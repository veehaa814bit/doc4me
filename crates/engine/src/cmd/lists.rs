//! List definitions: Define New Multilevel List (`list.define`) and reading one back
//! (`list.get`). A definition is Word's abstract numbering: nine levels, each with its number
//! format, style, start, restart rule, linked paragraph style, alignment, indents, what follows
//! the number and the number's font.

use doc4me_doc::StoryRef;
use doc4me_doc::numbering::{AbstractNum, Level, LevelSuffix, ListKind, Num, levels_for};
use doc4me_doc::props::{Align, NumRef, Rgb, TextColor, Underline};
use doc4me_doc::section::NumFormat;
use serde_json::{Value, json};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// The most levels a list has (Word's nine).
pub const LEVELS: usize = 9;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("list.define", "Define New Multilevel List", "Home › Paragraph › Multilevel List", define).params(
            r#"{"levels": [{"format"?: "decimal|lowerLetter|upperLetter|lowerRoman|upperRoman|decimalZero|ordinal|bullet|none", "text"?: "%1.%2." (%n = level n's number; the bullet character for bullet), "start"?: n, "restartAfter"?: 0-8 (0 = never; omit = the level above), "style"?: paragraph style linked to the level | null, "align"?: "left|center|right", "alignedAt"?: pt, "indentAt"?: pt, "follow"?: "tab|space|nothing", "tabAt"?: pt | null, "font"?: string | null, "bold"?: bool, "italic"?: bool, "size"?: pt | null, "underline"?: bool, "color"?: "RRGGBB" | null, "legal"?: bool}, …] (index = level, up to 9; fields left out keep the base list's), "num"?: list id to change in place (default: a new list), "apply"?: bool (default true: number the selected paragraphs), "name"?: string}"#,
        ),
        CommandSpec::new("list.get", "List Definition", "Home › Paragraph › Multilevel List", get)
            .params(r#"{"num"?: list id (default: the caret's list)} → {"num", "levels": [as list.define]}"#)
            .pure(),
        CommandSpec::new("list.levelStyle", "Number format", "Home › Paragraph › Multilevel List", level_style).params(
            r#"{"style"?: "joined" (1.1.1) | "parenThaiLetters" ((ก)) | "parenDecimal" ((1)) | "thaiLetterDot" (ก.) | "thaiLetterParen" (ก)) | "decimalDot" (1.) for the caret's level, "digits"?: "thai" | "arabic" for every level of its list}"#,
        )
        .when(|s| caret_list(s).is_none().then_some("the caret isn't in a list")),
        CommandSpec::new("list.multilevelPreset", "Multilevel List Library", "Home › Paragraph › Multilevel List", preset)
            .params(r#"{"preset": "headings" (1 / 1.1 / 1.1.1) | "paddedHeadings" (1 / 1.01 / 1.01.01) | "statute" (1 / 1(a) / 1(a)(1) / 1(a)(1)A / 1(a)(1)A(i)) | "article" | "outlineHeadings" | "chapter"} — a new list linked to Heading 1–9"#),
    ]
}

