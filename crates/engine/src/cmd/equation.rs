//! Equations: insert (empty, from the gallery, linear format or LaTeX), edit in place (type,
//! structures, symbols, caret movement, delete, build-up), convert between built-up and linear
//! form, inline/display, justification and equation numbers.

use doc4me_doc::math::{Arg, MNode, Math, MathJc, parse_linear, to_linear};
use doc4me_doc::math_edit::{self as me, MathPos, TypeStyle};
use doc4me_doc::math_latex::{parse_latex, to_latex};
use doc4me_doc::para::OBJ;
use doc4me_doc::{InlineObject, Pos};
use serde_json::{Value, json};

use super::{delete_selection, sel_result, split_para};
use crate::{CmdError, CmdResult, CommandSpec, MathEdit, Selection, Session, p};

fn editing(s: &Session) -> Option<&'static str> {
    if s.math.is_none() { Some("not editing an equation") } else { None }
}

fn near_equation(s: &Session) -> Option<&'static str> {
    if s.math.is_some() || equation_at_caret(s).is_some() { None } else { Some("no equation at the caret") }
}

/// Builds the equation command table: insert, edit and exit, typing, structures, symbols, caret
/// movement, deletion (including bounded surrounding deletion), enter, conversion, input format,
/// normal text, display, justification, numbering, set and get, gallery and structure actions.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        // Handwritten math (`crate::ink_math`): from the Ink Equation dialog's strokes, or the
        // linear text the dialog shows (and the user may have corrected).
        CommandSpec::new("insert.inkEquation", "Ink Equation", "Insert › Symbols › Equation", ink_equation)
            .params(r#"{"strokes"?: [[[x, y], …], …] (handwriting, y down), "linear"?: string (UnicodeMath, e.g. the dialog's corrected text)} → {"linear"}; neither shows Ink Equation"#),
        CommandSpec::new("draw.inkToMath", "Ink to Math", "Draw › Convert", ink_to_math)
            .when(|s| if crate::cmd::draw::lasso_selection(s).is_some() { None } else { Some("select handwritten math with the Lasso first") }),
        CommandSpec::new("insert.equation", "Equation", "Insert › Symbols", insert)
            .key("Alt+=")
            .params(r#"{"linear"?: string, "latex"?: string, "builtin"?: "pythagoras|area|quadratic|binomial|expansion|euler|derivative|taylor|gaussian|fourier|trig1|trig2|normal|bayes", "display"?: bool, "edit"?: bool (default true)}"#),
        CommandSpec::new("equation.edit", "Edit Equation", "Equation", edit)
            .pure()
            .when(near_equation)
            .params(r#"{"pos"?: {"path": [[node, child]…], "off": n}}"#),
        CommandSpec::new("equation.exit", "Leave Equation", "Equation", exit).pure().when(editing).params(r#"{"before"?: bool}"#),
        CommandSpec::new("equation.type", "Type in Equation", "Equation", type_text).when(editing).params(r#"{"text": string}"#),
        CommandSpec::new("equation.insertStructure", "Insert Structure", "Equation › Structures", insert_structure)
            .params(r#"{"id"?: string (see equation.gallery), "linear"?: string, "latex"?: string}"#),
        CommandSpec::new("equation.insertSymbol", "Insert Symbol", "Equation › Symbols", insert_symbol).params(r#"{"char": string}"#),
        CommandSpec::new("equation.move", "Move in Equation", "Equation", move_caret)
            .pure()
            .when(editing)
            .params(r#"{"dir": "left|right|up|down|home|end|next|prev"}"#),
        CommandSpec::new("equation.backspace", "Delete Back in Equation", "Equation", |s, _| delete(s, true)).when(editing),
        CommandSpec::new("equation.delete", "Delete in Equation", "Equation", |s, _| delete(s, false)).when(editing),
        CommandSpec::new("equation.deleteSurrounding", "Delete Around Caret in Equation", "Equation", delete_surrounding)
            .when(editing)
            .params(r#"{"before": n, "after": n}"#),
        CommandSpec::new("equation.enter", "Enter in Equation", "Equation", enter).when(editing),
        CommandSpec::new("equation.convert", "Convert", "Equation › Conversions", convert)
            .when(near_equation_or_all)
            .params(r#"{"to": "professional|linear", "all"?: bool}"#),
        CommandSpec::new("equation.inputFormat", "Input Format", "Equation › Conversions", |s, v| {
            if let Some(f) = p::str(v, "format") {
                s.math_latex = f.eq_ignore_ascii_case("latex");
            }
            Ok(json!({"format": if s.math_latex { "latex" } else { "unicode" }}))
        })
        .pure()
        .params(r#"{"format": "unicode|latex"}"#),
        CommandSpec::new("equation.normalText", "Normal Text", "Equation › Tools", |s, v| {
            s.math_normal_text = p::bool(v, "value").unwrap_or(!s.math_normal_text);
            Ok(json!({"normalText": s.math_normal_text}))
        })
        .pure()
        .params(r#"{"value"?: bool}"#),
        CommandSpec::new("equation.display", "Change to Display", "Equation", set_display).when(near_equation).params(r#"{"value"?: bool}"#),
        CommandSpec::new("equation.justify", "Justification", "Equation", justify)
            .when(near_equation)
            .params(r#"{"jc": "centerGroup|center|left|right"}"#),
        CommandSpec::new("equation.number", "Equation Number", "Equation", number).when(near_equation).params(r#"{"value"?: bool}"#),
        CommandSpec::new("equation.set", "Set Equation", "Equation", set).when(near_equation).params(r#"{"linear"?: string, "latex"?: string}"#),
        CommandSpec::new("equation.get", "Equation Info", "Equation", get).pure().when(near_equation),
        CommandSpec::new("equation.gallery", "Equation Gallery", "Equation › Structures", gallery).pure(),
        CommandSpec::new("equation.structureActions", "Structure Actions", "Equation", structure_actions).pure().when(editing),
        CommandSpec::new("equation.structure", "Change Structure", "Equation", structure)
            .when(editing)
            .params(r#"{"action": string (see equation.structureActions), "level"?: n}"#),
        CommandSpec::new("equation.functions", "Recognized Functions", "Equation › Tools › Equation Options", functions)
            .params(r#"{"add"?: name (letters A–Z, up to 24), "remove"?: name, "reset"?: true} → {"functions": [name]}: the names an equation sets upright as functions when it builds up (sin, log…)"#)
            .pure(),
    ]
}

/// Most names the Recognized Functions list keeps.
const MAX_FUNCTIONS: usize = 300;
/// Longest function name, in letters.
const MAX_FUNCTION_LEN: usize = 24;
/// Most characters one typing command takes.
const MAX_TYPE_CHARS: usize = 10_000;
/// Most equation units one delete-around-caret command can remove on either side.
const MAX_DELETE_SURROUNDING: usize = 10_000;

/// Equation Options › Recognized Functions: add, remove or restore the names (kept with the
/// user's preferences, like Word keeps them with Math AutoCorrect).
fn functions(s: &mut Session, v: &Value) -> CmdResult {
    let defaults = || doc4me_doc::math_linear::FUNCTION_NAMES.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    if p::bool(v, "reset") == Some(true) {
        s.prefs.math_functions = None;
    }
    let mut names = s.prefs.math_functions.clone().unwrap_or_else(defaults);
    if let Some(name) = p::str(v, "add").map(str::trim) {
        // The linear format reads a function name as a run of letters A–Z.
        if name.is_empty() || name.len() > MAX_FUNCTION_LEN || !name.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(CmdError::Params(format!("a function name is 1–{MAX_FUNCTION_LEN} letters A–Z")));
        }
        if !names.iter().any(|n| n == name) {
            if names.len() >= MAX_FUNCTIONS {
                return Err(CmdError::Params(format!("at most {MAX_FUNCTIONS} function names")));
            }
            names.push(name.to_string());
        }
    }
    if let Some(name) = p::str(v, "remove") {
        names.retain(|n| n != name.trim());
    }
    names.sort_by_key(|n| (n.to_lowercase(), n.clone()));
    let mut builtin = defaults();
    builtin.sort_by_key(|n| (n.to_lowercase(), n.clone()));
    if v.get("add").is_some() || v.get("remove").is_some() {
        s.prefs.math_functions = (names != builtin).then(|| names.clone());
    }
    Ok(json!({"functions": names}))
}

fn near_equation_or_all(_: &Session) -> Option<&'static str> {
    None
}

/// The equation the caret is at: on its U+FFFC or just after it (or the one being edited).
fn equation_at_caret(s: &Session) -> Option<Pos> {
    if let Some(m) = &s.math {
        return Some(m.at.clone());
    }
    let f = &s.sel.focus;
    let para = s.doc.para_at(f)?;
    let is_eq = |off: usize| matches!(para.object_at(off), Some(InlineObject::Equation { .. }));
    if is_eq(f.off) {
        return Some(f.clone());
    }
    let before = f.off.checked_sub(OBJ.len_utf8())?;
    if is_eq(before) {
        return Some(Pos { off: before, ..f.clone() });
    }
    // A selection holding exactly one equation.
    let (a, b) = s.sel.ordered();
    if a.path == b.path && b.off == a.off + OBJ.len_utf8() && is_eq(a.off) {
        return Some(a);
    }
    None
}

/// A conservative nesting budget shared by the math readers. Ordinary structures cost one;
/// matrices and lists of arguments cost two because their native JSON has extra arrays.
/// Empty and hidden arguments count as well: filling a slot must remain safe afterwards.
fn nesting_cost(nodes: &[MNode]) -> usize {
    let mut deepest = 1;
    let mut todo = vec![(nodes, 1_usize)];
    while let Some((nodes, depth)) = todo.pop() {
        deepest = deepest.max(depth);
        for node in nodes {
            match node {
                MNode::Matrix { rows, .. } => todo.extend(rows.iter().flatten().map(|a| (a.as_slice(), depth.saturating_add(2)))),
                MNode::Delim { elems, .. } | MNode::EqArr { rows: elems } => {
                    todo.extend(elems.iter().map(|a| (a.as_slice(), depth.saturating_add(2))));
                }
                _ => {
                    for i in 0..me::child_count(node) {
                        if let Some(a) = me::child(node, i) {
                            todo.push((a.as_slice(), depth.saturating_add(1)));
                        }
                    }
                }
            }
        }
    }
    deepest
}

/// Nested containers serde_json reads in native JSON (its recursion limit is 128).
const NATIVE_JSON_DEPTH: usize = 127;
/// Native JSON containers around an equation's nodes in a secondary story (a body paragraph
/// takes two fewer).
const NATIVE_EQUATION_FRAME: usize = 8;
/// Native JSON containers each enclosing table adds (table, rows, row, cells, cell, blocks).
const NATIVE_TABLE_COST: usize = 6;

fn check_nesting(before: &[MNode], after: &[MNode], at: &Pos) -> Result<(), CmdError> {
    // DOCX's math reader spends two levels per fraction, which bounds equations outside
    // tables. Native JSON spends two containers per nesting level; enclosing tables take
    // their own containers from the same reader limit, so only deep tables lower the bound.
    let tables = at.path.depth().saturating_mul(NATIVE_TABLE_COST);
    let native = NATIVE_JSON_DEPTH.saturating_sub(NATIVE_EQUATION_FRAME).saturating_sub(tables) / 2;
    let limit = (doc4me_doc::math::MAX_DEPTH / 2).min(native);
    let depth = nesting_cost(after);
    if depth > limit && depth >= nesting_cost(before) {
        return Err(CmdError::Params("equation nesting limit exceeded".into()));
    }
    // Existing deeper trees may be reduced; import limits remain unchanged.
    Ok(())
}

/// Run `f` on the equation at `at`; keeps its linear text in step and drops the source OMML
/// (it no longer matches).
///
/// The logical before-state is captured *after* lazy `nodes` materialization: an imported
/// equation that only gets normalized is a state change, never an IME content change.
fn with_eq<R>(s: &mut Session, at: &Pos, f: impl FnOnce(&mut Math, &mut bool) -> R) -> Result<R, CmdError> {
    edit_eq(s, at, false, f)
}

/// [`with_eq`]; `restyle`: `f` only changes the runs' properties, never the tree's shape, so an
/// equation already deeper than the nesting limit may take it (the limit still holds for one
/// first built from its linear text).
fn edit_eq<R>(s: &mut Session, at: &Pos, restyle: bool, f: impl FnOnce(&mut Math, &mut bool) -> R) -> Result<R, CmdError> {
    let para = s.doc.para_mut(at.story, &at.path)?;
    let Some(InlineObject::Equation { linear, display, math }) = para.object_at_mut(at.off) else {
        return Err(CmdError::Failed("no equation there".into()));
    };
    // Work on a candidate: even pure navigation can trigger build-up, and pure commands
    // have no document rollback snapshot in Session::run.
    let mut candidate = Math { nodes: math.nodes.clone(), omml: String::new(), jc: math.jc, linear: math.linear };
    let mut next_display = *display;
    let normalized = candidate.nodes.is_empty() && !linear.is_empty() && !candidate.linear;
    if normalized {
        candidate.nodes = parse_linear(linear);
    }
    let materialized = normalized.then(|| candidate.nodes.clone());
    let nodes_before = materialized.as_ref().unwrap_or(&math.nodes);
    let r = f(&mut candidate, &mut next_display);
    // Materializing cached linear text alone deepens nothing: check only a changed tree.
    if candidate.nodes != *nodes_before && !(restyle && !normalized) {
        check_nesting(nodes_before, &candidate.nodes, at)?;
    }
    let new_linear = if candidate.linear { plain(&candidate.nodes) } else { to_linear(&candidate.nodes) };
    *linear = new_linear;
    candidate.omml.clear();
    *math = candidate;
    *display = next_display;
    para.touch();
    Ok(r)
}

/// All the text of an equation's runs (its linear form while shown linear).
fn plain(nodes: &[MNode]) -> String {
    let mut s = String::new();
    for n in nodes {
        if let MNode::Run(r) = n {
            s.push_str(&r.text);
        }
    }
    s
}

fn result(s: &Session) -> CmdResult {
    let Some(m) = &s.math else { return sel_result(s) };
    let info = s.doc.para_at(&m.at).and_then(|p| match p.object_at(m.at.off) {
        Some(InlineObject::Equation { linear, display, .. }) => Some((linear.clone(), *display)),
        _ => None,
    });
    let (linear, display) = info.unwrap_or_default();
    Ok(json!({"editing": true, "linear": linear, "display": display, "pos": serde_json::to_value(&m.pos).unwrap_or(Value::Null)}))
}

/// Nodes from `linear`, `latex` or a gallery `id` / `builtin` parameter.
fn nodes_from(v: &Value) -> Option<Arg> {
    if let Some(id) = p::str(v, "id") {
        return crate::math_gallery::template(id).map(|t| t.nodes());
    }
    if let Some(b) = p::str(v, "builtin") {
        return crate::math_gallery::BUILT_INS.iter().find(|(id, _, _)| *id == b).map(|(_, _, lin)| parse_linear(lin));
    }
    if let Some(l) = p::str(v, "latex") {
        return Some(parse_latex(l));
    }
    p::str(v, "linear").map(parse_linear)
}

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let selected = if s.sel.is_collapsed() { String::new() } else { s.selected_text() };
    let nodes = match nodes_from(v) {
        Some(n) => n,
        None if p::str(v, "id").is_some() || p::str(v, "builtin").is_some() => return Err(CmdError::Params("unknown equation".into())),
        // Selected text becomes the equation (Word converts it).
        None => parse_linear(selected.trim()),
    };
    insert_nodes_as_equation(s, nodes, v)
}

fn ink_equation(s: &mut Session, v: &Value) -> CmdResult {
    let linear = if let Some(l) = p::str(v, "linear") {
        l.trim().chars().take(4000).collect::<String>()
    } else if let Some(strokes) = v.get("strokes") {
        crate::ink_math::recognize(&strokes_from(strokes)?).map_err(CmdError::Failed)?
    } else {
        s.push_ui_request(json!({"open": "inkEquation"}));
        return sel_result(s);
    };
    if linear.is_empty() {
        return Err(CmdError::Params("there is no equation to insert".into()));
    }
    let mut r = insert_nodes_as_equation(s, parse_linear(&linear), &json!({"edit": false}))?;
    r["linear"] = json!(linear);
    Ok(r)
}

/// Strokes in JSON: a list of lists of `[x, y]`, capped.
fn strokes_from(v: &Value) -> Result<Vec<crate::ink_math::Stroke>, CmdError> {
    let list = v.as_array().ok_or_else(|| CmdError::Params("`strokes` is a list of strokes, each a list of [x, y]".into()))?;
    Ok(list
        .iter()
        .take(crate::ink_math::MAX_STROKES)
        .map(|s| {
            s.as_array().into_iter().flatten().take(20_000).filter_map(|p| Some([p.get(0)?.as_f64()? as f32, p.get(1)?.as_f64()? as f32])).collect()
        })
        .collect())
}

/// Draw › Convert › Ink to Math: the lasso-selected pen strokes, recognised, become an equation
/// where the first of them was anchored; the strokes go (one undo step).
fn ink_to_math(s: &mut Session, _: &Value) -> CmdResult {
    let sel =
        crate::cmd::draw::lasso_selection(s).cloned().ok_or_else(|| CmdError::Disabled("select handwritten math with the Lasso first".into()))?;
    let layout = s.layout();
    let mut strokes = Vec::new();
    let mut items = Vec::new();
    for pos in &sel.items {
        let Some(InlineObject::Shape { w, h, freeform: Some(f), .. }) = s.doc.para_at(pos).and_then(|p| p.object_at(pos.off)) else { continue };
        if f.ink.is_none() {
            continue;
        }
        let Some(hit) = layout.object(pos, sel.page) else { continue };
        let r = hit.rect;
        for (pts, _) in f.placed(r.x, r.y, *w, *h) {
            strokes.push(pts);
        }
        items.push(pos.clone());
    }
    if strokes.is_empty() {
        return Err(CmdError::Failed("the selection has no handwriting".into()));
    }
    let linear = crate::ink_math::recognize(&strokes).map_err(CmdError::Failed)?;
    items.sort();
    items.dedup();
    for pos in items.iter().rev() {
        crate::cmd::draw::delete_object(s, pos)?;
    }
    s.view.draw.lasso = None;
    let Some(at) = items.first().cloned() else { return Err(CmdError::Failed("the selection has no handwriting".into())) };
    s.sel = Selection::caret(at);
    let mut r = insert_nodes_as_equation(s, parse_linear(&linear), &json!({"edit": false}))?;
    r["linear"] = json!(linear);
    Ok(r)
}

/// Clears any editing session, deletes the selection, creates an equation object (display on an
/// empty line unless the request overrides it), optionally opens editing at the first
/// placeholder, and reports a content change.
fn insert_nodes_as_equation(s: &mut Session, nodes: Arg, v: &Value) -> CmdResult {
    s.math = None;
    let mut props = s.typing_props();
    let at = delete_selection(s)?;
    check_nesting(&[], &nodes, &at)?;
    // On an empty line it's a display equation, in text an inline one.
    let empty_line = s.doc.para_at(&at).is_none_or(|p| p.text.trim().is_empty());
    let display = p::bool(v, "display").unwrap_or(empty_line);
    let linear = to_linear(&nodes);
    let caret = match me::next_placeholder(&nodes, &MathPos::default(), false) {
        Some(p) if !nodes.is_empty() => p,
        _ => MathPos::new(Vec::new(), me::units(&nodes)),
    };
    let obj = InlineObject::Equation { linear, display, math: Math { nodes, ..Default::default() } };
    super::mark_inline_insertion(s, &mut props);
    let end = s.doc.insert_object(&at, obj, &props)?;
    if p::bool(v, "edit").unwrap_or(true) {
        s.sel = Selection::caret(at.clone());
        s.math = Some(MathEdit { at, pos: caret, bold: None });
    } else {
        s.sel = Selection::caret(end);
    }
    // Creating an equation inserts visible content, even when its tree is initially empty.
    result(s)
}

/// Starts editing the equation at the caret, materializing lazy nodes and clamping the requested
/// position, and returns the equation and caret.
fn edit(s: &mut Session, v: &Value) -> CmdResult {
    edit_at(s, v.get("pos").and_then(|p| serde_json::from_value::<MathPos>(p.clone()).ok()))
}

/// [`edit`] at `pos` in the equation, or at its end without one.
pub(super) fn edit_at(s: &mut Session, pos: Option<MathPos>) -> CmdResult {
    let at = equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    let nodes = match s.doc.para_at(&at).and_then(|p| p.object_at(at.off)) {
        Some(InlineObject::Equation { math, linear, .. }) => {
            if math.nodes.is_empty() && !math.linear {
                parse_linear(linear)
            } else {
                math.nodes.clone()
            }
        }
        _ => return Err(CmdError::Failed("no equation there".into())),
    };
    let pos = pos.unwrap_or_else(|| MathPos::new(Vec::new(), me::units(&nodes)));
    s.sel = Selection::caret(at.clone());
    s.math = Some(MathEdit { pos: me::clamp(&nodes, &pos), at, bold: None });
    result(s)
}

fn exit(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(m) = s.math.take() {
        let before = p::bool(v, "before").unwrap_or(false);
        let off = if before { m.at.off } else { m.at.off + OBJ.len_utf8() };
        s.sel = Selection::caret(Pos { off, ..m.at });
    }
    sel_result(s)
}

fn current(s: &Session) -> Result<MathEdit, CmdError> {
    s.math.clone().ok_or_else(|| CmdError::Disabled("not editing an equation".into()))
}

/// Caps typing at `MAX_TYPE_CHARS`; empty text is a classified no-op. Linear form
/// inserts literal runs, while built-up form applies AutoCorrect and build-up before spaces and
/// relational characters.
fn type_text(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::line_feeds(p::req_str(v, "text")?);
    let m = current(s)?;
    if text.is_empty() {
        // No normalization, no linear-cache rewrite, no revision: an empty commit is a no-op.
        return result(s);
    }
    let latex = s.math_latex;
    let style = TypeStyle { nor: s.math_normal_text, bold: m.bold };
    let mut pos = m.pos.clone();
    with_eq(s, &m.at, |math, _| {
        if math.linear {
            // Linear form is plain text: no build-up.
            let text: String = text.chars().take(MAX_TYPE_CHARS).collect();
            pos = me::insert_text(&mut math.nodes, &pos, &text, TypeStyle { bold: style.bold, ..TypeStyle::default() });
            set_literal(&mut math.nodes);
            return;
        }
        for c in text.chars().take(MAX_TYPE_CHARS) {
            let rel = matches!(doc4me_doc::math::math_class(c), doc4me_doc::math::MClass::Rel);
            if !style.nor && (c == ' ' || c == '\t' || rel) {
                let mut changed = false;
                if let Some(p) = me::autocorrect(&mut math.nodes, &pos) {
                    pos = p;
                    changed = true;
                }
                // As in Word, a Space that finishes a `\name` only replaces it. `\int` + Space leaves
                // ∫ waiting for its limits: `_a^b` and then Space, or Space alone, builds the
                // operator. `\sqrt` + Space gives √ to type the radicand after, not an empty
                // radical.
                let waits = changed && c == ' ';
                // Only an operator this build-up makes takes the caret: one already there (from
                // the gallery, say) keeps it after it.
                let built_before = me::nary_node_before(&math.nodes, &pos);
                if !waits && let Some(p) = me::build_up(&mut math.nodes, &pos, latex) {
                    pos = if built_before { p } else { me::into_empty_operand(&math.nodes, &p) };
                    changed = true;
                }
                if c == ' ' && changed {
                    continue;
                }
            } else if !style.nor && !latex && !c.is_alphanumeric() {
                // Word corrects `\name` on any character that can't continue it (`\int_`,
                // `\alpha+`), keeps that character and builds nothing up yet. LaTeX input keeps
                // its commands (`\sqrt{`). The `\` of a next name finishes the one before
                // (`\alpha\beta`, #4255).
                if let Some(p) = me::autocorrect(&mut math.nodes, &pos) {
                    pos = p;
                }
            }
            pos = me::insert_text(&mut math.nodes, &pos, &c.to_string(), style);
        }
    })?;
    if let Some(m) = s.math.as_mut() {
        m.pos = pos;
    }
    result(s)
}
/// Runs of a linear-form equation are literal text.
fn set_literal(nodes: &mut Arg) {
    for n in nodes.iter_mut() {
        if let MNode::Run(r) = n {
            r.lit = true;
        }
    }
}

/// Inserts a gallery, linear or LaTeX structure: a new equation when none is being edited,
/// literal text in linear form, or nodes at the caret in built-up form.
fn insert_structure(s: &mut Session, v: &Value) -> CmdResult {
    let nodes = nodes_from(v).ok_or_else(|| CmdError::Params("give an id, linear or latex".into()))?;
    let Some(m) = s.math.clone() else {
        // Outside an equation: a new equation holding the structure.
        return insert_nodes_as_equation(s, nodes, &json!({}));
    };
    let mut pos = m.pos.clone();
    with_eq(s, &m.at, |math, _| {
        if math.linear {
            pos = me::insert_text(&mut math.nodes, &pos, &to_linear(&nodes), TypeStyle::default());
            set_literal(&mut math.nodes);
        } else {
            pos = me::insert_nodes(&mut math.nodes, &pos, nodes);
        }
    })?;
    if let Some(m) = s.math.as_mut() {
        m.pos = pos;
    }
    result(s)
}

/// Rejects an empty character; outside editing creates an equation, otherwise inserts the
/// character at the math caret, marked literal in linear form.
pub(super) fn insert_symbol(s: &mut Session, v: &Value) -> CmdResult {
    let c = p::req_str(v, "char")?.to_string();
    if c.is_empty() {
        return Err(CmdError::Params("empty char".into()));
    }
    let Some(m) = s.math.clone() else {
        return insert_nodes_as_equation(s, parse_linear(&c), &json!({}));
    };
    let mut pos = m.pos.clone();
    let style = TypeStyle { nor: s.math_normal_text, bold: m.bold };
    with_eq(s, &m.at, |math, _| {
        pos = me::insert_text(&mut math.nodes, &pos, &c, style);
        if math.linear {
            set_literal(&mut math.nodes);
        }
    })?;
    if let Some(m) = s.math.as_mut() {
        m.pos = pos;
    }
    result(s)
}

/// Bold in the equation being edited, with nothing selected in it: what is typed next at the
/// caret is bold or not, as in Word. Without `value` it turns bold off when the bold waiting at
/// the caret, or else the run before the caret, is bold.
pub(super) fn bold_at_caret(s: &mut Session, v: &Value) -> CmdResult {
    let m = current(s)?;
    let on = match p::bool(v, "value") {
        Some(b) => b,
        None => !bold_shown(s, &m),
    };
    if let Some(m) = s.math.as_mut() {
        m.bold = Some(on);
    }
    result(s)
}

/// Whether what is typed next at the math caret is bold: the bold waiting there, or else that
/// of the run the typing continues. Bold's button shows it.
pub(crate) fn bold_shown(s: &Session, m: &MathEdit) -> bool {
    let style = TypeStyle { nor: s.math_normal_text, bold: m.bold };
    nodes_of(s, &m.at).map_or(m.bold == Some(true), |n| me::typing_bold(&n, &m.pos, style))
}

/// Make every equation the selection holds bold or not, all its runs, as Word does when a
/// selection with equations in it is made bold.
pub(super) fn bold_selected_equations(s: &mut Session, on: bool) -> Result<(), CmdError> {
    let mut at = Vec::new();
    for (a, b) in s.selected_pieces().into_iter().filter(|(a, b)| a != b) {
        for path in s.doc.paths_between(&a, &b) {
            let Some(para) = s.doc.para_at(&Pos { story: a.story, path: path.clone(), off: 0 }) else { continue };
            let from = if path == a.path { a.off } else { 0 };
            let to = if path == b.path { b.off } else { para.text.len() };
            for (off, _) in para.text.match_indices(OBJ).filter(|(off, _)| (from..to).contains(off)) {
                if matches!(para.object_at(off), Some(InlineObject::Equation { .. })) {
                    at.push(Pos { story: a.story, path: path.clone(), off });
                }
            }
        }
    }
    for pos in at {
        edit_eq(s, &pos, true, |math, _| me::set_bold_all(&mut math.nodes, on))?;
    }
    Ok(())
}

fn nodes_of(s: &Session, at: &Pos) -> Option<Arg> {
    match s.doc.para_at(at)?.object_at(at.off)? {
        InlineObject::Equation { math, linear, .. } => {
            Some(if math.nodes.is_empty() && !math.linear { parse_linear(linear) } else { math.nodes.clone() })
        }
        _ => None,
    }
}

/// Validates the direction, commits an AutoCorrect or build-up triggered by leaving a slot as one
/// undoable edit, moves or clamps the math caret, and exits past either end.
fn move_caret(s: &mut Session, v: &Value) -> CmdResult {
    let m = current(s)?;
    let dir = p::str(v, "dir").unwrap_or("right");
    if !matches!(dir, "left" | "right" | "up" | "down" | "home" | "end" | "next" | "prev") {
        return Err(CmdError::Params(format!("unknown direction {dir}")));
    }
    // Leaving a slot finishes what was typed there (AutoCorrect names, build-up). That is worked
    // out on a local copy: plain navigation must leave the equation (and its source OMML)
    // untouched, and a real change is a document edit — undoable and marking the document dirty
    //. Any failure happens before the single commit, so no rollback is needed.
    let shown_linear = matches!(
        s.doc.para_at(&m.at).and_then(|p| p.object_at(m.at.off)),
        Some(InlineObject::Equation { math, .. }) if math.linear
    );
    let mut nodes = nodes_of(s, &m.at).ok_or_else(|| CmdError::Failed("no equation there".into()))?;
    let mut pos = m.pos.clone();
    let mut built = false;
    if !s.math_normal_text && !shown_linear {
        let latex = s.math_latex;
        let before = nodes.clone();
        let mut candidate = nodes.clone();
        let mut candidate_pos = pos.clone();
        let mut changed = false;
        if let Some(p) = me::autocorrect(&mut candidate, &candidate_pos) {
            candidate_pos = p;
            changed = true;
        }
        if let Some(p) = me::build_up(&mut candidate, &candidate_pos, latex) {
            candidate_pos = p;
            changed = true;
        }
        pos = candidate_pos;
        if changed && candidate != before {
            check_nesting(&before, &candidate, &m.at)?;
            // `equation.move` is a pure command, so record the edit here.
            s.checkpoint("Build Up");
            with_eq(s, &m.at, |math, _| math.nodes = candidate.clone())?;
            // `equation.move` is pure for ordinary navigation, so `Session::run` does not touch
            // the document for us. A build-up is a real edit: mark it dirty and refresh layout.
            s.touch();
            nodes = candidate;
            built = true;
        }
    }
    let next = match dir {
        "left" => me::move_left(&nodes, &pos),
        "right" => me::move_right(&nodes, &pos),
        "up" => Some(me::move_vertical(&nodes, &pos, true).unwrap_or(pos.clone())),
        "down" => Some(me::move_vertical(&nodes, &pos, false).unwrap_or(pos.clone())),
        "home" => Some(me::home_end(&nodes, &pos, false)),
        "end" => Some(me::home_end(&nodes, &pos, true)),
        "next" | "prev" => Some(me::next_placeholder(&nodes, &pos, dir == "prev").unwrap_or(pos.clone())),
        other => return Err(CmdError::Params(format!("unknown direction {other}"))),
    };
    match next {
        Some(p) => {
            // Bold waiting at the caret lasts until the caret moves (a move with nowhere to go,
            // Up on one line, keeps it).
            if let Some(m) = s.math.as_mut() {
                if p != pos || built {
                    m.bold = None;
                }
                m.pos = p;
            }
            result(s)
        }
        // Past either end: the caret leaves the equation.
        None => exit(s, &json!({"before": dir == "left"})),
    }
}
/// With the caret in an empty equation, removes the whole equation as a content change;
/// otherwise deletes backward or forward, updates the caret and records the effect.
fn delete(s: &mut Session, back: bool) -> CmdResult {
    let m = current(s)?;
    let nodes = nodes_of(s, &m.at).ok_or_else(|| CmdError::Failed("no equation there".into()))?;
    // An empty equation goes away entirely: removing the object is a content change.
    if nodes.is_empty() {
        s.math = None;
        s.sel = Selection { anchor: m.at.clone(), focus: Pos { off: m.at.off + OBJ.len_utf8(), ..m.at.clone() } };
        let at = delete_selection(s)?;
        s.sel = Selection::caret(at);
        return sel_result(s);
    }
    let mut pos = m.pos.clone();
    with_eq(s, &m.at, |math, _| {
        pos = if back { me::delete_back(&mut math.nodes, &pos) } else { me::delete_forward(&mut math.nodes, &pos) };
    })?;
    if let Some(m) = s.math.as_mut() {
        m.pos = pos;
    }
    result(s)
}

/// Delete a bounded number of equation units on each side of the caret in one transaction.
///
/// The requested steps are simulated on a local tree and caret. Any step that cannot make
/// progress refuses the whole request before the document is touched; the commit (if any) is a
/// single command and a single undo step.
fn delete_surrounding(s: &mut Session, v: &Value) -> CmdResult {
    let m = current(s)?;
    let before = p::u64(v, "before").and_then(|n| usize::try_from(n).ok()).unwrap_or(usize::MAX);
    let after = p::u64(v, "after").and_then(|n| usize::try_from(n).ok()).unwrap_or(usize::MAX);
    if before.saturating_add(after) == 0 {
        return Err(CmdError::Params("nothing to delete".into()));
    }
    if before > MAX_DELETE_SURROUNDING || after > MAX_DELETE_SURROUNDING {
        return Err(CmdError::Params(format!("at most {} units on each side", MAX_DELETE_SURROUNDING)));
    }
    let mut nodes = nodes_of(s, &m.at).ok_or_else(|| CmdError::Failed("no equation there".into()))?;
    let mut pos = m.pos.clone();
    for _ in 0..before {
        let prev_nodes = nodes.clone();
        let prev_pos = pos.clone();
        pos = me::delete_back(&mut nodes, &pos);
        if nodes == prev_nodes {
            // Walking into the next argument is not a deletion. A requested unit that only
            // moves the caret must refuse the whole request, or a later step can apply against
            // a tree the platform's surrounding snapshot did not describe.
            return Err(CmdError::Failed(if pos == prev_pos {
                "the equation cannot delete that many units".into()
            } else {
                "the equation delete made no progress".into()
            }));
        }
    }
    for _ in 0..after {
        let prev_nodes = nodes.clone();
        let prev_pos = pos.clone();
        pos = me::delete_forward(&mut nodes, &pos);
        if nodes == prev_nodes {
            return Err(CmdError::Failed(if pos == prev_pos {
                "the equation cannot delete that many units".into()
            } else {
                "the equation delete made no progress".into()
            }));
        }
    }
    with_eq(s, &m.at, |math, _| math.nodes = nodes)?;
    if let Some(m) = s.math.as_mut() {
        m.pos = pos;
    }
    Ok(json!({"before": before, "after": after, "changed": true}))
}
/// In built-up form runs AutoCorrect, build-up and equation numbering; when nothing changes,
/// leaves the equation and splits a new paragraph.
fn enter(s: &mut Session, _: &Value) -> CmdResult {
    let m = current(s)?;
    let latex = s.math_latex;
    let mut pos = m.pos.clone();
    let mut changed = false;
    with_eq(s, &m.at, |math, _| {
        if math.linear {
            return;
        }
        if let Some(p) = me::autocorrect(&mut math.nodes, &pos) {
            pos = p;
            changed = true;
        }
        if let Some(p) = me::build_up(&mut math.nodes, &pos, latex) {
            pos = p;
            changed = true;
        }
        if me::number_equation(&mut math.nodes) {
            pos = MathPos::new(Vec::new(), me::units(&math.nodes));
            changed = true;
        }
    })?;
    if changed {
        if let Some(m) = s.math.as_mut() {
            m.pos = pos;
        }
        return result(s);
    }
    // Nothing to build: Enter ends the equation and starts a new paragraph.
    s.math = None;
    let after = Pos { off: m.at.off + OBJ.len_utf8(), ..m.at };
    let new = split_para(s, &after)?;
    s.sel = Selection::caret(new);
    sel_result(s)
}

/// Built-up ↔ linear form for one equation's nodes.
fn convert_math(math: &mut Math, professional: bool, latex: bool) {
    if professional {
        if math.linear {
            let text = plain(&math.nodes);
            math.nodes = if latex { parse_latex(&text) } else { parse_linear(&text) };
            math.linear = false;
        }
    } else if !math.linear {
        let text = if latex { to_latex(&math.nodes) } else { to_linear(&math.nodes) };
        math.nodes = vec![MNode::Run(doc4me_doc::math::MRun { text, lit: true, ..Default::default() })];
        math.linear = true;
    }
}

/// Converts one equation or all equations between built-up and linear form, honoring LaTeX mode,
/// merging every effect and resetting the math caret.
fn convert(s: &mut Session, v: &Value) -> CmdResult {
    let professional = p::str(v, "to").map(|t| !t.eq_ignore_ascii_case("linear")).unwrap_or(true);
    let latex = s.math_latex;
    if p::bool(v, "all").unwrap_or(false) {
        let mut n = 0;
        let stories: Vec<doc4me_doc::StoryRef> =
            std::iter::once(doc4me_doc::StoryRef::Body).chain(s.doc.parts.keys().map(|k| doc4me_doc::StoryRef::Part(*k))).collect();
        for story in stories {
            for path in s.doc.para_paths(story) {
                let offs: Vec<usize> = s
                    .doc
                    .para(story, &path)
                    .map(|p| p.object_offsets().into_iter().filter(|o| matches!(p.object_at(*o), Some(InlineObject::Equation { .. }))).collect())
                    .unwrap_or_default();
                for off in offs {
                    let at = Pos { story, path: path.clone(), off };
                    with_eq(s, &at, |math, _| convert_math(math, professional, latex))?;
                    n += 1;
                }
            }
        }
        if let Some(m) = s.math.as_mut() {
            m.pos = MathPos::default();
        }
        s.clamp_selection();
        return Ok(json!({"converted": n}));
    }
    let at = equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    let mut end = 0;
    with_eq(s, &at, |math, _| {
        convert_math(math, professional, latex);
        end = me::units(&math.nodes);
    })?;
    if let Some(m) = s.math.as_mut() {
        m.pos = MathPos::new(Vec::new(), end);
    }
    result(s)
}

/// Toggles or sets the equation's inline or display mode.
fn set_display(s: &mut Session, v: &Value) -> CmdResult {
    let at = equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    with_eq(s, &at, |_, display| *display = p::bool(v, "value").unwrap_or(!*display))?;
    result(s)
}

/// Maps `jc` to the math justification, with unknown values falling back to center-group, and
/// forces display mode.
fn justify(s: &mut Session, v: &Value) -> CmdResult {
    let at = equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    let jc = match p::str(v, "jc").unwrap_or("centerGroup") {
        "left" => MathJc::Left,
        "right" => MathJc::Right,
        "center" => MathJc::Center,
        _ => MathJc::CenterGroup,
    };
    with_eq(s, &at, |math, display| {
        math.jc = jc;
        *display = true;
    })?;
    result(s)
}

/// Add (or remove) an automatic equation number: `#` with nothing after it.
fn number(s: &mut Session, v: &Value) -> CmdResult {
    let at = equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    let mut pos_reset = false;
    with_eq(s, &at, |math, display| {
        let numbered = matches!(math.nodes.as_slice(), [MNode::EqArr { rows }] if rows.iter().any(|r| doc4me_doc::math::has_number_mark(r)));
        let want = p::bool(v, "value").unwrap_or(!numbered);
        if want && !numbered {
            let mut row = std::mem::take(&mut math.nodes);
            row.push(MNode::Run(doc4me_doc::math::MRun::new("#")));
            math.nodes = vec![MNode::EqArr { rows: vec![row] }];
            *display = true;
            pos_reset = true;
        } else if !want && numbered {
            // Every row loses its number; a single row stands alone again, several stay an
            // array.
            if let [MNode::EqArr { rows }] = math.nodes.as_mut_slice() {
                let mut rows: Vec<Arg> = std::mem::take(rows).into_iter().map(without_number).collect();
                math.nodes = if rows.len() == 1 { rows.pop().unwrap_or_default() } else { vec![MNode::EqArr { rows }] };
            }
            pos_reset = true;
        }
    })?;
    if pos_reset && let Some(m) = s.math.as_mut() {
        m.pos = MathPos::default();
    }
    s.clamp_selection();
    result(s)
}

/// An equation-array row without its number: everything from the `#` on goes.
fn without_number(row: Arg) -> Arg {
    let mut out = Vec::new();
    for n in row {
        match n {
            MNode::Run(mut r) if !r.lit && r.text.contains('#') => {
                if let Some(k) = r.text.find('#') {
                    r.text.truncate(k);
                }
                if !r.text.is_empty() {
                    out.push(MNode::Run(r));
                }
                break;
            }
            n => out.push(n),
        }
    }
    out
}

/// Replaces the equation's nodes from linear or LaTeX input, forces built-up form, and puts the
/// caret at the new end.
fn set(s: &mut Session, v: &Value) -> CmdResult {
    let at = equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    let nodes = nodes_from(v).ok_or_else(|| CmdError::Params("give linear or latex".into()))?;
    let end = me::units(&nodes);
    with_eq(s, &at, |math, _| {
        math.nodes = nodes;
        math.linear = false;
    })?;
    if let Some(m) = s.math.as_mut() {
        m.pos = MathPos::new(Vec::new(), end);
    }
    result(s)
}

/// The equation at the caret (the one being edited, else one beside the caret) as `(display, linear)`, read without
/// running a command. A surface that shows the equation's state every frame reads this: a command, even a query,
/// would consume the replacement an input method's deletion promised (`Session::join_next_equation_edit`), whose
/// commit can arrive in a later frame.
pub fn at_caret(s: &Session) -> Option<(bool, &str)> {
    let at = equation_at_caret(s)?;
    match s.doc.para_at(&at).and_then(|p| p.object_at(at.off)) {
        Some(InlineObject::Equation { linear, display, .. }) => Some((*display, linear.as_str())),
        _ => None,
    }
}

fn get(s: &mut Session, _: &Value) -> CmdResult {
    let at = equation_at_caret(s).ok_or_else(|| CmdError::Disabled("no equation at the caret".into()))?;
    let Some(InlineObject::Equation { linear, display, math }) = s.doc.para_at(&at).and_then(|p| p.object_at(at.off)) else {
        return Err(CmdError::Failed("no equation there".into()));
    };
    let nodes = if math.nodes.is_empty() && !math.linear { parse_linear(linear) } else { math.nodes.clone() };
    Ok(json!({
        "linear": linear,
        "latex": to_latex(&nodes),
        "display": display,
        "linearForm": math.linear,
        "editing": s.math.is_some(),
        "pos": s.math.as_ref().map(|m| serde_json::to_value(&m.pos).unwrap_or(Value::Null)),
        "at": super::pos_json(&at),
    }))
}

fn structure_actions(s: &mut Session, _: &Value) -> CmdResult {
    let m = current(s)?;
    let nodes = nodes_of(s, &m.at).ok_or_else(|| CmdError::Failed("no equation there".into()))?;
    let acts: Vec<Value> =
        me::structure_actions(&nodes, &m.pos).into_iter().map(|(l, a, label)| json!({"level": l, "action": a, "label": label})).collect();
    Ok(json!({"actions": acts}))
}

/// Applies a named structure action at an explicit or inferred level, refusing an action that
/// does not apply at the caret.
fn structure(s: &mut Session, v: &Value) -> CmdResult {
    let m = current(s)?;
    let action = p::req_str(v, "action")?.to_string();
    let nodes = nodes_of(s, &m.at).ok_or_else(|| CmdError::Failed("no equation there".into()))?;
    let level = match p::u64(v, "level") {
        Some(l) => l as usize,
        None => me::structure_actions(&nodes, &m.pos)
            .into_iter()
            .find(|(_, a, _)| *a == action)
            .map(|(l, _, _)| l)
            .ok_or_else(|| CmdError::Params(format!("{action} doesn't apply here")))?,
    };
    let mut pos = None;
    with_eq(s, &m.at, |math, _| pos = me::apply_structure(&mut math.nodes, &m.pos, level, &action))?;
    let pos = pos.ok_or_else(|| CmdError::Params(format!("{action} doesn't apply here")))?;
    if let Some(m) = s.math.as_mut() {
        m.pos = pos;
    }
    result(s)
}

fn gallery(_: &mut Session, _: &Value) -> CmdResult {
    let structures: Vec<Value> = crate::math_gallery::STRUCTURES
        .iter()
        .map(|g| {
            json!({
                "id": g.id,
                "label": g.label.replace('\n', " "),
                "sections": g.sections.iter().map(|(name, ts)| json!({
                    "name": name,
                    "templates": ts.iter().map(|t| json!({"id": t.id, "label": t.label, "linear": t.linear})).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let symbols: Vec<Value> = crate::math_gallery::SYMBOL_SETS.iter().map(|(n, chars)| json!({"name": n, "chars": chars})).collect();
    let builtins: Vec<Value> = crate::math_gallery::BUILT_INS.iter().map(|(id, l, lin)| json!({"id": id, "label": l, "linear": lin})).collect();
    Ok(json!({"structures": structures, "symbols": symbols, "builtins": builtins}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use doc4me_doc::Document;

    fn session() -> Session {
        let mut s = Session::new(Document::new());
        s.run("document.setText", &json!({"text": ""})).unwrap();
        s
    }

    fn linear(s: &Session) -> String {
        s.math.as_ref().and_then(|m| s.doc.para_at(&m.at).and_then(|p| p.object_at(m.at.off))).map(|o| o.plain_text().to_string()).unwrap_or_default()
    }

    /// dlg-146: Equation Options › Recognized Functions: an added name is set upright as a
    /// function when the equation builds up; a removed one isn't; Restore Defaults goes back.
    #[test]
    fn recognized_functions_are_the_users() {
        let mut s = Session::new(Document::new());
        let list = |s: &mut Session| s.run("equation.functions", &json!({})).unwrap()["functions"].as_array().unwrap().len();
        let builtin = list(&mut s);
        let func = |s: &mut Session, linear: &str| {
            s.run("select.all", &json!({})).unwrap();
            s.run("edit.delete", &json!({})).ok();
            s.run("insert.equation", &json!({"linear": linear})).unwrap();
            let eq = s.doc.body.iter().find_map(|b| match &**b {
                doc4me_doc::Block::Para(p) => p.objects.iter().find_map(|o| match o {
                    InlineObject::Equation { math, .. } => Some(math.nodes.clone()),
                    _ => None,
                }),
                _ => None,
            });
            eq.is_some_and(|n| n.iter().any(|x| matches!(x, MNode::Func { .. })))
        };
        assert!(!func(&mut s, "erf x"), "not a function yet");
        assert!(func(&mut s, "sin x"));
        s.run("equation.functions", &json!({"add": "erf"})).unwrap();
        assert_eq!(list(&mut s), builtin + 1);
        assert!(func(&mut s, "erf x"), "added: a function");
        s.run("equation.functions", &json!({"remove": "sin"})).unwrap();
        assert!(!func(&mut s, "sin x"), "removed: letters");
        assert!(s.run("equation.functions", &json!({"add": "x2"})).is_err(), "letters only");
        assert!(s.run("equation.functions", &json!({"add": ""})).is_err());
        s.run("equation.functions", &json!({"reset": true})).unwrap();
        assert_eq!(list(&mut s), builtin);
        assert_eq!(s.prefs.math_functions, None);
        assert!(func(&mut s, "sin x") && !func(&mut s, "erf x"));
    }

    #[test]
    fn type_an_equation_like_word() {
        let mut s = session();
        s.run("insert.equation", &json!({})).unwrap();
        assert!(s.math.is_some(), "editing the new equation");
        // An empty line gives a display equation.
        assert!(matches!(s.doc.para_at(&s.math.as_ref().unwrap().at).unwrap().object_at(0), Some(InlineObject::Equation { display: true, .. })));
        for t in ["x", "=", "(-b\\pm", " ", "\\sqrt", " ", "(b^2-4ac))/2a", " "] {
            s.run("equation.type", &json!({"text": t})).unwrap();
        }
        assert_eq!(linear(&s), "x=(-b±√(b^2-4ac))/2a");
        let nodes = nodes_of(&s, &s.math.as_ref().unwrap().at).unwrap();
        assert!(matches!(nodes.get(1), Some(MNode::Frac { .. })), "{nodes:#?}");
        // One undo step for the typing.
        s.run("equation.exit", &json!({})).unwrap();
        s.run("edit.undo", &json!({})).unwrap();
        assert!(linear(&s).is_empty());
    }

    /// What the Insert tab puts in while an equation is being edited goes after it, not before; a
    /// symbol goes into the equation.
    #[test]
    fn inserting_from_an_equation_goes_after_it_and_a_symbol_into_it() {
        let kinds = |s: &Session| {
            let p = s.doc.para_at(&s.sel.focus).unwrap();
            p.objects.iter().map(|o| matches!(o, InlineObject::Equation { .. })).collect::<Vec<_>>()
        };
        for (id, params) in [
            ("insert.field", json!({"instr": "PAGE"})),
            ("insert.shape", json!({"kind": "star"})),
            ("references.footnote", json!({})),
            ("insert.dateTime", json!({"format": "d MMM yyyy"})),
        ] {
            let mut s = session();
            s.run("insert.equation", &json!({"linear": "abc"})).unwrap();
            let at = s.math.as_ref().unwrap().at.clone();
            s.run(id, &params).unwrap();
            assert!(s.math.is_none(), "{id} leaves the equation");
            let p = s.doc.para_at(&at).unwrap();
            assert!(matches!(p.object_at(at.off), Some(InlineObject::Equation { .. })), "{id}: the equation stays first");
            assert!(p.text.len() > at.off + OBJ.len_utf8(), "{id}: {:?}", p.text);
        }
        let mut s = session();
        s.run("insert.equation", &json!({"linear": "ab"})).unwrap();
        s.run("insert.symbol", &json!({"char": "π", "font": "Cambria Math"})).unwrap();
        assert_eq!((linear(&s).as_str(), s.math.is_some()), ("abπ", true));
        s.run("insert.symbol", &json!({"char": "\u{F061}", "font": "Symbol"})).unwrap();
        assert!(s.math.is_none());
        assert_eq!(kinds(&s), [true]);
        let p = s.doc.para_at(&s.sel.focus).unwrap();
        assert!(p.text.ends_with('\u{F061}'), "{:?}", p.text);
    }

    #[test]
    fn structures_symbols_and_navigation() {
        let mut s = session();
        s.run("equation.insertStructure", &json!({"id": "frac.stacked"})).unwrap();
        s.run("equation.type", &json!({"text": "1"})).unwrap();
        s.run("equation.move", &json!({"dir": "down"})).unwrap();
        s.run("equation.insertSymbol", &json!({"char": "π"})).unwrap();
        assert_eq!(linear(&s), "1/π");
        s.run("equation.move", &json!({"dir": "right"})).unwrap();
        s.run("equation.insertStructure", &json!({"id": "nary.sumLimits"})).unwrap();
        s.run("equation.type", &json!({"text": "k=1"})).unwrap();
        s.run("equation.move", &json!({"dir": "next"})).unwrap();
        s.run("equation.type", &json!({"text": "n"})).unwrap();
        s.run("equation.move", &json!({"dir": "next"})).unwrap();
        s.run("equation.type", &json!({"text": "k"})).unwrap();
        assert_eq!(linear(&s), "1/π∑_(k=1)^n▒k");
        let r = s.run("equation.get", &json!({})).unwrap();
        assert!(r["latex"].as_str().unwrap().contains("\\sum"));
        // Moving right past the end leaves the equation.
        for _ in 0..20 {
            if s.math.is_none() {
                break;
            }
            let _ = s.run("equation.move", &json!({"dir": "right"}));
        }
        assert!(s.math.is_none());
    }

    #[test]
    fn numbering_conversion_and_display() {
        let mut s = session();
        s.run("insert.equation", &json!({"linear": "E=mc^2"})).unwrap();
        s.run("equation.type", &json!({"text": "#(1)"})).unwrap();
        s.run("equation.enter", &json!({})).unwrap();
        assert_eq!(linear(&s), "E=mc^2#(1)");
        s.run("equation.number", &json!({"value": false})).unwrap();
        assert_eq!(linear(&s), "E=mc^2");
        s.run("equation.number", &json!({})).unwrap();
        assert_eq!(linear(&s), "E=mc^2#");
        s.run("equation.convert", &json!({"to": "linear"})).unwrap();
        s.run("equation.convert", &json!({"to": "professional"})).unwrap();
        assert_eq!(linear(&s), "E=mc^2#");
        s.run("equation.display", &json!({"value": false})).unwrap();
        let r = s.run("equation.get", &json!({})).unwrap();
        assert_eq!(r["display"], false);
        // LaTeX input.
        s.run("equation.set", &json!({"latex": "\\frac{a}{b}"})).unwrap();
        assert_eq!(linear(&s), "a/b");
        // Backspacing an equation empty, then once more, removes it.
        let mut n = 0;
        while s.math.is_some() && n < 50 {
            s.run("equation.backspace", &json!({})).unwrap();
            n += 1;
        }
        assert!(s.math.is_none());
        assert_eq!(s.doc.para_at(&s.sel.focus).unwrap().objects.len(), 0);
    }

    #[test]
    fn gallery_lists_everything() {
        let mut s = session();
        let g = s.run("equation.gallery", &json!({})).unwrap();
        assert_eq!(g["structures"].as_array().unwrap().len(), 11);
        assert!(g["symbols"].as_array().unwrap().len() >= 8);
        for b in crate::math_gallery::BUILT_INS {
            let mut s = session();
            s.run("insert.equation", &json!({"builtin": b.0, "edit": false})).unwrap();
        }
    }

    /// A session on a DOCX whose only paragraph is `<m:oMath>{math}</m:oMath>`.
    fn imported(math: &str) -> Session {
        use std::io::Write;
        let w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
        let m = "http://schemas.openxmlformats.org/officeDocument/2006/math";
        let parts = [
            (
                "[Content_Types].xml",
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.to_string(),
            ),
            (
                "_rels/.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_string(),
            ),
            ("word/document.xml", format!(r#"<w:document xmlns:w="{w}" xmlns:m="{m}"><w:body><w:p><m:oMath>{math}</m:oMath></w:p><w:sectPr/></w:body></w:document>"#)),
        ];
        let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, xml) in parts {
            zw.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zw.write_all(xml.as_bytes()).unwrap();
        }
        let bytes = zw.finish().unwrap().into_inner();
        let mut s = Session::new(doc4me_docx::read(&bytes).unwrap());
        s.run("equation.edit", &json!({})).unwrap();
        s
    }

    fn document_xml(s: &Session) -> String {
        use std::io::Read;
        let bytes = doc4me_docx::write(&s.doc).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut xml = String::new();
        z.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
        xml
    }

    #[test]
    fn removing_numbers_keeps_every_row() {
        // #444: a numbered two-row array lost its second row when its numbers were removed.
        for numbered in ["█(a#(1)@b#(2))", "█(a@b#(2))"] {
            let mut s = session();
            s.run("insert.equation", &json!({"linear": numbered})).unwrap();
            s.run("equation.number", &json!({"value": false})).unwrap();
            assert_eq!(linear(&s), "█(a@b)", "{numbered}");
            let mut back = Session::new(doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap());
            assert_eq!(back.run("equation.get", &json!({})).unwrap()["linear"], "█(a@b)", "{numbered} after save and reopen");
            s.run("edit.undo", &json!({})).unwrap();
            assert_eq!(linear(&s), numbered, "Undo restores the numbers");
        }
        // A single numbered row stands alone again.
        let mut s = session();
        s.run("insert.equation", &json!({"linear": "a#(1)"})).unwrap();
        s.run("equation.number", &json!({"value": false})).unwrap();
        assert_eq!(linear(&s), "a");
    }

    #[test]
    fn navigation_keeps_imported_omml() {
        // #446: a Left move without any change dropped the fraction's imported control colour.
        let red = r#"<m:f><m:fPr><m:ctrlPr><w:rPr><w:color w:val="FF0000"/></w:rPr></m:ctrlPr></m:fPr><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:r><m:t>b</m:t></m:r></m:den></m:f>"#;
        let mut s = imported(red);
        s.run("equation.move", &json!({"dir": "left"})).unwrap();
        assert!(document_xml(&s).contains(r#"w:val="FF0000""#), "the control colour survives navigation");
        // A genuine edit still writes the new content.
        s.run("equation.type", &json!({"text": "x"})).unwrap();
        assert_eq!(linear(&s), "a/bx");
        assert!(document_xml(&s).contains(">bx<"));
    }

    #[test]
    fn navigation_build_up_is_an_undoable_edit() {
        // #447: building `a/b` up on a Left move left the document clean and Undo did nothing.
        let mut s = imported("<m:r><m:t>a/b</m:t></m:r>");
        assert!(!s.dirty);
        s.run("equation.move", &json!({"dir": "left"})).unwrap();
        assert_eq!(s.run("equation.get", &json!({})).unwrap()["latex"], "\\frac{a}{b}");
        assert!(s.dirty, "build-up marks the document dirty");
        s.run("edit.undo", &json!({})).unwrap();
        s.run("equation.edit", &json!({})).unwrap();
        assert_eq!(s.run("equation.get", &json!({})).unwrap()["latex"], "a/b", "Undo restores the plain run");
        // Plain navigation is no edit.
        let mut s = imported("<m:r><m:t>abc</m:t></m:r>");
        s.run("equation.move", &json!({"dir": "left"})).unwrap();
        assert!(!s.dirty);
        assert_eq!(s.undo_depth(), 0);
    }

    #[test]
    fn a_typed_number_is_a_whole_script_base() {
        // WordCraft #6229, as Word for Windows: `10^3` + Space builds 10³, not 1·0³; a decimal too.
        use doc4me_doc::math::ScriptKind;
        for (typed, base) in [("10^3 ", "10"), ("2.5^2 ", "2.5"), ("1,000_i ", "1,000")] {
            let mut s = session();
            s.run("insert.equation", &json!({})).unwrap();
            s.run("equation.type", &json!({"text": typed})).unwrap();
            let nodes = nodes_of(&s, &s.math.as_ref().unwrap().at).unwrap();
            let [MNode::Script { kind: ScriptKind::Sup | ScriptKind::Sub, base: b, .. }] = &nodes[..] else { panic!("{typed}: {nodes:#?}") };
            assert!(matches!(b.as_slice(), [MNode::Run(r)] if r.text == base), "{typed}: {nodes:#?}");
        }
    }

    #[test]
    fn typing_on_after_a_number_keeps_what_space_built() {
        // WordCraft #6229: build-up writes the equation back to linear text and reads it again, so a
        // script or a fraction Space built isn't continued by a `,3` typed after it, and a grouped
        // number base keeps no brackets. Typed one character at a time, as a user does.
        for (typed, built) in
            [("x^2 ,3 ", "x^2 ,3"), ("a/2 ,3 ", "a/2 ,3"), ("a/2 3 ", "a/2 3"), ("f(x_1a,2) ", "f(x_1a,2)"), ("1,000^2 +y ", "1,000^2+y")]
        {
            let mut s = session();
            s.run("insert.equation", &json!({})).unwrap();
            for ch in typed.chars() {
                s.run("equation.type", &json!({"text": ch.to_string()})).unwrap();
            }
            let mut nodes = nodes_of(&s, &s.math.as_ref().unwrap().at).unwrap();
            // The last typed space stays in the trailing text; the structure is what counts.
            if let Some(MNode::Run(r)) = nodes.last_mut() {
                r.text = r.text.trim_end().to_string();
            }
            assert_eq!(nodes, parse_linear(built), "{typed}");
        }
    }

    #[test]
    fn latex_text_keeps_its_spaces() {
        // #448: `\text{for all x}` came out as `forallx`.
        for (tex, want) in [
            ("\\text{for all x}", "\\text{for all x}"),
            ("\\text{a b}", "\\text{a b}"),
            ("\\text{ab}", "\\text{ab}"),
            ("x + y", "x+y"),
            ("x+y", "x+y"),
        ] {
            let mut s = session();
            s.run("insert.equation", &json!({"latex": tex})).unwrap();
            assert_eq!(s.run("equation.get", &json!({})).unwrap()["latex"], want, "{tex}");
        }
    }
}

#[cfg(test)]
#[path = "../parity/equation.rs"]
mod parity;
