//! Character formatting (Home › Font).

use doc4me_doc::eq::{EncloseShape, EncloseStyle, Enclosure};
use doc4me_doc::props::{Border, CharProps, Highlight, Rgb, TextColor, Underline, VertAlign};
use doc4me_doc::resolve::ResolvedChar;
use doc4me_doc::section::NumFormat;
use doc4me_doc::{Pos, RevisionKind, StoryRef};
use serde_json::{Value, json};

use super::sel_result;
use super::tools::{is_turkic, lower_char, upper_char};
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// Word's font size list.
pub const SIZES: [f32; 17] = [8.0, 9.0, 10.0, 10.5, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 26.0, 28.0, 36.0, 48.0, 72.0];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("format.bold", "Bold", "Home › Font", |s, v| {
            // In an equation being edited, bold is the math text's.
            if s.math.is_some() {
                return super::equation::bold_at_caret(s, v);
            }
            let on = match p::bool(v, "value") {
                Some(b) => b,
                None => turns_on(s, shown_bold),
            };
            // The button formats both plain and complex-script text explicitly.
            let res = apply(s, &|c| {
                c.bold = Some(on);
                c.bold_cs = Some(on);
            })?;
            // Equations take it in their math text, which is what draws them.
            super::equation::bold_selected_equations(s, on)?;
            Ok(res)
        })
        .key("Mod+B")
        .params(r#"{"value"?: bool}"#),
        CommandSpec::new("format.italic", "Italic", "Home › Font", |s, v| {
            toggle(s, v, shown_italic, |c, on| {
                c.italic = Some(on);
                c.italic_cs = Some(on);
            })
        })
        .key("Mod+I")
        .params(r#"{"value"?: bool}"#),
        CommandSpec::new("format.underline", "Underline", "Home › Font", underline)
            .key("Mod+U")
            .params(r#"{"value"?: bool, "style"?: "single|double|thick|dotted|dash|dotDash|dotDotDash|wave|words"}"#),
        CommandSpec::new("format.emphasisMark", "Emphasis Mark", "Home › Font › Font", |s, v| {
            use doc4me_doc::props::EmphasisMark;
            let name = p::str(v, "mark").unwrap_or("dot");
            let mark = EmphasisMark::ALL
                .into_iter()
                .find(|m| m.ooxml().eq_ignore_ascii_case(name.trim()))
                .ok_or_else(|| CmdError::Params(format!("unknown emphasis mark `{name}` (none, dot, comma, circle, underDot)")))?;
            apply(s, &|c| c.emphasis = Some(mark))
        })
        .params(r#"{"mark"?: "none" | "dot" | "comma" | "circle" | "underDot"}"#),
        CommandSpec::new("format.underlineColor", "Underline Color", "Home › Font › Underline", |s, v| {
            let value = p::req_str(v, "color")?;
            let color = if value.eq_ignore_ascii_case("auto") {
                None
            } else {
                Some(Rgb::parse(value).ok_or_else(|| CmdError::Params("`color` must be RRGGBB or auto".into()))?)
            };
            apply(s, &|props| props.underline_color = color)
        })
        .params(r#"{"color": "RRGGBB" | "auto"} (auto follows the text colour)"#),
        CommandSpec::new("format.doubleUnderline", "Double Underline", "Home › Font › Underline", |s, _| {
            underline(s, &json!({"style": "double"}))
        })
        .key("Mod+Shift+D"),
        CommandSpec::new("format.wordUnderline", "Underline Words Only", "Home › Font › Underline", |s, _| {
            underline(s, &json!({"style": "words"}))
        })
        .key("Mod+Shift+W"),
        CommandSpec::new("format.strikethrough", "Strikethrough", "Home › Font", |s, v| toggle(s, v, |r| r.strike, |c, on| c.strike = Some(on)))
            .key("Mod+Shift+X")
            .params(r#"{"value"?: bool}"#),
        // Note: off clears the direct property only; a border inherited from a character style stays on.
        CommandSpec::new("format.border", "Character Border", "Home › Font", |s, v| {
            toggle(s, v, |r| r.border.is_some(), |c, on| c.border = on.then(|| Border::single(0.5)))
        })
        .params(r#"{"value"?: bool}"#),
        CommandSpec::new("format.doubleStrikethrough", "Double Strikethrough", "Home › Font › Font", |s, v| {
            toggle(s, v, |r| r.double_strike, |c, on| c.double_strike = Some(on))
        }),
        CommandSpec::new("format.subscript", "Subscript", "Home › Font", |s, v| {
            toggle(
                s,
                v,
                |r| r.vert_align == VertAlign::Subscript,
                |c, on| c.vert_align = Some(if on { VertAlign::Subscript } else { VertAlign::Baseline }),
            )
        })
        // Microsoft's list for Word for Windows; Ctrl+= zooms in there now.
        .key("Mod+Shift+-"),
        CommandSpec::new("format.superscript", "Superscript", "Home › Font", |s, v| {
            toggle(
                s,
                v,
                |r| r.vert_align == VertAlign::Superscript,
                |c, on| c.vert_align = Some(if on { VertAlign::Superscript } else { VertAlign::Baseline }),
            )
        })
        .key("Mod+Shift+="),
        CommandSpec::new("format.allCaps", "All Caps", "Home › Font › Font", |s, v| toggle(s, v, |r| r.caps, |c, on| c.caps = Some(on)))
            .key("Mod+Shift+A"),
        CommandSpec::new("format.smallCaps", "Small Caps", "Home › Font › Font", |s, v| {
            toggle(s, v, |r| r.small_caps, |c, on| c.small_caps = Some(on))
        })
        .key("Mod+Shift+K"),
        CommandSpec::new("format.hidden", "Hidden", "Home › Font › Font", |s, v| toggle(s, v, |r| r.hidden, |c, on| c.hidden = Some(on)))
            .key("Mod+Shift+H"),
        CommandSpec::new("format.outline", "Outline", "Home › Font › Text Effects", |s, v| {
            toggle(s, v, |r| r.outline, |c, on| c.outline = Some(on))
        }),
        CommandSpec::new("format.shadow", "Shadow", "Home › Font › Text Effects", |s, v| toggle(s, v, |r| r.shadow, |c, on| c.shadow = Some(on))),
        CommandSpec::new("format.emboss", "Emboss", "Home › Font › Font", |s, v| toggle(s, v, |r| r.emboss, |c, on| c.emboss = Some(on))),
        CommandSpec::new("format.engrave", "Engrave", "Home › Font › Font", |s, v| toggle(s, v, |r| r.engrave, |c, on| c.engrave = Some(on))),
        CommandSpec::new("format.font", "Font", "Home › Font", font).params(r#"{"name"?: string, "eastAsia"?: string}"#),
        // Word's Ctrl+Shift+Q: the selection in the Symbol font.
        CommandSpec::new("format.symbolFont", "Symbol Font", "Home › Font", |s, _| font(s, &json!({"name": "Symbol"}))).key("Mod+Shift+Q"),
        CommandSpec::new("format.size", "Font Size", "Home › Font", size).key("Mod+Shift+P").params(r#"{"size": number}"#),
        CommandSpec::new("format.growFont", "Increase Font Size", "Home › Font", |s, _| step_size(s, 1)).key("Mod+Shift+. / Mod+Shift+>"),
        CommandSpec::new("format.shrinkFont", "Decrease Font Size", "Home › Font", |s, _| step_size(s, -1)).key("Mod+Shift+, / Mod+Shift+<"),
        CommandSpec::new("format.growFont1", "Grow Font 1 Point", "Home › Font", |s, _| nudge_size(s, 1.0)).key("Mod+]"),
        CommandSpec::new("format.shrinkFont1", "Shrink Font 1 Point", "Home › Font", |s, _| nudge_size(s, -1.0)).key("Mod+["),
        CommandSpec::new("format.color", "Font Color", "Home › Font", color).params(r#"{"color": "RRGGBB" | "auto"}"#),
        CommandSpec::new("format.highlight", "Text Highlight Color", "Home › Font", highlight)
            .params(
                r#"{"color"?: "yellow|brightGreen|turquoise|pink|blue|red|darkBlue|teal|green|violet|darkRed|darkYellow|gray50|gray25|black|none"}"#,
            )
            // ⌘⌥H hides other apps on macOS.
            .key(super::non_mac("Mod+Alt+H")),
        CommandSpec::new("format.shading", "Character Shading", "Home › Font", |s, v| {
            let c = p::str(v, "color").and_then(Rgb::parse);
            apply(s, &|x| x.shading = c)
        })
        .params(r#"{"color": "RRGGBB" | null}"#),
        CommandSpec::new("format.changeCase", "Change Case", "Home › Font", change_case)
            .key("Shift+F3")
            .params(r#"{"mode"?: "sentence|lower|upper|title|toggle"}"#),
        CommandSpec::new("format.thaiDigits", "Convert to Thai Digits", "Home › Font", |s, v| convert_digits(s, v, true)).params(DIGITS),
        CommandSpec::new("format.arabicDigits", "Convert to Arabic Digits", "Home › Font", |s, v| convert_digits(s, v, false)).params(DIGITS),
        CommandSpec::new("format.clear", "Clear All Formatting", "Home › Font", |s, _| clear_all(s, false)),
        // Word's Ctrl+Space; ⌘Space is Spotlight, so Word for Mac uses ⌃Space.
        CommandSpec::new("format.resetChar", "Reset Character Formatting", "Home › Font", reset_char).key(super::mac_or("Ctrl+Space", "Mod+Space")),
        CommandSpec::new("format.spacing", "Character Spacing", "Home › Font › Font › Advanced", |s, v| {
            let x = p::req_f32(v, "points")?.clamp(-1584.0, 1584.0);
            apply(s, &|c| c.spacing = Some(x))
        })
        .params(r#"{"points": number}"#),
        CommandSpec::new("format.scale", "Character Scale", "Home › Font › Font › Advanced", |s, v| {
            let x = p::req_f32(v, "percent")?.clamp(1.0, 600.0);
            apply(s, &|c| c.scale = Some(x))
        })
        .params(r#"{"percent": number}"#),
        CommandSpec::new("format.position", "Character Position", "Home › Font › Font › Advanced", |s, v| {
            let x = p::req_f32(v, "points")?.clamp(-1584.0, 1584.0);
            apply(s, &|c| c.position = Some(x))
        })
        .params(r#"{"points": number}"#),
        CommandSpec::new("format.charStyle", "Apply Character Style", "Home › Styles", char_style).params(r#"{"style": string}"#),
        CommandSpec::new("format.set", "Set Character Formatting", "Home › Font › Font", set)
            .params(r#"{"props": CharProps, "clear"?: ["shading"|"border"|"underlineColor"]}"#),
        CommandSpec::new("format.fontDialog", "Font Dialog", "Home › Font", |s, _| {
            s.push_ui_request(json!({"open": "font"}));
            sel_result(s)
        })
        .key("Mod+D / Mod+Shift+F")
        .pure(),
        CommandSpec::new("format.enclose", "Enclose Characters", "Home › Font", enclose)
            .params(r#"{"shape": "circle|square|triangle|diamond" | null, "style"?: "shrink|enlarge", "text"?: string}"#),
        CommandSpec::new("format.state", "Formatting at Selection", "Home › Font", |s, _| Ok(state(s))).pure(),
    ]
}

/// The selection to format: the selection, or the word around a collapsed caret (Word
/// formats the whole word when the caret is inside one). `None` = caret between words.
fn target(s: &Session) -> Option<(Pos, Pos)> {
    if let Some(all) = selected_text_box(s) {
        return Some(all);
    }
    let (a, b) = s.sel.ordered();
    if a != b {
        return Some((a, b));
    }
    let p = s.doc.para_at(&a)?;
    let is_w = |c: char| c.is_alphanumeric() || matches!(c, '\'' | '’' | '_');
    let before = p.text.get(..a.off)?.chars().next_back();
    let after = p.text.get(a.off..)?.chars().next();
    if before.is_some_and(is_w) && after.is_some_and(is_w) {
        let (x, y) = p.word_at(a.off);
        // word_at includes trailing spaces; Word formats just the word.
        let word_end = p.text.get(x..y).map(|w| x + w.trim_end().len()).unwrap_or(y);
        return Some((Pos { off: x, ..a.clone() }, Pos { off: word_end, ..a }));
    }
    None
}

/// The non-empty rows of a column selection, if one is active.
pub(crate) fn column_rows(s: &Session) -> Option<Vec<(Pos, Pos)>> {
    if let Some(ranges) = s.table_text_ranges() {
        return Some(ranges);
    }
    let segs = s.column_segments()?;
    let rows: Vec<(Pos, Pos)> = segs
        .iter()
        .map(|(a, b)| (s.doc.clamp(a), s.doc.clamp(b)))
        .filter(|(a, b)| a != b && a.path == b.path && a.story == b.story)
        .map(|(a, b)| if a <= b { (a, b) } else { (b, a) })
        .collect();
    // An empty block (column mode just started) formats like a caret.
    (!rows.is_empty()).then_some(rows)
}

/// Apply a change to the selection (or the pending caret formatting).
pub fn apply(s: &mut Session, f: &dyn Fn(&mut CharProps)) -> CmdResult {
    apply_to(s, target, f)
}

/// The selection only, not the word at a caret: what highlighting formats.
fn selection(s: &Session) -> Option<(Pos, Pos)> {
    let (a, b) = s.sel.ordered();
    selected_text_box(s).or_else(|| (a != b).then_some((a, b)))
}

/// A text box selected as an object (its frame, not text in it): all its text, which the Font
/// group formats then, instead of the box's anchor in the text around it.
fn selected_text_box(s: &Session) -> Option<(Pos, Pos)> {
    let (_, doc4me_doc::para::InlineObject::Shape { story: Some(id), .. }) = super::objects::object_selection(s)? else { return None };
    let story = StoryRef::Part(*id);
    s.doc.parts.get(id).filter(|p| p.kind == doc4me_doc::PartKind::TextBox).map(|_| (s.doc.start_of(story), s.doc.end_of(story)))
}

/// [`apply`], with `target` choosing what a non-column selection formats.
fn apply_to(s: &mut Session, target: fn(&Session) -> Option<(Pos, Pos)>, f: &dyn Fn(&mut CharProps)) -> CmdResult {
    // A column selection formats each row's piece.
    if let Some(rows) = column_rows(s) {
        for (a, b) in rows {
            s.doc.format_range(&a, &b, f)?;
            if s.selected_table_cells().is_some() {
                let para = s.doc.para_mut(a.story, &a.path)?;
                f(&mut para.mark);
                para.touch();
            }
        }
        return sel_result(s);
    }
    match target(s) {
        Some((a, b)) => {
            s.doc.format_range(&a, &b, f)?;
            // The word at a caret took the change: so does formatting waiting for typing.
            if s.sel.is_collapsed()
                && let Some(pend) = s.pending.as_mut()
            {
                f(pend);
            }
        }
        None => {
            let mut pend = s.caret_props();
            f(&mut pend);
            s.pending = Some(pend);
            // An empty paragraph's mark takes the formatting too (so it shows the new size).
            let fpos = s.sel.focus.clone();
            if s.doc.para_at(&fpos).is_some_and(|p| p.is_empty())
                && let Ok(para) = s.doc.para_mut(fpos.story, &fpos.path)
            {
                f(&mut para.mark);
                para.touch();
            }
        }
    }
    sel_result(s)
}

/// Resolved formatting of every character in the target (or the caret).
fn resolved(s: &Session) -> Vec<ResolvedChar> {
    let mut out = Vec::new();
    if let Some(rows) = column_rows(s) {
        for (a, b) in rows {
            let Some(p) = s.doc.para_at(&a) else { continue };
            for (r, c) in p.run_ranges() {
                if r.end > a.off && r.start < b.off {
                    out.push(s.doc.styles.resolve_char(p.props.style.as_deref(), c));
                }
            }
            if p.is_empty() {
                out.push(s.doc.styles.resolve_char(p.props.style.as_deref(), &p.mark));
            }
            if out.len() > 10_000 {
                break;
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    // Formatting waiting at a caret is what the caret shows, also inside a word.
    let waiting = s.sel.is_collapsed() && s.waiting().is_some();
    let Some((a, b)) = target(s).filter(|_| !waiting) else {
        let f = &s.sel.focus;
        let style = s.doc.para_at(f).and_then(|p| p.props.style.clone());
        out.push(s.doc.styles.resolve_char(style.as_deref(), &s.caret_props()));
        return out;
    };
    for path in s.doc.paths_between(&a, &b) {
        let Some(p) = s.doc.para(a.story, &path) else { continue };
        let from = if path == a.path { a.off } else { 0 };
        let to = if path == b.path { b.off } else { p.len() };
        for (r, c) in p.run_ranges() {
            if r.end > from && r.start < to {
                out.push(s.doc.styles.resolve_char(p.props.style.as_deref(), c));
            }
        }
        if out.len() > 10_000 {
            break;
        }
    }
    if out.is_empty() && a.path != b.path && selected_text_box(s).is_none() {
        // A break belongs to the paragraph it ends: its mark's formatting, not the next
        // paragraph's. The last paragraph's mark isn't selected.
        for path in s.doc.paths_between(&a, &b).into_iter().take(10_001).filter(|p| *p != b.path) {
            if let Some(p) = s.doc.para(a.story, &path) {
                out.push(s.doc.styles.resolve_char(p.props.style.as_deref(), &p.mark));
            }
        }
    }
    if out.is_empty() {
        let p = s.doc.para_at(&a);
        let style = p.and_then(|p| p.props.style.clone());
        // An empty selected text box has only its paragraph mark, which is what gets formatted.
        let empty_box = selected_text_box(s).and(p).map(|p| &p.mark);
        out.push(s.doc.styles.resolve_char(style.as_deref(), empty_box.unwrap_or(&s.caret_props())));
    }
    out
}

/// Whether a toggle without a `value` turns its format on. A selection (including a selected
/// text box or a non-empty column block, whose `sel` is non-collapsed) follows its first
/// character in document order, as Word does: one that starts formatted loses the format, all of
/// it. A collapsed caret (including an empty column block) requires the whole word to
/// carry the format before toggling it off.
fn turns_on(s: &Session, has: impl Fn(&ResolvedChar) -> bool) -> bool {
    let chars = resolved(s);
    if !s.sel.is_collapsed() {
        return !chars.first().is_some_and(has);
    }
    !chars.iter().all(has)
}

/// Bold as drawn: a run marked complex script (`w:cs`) or right to left (`w:rtl`) shows its
/// complex-script bold.
fn shown_bold(r: &ResolvedChar) -> bool {
    if r.cs || r.rtl { r.bold_cs } else { r.bold }
}

/// Italic as drawn: a run marked complex script (`w:cs`) or right to left (`w:rtl`) shows its
/// complex-script italic.
fn shown_italic(r: &ResolvedChar) -> bool {
    if r.cs || r.rtl { r.italic_cs } else { r.italic }
}

fn toggle(s: &mut Session, v: &Value, get: fn(&ResolvedChar) -> bool, set: fn(&mut CharProps, bool)) -> CmdResult {
    let on = match p::bool(v, "value") {
        Some(b) => b,
        None => turns_on(s, get),
    };
    apply(s, &|c| set(c, on))
}

fn underline(s: &mut Session, v: &Value) -> CmdResult {
    let style = p::str(v, "style").map(Underline::from_ooxml);
    let on = match (p::bool(v, "value"), style) {
        (Some(b), _) => b,
        (None, Some(_)) => true,
        (None, None) => turns_on(s, |r| r.underline != Underline::None),
    };
    let u = if on { style.unwrap_or(Underline::Single) } else { Underline::None };
    apply(s, &|c| c.underline = Some(u))
}

/// `format.font`: `name` is the font (Latin text, and Persian/Arabic text too); `eastAsia` sets the
/// East Asian text's font on its own, as the Font dialog's Asian text font box does (#505).
fn font(s: &mut Session, v: &Value) -> CmdResult {
    let arg = |k: &str| -> Result<Option<String>, CmdError> {
        let Some(n) = v.get(k) else { return Ok(None) };
        let n = n.as_str().map(str::trim).unwrap_or("");
        if n.is_empty() || n.len() > 128 {
            return Err(CmdError::Params(format!("bad font name `{k}`")));
        }
        Ok(Some(n.to_string()))
    };
    let (name, east_asia) = (arg("name")?, arg("eastAsia")?);
    if name.is_none() && east_asia.is_none() {
        return Err(CmdError::Params("`name` or `eastAsia` (string) is required".into()));
    }
    // The font applies to Persian/Arabic text in the selection too (its complex-script font). A
    // Chinese, Japanese or Korean font is the East Asian text's font as well (`w:eastAsia`), as in
    // Word; choosing a Latin font leaves that text's font as it was.
    let ea = east_asia.or_else(|| {
        name.clone().filter(|n| {
            let r = doc4me_fonts::word::resolve(n, false, false);
            !r.substituted && r.face.is_east_asian()
        })
    });
    apply(s, &|c| {
        if let Some(n) = &name {
            c.set_font(Some(n.clone()));
            c.set_font_cs(Some(n.clone()));
        }
        if let Some(n) = &ea {
            c.set_font_ea(Some(n.clone()));
        }
    })
}

fn size(s: &mut Session, v: &Value) -> CmdResult {
    let sz = p::req_f32(v, "size")?;
    if !(1.0..=1638.0).contains(&sz) {
        return Err(CmdError::Params("size must be between 1 and 1638".into()));
    }
    // Word rounds to half points.
    let sz = (sz * 2.0).round() / 2.0;
    apply(s, &|c| {
        c.size = Some(sz);
        c.size_cs = Some(sz);
    })
}

fn current_size(s: &Session) -> f32 {
    resolved(s).first().map(|r| r.size).unwrap_or(12.0)
}

fn step_size(s: &mut Session, dir: i32) -> CmdResult {
    resize(s, &|cur| {
        if dir > 0 {
            SIZES.iter().copied().find(|x| *x > cur + 0.01).unwrap_or(((cur / 10.0).floor() + 1.0) * 10.0)
        } else {
            SIZES.iter().rev().copied().find(|x| *x < cur - 0.01).unwrap_or(1.0)
        }
    })
}

fn nudge_size(s: &mut Session, d: f32) -> CmdResult {
    resize(s, &|cur| cur + d)
}

/// Each run steps from its own size, inherited ones included, so a selection that mixes sizes
/// keeps the mix. Formats what [`apply`] formats, for Latin and complex scripts alike.
fn resize(s: &mut Session, next: &dyn Fn(f32) -> f32) -> CmdResult {
    let set = |c: &mut CharProps, size: f32| {
        let size = next(size).clamp(1.0, 1638.0);
        c.size = Some(size);
        c.size_cs = Some(size);
    };
    let Some(ranges) = column_rows(s).or_else(|| target(s).map(|range| vec![range])) else {
        // Pending typing props and an empty paragraph's mark get the same single change.
        let size = current_size(s);
        return apply(s, &|c| set(c, size));
    };
    // The word at a caret: formatting waiting for typing steps with it.
    let pending_size = current_size(s);
    if s.sel.is_collapsed()
        && let Some(pend) = s.pending.as_mut()
    {
        set(pend, pending_size);
    }
    // Resolved against one snapshot while formatting splits and joins runs.
    let styles = s.doc.styles.clone();
    for (a, b) in ranges {
        for path in s.doc.paths_between(&a, &b) {
            let p = s.doc.para_mut(a.story, &path)?;
            let style = p.props.style.clone();
            let from = if path == a.path { a.off } else { 0 };
            let to = if path == b.path { b.off } else { p.len() };
            let format = |c: &mut CharProps| set(c, styles.resolve_char(style.as_deref(), c).size);
            p.format(from, to, &format)?;
            // The paragraph mark, as `format_range` does it: a link ends before the mark.
            if to == p.len() && (from == 0 || path != a.path) {
                let style = p.mark.style.clone();
                format(&mut p.mark);
                if p.mark.link.take().is_some() {
                    p.mark.style = style.filter(|s| s != "Hyperlink");
                }
            }
            // An empty cell has only its mark, which needs a new layout too.
            p.touch();
        }
    }
    sel_result(s)
}

fn color(s: &mut Session, v: &Value) -> CmdResult {
    let c = p::req_str(v, "color")?;
    let tc = TextColor::parse(c).ok_or_else(|| CmdError::Params("color must be RRGGBB or auto".into()))?;
    apply(s, &|x| x.color = Some(tc))
}

/// Test the entire highlight target without the formatting-state query's run cap.
/// Resolve one run at a time and stop at the first mismatch, without collecting them.
fn target_has_highlight(s: &Session, h: Highlight) -> bool {
    let matches = |style: Option<&str>, props: &CharProps| s.doc.styles.resolve_char(style, props).highlight == h.rgb();
    let mut seen = false;
    if let Some(rows) = column_rows(s) {
        for (a, b) in rows {
            let Some(p) = s.doc.para_at(&a) else { continue };
            let mark = a == b || s.selected_table_cells().is_some() || (a.off == 0 && b.off == p.len());
            if !span_matches(p, mark, a.off, b.off, &matches, &mut seen) {
                return false;
            }
        }
        if seen {
            return true;
        }
    }
    if let Some((a, b)) = selection(s) {
        for path in s.doc.paths_between(&a, &b) {
            let Some(p) = s.doc.para(a.story, &path) else { continue };
            let from = if path == a.path { a.off } else { 0 };
            let to = if path == b.path { b.off } else { p.len() };
            // Match format_range: fully selected paragraphs include their mark.
            let mark = to == p.len() && (from == 0 || path != a.path);
            if !span_matches(p, mark, from, to, &matches, &mut seen) {
                return false;
            }
        }
    }
    // No runs: retain the caret/pending rule. A caret checks
    // what is typed next, not the word it's in.
    if selection(s).is_none() {
        let style = s.doc.para_at(&s.sel.focus).and_then(|p| p.props.style.as_deref());
        return seen || matches(style, &s.caret_props());
    }
    seen || resolved(s).iter().all(|r| r.highlight == h.rgb())
}

/// Whether the paragraph's mark (when `mark`) and the runs overlapping `from..to` all match
/// `matches`; `seen` records that something was checked.
fn span_matches(
    p: &doc4me_doc::Paragraph,
    mark: bool,
    from: usize,
    to: usize,
    matches: &impl Fn(Option<&str>, &CharProps) -> bool,
    seen: &mut bool,
) -> bool {
    let style = p.props.style.as_deref();
    if mark {
        *seen = true;
        if !matches(style, &p.mark) {
            return false;
        }
    }
    for (r, c) in p.run_ranges() {
        if r.end > from && r.start < to {
            *seen = true;
            if !matches(style, c) {
                return false;
            }
        }
    }
    true
}

/// The highlight colour `name` names: its display name, variant or OOXML value.
pub fn highlight_color(name: &str) -> Option<Highlight> {
    let normalized = name.replace(['-', ' ', '%'], "");
    Highlight::ALL.iter().copied().find(|h| {
        h.ooxml().eq_ignore_ascii_case(name)
            || h.name().replace(['-', ' ', '%'], "").eq_ignore_ascii_case(&normalized)
            || format!("{h:?}").eq_ignore_ascii_case(name)
    })
}

fn highlight(s: &mut Session, v: &Value) -> CmdResult {
    let color = v.get("color").map(|_| p::req_str(v, "color")).transpose()?;
    let h = match color {
        None => s.last_highlight,
        Some(c) => highlight_color(c).ok_or_else(|| CmdError::Params(format!("unknown highlight colour `{c}`")))?,
    };
    let value = if color.is_none() && target_has_highlight(s, h) { Highlight::None } else { h };
    // A caret highlights what is typed next, not the word it's in, as in Word.
    let result = apply_to(s, selection, &|x| x.highlight = Some(value))?;
    s.last_highlight = h;
    Ok(result)
}

/// `format.changeCase`: `mode` (lower, upper, title, sentence, toggle), or Shift+F3's cycle
/// without one. Works on the selection, the word at the caret.
fn change_case(s: &mut Session, v: &Value) -> CmdResult {
    let (a, b) = target(s).unwrap_or_else(|| s.sel.ordered());
    if a == b {
        return sel_result(s);
    }
    // Changing case rewrites the characters: refused in content locked against editing.
    super::controls::check_edit(s, &a, &b)?;
    // Only text that isn't a tracked deletion counts, for the mode and the conversion: after a
    // tracked change of case the old letters are still there, deleted (#1329).
    let text: String = s
        .doc
        .paths_between(&a, &b)
        .iter()
        .filter_map(|path| {
            let p = s.doc.para(a.story, path)?;
            let from = if *path == a.path { a.off } else { 0 };
            let to = if *path == b.path { b.off } else { p.len() };
            Some(live_chars(p, from, to).into_iter().map(|(_, c)| c).collect::<String>())
        })
        .collect::<Vec<_>>()
        .join("\n");
    let mode = p::str(v, "mode").map(str::to_string).unwrap_or_else(|| {
        // Shift+F3 cycles: lower → UPPER → Title → lower.
        if text.chars().any(char::is_lowercase) && text.chars().any(char::is_uppercase) && !is_title(&text) {
            "lower".into()
        } else if !text.chars().any(char::is_uppercase) {
            "upper".into()
        } else if text.chars().any(char::is_lowercase) {
            "lower".into()
        } else {
            "title".into()
        }
    });
    for path in s.doc.paths_between(&a, &b) {
        // Changed stretches of one run each: (start, end, replacement), in text order.
        let groups = {
            let Some(p) = s.doc.para(a.story, &path) else { continue };
            let from = if path == a.path { a.off } else { 0 };
            let to = if path == b.path { b.off } else { p.len() };
            let chars = live_chars(p, from, to);
            let src: String = chars.iter().map(|(_, c)| c).collect();
            // Turkish, Azerbaijani and Crimean Tatar text follows the same case mapping as
            // AutoCorrect (#1923); each run's own language decides (#3479).
            let turkic: Vec<bool> = chars
                .iter()
                .map(|(off, _)| {
                    let lang = s.doc.styles.resolve_char(p.props.style.as_deref(), p.props_of_char(*off)).lang;
                    is_turkic(lang.as_deref().or(s.editing_lang.as_deref()))
                })
                .collect();
            case_groups(p, &chars, &convert_chars(&src, &mode, from == 0, &turkic))
        };
        if groups.is_empty() {
            continue;
        }
        // With Track Changes on, a changed stretch is a tracked deletion of the old characters
        // followed by a tracked insertion of the new, so Reject All restores the old case (#1329).
        // Text this author inserted is rewritten in place (it stays one insertion); text already
        // deleted isn't in the stretches.
        let tracked = s.doc.settings.track_changes;
        let kinds: Vec<Tracked> = {
            let Some(p) = s.doc.para(a.story, &path) else { continue };
            groups
                .iter()
                .map(|(start, _, _)| {
                    let c = p.props_of_char(*start);
                    let own = c.ins.and_then(|i| s.doc.revisions.get(i as usize)).is_some_and(|rv| rv.author == s.author);
                    if tracked && !own { Tracked::Replace } else { Tracked::No }
                })
                .collect()
        };
        let revs = if kinds.contains(&Tracked::Replace) {
            Some((super::new_revision(s, RevisionKind::Delete), super::new_revision(s, RevisionKind::Insert)))
        } else {
            None
        };
        // Each stretch keeps its own run's formatting (#421); right to left so offsets hold.
        let para = s.doc.para_mut(a.story, &path)?;
        let mut spans: Vec<(usize, usize, usize)> = Vec::with_capacity(groups.len());
        for ((start, end, new), kind) in groups.iter().zip(&kinds).rev() {
            let old_len = end.saturating_sub(*start);
            match (kind, revs) {
                (Tracked::Replace, Some((del, ins))) => {
                    let mut props = para.props_of_char(*start).clone();
                    para.format(*start, *end, &|c| c.del = Some(del))?;
                    (props.ins, props.del, props.fmt_change) = (Some(ins), None, None);
                    para.insert_text(*end, new, &props)?;
                    spans.push((*start, *end, old_len.saturating_add(new.len())));
                }
                _ => {
                    if new.len() == old_len {
                        if para.text.get(*start..*end).is_some() {
                            para.text.replace_range(*start..*end, new);
                        }
                    } else {
                        let props = para.props_of_char(*start).clone();
                        para.delete(*start, *end)?;
                        para.insert_text(*start, new, &props)?;
                    }
                    spans.push((*start, *end, new.len()));
                }
            }
        }
        spans.reverse();
        para.touch();
        // The selection keeps covering the converted text when its length changed (#420).
        for end in [&mut s.sel.anchor, &mut s.sel.focus] {
            if end.story == a.story && end.path == path {
                end.off = map_offset(&spans, end.off);
            }
        }
    }
    sel_result(s)
}

/// How Change Case rewrites one stretch under Track Changes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tracked {
    /// In place: tracking is off, or the text is this author's own insertion.
    No,
    /// A tracked deletion of the old text and a tracked insertion of the new.
    Replace,
}

/// The characters of `p` in `from..to` that aren't tracked deletions, with their offsets.
fn live_chars(p: &doc4me_doc::Paragraph, from: usize, to: usize) -> Vec<(usize, char)> {
    let mut out = Vec::new();
    for (r, c) in p.run_ranges() {
        let (x, y) = (r.start.max(from), r.end.min(to));
        if c.del.is_some() || x >= y {
            continue;
        }
        if let Some(t) = p.text.get(x..y) {
            out.extend(t.char_indices().map(|(i, ch)| (x + i, ch)));
        }
    }
    out
}

/// Whether the selection has a Thai digit ๐–๙ that `format.arabicDigits` would change back (the
/// right-click menu offers it only then). An empty selection has none.
pub fn selection_has_thai_digits(s: &Session) -> bool {
    let (a, b) = s.sel.ordered();
    a != b
        && s.doc.paths_between(&a, &b).iter().any(|path| {
            s.doc.para(a.story, path).is_some_and(|p| {
                let from = if *path == a.path { a.off } else { 0 };
                let to = if *path == b.path { b.off } else { p.len() };
                live_chars(p, from, to).iter().any(|&(_, c)| swap_digit(c, false).is_some())
            })
        })
}

/// The other script's form of a digit: 0–9 → ๐–๙ when `thai`, ๐–๙ → 0–9 otherwise.
fn swap_digit(c: char, thai: bool) -> Option<char> {
    match c {
        '0'..='9' if thai => char::from_u32(u32::from(c) - u32::from('0') + 0x0E50),
        '\u{0E50}'..='\u{0E59}' if !thai => char::from_u32(u32::from(c) - 0x0E50 + u32::from('0')),
        _ => None,
    }
}

/// AutoFormat, the title bar's switch beside AutoSave (`file.autoFormat`, `{"value"?: bool}`,
/// toggling without one). Turning it on converts every Arabic digit the document shows to a Thai
/// digit, in every story, with the numbers Doc4Me makes (lists, page numbers), as one undoable
/// step; from then on typed Arabic digits become Thai digits ([`typed_digits`]). Turning it off
/// converts nothing back: typed digits just stay as typed. A protected document keeps its text;
/// only typing follows the switch there.
pub(crate) fn auto_format(s: &mut Session, v: &Value) -> CmdResult {
    let was = s.prefs.auto_thai_digits;
    let on = p::bool(v, "value").unwrap_or(!was);
    let protected = s.doc.settings.protection.is_some();
    let mut converted = 0usize;
    if on && !was && !protected {
        // The switch turns on only once every story converted: a failure leaves it off, with the
        // document put back by `Session::run`.
        for story in std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k))).collect::<Vec<_>>() {
            let (a, b) = (s.doc.start_of(story), s.doc.end_of(story));
            converted = converted.saturating_add(map_chars(s, &a, &b, &|c| swap_digit(c, true))?);
            convert_generated_numbers(s, &a, &b, true)?;
        }
    } else {
        // Nothing in the document changed: no undo step.
        s.only_read();
    }
    s.prefs.auto_thai_digits = on;
    Ok(json!({"value": on, "converted": converted, "protected": protected && on && !was}))
}

/// A new list of `kind` for a command that makes one: with AutoFormat on (`file.autoFormat`), its
/// decimal levels count in Thai digits, as the lists in the document did when it was turned on.
pub(crate) fn new_list(s: &mut Session, kind: doc4me_doc::ListKind) -> u32 {
    let thai = s.prefs.auto_thai_digits;
    let numbering = std::sync::Arc::make_mut(&mut s.doc.numbering);
    let id = numbering.add_list(kind);
    if thai && let Some(aid) = numbering.abstract_of(id).map(|a| a.id) {
        for l in numbering.abstracts.iter_mut().filter(|a| a.id == aid).flat_map(|a| a.levels.iter_mut()) {
            if let Some(f) = swap_num_format(l.format, true) {
                l.format = f;
            }
        }
    }
    id
}

/// `f` as a list or page number Doc4Me makes shows it: Thai digits for decimal with AutoFormat on.
pub(crate) fn auto_num_format(s: &Session, f: NumFormat) -> NumFormat {
    if s.prefs.auto_thai_digits { swap_num_format(f, true).unwrap_or(f) } else { f }
}

/// A number field's instruction as Doc4Me inserts it: with AutoFormat on, page counts, section
/// numbers and sequences take Thai digits (`\* ThaiArabic`), and page numbers follow the sections'
/// page numbering, which [`auto_thai_page_numbers`] makes Thai.
pub(crate) fn auto_field_instr(s: &Session, instr: &str) -> String {
    if s.prefs.auto_thai_digits { swap_field_digits(instr, true).unwrap_or_else(|| instr.to_string()) } else { instr.to_string() }
}

/// With AutoFormat on, every section's decimal page numbering becomes Thai digits, as turning it
/// on does: called when a page number is inserted, so it shows Thai digits wherever it goes.
pub(crate) fn auto_thai_page_numbers(s: &mut Session) {
    if !s.prefs.auto_thai_digits {
        return;
    }
    let ends: Vec<usize> = s.doc.sections().iter().map(|(e, _)| *e).collect();
    for end in ends {
        let x = s.doc.section_mut(end);
        if let Some(f) = swap_num_format(x.page_num_format, true) {
            x.page_num_format = f;
        }
    }
}

/// Text typed with AutoFormat on (`file.autoFormat`): Arabic digits 0–9 as Thai digits ๐–๙.
/// Other characters, and every character with AutoFormat off, are unchanged.
pub(crate) fn typed_digits<'a>(s: &Session, text: &'a str) -> std::borrow::Cow<'a, str> {
    if s.prefs.auto_thai_digits && text.chars().any(|c| c.is_ascii_digit()) {
        std::borrow::Cow::Owned(text.chars().map(|c| swap_digit(c, true).unwrap_or(c)).collect())
    } else {
        std::borrow::Cow::Borrowed(text)
    }
}

/// Convert to Thai Digits / Convert to Arabic Digits: 0–9 ↔ ๐–๙ in the selection, or in the word
/// at the insertion point. Each run keeps its formatting and text already deleted is left as it
/// is; with Track Changes on, each changed stretch becomes a deletion and an insertion. The
/// numbers Doc4Me makes follow too (see [`convert_generated_numbers`]).
const DIGITS: &str = r#"{"scope"?: "selection (default; the word at the caret when nothing is selected) | document (the whole body)"}"#;

fn convert_digits(s: &mut Session, v: &Value, thai: bool) -> CmdResult {
    match p::str(v, "scope").unwrap_or("selection") {
        "selection" => {}
        "document" => {
            let (from, to) = (s.doc.start_of(StoryRef::Body), s.doc.end_of(StoryRef::Body));
            map_chars(s, &from, &to, &|c| swap_digit(c, thai))?;
            convert_generated_numbers(s, &from, &to, thai)?;
            return sel_result(s);
        }
        other => return Err(CmdError::Params(format!("unknown scope `{other}`"))),
    }
    let (a, b) = s.sel.ordered();
    let (a, b) = if a == b { target(s).unwrap_or((a, b)) } else { (a, b) };
    if a == b {
        // No text to convert, but the paragraph's list and the section's numbers still follow.
        convert_generated_numbers(s, &a, &b, thai)?;
        return sel_result(s);
    }
    map_chars(s, &a, &b, &|c| swap_digit(c, thai))?;
    convert_generated_numbers(s, &a, &b, thai)?;
    sel_result(s)
}

/// Replace each character between `a` and `b` that `map` gives another form of (digits, Chinese
/// characters), and return how many changed. Each run keeps its formatting; text already deleted
/// and controls whose contents can't be edited (or still show their placeholder) stay as they
/// are; with Track Changes on, each changed stretch becomes a deletion and an insertion. The
/// selection keeps covering the converted text (the new form may be longer or shorter).
pub(crate) fn map_chars(s: &mut Session, a: &Pos, b: &Pos, map: &dyn Fn(char) -> Option<char>) -> Result<usize, CmdError> {
    let tracked = s.doc.settings.track_changes;
    // A control whose contents can't be edited, or still showing its placeholder, stays as it is.
    let fenced: Vec<doc4me_doc::ControlRange> =
        s.doc.control_ranges(a.story).into_iter().filter(|r| !r.control.lock.can_edit() || r.control.showing_placeholder).collect();
    let mut changed = 0usize;
    for path in s.doc.paths_between(a, b) {
        let groups = {
            let Some(p) = s.doc.para(a.story, &path) else { continue };
            let from = if path == a.path { a.off } else { 0 };
            let to = if path == b.path { b.off } else { p.len() };
            let Some(src) = p.text.get(from..to) else { continue };
            let deleted: Vec<std::ops::Range<usize>> = p.run_ranges().filter(|(_, c)| c.del.is_some()).map(|(r, _)| r).collect();
            let conv: Vec<String> = src
                .char_indices()
                .map(|(i, c)| match map(c) {
                    Some(d)
                        if d != c
                            && !deleted.iter().any(|r| r.contains(&(from + i)))
                            && !fenced.iter().any(|r| r.contains(&Pos { story: a.story, path: path.clone(), off: from + i })) =>
                    {
                        changed += 1;
                        d.to_string()
                    }
                    _ => c.to_string(),
                })
                .collect();
            let chars: Vec<(usize, char)> = src.char_indices().map(|(i, c)| (from + i, c)).collect();
            case_groups(p, &chars, &conv)
        };
        if groups.is_empty() {
            continue;
        }
        // (start, end, length after), right to left so the earlier offsets hold.
        let mut spans: Vec<(usize, usize, usize)> = Vec::with_capacity(groups.len());
        for (start, end, new) in groups.iter().rev() {
            let len = |s: &Session| s.doc.para(a.story, &path).map(|p| p.len()).unwrap_or(0);
            let before = len(s);
            let mut props = s.doc.para(a.story, &path).map(|p| p.props_of_char(*start).clone()).unwrap_or_default();
            if tracked {
                let x = Pos { story: a.story, path: path.clone(), off: *start };
                let y = Pos { off: *end, ..x.clone() };
                super::track_delete(s, &x, &y)?;
                // Text marked deleted stays, and the new characters follow it; the author's own
                // insertion is gone, and they take its place.
                let at = if len(s) == before { *end } else { *start };
                props.ins = Some(super::new_revision(s, doc4me_doc::RevisionKind::Insert));
                props.del = None;
                props.fmt_change = None;
                s.doc.para_mut(a.story, &path)?.insert_text(at, new, &props)?;
            } else {
                let para = s.doc.para_mut(a.story, &path)?;
                para.delete(*start, *end)?;
                para.insert_text(*start, new, &props)?;
            }
            let grown = len(s).saturating_add(end - start).saturating_sub(before);
            spans.push((*start, *end, grown));
        }
        spans.reverse();
        s.doc.para_mut(a.story, &path)?.touch();
        // The selection keeps covering the converted text (Thai digits are three bytes each).
        for end in [&mut s.sel.anchor, &mut s.sel.focus] {
            if end.story == a.story && end.path == path {
                end.off = map_offset(&spans, end.off);
            }
        }
    }
    Ok(changed)
}

/// A number field's instruction with its digits switched: `\* Arabic` ↔ `\* ThaiArabic`, and
/// Thai digits added to a page count, section number or sequence that has no number format (a
/// PAGE field follows its section's format instead). `None` when nothing changes.
fn swap_field_digits(instr: &str, thai: bool) -> Option<String> {
    let name = doc4me_layout::fields::field_name(instr);
    if !matches!(name.as_str(), "PAGE" | "NUMPAGES" | "SECTIONPAGES" | "SECTION" | "SEQ") {
        return None;
    }
    // The words of the instruction, by byte range.
    let mut words: Vec<std::ops::Range<usize>> = Vec::new();
    let mut start = None;
    for (i, c) in instr.char_indices() {
        match (c.is_whitespace(), start) {
            (true, Some(s)) => {
                words.push(s..i);
                start = None;
            }
            (false, None) => start = Some(i),
            _ => {}
        }
    }
    if let Some(s) = start {
        words.push(s..instr.len());
    }
    let mut numbered = false;
    for w in words.windows(2) {
        let (Some(sw), Some(v)) = (instr.get(w[0].clone()), instr.get(w[1].clone())) else { continue };
        if sw != "\\*" {
            continue;
        }
        let to = match v.to_ascii_lowercase().as_str() {
            "arabic" if thai => "ThaiArabic",
            "thaiarabic" if !thai => "Arabic",
            "mergeformat" | "charformat" | "upper" | "lower" | "caps" | "firstcap" => continue,
            _ => {
                numbered = true;
                continue;
            }
        };
        return Some(format!("{}{to}{}", instr.get(..w[1].start)?, instr.get(w[1].end..)?));
    }
    (thai && !numbered && name != "PAGE").then(|| format!("{} \\* ThaiArabic ", instr.trim_end()))
}

/// Switch the number fields of paragraph `path` in `story` (their codes, and a simple field's
/// shown result); `only_pages`: just the page and section fields (a header or footer).
fn convert_fields(s: &mut Session, story: StoryRef, path: &doc4me_doc::Path, thai: bool, only_pages: bool) -> Result<(), CmdError> {
    let wanted = |instr: &str| !only_pages || doc4me_layout::fields::field_name(instr) != "SEQ";
    let changes: Vec<(usize, String)> = match s.doc.para(story, path) {
        Some(p) => p
            .objects
            .iter()
            .enumerate()
            .filter_map(|(i, o)| match o {
                doc4me_doc::InlineObject::Field { instr, locked: false, .. }
                | doc4me_doc::InlineObject::FieldStart { instr, locked: false, dirty: false }
                    if wanted(instr) =>
                {
                    swap_field_digits(instr, thai).map(|n| (i, n))
                }
                _ => None,
            })
            .collect(),
        None => return Ok(()),
    };
    if changes.is_empty() {
        return Ok(());
    }
    let para = s.doc.para_mut(story, path)?;
    for (i, new) in changes {
        match para.objects.get_mut(i) {
            Some(doc4me_doc::InlineObject::Field { instr, result, .. }) => {
                *instr = new;
                *result = result.chars().map(|c| swap_digit(c, thai).unwrap_or(c)).collect();
            }
            Some(doc4me_doc::InlineObject::FieldStart { instr, .. }) => *instr = new,
            _ => {}
        }
    }
    para.touch();
    Ok(())
}

/// Decimal ↔ Thai numbers; other number formats stay as they are.
fn swap_num_format(f: NumFormat, thai: bool) -> Option<NumFormat> {
    match f {
        NumFormat::Decimal if thai => Some(NumFormat::ThaiNumbers),
        NumFormat::ThaiNumbers if !thai => Some(NumFormat::Decimal),
        _ => None,
    }
}

/// The numbers Doc4Me makes itself, which aren't text to convert: the list numbers of the
/// paragraphs in `a..b` (every level of their lists, and the lists that share their definition,
/// as Define New Multilevel List changes them) and the page, footnote and endnote numbers of the
/// sections `a..b` is in (in a header or footer: the sections that use it).
fn convert_generated_numbers(s: &mut Session, a: &Pos, b: &Pos, thai: bool) -> Result<(), CmdError> {
    let mut nums: Vec<u32> = Vec::new();
    for path in s.doc.paths_between(a, b) {
        convert_fields(s, a.story, &path, thai, false)?;
        let Some(p) = s.doc.para(a.story, &path) else { continue };
        let num = p.props.numbering.or_else(|| s.doc.styles.resolve_para(&p.props).numbering).filter(|n| n.num != 0).map(|n| n.num);
        if let Some(n) = num
            && !nums.contains(&n)
        {
            nums.push(n);
        }
    }
    let mut relist: Vec<u32> = Vec::new();
    for n in nums {
        let Some(aid) = s.doc.numbering.num(n).map(|x| x.abstract_id) else { continue };
        let mut changed = false;
        let numbering = std::sync::Arc::make_mut(&mut s.doc.numbering);
        let levels = numbering.abstracts.iter_mut().filter(|x| x.id == aid).flat_map(|x| x.levels.iter_mut());
        let own = numbering.nums.iter_mut().filter(|x| x.abstract_id == aid).flat_map(|x| x.level_overrides.iter_mut().map(|(_, l)| l));
        for l in levels.chain(own) {
            if let Some(f) = swap_num_format(l.format, thai) {
                l.format = f;
                changed = true;
            }
        }
        if changed {
            relist.extend(s.doc.numbering.nums.iter().filter(|x| x.abstract_id == aid && !relist.contains(&x.id)).map(|x| x.id).collect::<Vec<_>>());
        }
    }
    if !relist.is_empty() {
        super::lists::touch_lists(s, &relist)?;
        // Paragraphs numbered through their style (outline-numbered headings) relabel too.
        let styled: Vec<String> = s
            .doc
            .styles
            .styles
            .iter()
            .filter(|st| {
                let pp = doc4me_doc::props::ParaProps { style: Some(st.id.clone()), ..Default::default() };
                s.doc.styles.resolve_para(&pp).numbering.is_some_and(|n| relist.contains(&n.num))
            })
            .map(|st| st.id.clone())
            .collect();
        if !styled.is_empty() {
            super::lists::touch_styles(s, &styled)?;
        }
    }
    // The sections, by the body block each ends at.
    let ends: Vec<usize> = s.doc.sections().iter().map(|(e, _)| *e).collect();
    let picked: Vec<usize> = match a.story {
        StoryRef::Body => {
            let (i0, i1) = (a.path.0.first().copied().unwrap_or(0) as usize, b.path.0.first().copied().unwrap_or(0) as usize);
            let first = ends.iter().position(|e| i0 <= *e).unwrap_or(0);
            let last = ends.iter().position(|e| i1 <= *e).unwrap_or(first);
            ends.get(first..=last.max(first)).map(<[usize]>::to_vec).unwrap_or_default()
        }
        StoryRef::Part(id) => s
            .doc
            .sections()
            .iter()
            .filter(|(_, x)| [&x.headers, &x.footers].iter().any(|h| [h.default, h.first, h.even].contains(&Some(id))))
            .map(|(e, _)| *e)
            .collect(),
    };
    // The page fields of their headers and footers follow their page numbers.
    let mut parts: Vec<u32> = Vec::new();
    for end in &picked {
        let i = s.doc.section_index_of(*end);
        if let Some((_, x)) = s.doc.sections().get(i) {
            for h in [&x.headers, &x.footers] {
                parts.extend([h.default, h.first, h.even].into_iter().flatten().filter(|id| !parts.contains(id)).collect::<Vec<_>>());
            }
        }
    }
    for id in parts {
        for path in s.doc.para_paths(StoryRef::Part(id)) {
            convert_fields(s, StoryRef::Part(id), &path, thai, true)?;
        }
    }
    for end in picked {
        // The note formats in effect (the section's own, else the document's).
        let Some(x) = s.doc.sections().get(s.doc.section_index_of(end)).map(|(_, x)| (*x).clone()) else { continue };
        let (foot, end_note) = (s.doc.note_options(&x, false).num_fmt, s.doc.note_options(&x, true).num_fmt);
        let x = s.doc.section_mut(end);
        if let Some(f) = swap_num_format(x.page_num_format, thai) {
            x.page_num_format = f;
        }
        if let Some(f) = swap_num_format(foot, thai) {
            x.footnote_pr.num_fmt = Some(f);
        }
        if let Some(f) = swap_num_format(end_note, thai) {
            x.endnote_pr.num_fmt = Some(f);
        }
    }
    Ok(())
}

/// Group the characters `chars` (offsets in `p`) whose converted form `conv` differs into
/// stretches of adjacent characters that stay inside one run: `(start, end, replacement)`, in
/// text order.
fn case_groups(p: &doc4me_doc::Paragraph, chars: &[(usize, char)], conv: &[String]) -> Vec<(usize, usize, String)> {
    let runs: Vec<std::ops::Range<usize>> = p.run_ranges().map(|(r, _)| r).collect();
    let run_of = |off: usize| runs.iter().position(|r| r.contains(&off));
    let mut out: Vec<(usize, usize, String, Option<usize>)> = Vec::new();
    for (&(start, c), new) in chars.iter().zip(conv) {
        let end = start + c.len_utf8();
        let mut buf = [0u8; 4];
        if new.as_str() == c.encode_utf8(&mut buf) {
            continue;
        }
        let run = run_of(start);
        match out.last_mut() {
            Some(g) if g.1 == start && g.3 == run => {
                g.1 = end;
                g.2.push_str(new);
            }
            _ => out.push((start, end, new.clone(), run)),
        }
    }
    out.into_iter().map(|(a, b, n, _)| (a, b, n)).collect()
}

/// Where `off` lands after the stretches `(start, end, new_len)` (text order) were replaced;
/// an offset inside a stretch moves to its end.
fn map_offset(spans: &[(usize, usize, usize)], off: usize) -> usize {
    let mut out = off;
    for &(start, end, new_len) in spans {
        if end <= off {
            out = out.saturating_sub(end.saturating_sub(start)).saturating_add(new_len);
        } else if start < off {
            out = out.saturating_sub(off - start).saturating_add(new_len);
        }
    }
    out
}

fn is_title(t: &str) -> bool {
    t.split_whitespace().all(|w| w.chars().next().is_some_and(char::is_uppercase))
}

#[cfg(test)]
fn convert(src: &str, mode: &str, para_start: bool) -> String {
    let turkic = vec![false; src.chars().count()];
    convert_chars(src, mode, para_start, &turkic).concat()
}

fn convert_title_char(c: char, i: usize, up: &mut bool, upper: impl Fn(char) -> String, lower: impl Fn(usize, char) -> String) -> String {
    let n = if *up && c.is_alphabetic() {
        *up = false;
        upper(c)
    } else {
        lower(i, c)
    };
    if c.is_whitespace() {
        *up = true;
    }
    n
}

fn convert_sentence_char(
    c: char,
    i: usize,
    up: &mut bool,
    chars: &[char],
    upper: impl Fn(char) -> String,
    lower: impl Fn(usize, char) -> String,
) -> String {
    let n = if *up && c.is_alphabetic() {
        *up = false;
        upper(c)
    } else {
        lower(i, c)
    };
    let is_decimal = c == '.'
        && i.checked_sub(1).and_then(|j| chars.get(j)).is_some_and(char::is_ascii_digit)
        && chars.get(i + 1).is_some_and(char::is_ascii_digit);
    if matches!(c, '!' | '?') || (c == '.' && !is_decimal) {
        *up = true;
    }
    n
}

/// The case-converted form of each character of `src`, in order (one entry per char, so a
/// change of length such as ß → SS or İ → i̇ can be applied run by run). `turkic` is one flag
/// per char: true when that character's run is Turkish, Azerbaijani or Crimean Tatar.
fn convert_chars(src: &str, mode: &str, para_start: bool, turkic: &[bool]) -> Vec<String> {
    let chars: Vec<char> = src.chars().collect();
    // Greek capital sigma lowers to the final form at the end of a word (as `str::to_lowercase`).
    let lower = |i: usize, c: char| -> String {
        let prev = i.checked_sub(1).and_then(|j| chars.get(j)).is_some_and(|p| p.is_alphabetic());
        let next = chars.get(i + 1).is_some_and(|n| n.is_alphabetic());
        if c == 'Σ' && prev && !next {
            "ς".to_string()
        } else if turkic.get(i).copied().unwrap_or(false) {
            lower_char(c, true)
        } else {
            c.to_lowercase().collect()
        }
    };
    // Title case capitalises the first word of any selection; sentence case only at a paragraph start.
    let mut up = mode == "title" || para_start;
    let mut out = Vec::with_capacity(chars.len());
    for (i, &c) in chars.iter().enumerate() {
        let turkic = turkic.get(i).copied().unwrap_or(false);
        let upper = |c: char| upper_char(c, turkic);
        let new = match mode {
            "upper" => upper(c),
            "lower" => lower(i, c),
            "toggle" => {
                if c.is_uppercase() {
                    lower(i, c)
                } else {
                    upper(c)
                }
            }
            "title" => convert_title_char(c, i, &mut up, upper, lower),
            _ => convert_sentence_char(c, i, &mut up, &chars, upper, lower),
        };
        out.push(new);
    }
    out
}

/// Clear character formatting from the target. Ordinary partial selections keep paragraph
/// formatting. Each row of a block selection uses the block's paragraph reset behavior.
pub(super) fn clear_all(s: &mut Session, reset_paragraphs: bool) -> CmdResult {
    let text_box = selected_text_box(s);
    let ordinary_range = !reset_paragraphs && text_box.is_none() && !s.sel.is_collapsed();
    match text_box.or_else(|| target(s)) {
        Some((a, b)) => {
            let partial_end = if ordinary_range { partial_paragraph_end(&s.doc, &a, &b) } else { None };
            s.doc.format_range(&a, partial_end.as_ref().unwrap_or(&b), &|c| *c = c.cleared())?;
            if partial_end.is_none() {
                s.doc.format_paragraphs(&a, &b, &|p| *p = Default::default())?;
            }
        }
        None => {
            s.pending = Some(CharProps::default());
            let f = s.sel.focus.clone();
            s.doc.format_paragraphs(&f, &f, &|p| *p = Default::default())?;
        }
    }
    sel_result(s)
}

/// The end of a proper text subrange of one paragraph. At the next paragraph's start,
/// the selection includes the preceding break. End the character change before the next mark.
fn partial_paragraph_end(doc: &doc4me_doc::Document, a: &Pos, b: &Pos) -> Option<Pos> {
    if a.story != b.story {
        return None;
    }
    let para = doc.para_at(a)?;
    let end = if a.path == b.path {
        b.off
    } else if b.off == 0 && doc.para_paths_in(a, b).len() == 1 {
        para.len()
    } else {
        return None;
    };
    (a.off < end && (a.off > 0 || end < para.len())).then(|| Pos { off: end, ..a.clone() })
}

/// Remove direct character formatting, keeping the paragraph and any character style.
fn reset_char(s: &mut Session, _: &Value) -> CmdResult {
    match target(s) {
        Some((a, b)) => s.doc.format_range(&a, &b, &|c| *c = CharProps { style: c.style.clone(), ..c.cleared() })?,
        None => s.pending = Some(CharProps::default()),
    }
    sel_result(s)
}

fn char_style(s: &mut Session, v: &Value) -> CmdResult {
    let st = p::req_str(v, "style")?;
    use doc4me_doc::styles::StyleKind;
    let style = s.doc.styles.find(st).ok_or_else(|| CmdError::Params(format!("no style `{st}`")))?;
    // A run's style must be a character style (ECMA-376 §17.3.2.29); a linked paragraph style
    // gives its character half, as Apply Styles does on part of a paragraph.
    let linked = || style.linked.as_deref().and_then(|l| s.doc.styles.get(l)).filter(|l| l.kind == StyleKind::Character);
    let id = match style.kind {
        StyleKind::Character => style.id.clone(),
        StyleKind::Paragraph if let Some(l) = linked() => {
            let id = l.id.clone();
            // The outer command checked the requested style; check the one applied as well.
            super::protect::check_before(s, "format.charStyle", &json!({"style": id}))?;
            id
        }
        _ => return Err(CmdError::Params(format!("`{st}` is not a character style"))),
    };
    apply(s, &|c| c.style = Some(id.clone()))
}

fn set(s: &mut Session, v: &Value) -> CmdResult {
    let mut props: CharProps = p::props(v, "props")?.ok_or_else(|| CmdError::Params("`props` is required".into()))?;
    let clear: Vec<String> = match v.get("clear") {
        None => Vec::new(),
        Some(Value::Array(fields)) => fields
            .iter()
            .map(|field| field.as_str().map(str::to_string).ok_or_else(|| CmdError::Params("clear entries must be strings".into())))
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(CmdError::Params("clear must be an array of property names".into())),
    };
    if let Some(field) = clear.iter().find(|field| !matches!(field.as_str(), "shading" | "border" | "underlineColor")) {
        return Err(CmdError::Params(format!("can't clear character property `{field}`")));
    }
    // The font dialog and callers supplying one value format both scripts. Explicit
    // complex-script values still take precedence; importing a DOCX never uses this command.
    props.size_cs = props.size_cs.or(props.size);
    props.bold_cs = props.bold_cs.or(props.bold);
    props.italic_cs = props.italic_cs.or(props.italic);
    apply(s, &|c| {
        c.overlay(&props);
        for field in &clear {
            match field.as_str() {
                "shading" => c.shading = None,
                "border" => c.border = None,
                "underlineColor" => c.underline_color = None,
                _ => {}
            }
        }
    })
}

/// What the ribbon shows: the formatting at the selection (mixed values are null).
pub fn state(s: &Session) -> Value {
    let all = resolved(s);
    let first = all.first().cloned();
    let same = |f: &dyn Fn(&ResolvedChar) -> Value| -> Value {
        let Some(r) = &first else { return Value::Null };
        let v0 = f(r);
        if all.iter().all(|r| f(r) == v0) { v0 } else { Value::Null }
    };
    // A selected text box shows its own (first) paragraph's style, like its text's formatting.
    let at = selected_text_box(s).map_or_else(|| s.sel.focus.clone(), |(a, _)| a);
    let style = s.doc.para_at(&at).and_then(|p| p.props.style.clone()).unwrap_or_else(|| "Normal".into());
    let style_name = s.doc.styles.get(&style).map(|st| st.name.clone()).unwrap_or(style.clone());
    let font = same(&|r| json!(r.font));
    // The font's substitute when it isn't installed: the face its text is drawn in.
    let shown_as = font.as_str().and_then(|f| super::font::shown_as_in(&s.doc, f));
    let mut state = json!({
        "font": font,
        "fontShownAs": shown_as,
        "fontCs": same(&|r| json!(r.font_cs)),
        // A theme slot without a face uses the run's ordinary font, as layout does.
        "fontEastAsia": same(&|r| if r.font_ea.is_none() && r.font_ea_theme.is_some() { json!(r.font) } else { json!(r.font_ea) }),
        "size": same(&|r| json!(r.size)),
        "sizeCs": same(&|r| json!(r.size_cs)),
        "bold": s.math.as_ref().map_or_else(|| all.iter().all(shown_bold), |m| super::equation::bold_shown(s, m)),
        "boldCs": all.iter().all(|r| r.bold_cs),
        "italic": all.iter().all(shown_italic),
        "italicCs": all.iter().all(|r| r.italic_cs),
        "underline": all.iter().all(|r| r.underline != Underline::None),
        "underlineStyle": same(&|r| json!(r.underline)),
        "underlineColor": same(&|r| json!(r.underline_color.map_or_else(|| "auto".to_string(), |c| c.hex()))),
        "strike": all.iter().all(|r| r.strike),
        "doubleStrike": all.iter().all(|r| r.double_strike),
        "border": all.iter().all(|r| r.border.is_some()),
        "borderLine": same(&|r| json!(r.border)),
        "subscript": all.iter().all(|r| r.vert_align == VertAlign::Subscript),
        "superscript": all.iter().all(|r| r.vert_align == VertAlign::Superscript),
        "smallCaps": all.iter().all(|r| r.small_caps),
        "caps": all.iter().all(|r| r.caps),
        "hidden": all.iter().all(|r| r.hidden),
        "emphasisMark": same(&|r| json!(r.emphasis.ooxml())),
        "spacing": same(&|r| json!(r.spacing)),
        "scale": same(&|r| json!(r.scale)),
        "position": same(&|r| json!(r.position)),
        "outline": all.iter().all(|r| r.outline),
        "shadow": all.iter().all(|r| r.shadow),
        "emboss": all.iter().all(|r| r.emboss),
        "engrave": all.iter().all(|r| r.engrave),
        "shading": same(&|r| json!(r.shading)),
        // Kerning for fonts (points and above; 0 = off) and OpenType ligatures (`none` unless set).
        "kern": same(&|r| json!(r.kern)),
        "ligatures": same(&|r| json!(r.ligatures.as_deref().unwrap_or("none"))),
        "color": same(&|r| json!(match r.color { TextColor::Auto => "auto".to_string(), TextColor::Rgb(c) => c.hex() })),
        "highlight": same(&|r| json!(r.highlight.map(|c| c.hex()))),
        // `highlight` is null for mixed colours too; this is true when nothing is highlighted.
        "noHighlight": all.iter().all(|r| r.highlight.is_none()),
        "style": style,
        "styleName": style_name,
        // The proofing language (a BCP 47 tag; null when mixed or unset) and "Do not check".
        "lang": same(&|r| json!(r.lang)),
        "langBidi": same(&|r| json!(r.lang_bidi)),
        "noProof": all.iter().all(|r| r.no_proof),
    });
    // Apart: the macro above is at its nesting limit.
    let differs = |f: &dyn Fn(&ResolvedChar) -> bool| all.iter().any(f) && !all.iter().all(f);
    let vert = first.as_ref().map(|r| r.vert_align);
    let mixed: Vec<&str> = [
        ("bold", s.math.is_none() && differs(&shown_bold)),
        ("boldCs", differs(&|r| r.bold_cs)),
        ("italic", differs(&shown_italic)),
        ("italicCs", differs(&|r| r.italic_cs)),
        ("strike", differs(&|r| r.strike)),
        ("doubleStrike", differs(&|r| r.double_strike)),
        ("vertAlign", differs(&|r| Some(r.vert_align) == vert)),
        ("smallCaps", differs(&|r| r.small_caps)),
        ("caps", differs(&|r| r.caps)),
        ("hidden", differs(&|r| r.hidden)),
        ("outline", differs(&|r| r.outline)),
        ("shadow", differs(&|r| r.shadow)),
        ("emboss", differs(&|r| r.emboss)),
        ("engrave", differs(&|r| r.engrave)),
        ("underline", differs(&|r| r.underline != Underline::None)),
        ("border", differs(&|r| r.border == first.as_ref().and_then(|f| f.border))),
        ("shading", differs(&|r| r.shading == first.as_ref().and_then(|f| f.shading))),
        ("langBidi", differs(&|r| Some(&r.lang_bidi) == first.as_ref().map(|f| &f.lang_bidi))),
    ]
    .into_iter()
    .filter_map(|(name, differs)| differs.then_some(name))
    .collect();
    state["mixed"] = json!(mixed);
    state["namedEastAsianFont"] = json!(all.iter().any(|r| r.font_ea.as_deref().is_some_and(|f| !f.trim().is_empty())));
    state
}

#[cfg(test)]
mod tests {
    use super::convert;

    #[test]
    fn case_conversions() {
        assert_eq!(convert("hello world. again", "sentence", true), "Hello world. Again");
        assert_eq!(convert("hello WORLD", "title", true), "Hello World");
        assert_eq!(convert("Hello", "toggle", true), "hELLO");
        assert_eq!(convert("straße", "upper", true), "STRASSE");
        assert_eq!(convert("hello world", "title", false), "Hello World");
        assert_eq!(convert("ΣΟΦΟΣ ΟΔΟΣ", "lower", true), "σοφος οδος");
    }
}

/// What Enclose Characters works on: the selected text (one full-width or up to two half-width
/// characters), or enclosed characters already there (selected, or beside the caret).
#[derive(Clone, Debug, PartialEq)]
pub struct EncloseTarget {
    /// The range to replace.
    pub from: Pos,
    pub to: Pos,
    pub text: String,
    pub props: CharProps,
    /// The enclosure there now.
    pub current: Option<Enclosure>,
}

/// The selection as Enclose Characters sees it (an error says why it can't be enclosed).
pub fn enclose_target(s: &Session) -> Result<EncloseTarget, CmdError> {
    use doc4me_doc::para::OBJ;
    let (a, b) = s.sel.ordered();
    if a.story != b.story || a.path != b.path {
        return Err(CmdError::Failed("select characters within one paragraph".into()));
    }
    let para = s.doc.para_at(&a).ok_or_else(|| CmdError::Failed("no paragraph at the selection".into()))?;
    let enclosed = |off: usize| -> Option<EncloseTarget> {
        let Some(doc4me_doc::InlineObject::Field { instr, .. }) = para.object_at(off) else { return None };
        let e = Enclosure::parse(instr)?;
        let end = off + OBJ.len_utf8();
        Some(EncloseTarget {
            from: Pos { off, ..a.clone() },
            to: Pos { off: end, ..a.clone() },
            text: e.text.clone(),
            props: para.props_at(end).clone(),
            current: Some(e),
        })
    };
    if a.off == b.off {
        // A caret just after (or before) enclosed characters.
        let before = para.text.get(..a.off).and_then(|t| t.chars().next_back()).filter(|c| *c == OBJ).map(|c| a.off - c.len_utf8());
        return before.and_then(enclosed).or_else(|| enclosed(a.off)).ok_or_else(|| CmdError::Failed("select the characters to enclose".into()));
    }
    let text = para.text.get(a.off..b.off).ok_or_else(|| CmdError::Failed("bad selection".into()))?;
    if text == OBJ.to_string()
        && let Some(t) = enclosed(a.off)
    {
        return Ok(t);
    }
    if !doc4me_doc::eq::fits_enclosure(text) {
        return Err(CmdError::Failed("select one full-width character or up to two half-width characters".into()));
    }
    let first = text.chars().next().map(char::len_utf8).unwrap_or(0);
    Ok(EncloseTarget { from: a.clone(), to: b, text: text.to_string(), props: para.props_at(a.off + first).clone(), current: None })
}

/// Home › Font › Enclose Characters: put the selected character(s) in a circle, square, triangle
/// or diamond (an `EQ \o` field, see [`doc4me_doc::eq`]), or (`shape: null`) take them out.
fn enclose(s: &mut Session, v: &Value) -> CmdResult {
    let shape = match v.get("shape") {
        None => return Err(CmdError::Params("`shape` is required: circle, square, triangle, diamond, or null to remove".into())),
        Some(Value::Null) => None,
        Some(x) => {
            Some(x.as_str().and_then(EncloseShape::parse).ok_or_else(|| CmdError::Params("shape: circle|square|triangle|diamond|null".into()))?)
        }
    };
    let style = match p::str(v, "style") {
        Some(x) => Some(EncloseStyle::parse(x).ok_or_else(|| CmdError::Params("style: shrink|enlarge".into()))?),
        None => None,
    };
    // Text typed in the dialog replaces the selection's (or goes in at the caret).
    let given = match p::str(v, "text") {
        Some(t) if shape.is_some() && !doc4me_doc::eq::fits_enclosure(t) => {
            return Err(CmdError::Params("text: one full-width character or up to two half-width characters".into()));
        }
        Some(t) if shape.is_some() => Some(t.to_string()),
        _ => None,
    };
    let t = match (enclose_target(s), given) {
        (Ok(t), None) => t,
        (Ok(t), Some(text)) => EncloseTarget { text, ..t },
        (Err(_), Some(text)) if s.sel.anchor == s.sel.focus => {
            let at = s.sel.focus.clone();
            EncloseTarget { from: at.clone(), to: at, text, props: s.typing_props(), current: None }
        }
        (Err(e), _) => return Err(e),
    };
    if shape.is_none() && t.current.is_none() {
        return Err(CmdError::Failed("no enclosed characters at the selection".into()));
    }
    s.sel = crate::Selection { anchor: t.from.clone(), focus: t.to.clone() };
    let at = super::delete_selection(s)?;
    let end = match shape {
        Some(shape) => {
            let style = style.or(t.current.as_ref().map(|e| e.style)).unwrap_or_default();
            let e = Enclosure { shape, style, text: t.text.clone() };
            let obj = doc4me_doc::InlineObject::Field { instr: e.instr(), result: t.text, locked: false, dirty: false, code: false, form: None };
            s.doc.insert_object(&at, obj, &t.props)?
        }
        None => s.doc.insert_text(&at, &t.text, &t.props)?,
    };
    s.sel = crate::Selection { anchor: at, focus: end };
    sel_result(s)
}