/// The heading-linked lists in the Multilevel List library, by preset id.
fn preset_levels(preset: &str) -> Option<Vec<Level>> {
    use NumFormat as F;
    (0..LEVELS)
        .map(|i| {
            let n = i + 1;
            let at = |indent| Level { indent, hanging: indent, style: Some(format!("Heading{n}")), ..Level::default() };
            let (format, text, indent) = match preset {
                "headings" | "paddedHeadings" => {
                    let format = if preset == "paddedHeadings" && i > 0 { F::DecimalZero } else { F::Decimal };
                    let indent = if preset == "paddedHeadings" { 21.6 + 14.4 * i as f32 } else { 21.6 + 7.2 * i as f32 };
                    (format, (1..=n).map(|k| format!("%{k}")).collect::<Vec<_>>().join("."), indent)
                }
                "statute" => {
                    // Keep the entire reference on each heading. After the fifth level,
                    // repeat the four sublevels for the rest of the outline.
                    let (format, text) = [
                        (F::Decimal, "%1"),
                        (F::LowerLetter, "%1(%2)"),
                        (F::Decimal, "%1(%2)(%3)"),
                        (F::UpperLetter, "%1(%2)(%3)%4"),
                        (F::LowerRoman, "%1(%2)(%3)%4(%5)"),
                        (F::LowerLetter, "%1(%2)(%3)%4(%5)(%6)"),
                        (F::Decimal, "%1(%2)(%3)%4(%5)(%6)(%7)"),
                        (F::UpperLetter, "%1(%2)(%3)%4(%5)(%6)(%7)%8"),
                        (F::LowerRoman, "%1(%2)(%3)%4(%5)(%6)(%7)%8(%9)"),
                    ]
                    .get(i)?;
                    (*format, text.to_string(), 21.6 + 18.0 * i as f32)
                }
                "article" => match i {
                    0 => (F::UpperRoman, "Article %1.".to_string(), 0.0),
                    1 => (F::DecimalZero, "Section %1.%2".to_string(), 0.0),
                    _ => {
                        let f = [F::LowerLetter, F::LowerRoman, F::Decimal, F::LowerLetter, F::LowerRoman, F::LowerLetter, F::LowerRoman];
                        let t = if i < 4 {
                            format!("(%{n})")
                        } else if i < 7 {
                            format!("%{n})")
                        } else {
                            format!("%{n}.")
                        };
                        (f.get(i - 2).copied().unwrap_or(F::Decimal), t, 36.0 + 7.2 * (i - 2) as f32)
                    }
                },
                "outlineHeadings" => {
                    let f = [
                        F::UpperRoman,
                        F::UpperLetter,
                        F::Decimal,
                        F::LowerLetter,
                        F::Decimal,
                        F::LowerLetter,
                        F::LowerRoman,
                        F::LowerLetter,
                        F::LowerRoman,
                    ];
                    let t = match i {
                        0..=2 => format!("%{n}."),
                        3 => format!("%{n})"),
                        _ => format!("(%{n})"),
                    };
                    (f.get(i).copied().unwrap_or(F::Decimal), t, 36.0 * n as f32)
                }
                "chapter" if i == 0 => (F::Decimal, "Chapter %1".to_string(), 0.0),
                "chapter" => (F::None, String::new(), 0.0),
                _ => return None,
            };
            Some(Level { format, text, legal: preset == "article" && i == 1, ..at(indent) })
        })
        .collect()
}

fn preset(s: &mut Session, v: &Value) -> CmdResult {
    let id = p::req_str(v, "preset")?;
    let levels = preset_levels(id)
        .ok_or_else(|| CmdError::Params("`preset` must be headings, paddedHeadings, statute, article, outlineHeadings or chapter".into()))?;
    let levels: Vec<Value> = levels.iter().map(level_json).collect();
    let created = define(s, &json!({"levels": levels, "apply": false, "name": id}))?;
    let num = created
        .get("num")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| CmdError::Failed("the multilevel list could not be created".into()))?;
    let linked: Vec<String> = (1..=LEVELS).map(|i| format!("Heading{i}")).filter(|id| s.doc.styles.get(id).is_some()).collect();
    super::para::fmt(s, &|pp| {
        if !pp.style.as_ref().is_some_and(|style| linked.contains(style)) {
            pp.style = linked.first().cloned();
        }
        // The number comes from the style, so every heading, and every one added later, has it.
        pp.numbering = None;
        pp.indent_left = None;
        pp.indent_first = None;
        pp.indent_left_chars = None;
        pp.indent_first_chars = None;
    })?;
    let mut result = sel_result(s)?;
    result["num"] = json!(num);
    Ok(result)
}

