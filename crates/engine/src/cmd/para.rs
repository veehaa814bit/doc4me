//! Paragraph formatting, lists and styles (Home › Paragraph, Home › Styles).

use std::sync::Arc;

use doc4me_doc::collate::{SortKey, sort_key};
use doc4me_doc::numbering::ListKind;
use doc4me_doc::props::{Align, Border, BorderStyle, Borders, LineSpacing, NumRef, ParaProps, Rgb, TabAlign, TabLeader, TabStop};
use doc4me_doc::styles::{Style, StyleKind};
use doc4me_doc::{Block, CharProps, Pos};
use serde_json::{Value, json};

mod tools;
use tools::{
    blank_between, convert_breaks, indent_to_spaces, remove_blank, remove_extra_spaces, remove_line_breaks, separate_paragraphs, spaces_to_indent,
    trim_leading,
};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("para.alignLeft", "Align Left", "Home › Paragraph", |s, _| align(s, Align::Left)).key("Mod+L"),
        CommandSpec::new("para.alignCenter", "Center", "Home › Paragraph", |s, _| align(s, Align::Center)).key("Mod+E"),
        CommandSpec::new("para.alignRight", "Align Right", "Home › Paragraph", |s, _| align(s, Align::Right)).key("Mod+R"),
        CommandSpec::new("para.justify", "Justify", "Home › Paragraph", |s, _| align(s, Align::Justify)).key("Mod+J"),
        CommandSpec::new("para.distribute", "Distributed", "Home › Paragraph", |s, _| align(s, Align::Distribute)).key("Mod+Shift+J"),
        CommandSpec::new("para.thaiDistribute", "Thai Distributed", "Home › Paragraph", |s, _| align(s, Align::ThaiDistribute)),
        CommandSpec::new("para.align", "Alignment", "Home › Paragraph", |s, v| {
            let a = match p::req_str(v, "value")? {
                "left" => Align::Left,
                "center" => Align::Center,
                "right" => Align::Right,
                "justify" | "both" => Align::Justify,
                "distribute" => Align::Distribute,
                "thaiDistribute" => Align::ThaiDistribute,
                // Logical edges, whatever the paragraph's direction.
                "start" => return fmt(s, &|p| p.align = Some(Align::Left)),
                "end" => return fmt(s, &|p| p.align = Some(Align::Right)),
                x => return Err(CmdError::Params(format!("unknown alignment `{x}`"))),
            };
            // An explicit value sets it (no toggling back to the start edge like the buttons).
            set_align(s, a)
        })
        .params(r#"{"value": "left|center|right|justify|distribute|thaiDistribute (as seen on the page) | start|end (reading direction)"}"#),
        CommandSpec::new("para.rtl", "Right-to-Left Text Direction", "Home › Paragraph", |s, v| direction(s, v, true))
            .params(r#"{"value"?: bool (false = left to right)}"#),
        CommandSpec::new("para.ltr", "Left-to-Right Text Direction", "Home › Paragraph", |s, v| direction(s, v, false))
            .params(r#"{"value"?: bool (false = right to left)}"#),
        CommandSpec::new("para.indent", "Increase Indent", "Home › Paragraph", indent).key("Mod+M"),
        CommandSpec::new("para.outdent", "Decrease Indent", "Home › Paragraph", outdent).key("Mod+Shift+M"),
        CommandSpec::new("para.hangingIndent", "Hanging Indent", "Home › Paragraph › Paragraph", |s, _| {
            fmt(s, &|p| {
                let l = p.indent_left.unwrap_or(0.0) + 36.0;
                p.indent_left = Some(l);
                p.indent_first = Some(-36.0);
                p.cancel_char_indents(true, false, true);
            })
        })
        .key("Mod+T"),
        CommandSpec::new("para.removeHanging", "Reduce Hanging Indent", "Home › Paragraph › Paragraph", |s, _| {
            fmt(s, &|p| {
                p.indent_left = Some((p.indent_left.unwrap_or(0.0) - 36.0).max(0.0));
                p.indent_first = Some(0.0);
                p.cancel_char_indents(true, false, true);
            })
        })
        .key("Mod+Shift+T"),
        CommandSpec::new("para.indents", "Indents", "Layout › Paragraph", |s, v| {
            let (l, r, f) = (p::f32(v, "left"), p::f32(v, "right"), p::f32(v, "firstLine"));
            fmt(s, &|p| {
                if let Some(x) = l {
                    p.indent_left = Some(x.clamp(-1584.0, 1584.0));
                }
                if let Some(x) = r {
                    p.indent_right = Some(x.clamp(-1584.0, 1584.0));
                }
                if let Some(x) = f {
                    p.indent_first = Some(x.clamp(-1584.0, 1584.0));
                }
                p.cancel_char_indents(l.is_some(), r.is_some(), f.is_some());
            })
        })
        .params(r#"{"left"?: pt, "right"?: pt, "firstLine"?: pt (negative = hanging)}"#),
        CommandSpec::new("para.lineSpacing", "Line and Paragraph Spacing", "Home › Paragraph", line_spacing)
            .params(r#"{"value": number (multiple) } | {"atLeast": pt} | {"exactly": pt}"#),
        CommandSpec::new("para.single", "Single Spacing", "Home › Paragraph › Line Spacing", |s, _| ls(s, LineSpacing::Multiple(1.0))).key("Mod+1"),
        CommandSpec::new("para.double", "Double Spacing", "Home › Paragraph › Line Spacing", |s, _| ls(s, LineSpacing::Multiple(2.0))).key("Mod+2"),
        CommandSpec::new("para.oneAndHalf", "1.5 Line Spacing", "Home › Paragraph › Line Spacing", |s, _| ls(s, LineSpacing::Multiple(1.5))).key("Mod+5"),
        CommandSpec::new("para.spacing", "Paragraph Spacing", "Layout › Paragraph", |s, v| {
            let (b, a) = (p::f32(v, "before"), p::f32(v, "after"));
            let (b_auto, a_auto) = (p::bool(v, "beforeAuto"), p::bool(v, "afterAuto"));
            let (b_set, a_set) = (b.is_some(), a.is_some());
            fmt(s, &|p| {
                // A set amount replaces automatic spacing.
                if let Some(x) = b {
                    p.space_before = Some(x.clamp(0.0, 1584.0));
                    p.space_before_auto = Some(false);
                }
                if let Some(x) = a {
                    p.space_after = Some(x.clamp(0.0, 1584.0));
                    p.space_after_auto = Some(false);
                }
                if let Some(on) = b_auto {
                    p.space_before_auto = Some(on);
                }
                if let Some(on) = a_auto {
                    p.space_after_auto = Some(on);
                }
            })?;
            cancel_line_spacing(s, b_set, a_set)
        })
        .params(r#"{"before"?: pt, "after"?: pt, "beforeAuto"?: bool, "afterAuto"?: bool (automatic, HTML-style spacing: 14 pt)}"#),
        CommandSpec::new("para.addSpaceBefore", "Add Space Before Paragraph", "Home › Paragraph › Line Spacing", |s, _| {
            let has = current_para(s).space_before > 0.0;
            fmt(s, &|p| {
                p.space_before = Some(if has { 0.0 } else { 12.0 });
                p.space_before_auto = Some(false);
            })?;
            cancel_line_spacing(s, true, false)
        }),
        CommandSpec::new("para.removeSpaceAfter", "Remove Space After Paragraph", "Home › Paragraph › Line Spacing", |s, _| {
            let has = current_para(s).space_after > 0.0;
            fmt(s, &|p| {
                p.space_after = Some(if has { 0.0 } else { 8.0 });
                p.space_after_auto = Some(false);
            })?;
            cancel_line_spacing(s, false, true)
        }),
        // Back to the paragraph style: direct indents, spacing, alignment… go; the style, list
        // membership and drop cap stay. ⌘Q quits on macOS, so Word for Mac uses ⌃Q.
        CommandSpec::new("para.reset", "Reset Paragraph Formatting", "Home › Paragraph", |s, _| {
            fmt(s, &|p| {
                *p = ParaProps { style: p.style.take(), numbering: p.numbering.take(), drop_cap: p.drop_cap.take(), drop_cap_margin: p.drop_cap_margin.take(), drop_cap_distance: p.drop_cap_distance.take(), ..Default::default() }
            })
        })
        .key(super::mac_or("Ctrl+Q", "Mod+Q")),
        CommandSpec::new("para.style", "Apply Style", "Home › Styles", apply_style).params(r#"{"style": string (name or id)}"#),
        CommandSpec::new("para.normal", "Normal Style", "Home › Styles", |s, v| apply_paragraph_style(s, v, "Normal")).key("Mod+Shift+N"),
        CommandSpec::new("para.heading1", "Heading 1", "Home › Styles", |s, v| apply_paragraph_style(s, v, "Heading1")).key("Mod+Alt+1"),
        CommandSpec::new("para.heading2", "Heading 2", "Home › Styles", |s, v| apply_paragraph_style(s, v, "Heading2")).key("Mod+Alt+2"),
        CommandSpec::new("para.heading3", "Heading 3", "Home › Styles", |s, v| apply_paragraph_style(s, v, "Heading3")).key("Mod+Alt+3"),
        CommandSpec::new("para.bullets", "Bullets", "Home › Paragraph", |s, v| list(s, v, ListKind::Bullet)).params(r#"{"kind"?: "bullet" | single char, "off"?: bool}"#).key("Mod+Shift+L"),
        CommandSpec::new("para.numbering", "Numbering", "Home › Paragraph", |s, v| list(s, v, ListKind::Numbered))
            .params(r#"{"kind"?: "numbered|numberedParen|upperLetter|lowerLetter|lowerLetterDot|lowerRoman|outline|thaiNumbers|thaiLetters|thaiCounting|parenDecimal|parenThaiNumbers|parenThaiLetters", "off"?: bool}"#),
        CommandSpec::new("para.multilevel", "Multilevel List", "Home › Paragraph", |s, v| list(s, v, ListKind::Legal)).params(r#"{"kind"?: "legal|outline|thaiLegal|thaiOutline|hierarchical|thaiHierarchical"}"#),
        CommandSpec::new("para.listLevel", "Change List Level", "Home › Paragraph › Bullets", |s, v| {
            let lvl = p::u64(v, "level").unwrap_or(0).min(8) as u8;
            fmt(s, &|p| {
                if let Some(n) = p.numbering.as_mut() {
                    let moved = n.level != lvl;
                    n.level = lvl;
                    if moved {
                        drop_direct_indents(p);
                    }
                }
            })
        })
        .params(r#"{"level": 0-8}"#),
        CommandSpec::new("para.restartNumbering", "Restart at 1", "Home › Paragraph › Numbering", restart_numbering),
        CommandSpec::new("para.continueNumbering", "Continue Numbering", "Home › Paragraph › Numbering", continue_numbering),
        CommandSpec::new("para.moveUp", "Move Paragraph Up", "Home › Paragraph", |s, _| move_paras(s, true))
            .key(if cfg!(target_os = "macos") { "Ctrl+Shift+Up" } else { "Alt+Shift+Up" }),
        CommandSpec::new("para.moveDown", "Move Paragraph Down", "Home › Paragraph", |s, _| move_paras(s, false))
            .key(if cfg!(target_os = "macos") { "Ctrl+Shift+Down" } else { "Alt+Shift+Down" }),
        CommandSpec::new("para.promote", "Promote", "Home › Paragraph", |s, _| outline_step(s, true))
            .key(if cfg!(target_os = "macos") { "Ctrl+Shift+Left" } else { "Alt+Shift+Left" }),
        CommandSpec::new("para.demote", "Demote", "Home › Paragraph", |s, _| outline_step(s, false))
            .key(if cfg!(target_os = "macos") { "Ctrl+Shift+Right" } else { "Alt+Shift+Right" }),
        CommandSpec::new("para.shading", "Shading", "Home › Paragraph", |s, v| {
            let c = p::str(v, "color").and_then(Rgb::parse);
            if p::bool(v, "paragraph") != Some(true) {
                // Text selected within one paragraph is shaded itself, as in Word, so No Color
                // takes off the shading a file gave it.
                if shades_text(s) {
                    return super::format::apply(s, &|x| x.shading = c);
                }
                // Whole cells are shaded to their edges; No Color also clears their paragraphs.
                if shades_cells(s) {
                    super::table::shade_cells(s, c)?;
                    return if c.is_none() { fmt(s, &|p| p.shading = None) } else { sel_result(s) };
                }
            }
            fmt(s, &|p| p.shading = c)
        })
        .params(r#"{"color": "RRGGBB" | null, "paragraph"?: bool} (text selected inside one paragraph is shaded itself, as in Word; selected table cells are shaded to their edges; `paragraph: true` shades the paragraphs instead, as Borders and Shading › Apply to: Paragraph)"#),
        CommandSpec::new("para.borders", "Borders", "Home › Paragraph", borders).params(
            r#"{"kind": "bottom|top|left|right|none|all|outside|inside|horizontalLine", "width"?: pt, "color"?: "RRGGBB", "style"?: "single|double|dotted|dashed|thick|triple|dotDash|wave", "sides"?: Sides} where Sides = {"top"|"left"|"bottom"|"right"|"between": {"style"?, "width"?: pt, "color"?: "RRGGBB"} | null}: exactly these sides (others off), instead of `kind` (with whole table cells selected, `kind` borders the cells as a block instead of their paragraphs)"#,
        ),
        CommandSpec::new("para.sort", "Sort", "Home › Paragraph", sort).params(r#"{"descending"?: bool}"#),
        CommandSpec::new("para.keepNext", "Keep with Next", "Home › Paragraph › Line and Page Breaks", |s, v| tog(s, v, |p| p.keep_next, |p, b| p.keep_next = Some(b)))
            .params(r#"{"value"?: bool}"#),
        CommandSpec::new("para.keepLines", "Keep Lines Together", "Home › Paragraph › Line and Page Breaks", |s, v| tog(s, v, |p| p.keep_lines, |p, b| p.keep_lines = Some(b)))
            .params(r#"{"value"?: bool}"#),
        CommandSpec::new("para.pageBreakBefore", "Page Break Before", "Home › Paragraph › Line and Page Breaks", |s, v| {
            tog(s, v, |p| p.page_break_before, |p, b| p.page_break_before = Some(b))
        })
        .params(r#"{"value"?: bool}"#),
        CommandSpec::new("para.widowControl", "Widow/Orphan Control", "Home › Paragraph › Line and Page Breaks", |s, v| {
            tog(s, v, |p| p.widow_control, |p, b| p.widow_control = Some(b))
        })
        .params(r#"{"value"?: bool}"#),
        CommandSpec::new("para.asianTypography", "Asian Typography", "Home › Paragraph › Asian Typography", asian_typography).params(
            r#"{"kinsoku"?: bool (East Asian line-breaking rules), "wordWrap"?: bool (false: Latin words may break at any character), "overflowPunct"?: bool (hanging punctuation), "topLinePunct"?: bool (compress punctuation at the start of a line), "autoSpaceDE"?: bool (space between Asian and Latin text), "autoSpaceDN"?: bool (space between Asian text and numbers)} — flags left out stay as they are; returns the flags at the caret"#,
        ),
        CommandSpec::new("para.tabs", "Tabs", "Home › Paragraph › Paragraph", tabs).params(
            r#"{"tabs"?: [TabStop] (replace the direct stops), "set"?: [TabStop], "clear"?: [pt], "clearAll"?: bool, "default"?: pt} where TabStop = {"pos": pt, "align"?: "left|center|right|decimal|bar", "leader"?: "none|dot|hyphen|underscore|middleDot"}"#,
        ),
        CommandSpec::new("para.outlineLevel", "Outline Level", "Home › Paragraph › Paragraph", |s, v| {
            let l = p::u64(v, "level").map(|x| x.min(9) as u8);
            fmt(s, &|p| p.outline_level = l)
        }),
        CommandSpec::new("para.set", "Set Paragraph Formatting", "Home › Paragraph › Paragraph", set_props)
        .params(r#"{"props": ParaProps, "onPage"?: {"align"?: "left|center|right|justify|distribute|thaiDistribute", "left"?: pt, "right"?: pt} (alignment and indents as seen on the page: each paragraph's own direction, after `props`, says which edge is its start)}"#),
        CommandSpec::new("para.dialog", "Paragraph Settings", "Home › Paragraph", |s, _| {
            s.push_ui_request(json!({"open": "paragraph"}));
            sel_result(s)
        })
        .pure(),
        CommandSpec::new("styles.create", "Create a Style", "Home › Styles", create_style).params(r#"{"name": string, "basedOn"?: string, "fromSelection"?: bool}"#),
        CommandSpec::new("styles.modify", "Modify Style", "Home › Styles", modify_style).params(
            r#"{"style": string, "chr"?: CharProps, "para"?: ParaProps, "name"?: string, "next"?: string, "basedOn"?: style | null, "list"?: {"num"?: id, "kind"?: kind} | null, "listLevel"?: 0..8, "clear"?: ["shading"|"borders"|"underlineColor"], "resetFormatting"?: bool, "newDocuments"?: bool (new blank documents have the style like this too; when that can't be saved, nothing changes)}"#,
        ),
        CommandSpec::new("styles.updateToMatch", "Update Style to Match Selection", "Home › Styles", update_to_match).params(r#"{"style"?: string}"#),
        CommandSpec::new("styles.delete", "Delete Style", "Home › Styles", delete_style).params(r#"{"style": string (name or id; custom styles only)}"#),
        CommandSpec::new("styles.manage", "Manage Styles", "Home › Styles", |s, v| {
            let sort = p::str(v, "sort").unwrap_or("recommended");
            if !matches!(sort, "recommended" | "alphabetical") {
                return Err(CmdError::Params(format!("unknown sort `{sort}` (recommended|alphabetical)")));
            }
            let list = manage_list(s, sort == "alphabetical");
            s.push_ui_request(json!({"open": "manageStyles"}));
            Ok(list)
        })
        .params(r#"{"sort"?: "recommended|alphabetical"} → [{id, name, type: "paragraph|character|linked|table", builtIn, inGallery, hidden, basedOn, priority, format}]"#)
        .pure(),
        CommandSpec::new("styles.setVisibility", "Show or Hide Style", "Home › Styles", set_visibility)
            .params(r#"{"style": string, "gallery"?: bool (Styles gallery, w:qFormat), "hidden"?: bool (hidden from style lists, w:semiHidden)}"#),
        CommandSpec::new("styles.list", "Styles", "Home › Styles", |s, _| {
            Ok(Value::Array(
                s.doc.styles.styles.iter().map(|st| json!({"id": st.id, "name": st.name, "kind": st.kind, "quick": st.quick, "basedOn": st.based_on})).collect(),
            ))
        })
        .pure(),
        CommandSpec::new("styles.pane", "Styles Pane", "Home › Styles", |s, _| {
            s.view.styles_pane = !s.view.styles_pane;
            sel_result(s)
        })
        .key("Mod+Alt+Shift+S")
        .pure(),
        CommandSpec::new("styles.apply", "Apply Styles", "Home › Styles", apply_styles)
            .params(r#"{"style"?: string (name or id)}"#)
            .key(super::non_mac("Mod+Shift+S"))
            .pure(),
        CommandSpec::new("styles.addToGallery", "Add to Style Gallery", "Home › Styles", |s, v| {
            let id = style_id(s, p::req_str(v, "style")?)?;
            let on = p::bool(v, "value").unwrap_or(true);
            if let Some(st) = std::sync::Arc::make_mut(&mut s.doc.styles).get_mut(&id) {
                st.quick = on;
            }
            sel_result(s)
        })
        .params(r#"{"style": string (id or name), "value"?: bool (default true; false takes it out)}"#),
        CommandSpec::new("para.convertBreaks", "Convert Line Breaks to Paragraphs", "Home › Paragraph › Paragraph Tools", convert_breaks)
            .params(r#"{"scope"?: "selection|all"}"#),
        CommandSpec::new("para.blankBetween", "Insert Blank Paragraphs Between", "Home › Paragraph › Paragraph Tools", blank_between)
            .params(r#"{"scope"?: "selection|all", "after"?: bool (also after the last paragraph)}"#),
        CommandSpec::new("para.separateParagraphs", "Separate Paragraphs", "Home › Paragraph › Paragraph Tools", separate_paragraphs)
            .params(r#"{"scope"?: "selection|all"}"#),
        CommandSpec::new("para.removeBlank", "Delete Blank Paragraphs", "Home › Paragraph › Paragraph Tools", remove_blank)
            .params(r#"{"scope"?: "selection|all"}"#),
        CommandSpec::new("para.trimLeadingSpaces", "Remove Leading Spaces", "Home › Paragraph › Paragraph Tools", trim_leading)
            .params(r#"{"scope"?: "selection|all"}"#),
        CommandSpec::new("para.removeExtraSpaces", "Remove Extra Spaces", "Home › Paragraph › Paragraph Tools", remove_extra_spaces)
            .params(r#"{"scope"?: "selection|all"}"#),
        CommandSpec::new("para.spacesToIndent", "Convert Spaces to Indentation", "Home › Paragraph › Paragraph Tools", spaces_to_indent)
            .params(r#"{"scope"?: "selection|all"}"#),
        CommandSpec::new("para.indentToSpaces", "Convert Indents to Spaces", "Home › Paragraph › Paragraph Tools", indent_to_spaces)
            .params(r#"{"scope"?: "selection|all"}"#),
        CommandSpec::new("para.removeLineBreaks", "Remove Line Breaks", "Home › Paragraph › Paragraph Tools", remove_line_breaks)
            .params(r#"{"scope"?: "selection|all"}"#),
    ]
}

/// Resolved paragraph props for the last paragraph affected by the selection.
pub fn current_para(s: &Session) -> doc4me_doc::resolve::ResolvedPara {
    // A selection ending at the next paragraph's start doesn't format that paragraph (#418), so
    // its state comes from the last paragraph it does cover.
    let (a, b) = s.sel.ordered();
    let mut at = s.sel.focus.clone();
    if let Some(last) = s.doc.para_paths_in(&a, &b).pop()
        && last != at.path
        && at == b
    {
        at = Pos { path: last, off: 0, ..at };
    }
    let props = s.doc.para_at(&at).map(|p| p.props.clone()).unwrap_or_default();
    s.doc.styles.resolve_para(&props)
}

/// The paragraph formatting of the table style of the table the paragraph at `path` is in, as
/// layout resolves the paragraph with it (`None` outside a table, or for a table without a style).
fn table_style_para(doc: &doc4me_doc::Document, story: doc4me_doc::StoryRef, path: &doc4me_doc::Path) -> Option<ParaProps> {
    // [.., table, row, cell, block]: the innermost table is the path less its last three steps.
    let table = path.0.len().checked_sub(3).filter(|&n| n > 0).and_then(|n| doc.table(story, &doc4me_doc::Path(path.0[..n].to_vec())))?;
    Some(doc.styles.table_style(table.props.style.as_deref()?)?.para)
}

/// After setting the space before/after in points in the selected paragraphs: keep spacing in
/// lines (each paragraph's own or inherited, from its style or its table's style) from winning
/// over it, as Word does (`w:beforeLines="0"`). Paragraphs without spacing in lines are left as
/// they are.
fn cancel_line_spacing(s: &mut Session, before: bool, after: bool) -> CmdResult {
    let story = s.sel.focus.story;
    for path in s.selected_paragraph_paths() {
        let Some(para) = s.doc.para(story, &path) else { continue };
        let table = table_style_para(&s.doc, story, &path);
        let [b, a] = s.doc.styles.resolve_para_in(&para.props, table.as_ref()).space_lines;
        let (b, a) = (before && b != 0.0, after && a != 0.0);
        if b || a {
            let para = s.doc.para_mut(story, &path)?;
            for (on, lines) in [(b, &mut para.props.space_before_lines), (a, &mut para.props.space_after_lines)] {
                if on {
                    *lines = Some(0.0);
                }
            }
            para.touch();
        }
    }
    sel_result(s)
}

/// Set Paragraph Formatting, the Paragraph dialog's OK as one undo step: `props` on
/// every selected paragraph, then `onPage`'s alignment and indents as seen on the page, each
/// paragraph's own direction (once `props` is applied) saying which edge is its start.
fn set_props(s: &mut Session, v: &Value) -> CmdResult {
    let props: ParaProps = p::props(v, "props")?.ok_or_else(|| CmdError::Params("`props` is required".into()))?;
    let page = v.get("onPage").cloned().unwrap_or(Value::Null);
    let align = match p::str(&page, "align") {
        None => None,
        Some("left") => Some(Align::Left),
        Some("center") => Some(Align::Center),
        Some("right") => Some(Align::Right),
        Some("justify" | "both") => Some(Align::Justify),
        Some("distribute") => Some(Align::Distribute),
        Some("thaiDistribute") => Some(Align::ThaiDistribute),
        Some(x) => return Err(CmdError::Params(format!("unknown alignment `{x}`"))),
    };
    let indent = |k: &str| p::f32(&page, k).map(|x| x.clamp(-1584.0, 1584.0));
    let (left, right) = (indent("left"), indent("right"));
    let story = s.sel.focus.story;
    // A frame's new geometry leaves its anchor lock alone unless that is given too.
    let keeps_lock = v.pointer("/props/frame").is_some_and(|f| f.is_object() && f.get("anchorLock").is_none());
    for path in s.selected_paragraph_paths() {
        let Some(para) = s.doc.para(story, &path) else { continue };
        let new = s.doc.styles.resolve_para(&para.props.clone().overlaid(&props));
        let (rtl, auto) = (new.bidi, (new.space_before_auto, new.space_after_auto));
        let locked = keeps_lock && para.props.frame.as_ref().is_some_and(|f| f.anchor_lock);
        let para = s.doc.para_mut(story, &path)?;
        para.props.overlay(&props);
        if let Some(f) = para.props.frame.as_mut().filter(|_| locked) {
            f.anchor_lock = true;
        }
        if let Some(a) = align {
            para.props.align = Some(a.visual(rtl));
        }
        let (start, end) = if rtl { (right, left) } else { (left, right) };
        if let Some(x) = start {
            para.props.indent_left = Some(x);
        }
        if let Some(x) = end {
            para.props.indent_right = Some(x);
        }
        // Space given in points takes the place of automatic spacing.
        if props.space_before.is_some() && props.space_before_auto.is_none() && auto.0 {
            para.props.space_before_auto = Some(false);
        }
        if props.space_after.is_some() && props.space_after_auto.is_none() && auto.1 {
            para.props.space_after_auto = Some(false);
        }
        para.touch();
        // An indent given in points wins over one in characters, the paragraph's own or its
        // style's, unless `props` gives the characters too: Word's dialog writes
        // `w:firstLineChars="0"` (and the like) for it. Paragraphs without one stay as they are.
        let points = |pt: bool, chars: Option<f32>| pt && chars.is_none();
        let set = [
            points(props.indent_left.is_some() || start.is_some(), props.indent_left_chars),
            points(props.indent_right.is_some() || end.is_some(), props.indent_right_chars),
            points(props.indent_first.is_some(), props.indent_first_chars),
        ];
        let Some(para) = s.doc.para(story, &path) else { continue };
        let chars = s.doc.styles.resolve_para(&para.props).indent_chars;
        let [l, r, f] = [0, 1, 2].map(|i| set[i] && chars[i] != 0.0);
        if l || r || f {
            s.doc.para_mut(story, &path)?.props.cancel_char_indents(l, r, f);
        }
    }
    // The space given in points (the dialog's Before/After) wins over spacing in lines, unless
    // `props` gives the lines too.
    let points_only = |pt: Option<f32>, lines: Option<f32>| pt.is_some() && lines.is_none();
    cancel_line_spacing(s, points_only(props.space_before, props.space_before_lines), points_only(props.space_after, props.space_after_lines))
}

/// Whether Shading (`para.shading` without `paragraph: true`) shades table cells: the selection is inside one
/// table and is not text within one paragraph ([`shades_text`]). What reads the colour in effect asks this too.
pub fn shades_cells(s: &Session) -> bool {
    !shades_text(s) && super::table::in_one_table(s)
}

pub fn fmt(s: &mut Session, f: &dyn Fn(&mut ParaProps)) -> CmdResult {
    let story = s.sel.focus.story;
    for path in s.selected_paragraph_paths() {
        let para = s.doc.para_mut(story, &path)?;
        f(&mut para.props);
        para.touch();
    }
    sel_result(s)
}

/// `a` is the alignment as seen on the page (the buttons): in a right-to-left paragraph
/// Align Left is its end edge.
fn align(s: &mut Session, a: Align) -> CmdResult {
    let r = current_para(s);
    // Clicking the active alignment again returns to the start edge (Word).
    let logical = a.visual(r.bidi);
    let target = if r.align == logical && logical != Align::Left { None } else { Some(a) };
    let focus_rtl = r.bidi;
    fmt(s, &|p| {
        let rtl = p.bidi.unwrap_or(focus_rtl);
        p.align = Some(target.map_or(Align::Left, |a| a.visual(rtl)));
    })
}

/// Set the alignment as seen on the page in every selected paragraph, in its own direction.
fn set_align(s: &mut Session, a: Align) -> CmdResult {
    let focus_rtl = current_para(s).bidi;
    fmt(s, &|p| p.align = Some(a.visual(p.bidi.unwrap_or(focus_rtl))))
}

/// Paragraph reading order (Word's Right-to-Left / Left-to-Right Text Direction buttons). Only
/// the direction changes: alignment and indents are logical, so a start-aligned paragraph moves
/// to the other side, as in Word. `rtl` is what the command turns on; `value: false` turns it off.
fn direction(s: &mut Session, v: &Value, rtl: bool) -> CmdResult {
    let on = p::bool(v, "value").unwrap_or(true);
    let want = if on { rtl } else { !rtl };
    fmt(s, &|p| p.bidi = Some(want))
}

fn tog(s: &mut Session, v: &Value, get: fn(&ParaProps) -> Option<bool>, set: fn(&mut ParaProps, bool)) -> CmdResult {
    let on = p::bool(v, "value").unwrap_or_else(|| {
        let r = current_para(s);
        let props = s.doc.para_at(&s.sel.focus).map(|p| p.props.clone()).unwrap_or_default();
        let _ = r;
        !get(&props).unwrap_or(false)
    });
    fmt(s, &|p| set(p, on))
}

/// Asian Typography (the Paragraph dialog's tab): sets the given flags on every selected
/// paragraph and returns the resolved flags at the caret.
fn asian_typography(s: &mut Session, v: &Value) -> CmdResult {
    let flag = |k: &str| p::bool(v, k);
    let (kinsoku, word_wrap, overflow, top_line, de, dn) =
        (flag("kinsoku"), flag("wordWrap"), flag("overflowPunct"), flag("topLinePunct"), flag("autoSpaceDE"), flag("autoSpaceDN"));
    let mut out = if [kinsoku, word_wrap, overflow, top_line, de, dn].iter().any(Option::is_some) {
        fmt(s, &|p| {
            let set = |field: &mut Option<bool>, val: Option<bool>| {
                if val.is_some() {
                    *field = val;
                }
            };
            set(&mut p.kinsoku, kinsoku);
            set(&mut p.word_wrap, word_wrap);
            set(&mut p.overflow_punct, overflow);
            set(&mut p.top_line_punct, top_line);
            set(&mut p.auto_space_de, de);
            set(&mut p.auto_space_dn, dn);
        })?
    } else {
        sel_result(s)?
    };
    let r = current_para(s);
    if let Some(o) = out.as_object_mut() {
        o.insert(
            "asianTypography".into(),
            json!({
                "kinsoku": r.kinsoku, "wordWrap": r.word_wrap, "overflowPunct": r.overflow_punct,
                "topLinePunct": r.top_line_punct, "autoSpaceDE": r.auto_space_de, "autoSpaceDN": r.auto_space_dn,
            }),
        );
    }
    Ok(out)
}

/// A list item that moves to another level takes that level's indents: a direct indent (a ruler
/// drag, a pasted block, a Word file's `w:ind`) would otherwise win over them and leave the item
/// out of line with its level.
pub(crate) fn drop_direct_indents(p: &mut ParaProps) {
    p.indent_left = None;
    p.indent_first = None;
    p.indent_left_chars = None;
    p.indent_first_chars = None;
}

pub fn indent(s: &mut Session, _: &Value) -> CmdResult {
    let a = s.sel.ordered().0;
    let paths = s.selected_paragraph_paths();
    let tab = s.doc.settings.default_tab.max(1.0);
    for path in paths {
        let (num, left) = {
            let Some(p) = s.doc.para(a.story, &path) else { continue };
            (p.props.numbering.filter(|n| n.num != 0), s.doc.styles.resolve_para(&p.props).indent_left)
        };
        let para = s.doc.para_mut(a.story, &path)?;
        match num {
            Some(n) => {
                let level = n.level.saturating_add(1).min(8);
                para.props.numbering = Some(NumRef { num: n.num, level });
                if level != n.level {
                    drop_direct_indents(&mut para.props);
                }
            }
            None => {
                para.props.indent_left = Some(((left / tab).floor() + 1.0) * tab);
                para.props.cancel_char_indents(true, false, false);
            }
        }
        para.touch();
    }
    sel_result(s)
}

pub fn outdent(s: &mut Session, _: &Value) -> CmdResult {
    let a = s.sel.ordered().0;
    let paths = s.selected_paragraph_paths();
    let tab = s.doc.settings.default_tab.max(1.0);
    for path in paths {
        let (num, left) = {
            let Some(p) = s.doc.para(a.story, &path) else { continue };
            (p.props.numbering.filter(|n| n.num != 0), s.doc.styles.resolve_para(&p.props).indent_left)
        };
        let para = s.doc.para_mut(a.story, &path)?;
        match num {
            Some(n) => {
                let level = n.level.saturating_sub(1);
                para.props.numbering = Some(NumRef { num: n.num, level });
                if level != n.level {
                    drop_direct_indents(&mut para.props);
                }
            }
            None => {
                para.props.indent_left = Some((((left / tab).ceil() - 1.0) * tab).max(0.0));
                para.props.cancel_char_indents(true, false, false);
            }
        }
        para.touch();
    }
    sel_result(s)
}

fn ls(s: &mut Session, l: LineSpacing) -> CmdResult {
    fmt(s, &|p| p.line_spacing = Some(l))
}

fn line_spacing(s: &mut Session, v: &Value) -> CmdResult {
    let l = if let Some(x) = p::f32(v, "atLeast") {
        LineSpacing::AtLeast(x.clamp(0.0, 1584.0))
    } else if let Some(x) = p::f32(v, "exactly") {
        LineSpacing::Exactly(x.clamp(0.7, 1584.0))
    } else {
        LineSpacing::Multiple(p::req_f32(v, "value")?.clamp(0.06, 132.0))
    };
    ls(s, l)
}

fn style_id(s: &Session, name: &str) -> Result<String, CmdError> {
    s.doc.styles.find(name).map(|x| x.id.clone()).ok_or_else(|| CmdError::Params(format!("no style `{name}`")))
}

/// Apply Styles. Pure itself: with a `style` it runs `para.style` as its own command (so undo,
/// protection, macro recording and Repeat see a real edit); without one it only shows the
/// styles pane, which is view state and never an edit.
fn apply_styles(s: &mut Session, v: &Value) -> CmdResult {
    match v.get("style") {
        None => {
            s.view.styles_pane = true;
            Ok(json!({"pane": true}))
        }
        Some(Value::String(name)) if !name.trim().is_empty() => s.run("para.style", &json!({"style": name})),
        Some(Value::String(_)) => Err(CmdError::Params("`style` must not be empty".into())),
        Some(_) => Err(CmdError::Params("`style` must be a string (name or id)".into())),
    }
}

/// The dedicated paragraph style shortcuts always target paragraphs.
fn apply_paragraph_style(s: &mut Session, v: &Value, name: &str) -> CmdResult {
    p::only_keys(v, &[])?;
    apply_named_style(s, name, false)
}

fn apply_named_style(s: &mut Session, name: &str, use_linked_char: bool) -> CmdResult {
    let id = style_id(s, name)?;
    let style = s.doc.styles.get(&id);
    let kind = style.map(|x| x.kind).unwrap_or_default();
    if kind == StyleKind::Character {
        return super::format::apply(s, &|c| c.style = Some(id.clone()));
    }
    let (a, b) = s.sel.ordered();
    if use_linked_char
        && kind == StyleKind::Paragraph
        && let Some(linked) = style.and_then(|st| st.linked.as_deref()).and_then(|id| s.doc.styles.get(id))
        && linked.kind == StyleKind::Character
        && partial_text_selection(s, &a, &b)
    {
        let id = linked.id.clone();
        // The outer command checks the requested style. Check the character style it will apply as well.
        super::protect::check_before(s, "format.charStyle", &json!({"style": id}))?;
        return super::format::apply(s, &|c| c.style = Some(id.clone()));
    }
    // A style linked to a list level (a heading in a numbered-headings list) brings its number.
    let numbered = s.doc.styles.resolve_para(&ParaProps { style: Some(id.clone()), ..Default::default() }).numbering.is_some();
    fmt(s, &|p| {
        p.style = Some(id.clone());
        // Applying a heading or Normal removes direct list numbering (except list styles); a
        // numbered style's own number replaces any direct numbering, even numbering switched off.
        if numbered || ((id.starts_with("Heading") || id == "Title" || id == "Normal") && p.numbering.is_some_and(|n| n.num != 0)) {
            p.numbering = None;
        }
    })?;
    reset_direct_formatting(s)?;
    s.pending = None;
    sel_result(s)
}

/// A nonempty stream of text within one paragraph, short of selecting all its text.
fn partial_text_selection(s: &Session, a: &Pos, b: &Pos) -> bool {
    a.story == b.story
        && a.path == b.path
        && a.off < b.off
        && s.selected_table_cells().is_none()
        && super::objects::object_selection(s).is_none()
        && s.doc.para_at(a).is_some_and(|p| b.off <= p.len() && (a.off > 0 || b.off < p.len()))
}

/// A character property a paragraph style can reset: whether a run sets it directly, and how to
/// clear it.
type Reset = (fn(&CharProps) -> bool, fn(&mut CharProps));

/// The direct character formatting applying a paragraph style can reset, as observed in Word.
/// Word keeps highlight, superscript and subscript, scale, shading, borders, the underline's
/// colour, language, no-proof and the character style whatever they cover, so they are not here.
const RESETS: [Reset; 24] = [
    (|c| c.font.is_some(), |c| c.set_font(None)),
    (|c| c.font_cs.is_some(), |c| c.set_font_cs(None)),
    (
        |c| c.font_ea.is_some() || c.font_ea_theme.is_some() || c.hint_ea.is_some(),
        |c| {
            c.set_font_ea(None);
            c.hint_ea = None;
        },
    ),
    (|c| c.size.is_some(), |c| c.size = None),
    (|c| c.size_cs.is_some(), |c| c.size_cs = None),
    (|c| c.color.is_some(), |c| c.color = None),
    (|c| c.bold.is_some(), |c| c.bold = None),
    (|c| c.bold_cs.is_some(), |c| c.bold_cs = None),
    (|c| c.italic.is_some(), |c| c.italic = None),
    (|c| c.italic_cs.is_some(), |c| c.italic_cs = None),
    (|c| c.underline.is_some(), |c| c.underline = None),
    (|c| c.strike.is_some(), |c| c.strike = None),
    (|c| c.double_strike.is_some(), |c| c.double_strike = None),
    (|c| c.caps.is_some(), |c| c.caps = None),
    (|c| c.small_caps.is_some(), |c| c.small_caps = None),
    (|c| c.spacing.is_some(), |c| c.spacing = None),
    (|c| c.position.is_some(), |c| c.position = None),
    (|c| c.kern.is_some(), |c| c.kern = None),
    (|c| c.hidden.is_some(), |c| c.hidden = None),
    (|c| c.emboss.is_some(), |c| c.emboss = None),
    (|c| c.engrave.is_some(), |c| c.engrave = None),
    (|c| c.outline.is_some(), |c| c.outline = None),
    (|c| c.shadow.is_some(), |c| c.shadow = None),
    (|c| c.emphasis.is_some(), |c| c.emphasis = None),
];

/// Clear `resets` in `a..b` of `para` (bytes), and in its mark when `mark`.
fn clear_resets(para: &mut doc4me_doc::Paragraph, a: usize, b: usize, mark: bool, resets: &[fn(&mut CharProps)]) -> Result<(), CmdError> {
    if resets.is_empty() {
        return Ok(());
    }
    let reset = |c: &mut CharProps| {
        for f in resets {
            f(c);
        }
    };
    para.format(a, b, &reset)?;
    if mark {
        reset(&mut para.mark);
    }
    para.touch();
    Ok(())
}

/// What applying a paragraph style does to direct character formatting, as observed in Word:
/// - A caret, or a selection of a whole paragraph or of several paragraphs: the selection from its
///   start to the end of its first paragraph decides, the paragraph mark counted as one character
///   (the whole paragraph for a caret). Each property in [`RESETS`] set directly on at least half
///   of those characters is reset in every selected paragraph, text and mark. One set on less
///   stays everywhere, even where it covers a whole later paragraph.
/// - A selection inside one paragraph: only the selection loses that formatting. Outside it,
///   nothing changes, however much of the paragraph it covers.
fn reset_direct_formatting(s: &mut Session) -> Result<(), CmdError> {
    let story = s.sel.focus.story;
    let (a, b) = s.sel.ordered();
    let paths = s.selected_paragraph_paths();
    let Some(first) = paths.first() else { return Ok(()) };
    let all: Vec<fn(&mut CharProps)> = RESETS.iter().map(|(_, clear)| *clear).collect();
    if a != b && a.path == b.path && paths.len() == 1 {
        let para = s.doc.para_mut(story, first)?;
        let (from, to) = (para.clamp(a.off), para.clamp(b.off));
        if from > 0 || to < para.len() {
            return clear_resets(para, from, to, false, &all);
        }
    }
    // Characters of the first paragraph from `start`, the mark included, and how many of them set
    // each property.
    let para = s.doc.para(story, first).ok_or_else(|| CmdError::Failed("the selected paragraph is gone".into()))?;
    let start = if a != b && a.path == *first { para.clamp(a.off) } else { 0 };
    let total = para.text.get(start..).map_or(0, |t| t.chars().count()).saturating_add(1);
    let mut set = [0usize; RESETS.len()];
    let runs = para.run_ranges().map(|(r, c)| (para.text.get(r.start.max(start)..r.end.max(start)).map_or(0, |t| t.chars().count()), c));
    for (n, c) in runs.chain(std::iter::once((1, &para.mark))) {
        for (count, (has, _)) in set.iter_mut().zip(RESETS.iter()) {
            if has(c) {
                *count = count.saturating_add(n);
            }
        }
    }
    let reset: Vec<fn(&mut CharProps)> =
        set.iter().zip(RESETS.iter()).filter(|(count, _)| count.saturating_mul(2) >= total).map(|(_, (_, clear))| *clear).collect();
    for path in &paths {
        let para = s.doc.para_mut(story, path)?;
        let len = para.len();
        clear_resets(para, 0, len, true, &reset)?;
    }
    Ok(())
}

/// Deserialize `T` from `v`, rejecting unknown fields on `T` and any nested structs.
fn deserialize_strict<T: serde::de::DeserializeOwned>(section: &str, v: &Value) -> Result<T, CmdError> {
    use serde::de::{DeserializeSeed, EnumAccess, IntoDeserializer, MapAccess, SeqAccess, VariantAccess, Visitor};

    struct StrictDe<'a> {
        value: &'a Value,
        path: String,
    }
    struct StrictSeq<'a> {
        iter: std::slice::Iter<'a, Value>,
        path: &'a str,
        index: usize,
    }
    struct StrictMap<'a> {
        iter: serde_json::map::Iter<'a>,
        path: &'a str,
        current_key: Option<&'a str>,
        pending: Option<&'a Value>,
    }
    struct StrictEnum<'a> {
        variant: &'a str,
        value: &'a Value,
        path: String,
    }

    fn format_expected(fields: &[&str]) -> String {
        match fields {
            [] => "there are no fields".into(),
            [one] => format!("expected `{one}`"),
            [a, b] => format!("expected `{a}` or `{b}`"),
            _ => {
                let list = fields.iter().map(|f| format!("`{f}`")).collect::<Vec<_>>().join(", ");
                format!("expected one of {list}")
            }
        }
    }

    // Internally tagged enums buffer their fields before decoding them, bypassing StrictMap.
    fn validate_text_fill(path: &str, fill: &Value) -> Result<(), serde_json::Error> {
        let fill_path = format!("{path}.fill");
        let tag = fill.get("type").or_else(|| fill.get(0));
        // Serde's numeric variant indices follow the TextFill declaration order.
        let fields: &[_] = match (tag.and_then(Value::as_str), tag.and_then(Value::as_u64)) {
            (Some("none"), _) | (_, Some(0)) => &["type"],
            (Some("solid"), _) | (_, Some(1)) => &["type", "color", "transparency"],
            (Some("gradient"), _) | (_, Some(2)) => &["type", "stops", "angle"],
            _ => return Ok(()), // The regular decoder reports missing or unknown tags.
        };
        let stops = if let Some(map) = fill.as_object() {
            if let Some(key) = map.keys().find(|key| !fields.contains(&key.as_str())) {
                return Err(serde::de::Error::custom(format!("`{fill_path}`: unknown field `{key}`, {}", format_expected(fields))));
            }
            map.get("stops")
        } else if fields.contains(&"stops") {
            fill.get(1)
        } else {
            None
        };
        if let Some(stops) = stops.and_then(Value::as_array) {
            for (i, stop) in stops.iter().enumerate() {
                let stop_path = format!("{fill_path}.stops[{i}]");
                <doc4me_doc::wordart::GradStop as serde::Deserialize>::deserialize(StrictDe { value: stop, path: stop_path.clone() })
                    .map_err(|e| with_path(&stop_path, e))?;
            }
        }
        Ok(())
    }

    fn has_path_prefix(msg: &str, path: &str) -> bool {
        msg.strip_prefix('`').and_then(|rest| rest.strip_prefix(path)).is_some_and(|rest| matches!(rest.chars().next(), Some('`' | '.' | '[')))
    }

    fn with_path(path: &str, err: serde_json::Error) -> serde_json::Error {
        let msg = err.to_string();
        if has_path_prefix(&msg, path) { err } else { serde::de::Error::custom(format!("`{path}`: {msg}")) }
    }

    impl<'de> SeqAccess<'de> for StrictSeq<'_> {
        type Error = serde_json::Error;
        fn next_element_seed<S: DeserializeSeed<'de>>(&mut self, seed: S) -> Result<Option<S::Value>, Self::Error> {
            let Some(v) = self.iter.next() else { return Ok(None) };
            let idx = self.index;
            self.index += 1;
            let child = format!("{}[{idx}]", self.path);
            seed.deserialize(StrictDe { value: v, path: child.clone() }).map(Some).map_err(|e| with_path(&child, e))
        }
    }

    impl<'de> MapAccess<'de> for StrictMap<'_> {
        type Error = serde_json::Error;
        fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>, Self::Error> {
            let Some((k, v)) = self.iter.next() else { return Ok(None) };
            self.current_key = Some(k.as_str());
            self.pending = Some(v);
            seed.deserialize(k.as_str().into_deserializer()).map(Some)
        }
        fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, Self::Error> {
            let v = self.pending.take().ok_or_else(|| serde::de::Error::custom("missing map value"))?;
            let key = self.current_key.take().unwrap_or("");
            let child = format!("{}.{key}", self.path);
            seed.deserialize(StrictDe { value: v, path: child.clone() }).map_err(|e| with_path(&child, e))
        }
    }

    impl<'de> VariantAccess<'de> for StrictEnum<'_> {
        type Error = serde_json::Error;
        fn unit_variant(self) -> Result<(), Self::Error> {
            serde::Deserialize::deserialize(self.value)
        }
        fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, Self::Error> {
            let child = format!("{}.{}", self.path, self.variant);
            seed.deserialize(StrictDe { value: self.value, path: child.clone() }).map_err(|e| with_path(&child, e))
        }
        fn tuple_variant<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, Self::Error> {
            let child = format!("{}.{}", self.path, self.variant);
            serde::Deserializer::deserialize_tuple(StrictDe { value: self.value, path: child.clone() }, len, visitor)
                .map_err(|e| with_path(&child, e))
        }
        fn struct_variant<V: Visitor<'de>>(self, fields: &'static [&'static str], visitor: V) -> Result<V::Value, Self::Error> {
            let child = format!("{}.{}", self.path, self.variant);
            serde::Deserializer::deserialize_struct(StrictDe { value: self.value, path: child.clone() }, "", fields, visitor)
                .map_err(|e| with_path(&child, e))
        }
    }

    impl<'de> EnumAccess<'de> for StrictEnum<'_> {
        type Error = serde_json::Error;
        type Variant = Self;
        fn variant_seed<V: DeserializeSeed<'de>>(self, seed: V) -> Result<(V::Value, Self::Variant), Self::Error> {
            let val = seed.deserialize(self.variant.into_deserializer()).map_err(|e| with_path(&self.path, e))?;
            Ok((val, self))
        }
    }

    impl<'de> serde::Deserializer<'de> for StrictDe<'_> {
        type Error = serde_json::Error;

        fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
            match self.value {
                Value::Null => visitor.visit_unit(),
                Value::Bool(b) => visitor.visit_bool(*b),
                Value::Number(n) => n.deserialize_any(visitor),
                Value::String(s) => visitor.visit_str(s),
                Value::Array(arr) => visitor.visit_seq(StrictSeq { iter: arr.iter(), path: &self.path, index: 0 }),
                Value::Object(map) => visitor.visit_map(StrictMap { iter: map.iter(), path: &self.path, current_key: None, pending: None }),
            }
        }

        fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
            if self.value.is_null() { visitor.visit_none() } else { visitor.visit_some(self) }
        }

        fn deserialize_newtype_struct<V: Visitor<'de>>(self, _name: &'static str, visitor: V) -> Result<V::Value, Self::Error> {
            visitor.visit_newtype_struct(self)
        }

        fn deserialize_enum<V: Visitor<'de>>(
            self,
            _name: &'static str,
            _variants: &'static [&'static str],
            visitor: V,
        ) -> Result<V::Value, Self::Error> {
            match self.value {
                Value::String(s) => visitor.visit_enum(s.as_str().into_deserializer()).map_err(|e| with_path(&self.path, e)),
                Value::Object(map) if map.len() == 1 => {
                    if let Some((k, v)) = map.iter().next() {
                        visitor.visit_enum(StrictEnum { variant: k, value: v, path: self.path })
                    } else {
                        self.deserialize_any(visitor)
                    }
                }
                _ => self.deserialize_any(visitor),
            }
        }

        fn deserialize_struct<V: Visitor<'de>>(
            self,
            name: &'static str,
            fields: &'static [&'static str],
            visitor: V,
        ) -> Result<V::Value, Self::Error> {
            if name == "TextEffects" {
                let fill = match self.value {
                    Value::Array(values) => fields.iter().position(|&field| field == "fill").and_then(|index| values.get(index)),
                    _ => self.value.get("fill"),
                };
                if let Some(fill) = fill {
                    validate_text_fill(&self.path, fill)?;
                }
            }
            if let Value::Object(map) = self.value {
                for key in map.keys() {
                    if !fields.contains(&key.as_str()) {
                        return Err(serde::de::Error::custom(format!("`{}`: unknown field `{key}`, {}", self.path, format_expected(fields))));
                    }
                }
                return visitor.visit_map(StrictMap { iter: map.iter(), path: &self.path, current_key: None, pending: None });
            }
            self.deserialize_any(visitor)
        }

        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf
            unit unit_struct seq tuple tuple_struct map identifier ignored_any
        }
    }

    T::deserialize(StrictDe { value: v, path: section.to_string() }).map_err(|e| {
        let msg = e.to_string();
        if has_path_prefix(&msg, section) { CmdError::Params(msg) } else { CmdError::Params(format!("`{section}`: {msg}")) }
    })
}

fn apply_style(s: &mut Session, v: &Value) -> CmdResult {
    apply_named_style(s, p::req_str(v, "style")?, true)
}

/// Partition the selected paragraphs into `(list_paths, blank_paths)` using the
/// `skip_blank_list_paragraphs` preference. Blanks are skipped only beside text: a caret in an
/// empty paragraph starts a list there, and empty table cells selected on their own (a column for
/// row numbers) are numbered.
pub(crate) fn list_target_paths(s: &Session) -> (Vec<doc4me_doc::Path>, Vec<doc4me_doc::Path>) {
    let story = s.sel.ordered().0.story;
    let selected = s.selected_paragraph_paths();
    let is_blank = |path: &doc4me_doc::Path| s.doc.para(story, path).is_some_and(|x| x.is_empty());
    let skip_blank = s.prefs.skip_blank_list_paragraphs && !selected.iter().all(is_blank);
    selected.into_iter().partition(|path| !(skip_blank && is_blank(path)))
}

/// Remove numbering, direct list indents, and (when it adds no numbering) `ListParagraph`.
fn clear_list_props(props: &mut ParaProps, keep_list_style: bool) {
    props.numbering = Some(NumRef { num: 0, level: 0 });
    props.indent_left = None;
    props.indent_first = None;
    props.indent_left_chars = None;
    props.indent_first_chars = None;
    if props.style.as_deref() == Some("ListParagraph") && !keep_list_style {
        props.style = None;
    }
}

/// Apply `f` to `list_paths`, clearing numbering from any skipped `blank_paths` that were already
/// in a list so no old bullet or number is left among the new list.
pub(crate) fn apply_to_list_targets(
    s: &mut Session,
    list_paths: &[doc4me_doc::Path],
    blank_paths: &[doc4me_doc::Path],
    f: &dyn Fn(&mut ParaProps),
) -> CmdResult {
    let story = s.sel.ordered().0.story;
    if !blank_paths.is_empty() {
        let keep_list_style = s.doc.styles.resolve_para(&ParaProps { style: Some("ListParagraph".into()), ..Default::default() }).numbering.is_some();
        for path in blank_paths {
            let para = s.doc.para(story, path);
            if para.is_some_and(|x| s.doc.styles.resolve_para(&x.props).numbering.is_some_and(|n| n.num != 0)) {
                let para = s.doc.para_mut(story, path)?;
                clear_list_props(&mut para.props, keep_list_style);
                para.touch();
            }
        }
    }
    for path in list_paths {
        let para = s.doc.para_mut(story, path)?;
        f(&mut para.props);
        para.touch();
    }
    sel_result(s)
}

/// Toggle lists using effective paragraph numbering; an explicit off request removes numbering.
fn list(s: &mut Session, v: &Value, default: ListKind) -> CmdResult {
    let kind = p::str(v, "kind").and_then(ListKind::parse).unwrap_or(default);
    let off = p::bool(v, "off").unwrap_or(false);
    let a = s.sel.ordered().0;
    let (list_paths, blank_paths) = list_target_paths(s);
    // Toggle: if every paragraph the list applies to already has this kind of list, remove it.
    let current: Vec<Option<NumRef>> = list_paths
        .iter()
        .map(|p| s.doc.para(a.story, p).and_then(|x| s.doc.styles.resolve_para(&x.props).numbering).filter(|n| n.num != 0))
        .collect();
    let same_kind = |n: &NumRef| {
        let want = doc4me_doc::numbering::levels_for(kind);
        // Is the list's level `i` (with this list's own overrides) the preset's level `i`?
        let level_is = |i: u8, with_text: bool| match (s.doc.numbering.level(n.num, i), want.get(usize::from(i))) {
            (Some(l), Some(w)) => {
                (w.format == doc4me_doc::section::NumFormat::Bullet) == (l.format == doc4me_doc::section::NumFormat::Bullet)
                    // A named preset is the same one only in its number style and text: "1." and "A." are
                    // both `%1.`, so picking one over the other changes the list, not switches it off.
                    && (!with_text || (w.text == l.text && super::format::auto_num_format(s, w.format) == l.format))
            }
            _ => false,
        };
        let named = p::str(v, "kind").is_some();
        // A named preset is told by its first level as well as the paragraph's own, as deeper levels of
        // two presets can look alike; unless the list starts with the other kind of marker (a bullet
        // above numbers, or the reverse), where the paragraph's own level decides.
        let is_bullet = |i: u8| s.doc.numbering.level(n.num, i).map(|l| l.format == doc4me_doc::section::NumFormat::Bullet);
        let one_kind_throughout = is_bullet(0) == is_bullet(n.level);
        level_is(n.level, named) && (!named || !one_kind_throughout || level_is(0, true))
    };
    let remove = off || (!current.is_empty() && current.iter().all(|n| n.as_ref().is_some_and(same_kind)));
    if remove {
        let keep_list_style = s.doc.styles.resolve_para(&ParaProps { style: Some("ListParagraph".into()), ..Default::default() }).numbering.is_some();
        return fmt(s, &|p| clear_list_props(p, keep_list_style));
    }
    // Continue the list of the previous paragraph if it has the same kind; else a new list.
    let prev_num = s
        .doc
        .prev_para(a.story, &a.path)
        .and_then(|q| s.doc.para(a.story, &q).and_then(|x| x.props.numbering))
        .filter(|n| n.num != 0 && same_kind(&NumRef { level: 0, ..*n }));
    let num = match prev_num {
        Some(n) => n.num,
        None => match kind {
            ListKind::Bullet | ListKind::BulletChar(_) => match s.doc.numbering.find_kind(kind) {
                Some(n) => n,
                None => Arc::make_mut(&mut s.doc.numbering).add_list(kind),
            },
            _ => super::format::new_list(s, kind),
        },
    };
    apply_to_list_targets(s, &list_paths, &blank_paths, &|props| {
        let level = props.numbering.filter(|n| n.num != 0).map(|n| n.level).unwrap_or(0);
        props.numbering = Some(NumRef { num, level });
        props.indent_left = None;
        props.indent_first = None;
        props.indent_left_chars = None;
        props.indent_first_chars = None;
        if props.style.is_none() || props.style.as_deref() == Some("Normal") {
            props.style = Some("ListParagraph".into());
        }
    })
}

fn restart_numbering(s: &mut Session, _: &Value) -> CmdResult {
    let f = s.sel.focus.clone();
    let Some(n) = s.doc.para_at(&f).and_then(|p| p.props.numbering).filter(|n| n.num != 0) else {
        return Err(CmdError::Failed("not in a numbered list".into()));
    };
    let new = std::sync::Arc::make_mut(&mut s.doc.numbering).restart(n.num).ok_or_else(|| CmdError::Failed("bad list".into()))?;
    // This paragraph and the following ones of the same list use the new instance.
    let paths: Vec<_> = s.doc.para_paths(f.story).into_iter().filter(|p| *p >= f.path).collect();
    for path in paths {
        let para = s.doc.para_mut(f.story, &path)?;
        match para.props.numbering {
            Some(x) if x.num == n.num => {
                para.props.numbering = Some(NumRef { num: new, level: x.level });
                para.touch();
            }
            _ => {
                if para.props.numbering.is_none() && !para.is_empty() {
                    break;
                }
            }
        }
    }
    sel_result(s)
}

/// Join this list instance to the nearest earlier instance of the same list definition.
fn continue_numbering(s: &mut Session, _: &Value) -> CmdResult {
    let f = s.sel.focus.clone();
    let current =
        s.doc.para_at(&f).and_then(|p| p.props.numbering).filter(|n| n.num != 0).ok_or_else(|| CmdError::Failed("not in a numbered list".into()))?;
    let abstract_id = s.doc.numbering.num(current.num).map(|n| n.abstract_id).ok_or_else(|| CmdError::Failed("bad list".into()))?;
    let paths = s.doc.para_paths(f.story);
    let previous = paths
        .iter()
        .rev()
        .filter(|path| **path < f.path)
        .filter_map(|path| s.doc.para(f.story, path).and_then(|p| p.props.numbering).filter(|n| n.num != 0))
        .find(|n| s.doc.numbering.num(n.num).is_some_and(|instance| instance.abstract_id == abstract_id))
        .ok_or_else(|| CmdError::Failed("no previous compatible list".into()))?;
    for path in paths.into_iter().filter(|path| *path >= f.path) {
        let para = s.doc.para_mut(f.story, &path)?;
        match para.props.numbering {
            Some(n) if n.num == current.num => {
                para.props.numbering = Some(NumRef { num: previous.num, level: n.level });
                para.touch();
            }
            _ if !para.is_empty() => break,
            _ => {}
        }
    }
    sel_result(s)
}

/// Most tab stops a paragraph keeps.
const MAX_TABS: usize = 64;

/// Tab stops: replace the direct list, set and clear stops, and change the default interval, in
/// one step. Clearing a stop the paragraph style defines records a clear stop over it.
fn tabs(s: &mut Session, v: &Value) -> CmdResult {
    let stops = |k: &str| -> Result<Option<Vec<TabStop>>, CmdError> {
        let Some(x) = v.get(k).filter(|x| !x.is_null()) else { return Ok(None) };
        let list: Vec<TabStop> = serde_json::from_value(x.clone()).map_err(|e| CmdError::Params(format!("`{k}`: {e}")))?;
        if list.len() > MAX_TABS {
            return Err(CmdError::Params(format!("at most {MAX_TABS} tab stops")));
        }
        if list.iter().any(|t| !t.pos.is_finite() || t.pos.abs() > 1584.0) {
            return Err(CmdError::Params("tab positions are points within ±1584".into()));
        }
        Ok(Some(list))
    };
    let replace = stops("tabs")?;
    let set = stops("set")?.unwrap_or_default();
    let clear: Vec<f32> = match v.get("clear").filter(|x| !x.is_null()) {
        None => Vec::new(),
        Some(x) => {
            let list: Vec<f32> = serde_json::from_value(x.clone()).map_err(|e| CmdError::Params(format!("`clear`: {e}")))?;
            if list.len() > MAX_TABS || list.iter().any(|p| !p.is_finite()) {
                return Err(CmdError::Params(format!("`clear` is at most {MAX_TABS} positions in points")));
            }
            list
        }
    };
    let clear_all = p::bool(v, "clearAll").unwrap_or(false);
    if let Some(d) = p::f32(v, "default") {
        s.doc.settings.default_tab = d.clamp(1.0, 1584.0);
    }
    if replace.is_none() && set.is_empty() && clear.is_empty() && !clear_all {
        return sel_result(s);
    }
    let styles = s.doc.styles.clone();
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    fmt(s, &|p| {
        // The stops the paragraph inherits from its style.
        let inherited = styles.resolve_para(&ParaProps { tabs: None, ..p.clone() }).tabs;
        let mut list = replace.clone().unwrap_or_else(|| p.tabs.clone().unwrap_or_default());
        let clear_at = |list: &mut Vec<TabStop>, pos: f32| {
            list.retain(|t| !near(t.pos, pos));
            if inherited.iter().any(|t| near(t.pos, pos)) {
                list.push(TabStop { pos, align: TabAlign::Clear, leader: TabLeader::None });
            }
        };
        if clear_all {
            list.clear();
            for t in &inherited {
                clear_at(&mut list, t.pos);
            }
        }
        for pos in &clear {
            clear_at(&mut list, *pos);
        }
        for t in &set {
            list.retain(|x| !near(x.pos, t.pos));
            list.push(*t);
        }
        list.sort_by(|a, b| a.pos.total_cmp(&b.pos));
        list.truncate(MAX_TABS);
        p.tabs = Some(list);
    })
}

/// A `sides` object: exactly the sides it names, each `{"style", "width", "color"}`.
pub fn border_sides(v: &Value, space_tb: f32, space_lr: f32) -> Result<Borders, CmdError> {
    let obj = v.as_object().ok_or_else(|| CmdError::Params("`sides` is an object".into()))?;
    let side = |k: &str, space: f32| -> Option<Border> {
        let x = obj.get(k).filter(|x| x.is_object())?;
        let style = p::str(x, "style").map(BorderStyle::from_ooxml).unwrap_or(BorderStyle::Single);
        let width = p::f32(x, "width").unwrap_or(0.5).clamp(0.25, 6.0);
        Some(Border { style, width, color: p::str(x, "color").and_then(Rgb::parse), space })
    };
    Ok(Borders {
        top: side("top", space_tb),
        left: side("left", space_lr),
        bottom: side("bottom", space_tb),
        right: side("right", space_lr),
        between: side("between", space_tb),
        inside_v: None,
    })
}

/// Move Paragraph Up / Down (Alt+Shift+Up/Down, ⌃⇧↑/↓ on macOS): the paragraphs the selection
/// touches swap places with the paragraph above or below, in their own container (the story or
/// a table cell), keeping their formatting and list membership; the selection moves with them.
/// A selection that ends at the very start of a paragraph doesn't touch that paragraph (a
/// selected paragraph includes its mark). Refused at the top or bottom of the container, next to
/// a table, across a section break and for a selection across table cells.
/// Alt+Shift+Up / Down with the selection in one table: its rows move past the row above or below.
fn move_rows(s: &mut Session, up: bool) -> Option<CmdResult> {
    let (a, b) = s.sel.ordered();
    let ((ta, ra, _), (tb, rb, _)) = (a.path.cell()?, b.path.cell()?);
    if ta != tb || a.story != b.story {
        return None;
    }
    let (story, depth) = (a.story, ta.0.len());
    let (lo, hi) = (ra.min(rb), ra.max(rb));
    Some((|| {
        let t = s.doc.table_mut(story, &ta)?;
        if up {
            let Some(above) = lo.checked_sub(1) else { return Err(CmdError::Failed("already at the top".into())) };
            t.rows.get_mut(above..=hi).ok_or_else(|| CmdError::Failed("bad rows".into()))?.rotate_left(1);
        } else {
            let below = hi + 1;
            if below >= t.rows.len() {
                return Err(CmdError::Failed("already at the bottom".into()));
            }
            t.rows.get_mut(lo..=below).ok_or_else(|| CmdError::Failed("bad rows".into()))?.rotate_right(1);
        }
        for p in [&mut s.sel.anchor, &mut s.sel.focus] {
            if p.path.0.starts_with(&ta.0)
                && let Some(row) = p.path.0.get_mut(depth)
            {
                *row = if up { row.saturating_sub(1) } else { *row + 1 };
            }
        }
        sel_result(s)
    })())
}

fn move_paras(s: &mut Session, up: bool) -> CmdResult {
    // Outline view: what's collapsed moves with its heading, past whole shown paragraphs.
    if let Some(r) = super::outline::move_shown(s, up) {
        return r;
    }
    // In a table Word moves the selected rows.
    if let Some(r) = move_rows(s, up) {
        return r;
    }
    let (a, b) = s.sel.ordered();
    if a.story != b.story || a.path.parent() != b.path.parent() {
        return Err(CmdError::Failed("select paragraphs in one place (not across table cells) to move them".into()));
    }
    let i0 = a.path.last();
    let mut i1 = b.path.last();
    let past_end = i1 > i0 && b.off == 0;
    if past_end {
        i1 -= 1;
    }
    let bl = s.doc.container_mut(a.story, &a.path)?;
    let (lo, hi) = if up {
        let Some(n) = i0.checked_sub(1) else { return Err(CmdError::Failed("already at the top".into())) };
        (n, i1)
    } else {
        let n = i1.saturating_add(1);
        if n >= bl.len() {
            return Err(CmdError::Failed("already at the bottom".into()));
        }
        (i0, n)
    };
    let neighbour = if up { lo } else { hi };
    if !matches!(bl.get(neighbour).map(|b| &**b), Some(Block::Para(_))) {
        return Err(CmdError::Failed("a table is in the way".into()));
    }
    let Some(slice) = bl.get_mut(lo..=hi) else { return Err(CmdError::Failed("bad range".into())) };
    if slice.iter().any(|b| b.as_para().is_some_and(|p| p.section.is_some())) {
        return Err(CmdError::Failed("paragraphs don't move across a section break".into()));
    }
    if up {
        slice.rotate_left(1);
    } else {
        slice.rotate_right(1);
    }
    // The selection follows the moved paragraphs.
    let len = bl.len();
    let shift = |p: &Pos| -> Pos {
        let i = p.path.last();
        let j = if (i0..=i1).contains(&i) {
            if up { i - 1 } else { i + 1 }
        } else if !up && i == i1 + 1 {
            // The end just past the range: the start of whatever follows it now.
            return if i1 + 2 < len {
                Pos { path: p.path.with_last(i1 + 2), off: 0, ..p.clone() }
            } else {
                Pos { path: p.path.with_last(i1 + 1), off: usize::MAX, ..p.clone() }
            };
        } else {
            i
        };
        Pos { path: p.path.with_last(j), ..p.clone() }
    };
    let (anchor, focus) = (shift(&s.sel.anchor), shift(&s.sel.focus));
    s.sel = crate::Selection { anchor: s.doc.clamp(&anchor), focus: s.doc.clamp(&focus) };
    s.goal_x = None;
    sel_result(s)
}

/// The heading level (1–9) a paragraph's style gives it, if it is a heading.
fn heading_level(s: &Session, props: &ParaProps) -> Option<u8> {
    s.doc.styles.resolve_para(props).outline_level.filter(|l| *l < 9).map(|l| l + 1)
}

/// Give paragraph `path` Heading `level` (1–9), or make it body text (`None`: the default
/// paragraph style); its own outline level goes, so the style's counts.
pub(crate) fn set_heading(s: &mut Session, story: doc4me_doc::StoryRef, path: &doc4me_doc::Path, level: Option<u8>) -> Result<(), CmdError> {
    let style = level.map(|n| ensure_heading_style(s, n.clamp(1, 9)));
    let para = s.doc.para_mut(story, path)?;
    para.props.style = style;
    para.props.outline_level = None;
    para.touch();
    Ok(())
}

/// Make sure the built-in `Heading{n}` style (and its linked character style) is in the
/// document, for files that didn't bring it.
fn ensure_heading_style(s: &mut Session, n: u8) -> String {
    let id = format!("Heading{n}");
    if s.doc.styles.get(&id).is_none() {
        let builtin = doc4me_doc::styles::StyleSheet::builtin();
        for sid in [id.clone(), format!("{id}Char")] {
            if s.doc.styles.get(&sid).is_none()
                && let Some(st) = builtin.get(&sid).cloned()
            {
                std::sync::Arc::make_mut(&mut s.doc.styles).upsert(st);
            }
        }
        touch_all(s);
    }
    id
}

/// Promote / Demote (Alt+Shift+Left/Right, ⌃⇧←/→ on macOS), Word's outline keys outside Outline
/// view: a heading goes up or down one level (Heading 1 and Heading 9 are the ends); body text
/// promoted becomes a heading at the level of the heading before it (Heading 1 when there is
/// none) and can't be demoted further; a list item changes list level like Shift+Tab / Tab.
fn outline_step(s: &mut Session, promote: bool) -> CmdResult {
    // Outline view: the headings hidden under a collapsed heading move a level with it.
    let carried = super::outline::hidden_subheadings(s);
    let (a, b) = s.sel.ordered();
    // (Only the selected cells, not those between them.)
    let paths: Vec<doc4me_doc::Path> = match s.table_text_ranges() {
        Some(ranges) => ranges.into_iter().map(|(at, _)| at.path).collect(),
        None => s.doc.paths_between(&a, &b),
    };
    // The heading before the selection, for promoted body text.
    let before = s
        .doc
        .para_paths(a.story)
        .into_iter()
        .take_while(|p| *p < a.path)
        .filter_map(|p| s.doc.para(a.story, &p).and_then(|q| heading_level(s, &q.props)))
        .last()
        .unwrap_or(1);
    let mut changed = false;
    for path in paths {
        let Some(p) = s.doc.para(a.story, &path) else { continue };
        let list = p.props.numbering.filter(|n| n.num != 0);
        let target = match (list, heading_level(s, &p.props)) {
            (Some(n), _) => {
                let level = if promote { n.level.saturating_sub(1) } else { n.level.saturating_add(1).min(8) };
                if level != n.level {
                    let para = s.doc.para_mut(a.story, &path)?;
                    para.props.numbering = Some(NumRef { num: n.num, level });
                    // As Tab / Shift+Tab: the item takes the new level's indents.
                    drop_direct_indents(&mut para.props);
                    para.touch();
                    changed = true;
                }
                continue;
            }
            (None, Some(h)) if promote => h.checked_sub(1).filter(|l| *l >= 1),
            (None, Some(h)) => Some(h + 1).filter(|l| *l <= 9),
            (None, None) if promote => Some(before),
            (None, None) => None,
        };
        let Some(n) = target else { continue };
        let id = ensure_heading_style(s, n);
        let para = s.doc.para_mut(a.story, &path)?;
        para.props.style = Some(id);
        para.props.outline_level = None;
        para.touch();
        changed = true;
    }
    if !changed {
        return Err(CmdError::Failed(if promote { "nothing to promote".into() } else { "nothing to demote".into() }));
    }
    for (j, h) in carried {
        let n = if promote { h.saturating_sub(1).max(1) } else { (h + 1).min(9) };
        if n != h {
            set_heading(s, doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(j), Some(n))?;
        }
    }
    sel_result(s)
}

/// The shading `para.shading` would change: the selected text's, the cells' or the paragraphs' own;
/// `None` for none and for mixed ones.
pub fn current_shading(s: &Session) -> Option<Rgb> {
    let same = |mut all: Vec<Option<Rgb>>| {
        all.dedup();
        if let [one] = all.as_slice() { *one } else { None }
    };
    if shades_text(s) {
        return super::format::state(s).get("shading").and_then(|c| serde_json::from_value::<Option<Rgb>>(c.clone()).ok()).flatten();
    }
    if shades_cells(s) {
        return super::table::current_shading(s);
    }
    let story = s.sel.focus.story;
    same(s.selected_paragraph_paths().iter().filter_map(|path| Some(s.doc.styles.resolve_para(&s.doc.para(story, path)?.props).shading)).collect())
}

/// Whether Shading applies to the selected text rather than to paragraphs: a selection inside one
/// paragraph, short of its mark. A selection reaching past the mark ends at the next paragraph's
/// start, so all of a paragraph's text is still text, except in the last paragraph of its story,
/// cell or box, where it stands for the paragraph with its mark. A selected picture, shape or text
/// box is its object character, not text (a field's object character is).
pub(crate) fn shades_text(s: &Session) -> bool {
    let (a, b) = s.sel.ordered();
    if a == b || a.story != b.story || a.path != b.path {
        return false;
    }
    let Some(p) = s.doc.para_at(&a) else { return false };
    if super::objects::object_selection(s).is_some() {
        return false;
    }
    let last = s.doc.next_para(a.story, &a.path).is_none_or(|q| q.parent() != a.path.parent());
    !(last && a.off == 0 && b.off >= p.len())
}

fn borders(s: &mut Session, v: &Value) -> CmdResult {
    let table_kind = matches!(p::str(v, "kind"), Some("all" | "outside" | "inside" | "none" | "top" | "bottom" | "left" | "right"));
    if v.get("sides").is_none() && table_kind && s.selected_table_cells().is_some() {
        let style = p::str(v, "style").map(BorderStyle::from_ooxml).unwrap_or(BorderStyle::Single);
        let b =
            Border { style, width: p::f32(v, "width").unwrap_or(0.5).clamp(0.25, 6.0), color: p::str(v, "color").and_then(Rgb::parse), space: 0.0 };
        return super::cell_borders::cell_block_borders(s, p::str(v, "kind").unwrap_or("all"), b);
    }
    if let Some(sides) = v.get("sides") {
        let b = border_sides(sides, 1.0, 4.0)?;
        // An explicit empty set keeps a style's borders off.
        return fmt(s, &|p| p.borders = Some(b));
    }
    let kind = p::str(v, "kind").unwrap_or("bottom");
    let width = p::f32(v, "width").unwrap_or(0.5).clamp(0.25, 6.0);
    let color = p::str(v, "color").and_then(Rgb::parse);
    let style = p::str(v, "style").map(BorderStyle::from_ooxml).unwrap_or(BorderStyle::Single);
    let b = Border { style, width, color, space: if kind == "left" || kind == "right" { 4.0 } else { 1.0 } };
    if kind == "horizontalLine" {
        // A paragraph with a bottom border, like Word's Horizontal Line.
        return fmt(s, &|p| p.borders = Some(Borders { bottom: Some(Border { width: 1.5, ..b }), ..Default::default() }));
    }
    fmt(s, &|p| {
        let mut cur = p.borders.unwrap_or_default();
        match kind {
            "none" => cur = Borders::default(),
            "all" => cur = Borders::all(b),
            "outside" => {
                cur.top = Some(b);
                cur.bottom = Some(b);
                cur.left = Some(b);
                cur.right = Some(b);
            }
            "inside" => cur.between = Some(b),
            "top" => cur.top = if cur.top.is_some_and(|x| x.is_visible()) { None } else { Some(b) },
            "bottom" => cur.bottom = if cur.bottom.is_some_and(|x| x.is_visible()) { None } else { Some(b) },
            "left" => cur.left = if cur.left.is_some_and(|x| x.is_visible()) { None } else { Some(b) },
            "right" => cur.right = if cur.right.is_some_and(|x| x.is_visible()) { None } else { Some(b) },
            _ => {}
        }
        p.borders = if cur.any_visible() { Some(cur) } else { Some(Borders::default()) };
    })
}

/// Sort the selected paragraphs in one container, without moving section breaks: a break on the
/// last selected paragraph stays at the end of the range, and one before it refuses the sort.
fn sort(s: &mut Session, v: &Value) -> CmdResult {
    let desc = p::bool(v, "descending").unwrap_or(false);
    let (a, b) = s.sel.ordered();
    if a.path.parent() != b.path.parent() {
        return Err(CmdError::Failed("select paragraphs in one place to sort".into()));
    }
    let (i0, mut i1) = (a.path.last(), b.path.last());
    if i1 > i0 && b.off == 0 {
        i1 -= 1;
    }
    let lang = s.doc.para(a.story, &a.path).and_then(|p| super::para_lang(&s.doc, p)).or_else(|| super::default_lang(s));
    let bl = s.doc.container_mut(a.story, &a.path)?;
    let Some(slice) = bl.get_mut(i0..=i1) else { return Err(CmdError::Failed("bad range".into())) };
    if slice.iter().any(|b| !matches!(**b, Block::Para(_))) {
        return Err(CmdError::Failed("sorting tables isn't supported here; use Table › Sort".into()));
    }
    // A section's page setup belongs to its boundary, not to the paragraph's sort key. A break
    // on the last paragraph ends the sorted range and stays on whichever paragraph ends up last.
    let last = slice.len() - 1;
    if slice[..last].iter().any(|b| b.as_para().is_some_and(|p| p.section.is_some())) {
        return Err(CmdError::Failed("select paragraphs without section breaks to sort".into()));
    }
    // A control's markers must travel together. Local pairs and paragraphs inside a larger
    // control are safe, but moving a boundary apart loses the control when the file is saved.
    if slice.iter().filter_map(|b| b.as_para()).any(|p| {
        let mut depth = 0usize;
        for object in &p.objects {
            match object {
                doc4me_doc::InlineObject::ControlStart { .. } => depth = depth.saturating_add(1),
                doc4me_doc::InlineObject::ControlEnd => {
                    let Some(remaining) = depth.checked_sub(1) else { return true };
                    depth = remaining;
                }
                _ => {}
            }
        }
        depth != 0
    }) {
        return Err(CmdError::Failed("select paragraphs without cross-paragraph content control boundaries to sort".into()));
    }
    let section = if slice[last].as_para().is_some_and(|p| p.section.is_some()) {
        match Arc::make_mut(&mut slice[last]) {
            Block::Para(p) => {
                p.touch();
                p.section.take()
            }
            Block::Table(_) => None,
        }
    } else {
        None
    };
    let mut keyed: Vec<_> =
        slice.iter().map(|b| (natural_key(&b.as_para().map(|p| p.plain_text()).unwrap_or_default(), lang.as_deref()), b.clone())).collect();
    keyed.sort_by(|(x, _), (y, _)| {
        let o = natural_cmp(x, y);
        if desc { o.reverse() } else { o }
    });
    for (dst, (_, blk)) in slice.iter_mut().zip(keyed) {
        *dst = blk;
    }
    if section.is_some()
        && let Block::Para(p) = Arc::make_mut(&mut slice[last])
    {
        p.section = section;
        p.touch();
    }
    s.sel = crate::Selection { anchor: Pos { off: 0, ..a }, focus: b };
    sel_result(s)
}

/// Compare strings with embedded numbers numerically ("item 2" < "item 10").
fn natural_key(text: &str, lang: Option<&str>) -> (Option<f64>, SortKey) {
    let number = text.trim().split(|c: char| !c.is_ascii_digit()).next().and_then(|n| n.parse::<f64>().ok());
    (number, sort_key(text, lang))
}

/// Numbered paragraphs come first in numeric order; the rest compare by their language's alphabet.
fn natural_cmp(a: &(Option<f64>, SortKey), b: &(Option<f64>, SortKey)) -> std::cmp::Ordering {
    let number = match (a.0, b.0) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    };
    number.then_with(|| a.1.cmp(&b.1))
}

fn create_style(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "name")?.trim().to_string();
    if name.is_empty() {
        return Err(CmdError::Params("name is empty".into()));
    }
    if s.doc.styles.find(&name).is_some() {
        return Err(CmdError::Failed(format!("a style named `{name}` already exists")));
    }
    let id = s.doc.styles.new_id(&name);
    let based = match v.get("basedOn") {
        None | Some(Value::Null) => "Normal".into(),
        Some(_) => {
            // A style stored with padding in its name or ID is found as written; the trimmed text is the fallback.
            let parent = p::req_str(v, "basedOn")?;
            if parent.trim().is_empty() {
                return Err(CmdError::Params("`basedOn` must not be empty".into()));
            }
            style_id(s, parent).or_else(|_| style_id(s, parent.trim()))?
        }
    };
    let mut st = Style {
        id: id.clone(),
        name,
        kind: StyleKind::Paragraph,
        based_on: Some(based),
        next: Some(id.clone()),
        quick: true,
        priority: Some(50),
        ..Default::default()
    };
    if p::bool(v, "fromSelection").unwrap_or(true)
        && let Some(para) = s.doc.para_at(&s.sel.focus)
    {
        st.para = para.props.clone();
        st.para.style = None;
        st.para.numbering = None;
        st.chr = para.props_at(s.sel.focus.off).clone().without_symbol();
        st.chr.style = None;
        st.chr.set_link(None);
        st.chr.ins = None;
        st.chr.del = None;
        st.chr.fmt_change = None;
        st.para = st.para.formatting();
    }
    std::sync::Arc::make_mut(&mut s.doc.styles).upsert(st);
    apply_style(s, &json!({"style": id}))?;
    Ok(json!({"id": id}))
}

fn modify_style(s: &mut Session, v: &Value) -> CmdResult {
    let id = style_id(s, p::req_str(v, "style")?)?;
    let chr: Option<CharProps> = v.get("chr").map(|c| deserialize_strict("chr", c)).transpose()?;
    let para: Option<ParaProps> = v.get("para").map(|c| deserialize_strict("para", c)).transpose()?;
    // Enter looks up the following style by ID. Resolve names before mutating the style,
    // so an invalid target also refuses the other changes in this command.
    let next = match v.get("next") {
        None | Some(Value::Null) => None,
        Some(_) => {
            let name = p::req_str(v, "next")?;
            let target = s.doc.styles.find(name).ok_or_else(|| CmdError::Params(format!("no style `{name}` for `next`")))?;
            if target.kind != StyleKind::Paragraph {
                return Err(CmdError::Params(format!("`next` must be a paragraph style, got `{name}`")));
            }
            Some(target.id.clone())
        }
    };
    let name = p::str(v, "name").map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    // A new name can't be another style's.
    if let Some(n) = name.as_deref()
        && s.doc.styles.name_taken(&id, n)
    {
        return Err(CmdError::Failed(format!("a style named `{n}` already exists")));
    }
    if let Some(n) = name.as_deref()
        && s.doc.styles.get(&id).is_some_and(|x| x.kind == StyleKind::Table)
    {
        super::table_style::check_normal_table_name(s, n, Some(&id))?;
    }
    // The space before/after given in points wins over the style's spacing in lines, its own or
    // inherited, unless the lines are given too: as for a paragraph, `w:beforeLines="0"`.
    let inherited = s.doc.styles.para_style_props(&id).0;
    let auto = (inherited.space_before_auto == Some(true), inherited.space_after_auto == Some(true));
    let cancel = para.as_ref().map(|pp| {
        let points_only = |pt: Option<f32>, lines: Option<f32>, have: Option<f32>| pt.is_some() && lines.is_none() && have.is_some_and(|l| l != 0.0);
        (
            points_only(pp.space_before, pp.space_before_lines, inherited.space_before_lines),
            points_only(pp.space_after, pp.space_after_lines, inherited.space_after_lines),
        )
    });
    // Based on another style (null: none). Never on itself, or on a style based on it.
    let based_on = match v.get("basedOn") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(n)) if n.trim().is_empty() => Some(None),
        Some(Value::String(n)) => {
            let b = style_id(s, n)?;
            if b == id || s.doc.styles.chain(&b).iter().any(|x| x.id == id) {
                return Err(CmdError::Params(format!("`{n}` is based on this style: it can't be its base too")));
            }
            Some(Some(b))
        }
        Some(_) => return Err(CmdError::Params("`basedOn` must be a style name or null".into())),
    };
    // A font or size set for Latin text carries to Thai unless the style already has an explicit
    // complex-script setting. Preserve a separate Thai font when only the Latin font is changed.
    let latin_font = s.doc.styles.resolve_char(Some(&id), &CharProps::default()).font;
    let d = &s.doc.styles.default_chr;
    let (eff_b, eff_b_cs, eff_i, eff_i_cs) =
        s.doc.styles.chain(&id).into_iter().fold((d.bold, d.bold_cs, d.italic, d.italic_cs), |(b, b_cs, i, i_cs), st| {
            (st.chr.bold.or(b), st.chr.bold_cs.or(b_cs), st.chr.italic.or(i), st.chr.italic_cs.or(i_cs))
        });
    let chr = chr.map(|mut c| {
        if c.font_cs.is_none() && c.font.as_ref().is_some_and(|f| *f != latin_font) {
            c.font_cs = c.font.clone();
        }
        c.size_cs = c.size_cs.or(c.size);
        if eff_b_cs.filter(|&cs| Some(cs) != eff_b).is_none() {
            c.bold_cs = c.bold_cs.or(c.bold);
        }
        if eff_i_cs.filter(|&cs| Some(cs) != eff_i).is_none() {
            c.italic_cs = c.italic_cs.or(c.italic);
        }
        c
    });
    // Numbering for the style: an existing document list, a new multilevel list, or none.
    let level = p::u64(v, "listLevel").unwrap_or(0).min(8) as u8;
    let numbering = match v.get("list") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(l) => {
            let num = if let Some(n) = l.get("num").and_then(Value::as_u64) {
                let n = n.min(u32::MAX as u64) as u32;
                s.doc.numbering.num(n).ok_or_else(|| CmdError::Params("no such list".into()))?;
                n
            } else {
                let kind = l
                    .get("kind")
                    .and_then(Value::as_str)
                    .and_then(ListKind::parse)
                    .ok_or_else(|| CmdError::Params("`list` needs `num` or `kind`".into()))?;
                std::sync::Arc::make_mut(&mut s.doc.numbering).add_list(kind)
            };
            let aid = s.doc.numbering.num(num).map(|n| n.abstract_id);
            if let Some(aid) = aid
                && let Some(lv) = std::sync::Arc::make_mut(&mut s.doc.numbering)
                    .abstracts
                    .iter_mut()
                    .find(|a| a.id == aid)
                    .and_then(|a| a.levels.get_mut(level as usize))
            {
                lv.style = Some(id.clone());
            }
            Some(Some(NumRef { num, level }))
        }
    };
    let clear: Vec<String> =
        v.get("clear").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let st = std::sync::Arc::make_mut(&mut s.doc.styles).get_mut(&id).ok_or_else(|| CmdError::Params("no such style".into()))?;
    if p::bool(v, "resetFormatting").unwrap_or(false) {
        st.chr = CharProps::default();
        st.para = ParaProps::default();
        st.numbering_from_base = false;
    }
    if let Some(c) = chr {
        st.chr.overlay(&c);
    }
    if let Some(n) = numbering {
        st.para.numbering = n;
        st.numbering_from_base = false;
    }
    for c in &clear {
        match c.as_str() {
            "shading" => st.para.shading = None,
            "borders" => st.para.borders = None,
            "underlineColor" => st.chr.underline_color = None,
            _ => {}
        }
    }
    if let Some(pp) = para {
        if pp.numbering.is_some() {
            st.numbering_from_base = false;
        }
        st.para.overlay(&pp);
        // Points put an end to the style's automatic spacing, its own or inherited.
        if pp.space_before.is_some() && pp.space_before_auto.is_none() && auto.0 {
            st.para.space_before_auto = Some(false);
        }
        if pp.space_after.is_some() && pp.space_after_auto.is_none() && auto.1 {
            st.para.space_after_auto = Some(false);
        }
        st.para.cancel_char_indents(
            pp.indent_left.is_some() && pp.indent_left_chars.is_none(),
            pp.indent_right.is_some() && pp.indent_right_chars.is_none(),
            pp.indent_first.is_some() && pp.indent_first_chars.is_none(),
        );
    }
    if let Some((before, after)) = cancel {
        if before {
            st.para.space_before_lines = Some(0.0);
        }
        if after {
            st.para.space_after_lines = Some(0.0);
        }
    }
    if let Some(n) = next {
        st.next = Some(n);
    }
    if let Some(b) = based_on {
        st.based_on = b;
    }
    if let Some(n) = name {
        st.name = n;
    }
    // A style that sets only a list level takes its (new) base's list.
    std::sync::Arc::make_mut(&mut s.doc.styles).follow_base_lists();
    // Every paragraph's layout depends on styles: bump all revisions.
    touch_all(s);
    if p::bool(v, "newDocuments") == Some(true) {
        super::defaults::set_styles(s, &json!({"style": id, "scope": "new"}))?;
    }
    sel_result(s)
}

/// Update Style to Match Selection: the style takes on how the selection looks — its paragraph
/// style, character style and direct formatting, read at the start of the selection — so every
/// paragraph using the style changes. A paragraph style is then applied to the selected
/// paragraphs, whose direct formatting the style now carries is dropped (other direct formatting,
/// a bold word say, stays). The style keeps its outline level and list numbering.
fn update_to_match(s: &mut Session, v: &Value) -> CmdResult {
    let (a, _) = s.sel.ordered();
    let Some(para) = s.doc.para_at(&a).cloned() else { return sel_result(s) };
    let id = match p::str(v, "style") {
        Some(n) => style_id(s, n)?,
        None => para.props.style.clone().unwrap_or_else(|| "Normal".into()),
    };
    let sheet = &s.doc.styles;
    let Some(target) = sheet.get(&id).cloned() else { return Err(CmdError::Params(format!("no style `{id}`"))) };
    if !matches!(target.kind, StyleKind::Paragraph | StyleKind::Character) {
        return Err(CmdError::Failed(format!("`{}` can't be updated to match the selection", target.name)));
    }
    let direct = if s.sel.is_collapsed() { para.props_at(a.off) } else { para.props_of_char(a.off) }.clone().without_symbol();
    let para_style = para.props.style.clone().unwrap_or_else(|| "Normal".into());
    // How the selection looks: document defaults, its paragraph style chain, its character
    // style chain, direct formatting (the resolve order, before defaults are filled in).
    let (mut want_p, mut want_c) = sheet.para_style_props(&para_style);
    let char_chain = |c: &mut CharProps, style: Option<&str>| {
        for st in style.map(|cs| sheet.chain(cs)).unwrap_or_default() {
            if matches!(st.kind, StyleKind::Character | StyleKind::Paragraph) {
                c.overlay(&st.chr);
            }
        }
    };
    char_chain(&mut want_c, direct.style.as_deref());
    want_c.overlay(&CharProps { style: None, ..direct.formatting() });
    want_p.overlay(&ParaProps { style: None, numbering: None, ..para.props.formatting() });
    // How the style looks now, in the same terms.
    let (have_p, have_c) = match target.kind {
        StyleKind::Character => {
            let (pp, mut cc) = sheet.para_style_props(&para_style);
            char_chain(&mut cc, Some(&id));
            (pp, cc)
        }
        _ => sheet.para_style_props(&id),
    };
    let chr = retarget(&target.chr, &have_c, &want_c, CHAR_KEEP)?;
    let pp = if target.kind == StyleKind::Paragraph { retarget(&target.para, &have_p, &want_p, PARA_KEEP)? } else { target.para.clone() };
    if let Some(st) = std::sync::Arc::make_mut(&mut s.doc.styles).get_mut(&id) {
        st.chr = chr;
        st.para = pp;
    }
    if target.kind == StyleKind::Paragraph {
        // The selected paragraphs take the style; what it now gives them needn't stay direct.
        for path in s.selected_paragraph_paths() {
            let p = s.doc.para_mut(a.story, &path)?;
            p.props.style = Some(id.clone());
            p.props = strip_matching(&p.props, &want_p, PARA_KEEP);
            let len = p.len();
            p.format(0, len, &|c| *c = strip_matching(c, &want_c, CHAR_KEEP))?;
            p.mark = strip_matching(&p.mark, &want_c, CHAR_KEEP);
        }
    }
    s.pending = None;
    touch_all(s);
    sel_result(s)
}

/// Character properties Update to Match leaves alone: the character style, links and revisions.
const CHAR_KEEP: &[&str] = &["style", "link", "ins", "del", "fmtChange"];
/// Paragraph properties Update to Match leaves alone: the style, its outline level (a heading
/// stays a heading), list numbering and revisions.
const PARA_KEEP: &[&str] = &["style", "outlineLevel", "numbering", "numChange", "fmtChange"];

fn props_map<T: serde::Serialize>(t: &T) -> serde_json::Map<String, Value> {
    match serde_json::to_value(t) {
        Ok(Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    }
}

/// A style's own properties `own`, changed so that its chain gives `want` where it gave `have`:
/// a property that differs is set to the wanted value, or dropped (inherited again) when the
/// selection doesn't set it at all.
fn retarget<T: serde::Serialize + serde::de::DeserializeOwned>(own: &T, have: &T, want: &T, keep: &[&str]) -> Result<T, CmdError> {
    let (mut out, have, want) = (props_map(own), props_map(have), props_map(want));
    let keys: std::collections::BTreeSet<&String> = have.keys().chain(want.keys()).collect();
    for k in keys {
        if keep.contains(&k.as_str()) || have.get(k) == want.get(k) {
            continue;
        }
        match want.get(k) {
            Some(v) => out.insert(k.clone(), v.clone()),
            None => out.remove(k),
        };
    }
    serde_json::from_value(Value::Object(out)).map_err(|e| CmdError::Failed(e.to_string()))
}

/// `direct` without the properties that have the same value in `inherited` (outside `keep`).
fn strip_matching<T: serde::Serialize + serde::de::DeserializeOwned + Clone>(direct: &T, inherited: &T, keep: &[&str]) -> T {
    let (mut out, inherited) = (props_map(direct), props_map(inherited));
    out.retain(|k, v| keep.contains(&k.as_str()) || inherited.get(k) != Some(v));
    serde_json::from_value(Value::Object(out)).unwrap_or_else(|_| direct.clone())
}

/// Delete a custom style. Text that uses it falls back to the style it was based on (or the
/// default style), styles based on it are rebased, and a custom character style linked to it
/// goes with it. Built-in styles are refused.
fn delete_style(s: &mut Session, v: &Value) -> CmdResult {
    let id = style_id(s, p::req_str(v, "style")?)?;
    let Some(st) = s.doc.styles.get(&id).cloned() else { return Err(CmdError::Params(format!("no style `{id}`"))) };
    // Table styles: their tables take Table Grid and styles based on them keep their look.
    if st.kind == StyleKind::Table {
        let mut out = super::table_style::delete(s, &id)?;
        if let Some(o) = out.as_object_mut() {
            let tables = o.get("tables").cloned().unwrap_or(json!(0));
            o.insert("deleted".into(), json!([id]));
            o.insert("restyled".into(), tables);
        }
        return Ok(out);
    }
    if st.builtin {
        return Err(CmdError::Failed(format!("`{}` is a built-in style and can't be deleted", st.name)));
    }
    let mut gone = vec![st.clone()];
    if let Some(partner) = st.linked.as_deref().and_then(|l| s.doc.styles.get(l))
        && !partner.builtin
        && partner.linked.as_deref() == Some(id.as_str())
    {
        gone.push(partner.clone());
    }
    let mut changed = 0;
    for g in &gone {
        std::sync::Arc::make_mut(&mut s.doc.styles).remove(&g.id);
        // Fall back to the base only while it is a style of the same kind that still exists.
        let base = g.based_on.clone().filter(|b| s.doc.styles.get(b).is_some_and(|x| x.kind == g.kind));
        changed += s.doc.restyle(&g.id, base);
    }
    touch_all(s);
    Ok(json!({"deleted": gone.iter().map(|g| g.id.clone()).collect::<Vec<_>>(), "restyled": changed}))
}

/// Styles gallery and style list visibility (`w:qFormat` / `w:semiHidden`).
fn set_visibility(s: &mut Session, v: &Value) -> CmdResult {
    let id = style_id(s, p::req_str(v, "style")?)?;
    let (gallery, hidden) = (p::bool(v, "gallery"), p::bool(v, "hidden"));
    if gallery.is_none() && hidden.is_none() {
        return Err(CmdError::Params("give `gallery` and/or `hidden`".into()));
    }
    let st = std::sync::Arc::make_mut(&mut s.doc.styles).get_mut(&id).ok_or_else(|| CmdError::Params(format!("no style `{id}`")))?;
    if let Some(h) = hidden {
        st.hidden = h;
    }
    if let Some(g) = gallery {
        st.quick = g;
        // Showing a style in the gallery unhides it.
        if g {
            st.hidden = false;
        }
    }
    let out = json!({"style": st.id, "inGallery": st.quick && !st.hidden && st.kind != StyleKind::Table, "hidden": st.hidden});
    touch_all(s);
    Ok(out)
}

/// Manage Styles' list: paragraph, character, linked and table styles (a linked pair once, as
/// its paragraph half), sorted as recommended (priority, then name) or alphabetically.
pub fn manage_list(s: &Session, alphabetical: bool) -> Value {
    let sheet = &s.doc.styles;
    let links_back = |a: &Style, b: &str| sheet.get(b).is_some_and(|x| x.linked.as_deref() == Some(a.id.as_str()));
    let mut list: Vec<&Style> = sheet
        .styles
        .iter()
        .filter(|st| match st.kind {
            StyleKind::Numbering => false,
            // The character half of a linked pair is listed as the linked style.
            StyleKind::Character => {
                !st.linked.as_deref().is_some_and(|l| sheet.get(l).is_some_and(|x| x.kind == StyleKind::Paragraph) && links_back(st, l))
            }
            _ => true,
        })
        .collect();
    if alphabetical {
        list.sort_by_cached_key(|st| st.name.to_lowercase());
    } else {
        list.sort_by_cached_key(|st| (st.priority.unwrap_or(99), st.name.to_lowercase()));
    }
    Value::Array(
        list.into_iter()
            .map(|st| {
                let ty = match st.kind {
                    // Linked: its character half links back (or isn't in the document yet).
                    StyleKind::Paragraph
                        if st.linked.as_deref().is_some_and(|l| sheet.get(l).is_none_or(|x| x.kind == StyleKind::Character && links_back(st, l))) =>
                    {
                        "linked"
                    }
                    StyleKind::Paragraph => "paragraph",
                    StyleKind::Character => "character",
                    _ => "table",
                };
                json!({
                    "id": st.id,
                    "name": st.name,
                    "type": ty,
                    "builtIn": st.builtin || (st.kind == StyleKind::Table && super::table_style::is_builtin_table_style(st)),
                    "inGallery": st.quick && !st.hidden && st.kind != StyleKind::Table,
                    "hidden": st.hidden,
                    "basedOn": st.based_on.as_deref().and_then(|b| sheet.get(b)).map(|b| b.name.clone()),
                    "priority": st.priority,
                    "format": own_format(st),
                })
            })
            .collect(),
    )
}

/// The formatting a style sets itself (not what it inherits), for its description.
fn own_format(st: &Style) -> Value {
    let mut f = serde_json::Map::new();
    let c = &st.chr;
    if let Some(x) = &c.font {
        f.insert("font".into(), json!(x));
    }
    if let Some(x) = c.size {
        f.insert("size".into(), json!(x));
    }
    for (k, v) in [("bold", c.bold), ("italic", c.italic), ("caps", c.caps), ("smallCaps", c.small_caps)] {
        if let Some(b) = v {
            f.insert(k.into(), json!(b));
        }
    }
    if let Some(doc4me_doc::TextColor::Rgb(rgb)) = c.color {
        f.insert("color".into(), json!(rgb.hex()));
    }
    let pp = &st.para;
    if let Some(a) = pp.align {
        f.insert("align".into(), json!(a));
    }
    if let Some(x) = pp.space_before {
        f.insert("spaceBefore".into(), json!(x));
    }
    if let Some(x) = pp.space_after {
        f.insert("spaceAfter".into(), json!(x));
    }
    if let Some(x) = pp.indent_left {
        f.insert("indentLeft".into(), json!(x));
    }
    if let Some(LineSpacing::Multiple(m)) = pp.line_spacing {
        f.insert("lineSpacing".into(), json!(m));
    }
    Value::Object(f)
}

/// Style edits re-lay out every paragraph: the layout cache is keyed on the style sheet, so
/// nothing needs touching here (kept as the one place to hook style-change side effects).
pub fn touch_all(s: &mut Session) {
    s.dirty = true;
}

/// Which Home › Paragraph list buttons show as on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListButtons {
    pub bullets: bool,
    pub numbering: bool,
    pub multilevel: bool,
}

/// The list buttons for a paragraph with resolved `numbering` (the ribbon passes the paragraph
/// props it already resolved). The paragraph's own level decides Bullets (a bulleted level) or
/// Numbering (a numbered one); Multilevel is on too when the list numbers its levels together:
/// some level's label shows another level's number (`1.1.`) or uses legal numbering.
pub fn list_buttons(doc: &doc4me_doc::Document, numbering: Option<NumRef>) -> ListButtons {
    let Some(n) = numbering.filter(|n| n.num != 0) else { return ListButtons::default() };
    let Some(level) = doc.numbering.level(n.num, n.level) else { return ListButtons::default() };
    let bullets = level.format == doc4me_doc::section::NumFormat::Bullet;
    let joined = |i: u8| {
        doc.numbering.level(n.num, i).is_some_and(|l| {
            let own = u32::from(i) + 1;
            l.legal || l.text.split('%').skip(1).filter_map(|t| t.chars().next()?.to_digit(10)).any(|k| k != own)
        })
    };
    let multilevel = (0..9u8).any(joined);
    ListButtons { bullets, numbering: !bullets, multilevel }
}
/// Make sure the built-in style `id` is in the document, with the styles it is based on and
/// linked to, for a file that didn't bring it: a paragraph a command puts in that style
/// otherwise names a style the document doesn't have. A style of the file's own with that id or
/// name is left as it is.
pub(crate) fn ensure_builtin_style(s: &mut Session, id: &str) {
    if s.doc.styles.get(id).is_some() {
        return;
    }
    let builtin = doc4me_doc::styles::StyleSheet::builtin();
    let mut wanted = vec![id.to_string()];
    let mut added = false;
    while let Some(sid) = wanted.pop() {
        let Some(st) = builtin.get(&sid) else { continue };
        if s.doc.styles.get(&sid).is_some() || s.doc.styles.find(&st.name).is_some() {
            continue;
        }
        wanted.extend(st.based_on.iter().chain(&st.linked).cloned());
        std::sync::Arc::make_mut(&mut s.doc.styles).upsert(st.clone());
        added = true;
    }
    if added {
        touch_all(s);
    }
}