/// A level as `list.define` takes it.
pub fn level_json(l: &Level) -> Value {
    let color = match l.chr.color {
        Some(TextColor::Rgb(c)) => json!(c.hex()),
        _ => Value::Null,
    };
    json!({
        "format": l.format.ooxml(),
        "text": l.text,
        "start": l.start,
        "restartAfter": if l.restart { l.restart_after.map(Value::from).unwrap_or(Value::Null) } else { json!(0) },
        "style": l.style,
        "align": match l.align {
            Align::Center => "center",
            Align::Right => "right",
            _ => "left",
        },
        "alignedAt": l.indent - l.hanging,
        "indentAt": l.indent,
        "follow": match l.suffix {
            LevelSuffix::Tab => "tab",
            LevelSuffix::Space => "space",
            LevelSuffix::Nothing => "nothing",
        },
        "tabAt": l.tab,
        "font": l.chr.font.as_ref().or(l.chr.font_cs.as_ref()),
        "bold": l.chr.bold.unwrap_or(false),
        "italic": l.chr.italic.unwrap_or(false),
        "size": l.chr.size.or(l.chr.size_cs),
        "underline": l.chr.underline.is_some_and(|u| u != Underline::None),
        "color": color,
        "legal": l.legal,
    })
}

/// `base` changed by the fields `v` gives.
pub fn level_from(mut l: Level, i: usize, v: &Value) -> Level {
    let pt = |k: &str| p::f32(v, k).map(|x| x.clamp(-1584.0, 1584.0));
    if let Some(f) = p::str(v, "format") {
        l.format = NumFormat::from_ooxml(f);
    }
    if let Some(t) = p::str(v, "text") {
        l.text = t.chars().take(64).collect();
    }
    if let Some(s) = p::u64(v, "start") {
        l.start = s.min(32_767) as u32;
    }
    match v.get("restartAfter") {
        Some(Value::Null) => {
            l.restart = true;
            l.restart_after = None;
        }
        Some(r) => {
            if let Some(k) = r.as_u64() {
                l.restart = k != 0;
                // Restarting after the level just above is the default.
                l.restart_after = Some(k.min(8) as u8).filter(|k| *k != 0 && *k as usize != i);
            }
        }
        None => {}
    }
    match v.get("style") {
        Some(Value::Null) => l.style = None,
        Some(Value::String(s)) => l.style = Some(s.chars().take(253).collect()).filter(|s: &String| !s.is_empty()),
        _ => {}
    }
    if let Some(a) = p::str(v, "align") {
        l.align = match a {
            "center" => Align::Center,
            "right" => Align::Right,
            _ => Align::Left,
        };
    }
    let aligned = pt("alignedAt").unwrap_or(l.indent - l.hanging);
    if let Some(ind) = pt("indentAt") {
        l.indent = ind;
    }
    l.hanging = l.indent - aligned;
    if let Some(f) = p::str(v, "follow") {
        l.suffix = match f {
            "space" => LevelSuffix::Space,
            "nothing" => LevelSuffix::Nothing,
            _ => LevelSuffix::Tab,
        };
    }
    match v.get("tabAt") {
        Some(Value::Null) => l.tab = None,
        Some(_) => l.tab = pt("tabAt").or(l.tab),
        None => {}
    }
    match v.get("font") {
        Some(Value::Null) => (l.chr.font, l.chr.font_cs) = (None, None),
        Some(Value::String(s)) => {
            let f = Some(s.chars().take(64).collect()).filter(|s: &String| !s.trim().is_empty());
            (l.chr.font, l.chr.font_cs) = (f.clone(), f);
        }
        _ => {}
    }
    if let Some(b) = p::bool(v, "bold") {
        (l.chr.bold, l.chr.bold_cs) = if b { (Some(true), Some(true)) } else { (None, None) };
    }
    if let Some(b) = p::bool(v, "italic") {
        (l.chr.italic, l.chr.italic_cs) = if b { (Some(true), Some(true)) } else { (None, None) };
    }
    match v.get("size") {
        Some(Value::Null) => (l.chr.size, l.chr.size_cs) = (None, None),
        Some(_) => {
            if let Some(size) = p::f32(v, "size").filter(|s| s.is_finite()).map(|s| (s * 2.0).round().clamp(2.0, 3276.0) / 2.0) {
                (l.chr.size, l.chr.size_cs) = (Some(size), Some(size));
            }
        }
        None => {}
    }
    if let Some(b) = p::bool(v, "underline") {
        l.chr.underline = b.then_some(Underline::Single);
    }
    match v.get("color") {
        Some(Value::Null) => l.chr.color = None,
        Some(Value::String(s)) => l.chr.color = Rgb::parse(s).map(TextColor::Rgb).or(l.chr.color),
        _ => {}
    }
    if let Some(b) = p::bool(v, "legal") {
        l.legal = b;
    }
    l
}

/// The caret's list, if it is in one.
pub fn caret_list(s: &Session) -> Option<u32> {
    let para = s.doc.para_at(&s.sel.focus)?;
    para.props.numbering.or_else(|| s.doc.styles.resolve_para(&para.props).numbering).filter(|n| n.num != 0).map(|n| n.num)
}

/// The nine levels list `num` shows (its own level definitions over its abstract list's).
pub fn levels_of(s: &Session, num: u32) -> Option<Vec<Level>> {
    s.doc.numbering.num(num)?;
    Some((0..LEVELS).map(|i| s.doc.numbering.level(num, i as u8).cloned().unwrap_or_else(|| default_level(i))).collect())
}

/// Level `i` of a new multilevel list: 1. a. i.
fn default_level(i: usize) -> Level {
    levels_for(ListKind::Numbered).into_iter().nth(i).unwrap_or_default()
}

/// Define a new bullet list with its own character formatting. Only the levels used by the
/// selected paragraphs get the chosen character, so multilevel bullets retain their indentation
/// and list level.
pub fn define_bullet(s: &mut Session, v: &Value) -> CmdResult {
    let ch = match v.get("char") {
        None => '★',
        Some(value) => {
            let value = value.as_str().ok_or_else(|| CmdError::Params("char must be one character".into()))?;
            let mut chars = value.chars();
            match (chars.next(), chars.next()) {
                (Some(ch), None) if !ch.is_control() => ch,
                _ => return Err(CmdError::Params("char must be one character".into())),
            }
        }
    };
    let font = match v.get("font") {
        None => None,
        Some(value) => {
            let name = value.as_str().map(str::trim).ok_or_else(|| CmdError::Params("font must be a family name".into()))?;
            if name.len() > 128 {
                return Err(CmdError::Params("font name too long".into()));
            }
            (!name.is_empty()).then(|| name.to_string())
        }
    };
    let size = match v.get("size") {
        None => None,
        Some(value) => match value.as_f64() {
            Some(pt) if (1.0..=1638.0).contains(&pt) => Some(pt as f32),
            _ => return Err(CmdError::Params("size must be 1 to 1638 points".into())),
        },
    };
    let flag = |key: &str| -> Result<Option<bool>, CmdError> {
        match v.get(key) {
            None => Ok(None),
            Some(value) => value.as_bool().map(Some).ok_or_else(|| CmdError::Params(format!("{key} must be true or false"))),
        }
    };
    let (bold, italic) = (flag("bold")?, flag("italic")?);
    let color = match v.get("color") {
        None => None,
        Some(value) => {
            let value = value.as_str().ok_or_else(|| CmdError::Params("color must be RRGGBB or auto".into()))?;
            Some(TextColor::parse(value).ok_or_else(|| CmdError::Params("color must be RRGGBB or auto".into()))?)
        }
    };
    let align = match p::str(v, "align") {
        None if v.get("align").is_none() => None,
        Some("left") => Some(Align::Left),
        Some("center") => Some(Align::Center),
        Some("right") => Some(Align::Right),
        _ => return Err(CmdError::Params("align must be left, center or right".into())),
    };

    let styles = s.doc.styles.clone();
    let level_of = |props: &doc4me_doc::props::ParaProps| styles.resolve_para(props).numbering.filter(|n| n.num != 0).map_or(0, |n| n.level);
    let story = s.sel.ordered().0.story;
    let (list_paths, blank_paths) = super::para::list_target_paths(s);
    let used: std::collections::BTreeSet<u8> =
        list_paths.iter().filter_map(|path| s.doc.para(story, path)).map(|para| level_of(&para.props)).collect();
    let mut levels = levels_for(ListKind::BulletChar(ch));
    for level in used {
        if let Some(level) = levels.get_mut(usize::from(level)) {
            level.text = ch.to_string();
            level.chr.font = font.clone();
            if size.is_some() {
                level.chr.size = size;
            }
            if bold.is_some() {
                level.chr.bold = bold;
            }
            if italic.is_some() {
                level.chr.italic = italic;
            }
            if color.is_some() {
                level.chr.color = color;
            }
            if let Some(align) = align {
                level.align = align;
            }
        }
    }

    let numbering = std::sync::Arc::make_mut(&mut s.doc.numbering);
    let abstract_id = numbering.next_abstract_id();
    numbering.abstracts.push(AbstractNum { id: abstract_id, name: None, levels, ..Default::default() });
    let num_id = numbering.next_num_id();
    numbering.nums.push(Num { id: num_id, abstract_id, ..Default::default() });

    super::para::apply_to_list_targets(s, &list_paths, &blank_paths, &|props| {
        let level = level_of(props);
        props.numbering = Some(NumRef { num: num_id, level });
        props.indent_left = None;
        props.indent_first = None;
        props.indent_left_chars = None;
        props.indent_first_chars = None;
        if props.style.is_none() || props.style.as_deref() == Some("Normal") {
            props.style = Some("ListParagraph".into());
        }
    })
}

/// `num`: a list id. Anything but a whole number in range is refused, never read as another list.
fn list_id(v: &Value) -> Result<Option<u32>, CmdError> {
    match v.get("num") {
        None => Ok(None),
        Some(n) => n
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| CmdError::Params("`num` must be a non-negative 32-bit integer".into())),
    }
}

fn get(s: &mut Session, v: &Value) -> CmdResult {
    let num = list_id(v)?.or_else(|| caret_list(s)).ok_or_else(|| CmdError::Failed("not in a list".into()))?;
    let levels = levels_of(s, num).ok_or_else(|| CmdError::Params("no such list".into()))?;
    Ok(json!({"num": num, "levels": levels.iter().map(level_json).collect::<Vec<_>>()}))
}

/// Multilevel List › Number Style of This Level: the look of the caret's level, or the whole
/// list's digits, changed in place.
fn level_style(s: &mut Session, v: &Value) -> CmdResult {
    let at = s
        .doc
        .para_at(&s.sel.focus)
        .and_then(|p| p.props.numbering.or_else(|| s.doc.styles.resolve_para(&p.props).numbering))
        .filter(|n| n.num != 0)
        .ok_or_else(|| CmdError::Failed("not in a list".into()))?;
    let levels = levels_of(s, at.num).ok_or_else(|| CmdError::Failed("bad list".into()))?;
    let lv = usize::from(at.level).min(LEVELS - 1);
    let mut given = vec![Value::Null; LEVELS];
    if let Some(style) = p::str(v, "style") {
        let digits = if levels.iter().any(|l| l.format == NumFormat::ThaiNumbers) { NumFormat::ThaiNumbers } else { NumFormat::Decimal };
        let n = lv + 1;
        let (format, text) = match style {
            "joined" => (digits, if lv == 0 { "%1.".into() } else { (1..=n).map(|k| format!("%{k}")).collect::<Vec<_>>().join(".") }),
            "parenThaiLetters" => (NumFormat::ThaiLetters, format!("(%{n})")),
            "parenDecimal" => (digits, format!("(%{n})")),
            "thaiLetterDot" => (NumFormat::ThaiLetters, format!("%{n}.")),
            "thaiLetterParen" => (NumFormat::ThaiLetters, format!("%{n})")),
            "decimalDot" => (digits, format!("%{n}.")),
            _ => return Err(CmdError::Params("unknown style".into())),
        };
        if let Some(g) = given.get_mut(lv) {
            *g = json!({"format": format.ooxml(), "text": text});
        }
    }
    if let Some(d) = p::str(v, "digits") {
        let (from, to) = match d {
            "thai" => (NumFormat::Decimal, NumFormat::ThaiNumbers),
            "arabic" => (NumFormat::ThaiNumbers, NumFormat::Decimal),
            _ => return Err(CmdError::Params("digits must be thai or arabic".into())),
        };
        for (i, l) in levels.iter().enumerate() {
            let Some(g) = given.get_mut(i) else { continue };
            let current = g.get("format").and_then(Value::as_str).map(NumFormat::from_ooxml).unwrap_or(l.format);
            if current == from {
                let text = g.get("text").and_then(Value::as_str).unwrap_or(&l.text).to_string();
                *g = json!({"format": to.ooxml(), "text": text});
            }
        }
    }
    if given.iter().all(Value::is_null) {
        return Err(CmdError::Params("give `style` or `digits`".into()));
    }
    define(s, &json!({"num": at.num, "apply": false, "levels": given}))
}

fn define(s: &mut Session, v: &Value) -> CmdResult {
    let given = v.get("levels").and_then(Value::as_array).ok_or_else(|| CmdError::Params("`levels` (array) is required".into()))?;
    let target = list_id(v)?;
    let base = match target {
        Some(n) => levels_of(s, n).ok_or_else(|| CmdError::Params("no such list".into()))?,
        None => (0..LEVELS).map(default_level).collect(),
    };
    let levels: Vec<Level> = base
        .into_iter()
        .enumerate()
        .map(|(i, l)| match given.get(i) {
            Some(lv) if lv.is_object() => level_from(l, i, lv),
            _ => l,
        })
        .collect();
    let name = p::str(v, "name").map(|n| n.chars().take(64).collect::<String>()).filter(|n| !n.trim().is_empty());
    let num = match target {
        Some(n) => {
            // Change the list in place: every list sharing its definition follows.
            let aid = s.doc.numbering.num(n).map(|x| x.abstract_id).ok_or_else(|| CmdError::Params("no such list".into()))?;
            if let Some(a) = std::sync::Arc::make_mut(&mut s.doc.numbering).abstracts.iter_mut().find(|a| a.id == aid) {
                a.levels = levels.clone();
                if name.is_some() {
                    a.name = name;
                }
            }
            if let Some(x) = std::sync::Arc::make_mut(&mut s.doc.numbering).nums.iter_mut().find(|x| x.id == n) {
                x.level_overrides.clear();
            }
            let sharing: Vec<u32> = s.doc.numbering.nums.iter().filter(|x| x.abstract_id == aid).map(|x| x.id).collect();
            touch_lists(s, &sharing)?;
            n
        }
        None => {
            // A new list counts in Thai digits with AutoFormat on (`file.autoFormat`).
            let mut levels = levels.clone();
            for l in &mut levels {
                l.format = super::format::auto_num_format(s, l.format);
            }
            let aid = s.doc.numbering.next_abstract_id();
            std::sync::Arc::make_mut(&mut s.doc.numbering).abstracts.push(AbstractNum { id: aid, name, levels, ..Default::default() });
            let nid = s.doc.numbering.next_num_id();
            std::sync::Arc::make_mut(&mut s.doc.numbering).nums.push(Num { id: nid, abstract_id: aid, ..Default::default() });
            nid
        }
    };
    // Skipped blank paragraphs that were in a list before this command: only those have numbering to
    // clear. Worked out before the styles are linked below, so a blank paragraph that is numbered
    // only by a style linked in this call is left alone (a direct "no list" would override the link).
    // Once the styles are linked, those the linked styles number in this list are dropped as well.
    let apply = p::bool(v, "apply").unwrap_or(true);
    let (list_paths, blank_paths) = if apply { super::para::list_target_paths(s) } else { Default::default() };
    let blank_paths: Vec<_> = {
        let story = s.sel.ordered().0.story;
        blank_paths
            .into_iter()
            .filter(|path| s.doc.para(story, path).is_some_and(|x| s.doc.styles.resolve_para(&x.props).numbering.is_some_and(|n| n.num != 0)))
            .collect()
    };
    // Levels linked to a paragraph style number every paragraph in that style.
    let mut linked = Vec::new();
    for (i, l) in levels.iter().enumerate() {
        let Some(id) = l.style.as_deref().map(|st| s.doc.styles.find(st).map(|x| x.id.clone()).unwrap_or_else(|| st.to_string())) else { continue };
        if let Some(st) = std::sync::Arc::make_mut(&mut s.doc.styles).get_mut(&id) {
            st.para.numbering = Some(NumRef { num, level: i as u8 });
            st.numbering_from_base = false;
            linked.push(id);
        }
    }
    if !linked.is_empty() {
        linked.append(&mut std::sync::Arc::make_mut(&mut s.doc.styles).follow_base_lists());
        touch_styles(s, &linked)?;
    }
    // A blank paragraph with no numbering of its own that a linked style numbers in this list now
    // follows that style, whether the link is new or was already there: leave it alone.
    let blank_paths: Vec<_> = {
        let story = s.sel.ordered().0.story;
        blank_paths
            .into_iter()
            .filter(|path| {
                s.doc.para(story, path).is_none_or(|x| {
                    x.props.numbering.is_some_and(|n| n.num != 0) || s.doc.styles.resolve_para(&x.props).numbering.is_none_or(|n| n.num != num)
                })
            })
            .collect()
    };
    if apply {
        // The style each level is linked to (its id), by level.
        let level_style: Vec<Option<String>> = levels
            .iter()
            .map(|l| l.style.as_deref().map(|st| s.doc.styles.find(st).map(|x| x.id.clone()).unwrap_or_else(|| st.to_string())))
            .collect();
        // Applying a linked heading style also clears direct font, size, and colour overrides so
        // the paragraph takes the style's look.
        let story = s.sel.ordered().0.story;
        let paths = list_paths;
        let before: Vec<Option<String>> = paths.iter().map(|path| s.doc.para(story, path).and_then(|para| para.props.style.clone())).collect();
        super::para::apply_to_list_targets(s, &paths, &blank_paths, &|pp| {
            // A paragraph in a style linked to one of these levels is numbered by that style.
            if pp.style.as_ref().is_some_and(|style| level_style.iter().flatten().any(|linked| linked == style)) {
                pp.numbering = None;
                return;
            }
            // Paragraphs already in a list keep their level.
            let level = pp.numbering.filter(|n| n.num != 0).map(|n| n.level).unwrap_or(0);
            // A linked style supplies both the heading appearance and its numbering.
            if let Some(style) = level_style.get(level as usize).cloned().flatten() {
                pp.style = Some(style);
                pp.numbering = None;
                pp.indent_left = None;
                pp.indent_first = None;
                pp.indent_left_chars = None;
                pp.indent_first_chars = None;
                return;
            }
            pp.numbering = Some(NumRef { num, level });
            pp.indent_left = None;
            pp.indent_first = None;
            pp.indent_left_chars = None;
            pp.indent_first_chars = None;
            if pp.style.is_none() || pp.style.as_deref() == Some("Normal") {
                pp.style = Some("ListParagraph".into());
            }
        })?;
        for (path, was_style) in paths.iter().zip(before) {
            let para = s.doc.para_mut(story, path)?;
            if para.props.style != was_style
                && para.props.style.as_ref().is_some_and(|style| level_style.iter().flatten().any(|linked| linked == style))
            {
                clear_direct_font(para)?;
            }
        }
    }
    let mut r = sel_result(s)?;
    r["num"] = json!(num);
    Ok(r)
}

/// Clear direct font, size, and colour overrides after applying a linked paragraph style.
fn clear_direct_font(para: &mut doc4me_doc::Paragraph) -> Result<(), CmdError> {
    let len = para.len();
    para.format(0, len, &|c| {
        c.set_font(None);
        c.set_font_cs(None);
        c.set_font_ea(None);
        c.size = None;
        c.size_cs = None;
        c.color = None;
    })?;
    para.mark.set_font(None);
    para.mark.set_font_cs(None);
    para.mark.set_font_ea(None);
    para.mark.size = None;
    para.mark.size_cs = None;
    para.mark.color = None;
    para.touch();
    Ok(())
}

/// Lay out again every paragraph in one of `nums`.
pub(crate) fn touch_lists(s: &mut Session, nums: &[u32]) -> Result<(), CmdError> {
    touch_where(s, &|p| p.props.numbering.is_some_and(|n| nums.contains(&n.num)))
}

/// Lay out again every paragraph in one of `styles`.
pub(crate) fn touch_styles(s: &mut Session, styles: &[String]) -> Result<(), CmdError> {
    touch_where(s, &|p| p.props.style.as_ref().is_some_and(|st| styles.contains(st)))
}

/// Lay out again every paragraph, in every story, that `f` picks.
fn touch_where(s: &mut Session, f: &dyn Fn(&doc4me_doc::Paragraph) -> bool) -> Result<(), CmdError> {
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k))).collect();
    for story in stories {
        for path in s.doc.para_paths(story) {
            if s.doc.para(story, &path).is_some_and(f) {
                s.doc.para_mut(story, &path)?.touch();
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use doc4me_doc::Document;
    use doc4me_layout::Placed;
    use serde_json::json;

    use crate::Session;

    fn labels(s: &mut Session) -> Vec<String> {
        let l = s.layout();
        l.pages
            .iter()
            .flat_map(|p| &p.items)
            .filter_map(|i| if let Placed::Lines { para, l0: 0, .. } = i { para.label.as_ref().map(|lb| lb.text.clone()) } else { None })
            .collect()
    }

    /// #328: a custom three-level list numbers paragraphs 1. / 1.1. / a) and survives a save to
    /// .docx and back with every level setting.
    #[test]
    fn a_defined_multilevel_list_numbers_and_round_trips_through_docx() {
        let mut s = Session::new(Document::new());
        for (i, t) in ["One", "Two", "Three"].iter().enumerate() {
            if i > 0 {
                s.run("text.newParagraph", &json!({})).unwrap();
            }
            s.run("text.insert", &json!({"text": t})).unwrap();
        }
        s.run("select.all", &json!({})).unwrap();
        let levels = json!([
            {"format": "decimal", "text": "%1.", "start": 1, "alignedAt": 0, "indentAt": 18, "follow": "tab", "tabAt": 24, "font": "Arial", "bold": true},
            {"format": "decimal", "text": "%1.%2.", "alignedAt": 18, "indentAt": 45, "follow": "space", "restartAfter": 1},
            {"format": "lowerLetter", "text": "%3)", "start": 1, "align": "right", "alignedAt": 54, "indentAt": 72, "follow": "nothing", "restartAfter": 0, "style": "Heading3"},
        ]);
        let r = s.run("list.define", &json!({"levels": levels, "name": "Spec"})).unwrap();
        let num = r["num"].as_u64().unwrap() as u32;
        // Second and third paragraphs one and two levels down.
        let paths = s.doc.para_paths(doc4me_doc::StoryRef::Body);
        for (k, lvl) in [(1usize, 1u8), (2, 2)] {
            let p = s.doc.para_mut(doc4me_doc::StoryRef::Body, &paths[k]).unwrap();
            p.props.numbering = Some(doc4me_doc::props::NumRef { num, level: lvl });
            p.touch();
        }
        s.relayout();
        assert_eq!(labels(&mut s), ["1.", "1.1.", "a)"]);

        let back = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
        let mut b = Session::new(back);
        assert_eq!(labels(&mut b), ["1.", "1.1.", "a)"]);
        let got = b.run("list.get", &json!({"num": num})).unwrap();
        let want = s.run("list.get", &json!({"num": num})).unwrap();
        assert_eq!(got["levels"], want["levels"], "every level setting round-trips");
        let l = &got["levels"];
        assert_eq!((l[0]["tabAt"].as_f64(), l[0]["font"].as_str(), l[0]["bold"].as_bool()), (Some(24.0), Some("Arial"), Some(true)));
        assert_eq!((l[1]["follow"].as_str(), l[1]["alignedAt"].as_f64(), l[1]["indentAt"].as_f64()), (Some("space"), Some(18.0), Some(45.0)));
        assert_eq!((l[2]["restartAfter"].as_u64(), l[2]["align"].as_str(), l[2]["style"].as_str()), (Some(0), Some("right"), Some("Heading3")));
        assert_eq!(l[2]["follow"], "nothing");
        // Programmatic calls without levels are an error, not a dialog.
        assert!(s.run("list.define", &json!({})).is_err());
    }
}
