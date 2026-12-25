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

#[test]
fn nested_equation_build_up_refusal_preserves_caret_and_history() {
    let mut s = session();
    for _ in 0..31 {
        s.run("equation.insertStructure", &json!({"id": "frac.stacked"})).unwrap();
    }
    s.run("equation.type", &json!({"text": "a/b"})).unwrap();
    let before = s.doc.clone();
    let caret = s.math.clone();
    let history = s.undo_labels();
    let rev = s.rev();
    for (id, params) in [("equation.type", json!({"text": " "})), ("equation.move", json!({"dir": "next"}))] {
        assert!(s.run(id, &params).is_err(), "{id}");
        assert_eq!(s.doc, before, "{id}");
        assert_eq!(s.math, caret, "{id}");
        assert_eq!(s.undo_labels(), history, "{id}");
        assert_eq!(s.rev(), rev, "{id}");
    }
    // A refused edit does not consume a redo step either.
    s.run("edit.undo", &json!({})).unwrap();
    assert!(s.can_redo());
    assert!(s.run("equation.insertStructure", &json!({"id": "frac.stacked"})).is_err());
    assert!(s.can_redo());
    s.run("edit.redo", &json!({})).unwrap();
    assert_eq!(s.doc, before);
}

#[test]
fn nested_equation_templates_keep_their_native_and_docx_content() {
    for (id, count) in [("script.sup", 31), ("rad.sqrt", 31), ("fn.sin", 31), ("brk.paren", 15), ("brk.stack2", 15), ("mat.2x2", 15)] {
        let mut s = session();
        for _ in 0..count {
            s.run("equation.insertStructure", &json!({"id": id})).unwrap();
        }
        s.run("equation.insertSymbol", &json!({"char": "Deep marker"})).unwrap();
        let before = s.doc.clone();
        assert!(s.run("equation.insertStructure", &json!({"id": id})).is_err(), "{id}");
        assert_eq!(s.doc, before, "{id}");
        let native = serde_json::to_vec(&s.doc).unwrap();
        assert_eq!(serde_json::from_slice::<Document>(&native).unwrap(), before, "{id}");
        let at = &s.math.as_ref().unwrap().at;
        let mut expected = nodes_of(&s, at).unwrap();
        // The writer spells out implicit centred matrix columns, even at depth one.
        // Normalize only that established default; compare all arguments and text exactly.
        fn explicit_matrix_defaults(nodes: &mut Arg) {
            for node in nodes {
                if let MNode::Matrix { rows, col_jc } = node
                    && col_jc.is_empty()
                {
                    col_jc.resize(rows.iter().map(Vec::len).max().unwrap_or(0), doc4me_doc::math::ColJc::Center);
                }
                for i in 0..me::child_count(node) {
                    if let Some(arg) = me::child_mut(node, i) {
                        explicit_matrix_defaults(arg);
                    }
                }
            }
        }
        explicit_matrix_defaults(&mut expected);
        let back = Session::new(doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap());
        assert_eq!(nodes_of(&back, at).unwrap(), expected, "{id}");
    }
}

#[test]
fn nested_equation_boundary_conversion_and_failed_new_insert_are_atomic() {
    let mut s = session();
    for _ in 0..31 {
        s.run("equation.insertStructure", &json!({"id": "frac.stacked"})).unwrap();
    }
    s.run("equation.type", &json!({"text": "1"})).unwrap();
    let at = s.math.as_ref().unwrap().at.clone();
    let expected = nodes_of(&s, &at).unwrap();
    let before = s.doc.clone();
    s.run("equation.convert", &json!({"to": "linear"})).unwrap();
    let shown_linear = s.doc.clone();
    let caret = s.math.clone();
    let history = s.undo_labels();
    // The existing parser may use additional argument wrappers when reading linear text.
    // If that exceeds the budget, keep the complete linear text and the conversion's undo.
    assert!(s.run("equation.convert", &json!({"to": "professional"})).is_err());
    assert_eq!(s.doc, shown_linear);
    assert_eq!(s.math, caret);
    assert_eq!(s.undo_labels(), history);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.doc, before);
    assert_eq!(nodes_of(&s, &at).unwrap(), expected);
    // New-equation insertion validates after deleting a selection; refusal restores that
    // selection and its content as well as the existing history.
    // Eleven enclosing tables leave room for 26 levels in native JSON.
    let mut s = session();
    for _ in 0..11 {
        s.run("table.quick", &json!({"rows": 1, "cols": 1})).unwrap();
    }
    s.run("text.insert", &json!({"text": "Keep this selected text"})).unwrap();
    s.run("select.text", &json!({"text": "Keep this selected text"})).unwrap();
    let before = s.doc.clone();
    let sel = s.sel.clone();
    let history = s.undo_labels();
    let latex = format!("{}x{}", "\\sqrt{".repeat(30), "}".repeat(30));
    assert!(s.run("insert.equation", &json!({"latex": latex})).is_err());
    assert_eq!(s.doc, before);
    assert_eq!(s.sel, sel);
    assert_eq!(s.undo_labels(), history);
    assert!(s.math.is_none());
}

#[test]
fn left_and_right_step_into_an_equation_next_to_the_caret() {
    let mut s = session();
    s.run("document.setText", &json!({"text": "ab\ncd"})).unwrap();
    let p0 = s.doc.start_of(s.sel.focus.story);
    let p1 = Pos { path: s.doc.next_para(p0.story, &p0.path).unwrap(), ..p0.clone() };
    // An equation between "a" and "b", and another one between "c" and "d".
    for p in [&p0, &p1] {
        s.run("caret.set", &json!({"pos": Pos { off: 1, ..p.clone() }})).unwrap();
        s.run("insert.equation", &json!({"linear": "x+y", "edit": false})).unwrap();
    }
    let after = 1 + OBJ.len_utf8();
    let editing = |s: &Session| s.math.as_ref().map(|m| (m.at.path.clone(), m.at.off, m.pos.clone()));

    // Right from "a|" enters the equation at its start.
    s.run("caret.set", &json!({"pos": Pos { off: 1, ..p0.clone() }})).unwrap();
    s.run("caret.right", &json!({})).unwrap();
    assert_eq!(editing(&s), Some((p0.path.clone(), 1, MathPos::default())));
    // Leaving it to the right, the next Right goes on to the text, not back in.
    for _ in 0..10 {
        if s.math.is_none() {
            break;
        }
        s.run("equation.move", &json!({"dir": "right"})).unwrap();
    }
    assert_eq!((s.math.is_none(), s.sel.focus.off), (true, after));
    s.run("caret.right", &json!({})).unwrap();
    assert_eq!((s.math.is_none(), s.sel.focus.off), (true, after + 1));

    // Left from just after the equation in the second paragraph enters it at its end.
    s.run("caret.set", &json!({"pos": Pos { off: after, ..p1.clone() }})).unwrap();
    s.run("caret.left", &json!({})).unwrap();
    let end = MathPos::new(Vec::new(), me::units(&nodes_of(&s, &Pos { off: 1, ..p1.clone() }).unwrap()));
    assert_eq!(editing(&s), Some((p1.path.clone(), 1, end)));
    for _ in 0..10 {
        if s.math.is_none() {
            break;
        }
        s.run("equation.move", &json!({"dir": "left"})).unwrap();
    }
    assert_eq!((s.math.is_none(), s.sel.focus.off), (true, 1));
    s.run("caret.left", &json!({})).unwrap();
    assert_eq!((s.math.is_none(), s.sel.focus.off), (true, 0));

    // Shift+Right selects over the equation, as before.
    s.run("caret.set", &json!({"pos": Pos { off: 1, ..p0.clone() }})).unwrap();
    s.run("caret.right", &json!({"extend": true})).unwrap();
    assert_eq!((s.math.is_none(), s.sel.anchor.off, s.sel.focus.off), (true, 1, after));

    // caret.left/right sent while editing (the arrow keys go to equation.move instead) leave
    // the equation and move on, as before, rather than opening the equation they land next to.
    s.run("caret.set", &json!({"pos": Pos { off: after, ..p0.clone() }})).unwrap();
    s.run("equation.edit", &json!({})).unwrap();
    s.run("caret.left", &json!({})).unwrap();
    assert_eq!((s.math.is_none(), s.sel.focus.off), (true, 1));
    // With two equations side by side, Right from the first goes on past the second.
    s.run("caret.set", &json!({"pos": Pos { off: after, ..p1.clone() }})).unwrap();
    s.run("insert.equation", &json!({"linear": "z", "edit": false})).unwrap();
    s.run("caret.set", &json!({"pos": Pos { off: 1, ..p1.clone() }})).unwrap();
    s.run("equation.edit", &json!({})).unwrap();
    s.run("caret.right", &json!({})).unwrap();
    assert_eq!((s.math.is_none(), s.sel.focus.off), (true, after + OBJ.len_utf8()));
    // That holds only for the command that left the equation: the next Right opens one again.
    s.run("caret.set", &json!({"pos": Pos { off: 1, ..p0.clone() }})).unwrap();
    s.run("caret.right", &json!({})).unwrap();
    assert_eq!(editing(&s), Some((p0.path.clone(), 1, MathPos::default())));
}

#[test]
fn typed_multi_letter_scripts_stay_whole() {
    // #1609, Word for Mac 16.113.4: `V_dd` + Space leaves "dd" entirely in the subscript.
    for typed in ["V_dd", "V_(dd)"] {
        let mut s = session();
        s.run("insert.equation", &json!({})).unwrap();
        s.run("equation.type", &json!({"text": typed})).unwrap();
        s.run("equation.type", &json!({"text": " "})).unwrap();
        let nodes = nodes_of(&s, &s.math.as_ref().unwrap().at).unwrap();
        assert_eq!(nodes.len(), 1, "{typed}: {nodes:#?}");
        assert!(matches!(&nodes[0], MNode::Script { sub, .. } if matches!(sub.as_slice(), [MNode::Run(r)] if r.text == "dd")), "{typed}: {nodes:#?}");
    }
    let mut s = session();
    s.run("insert.equation", &json!({})).unwrap();
    s.run("equation.type", &json!({"text": "x^ab "})).unwrap();
    let nodes = nodes_of(&s, &s.math.as_ref().unwrap().at).unwrap();
    assert!(matches!(&nodes[0], MNode::Script { sup, .. } if matches!(sup.as_slice(), [MNode::Run(r)] if r.text == "ab")), "{nodes:#?}");
}

#[test]
fn typed_stacked_scripts_nest_to_the_right() {
    // #6074, Word for Windows (build 16.0.20527): `a^b^c` + Space builds a^(b^c).
    use doc4me_doc::math::ScriptKind;
    let mut s = session();
    s.run("insert.equation", &json!({})).unwrap();
    s.run("equation.type", &json!({"text": "a^b^c "})).unwrap();
    let nodes = nodes_of(&s, &s.math.as_ref().unwrap().at).unwrap();
    let [MNode::Script { kind: ScriptKind::Sup, base, sup, .. }] = &nodes[..] else { panic!("{nodes:#?}") };
    assert!(matches!(base.as_slice(), [MNode::Run(r)] if r.text == "a"), "{nodes:#?}");
    assert!(
        matches!(sup.as_slice(), [MNode::Script { kind: ScriptKind::Sup, base, sup, .. }]
            if matches!(base.as_slice(), [MNode::Run(r)] if r.text == "b") && matches!(sup.as_slice(), [MNode::Run(r)] if r.text == "c")),
        "{nodes:#?}"
    );
}

/// The n-ary operator in the equation, with its limits (shown or not) and operand as text.
fn nary_of(s: &Session) -> Option<(char, Option<String>, Option<String>, String)> {
    nodes_of(s, &s.math.as_ref()?.at)?.iter().find_map(|n| match n {
        MNode::Nary { chr, sub_hide, sup_hide, sub, sup, e, .. } => {
            Some((*chr, (!sub_hide).then(|| to_linear(sub)), (!sup_hide).then(|| to_linear(sup)), to_linear(e)))
        }
        _ => None,
    })
}

#[test]
fn an_autocorrected_operator_waits_for_its_limits() {
    // #4917: as in Word, `\int` + Space gives a ∫ that `_x^y` then Space decorates; the
    // operand typed next goes inside the operator.
    let typed = |keys: &[&str]| {
        let mut s = session();
        s.run("insert.equation", &json!({})).unwrap();
        for t in keys {
            s.run("equation.type", &json!({"text": t})).unwrap();
        }
        s
    };
    let s = typed(&[r"\int", " "]);
    assert_eq!(linear(&s), "∫", "the operator waits, not yet built");
    assert!(nary_of(&s).is_none());
    let s = typed(&[r"\int", " ", "_x^y", " ", "f"]);
    assert_eq!(nary_of(&s), Some(('∫', Some("x".into()), Some("y".into()), "f".into())));
    let s = typed(&[r"\sum", " ", "_(k=1)^n", " ", "k"]);
    assert_eq!(nary_of(&s), Some(('∑', Some("k=1".into()), Some("n".into()), "k".into())));
    // Only a lower limit.
    let s = typed(&[r"\prod", " ", "_i", " ", "a"]);
    assert_eq!(nary_of(&s), Some(('∏', Some("i".into()), None, "a".into())));
    // Space alone builds it without limits, the caret in its operand.
    let s = typed(&[r"\int", " ", " ", "x"]);
    assert_eq!(nary_of(&s), Some(('∫', None, None, "x".into())));
    // Typing the operand straight after it, as before.
    let s = typed(&[r"\int", " ", "x", " "]);
    assert_eq!(nary_of(&s), Some(('∫', None, None, "x".into())));
    // Enter builds the operator and leaves the caret after it; Right builds it and, at the
    // equation's end, leaves the equation, both as before.
    let mut s = typed(&[r"\int", " ", "_0^1"]);
    s.run("equation.enter", &json!({})).unwrap();
    assert_eq!(nary_of(&s), Some(('∫', Some("0".into()), Some("1".into()), String::new())));
    assert_eq!(s.math.as_ref().unwrap().pos, MathPos::new(Vec::new(), 1));
    let mut s = typed(&[r"\int", " ", "_0^1"]);
    let at = s.math.as_ref().unwrap().at.clone();
    s.run("equation.move", &json!({"dir": "right"})).unwrap();
    assert!(s.math.is_none(), "Right at the end leaves the equation");
    assert!(matches!(nodes_of(&s, &at).as_deref(), Some([MNode::Nary { e, .. }]) if e.is_empty()));
    // One undo step takes the whole typing away, leaving the empty equation.
    let mut s = typed(&[r"\int", " ", "_0^1", " ", "t"]);
    let at = s.math.as_ref().unwrap().at.clone();
    s.run("equation.exit", &json!({})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    let left = s.doc.para_at(&at).and_then(|p| p.object_at(at.off)).map(|o| o.plain_text().to_string());
    assert_eq!(left.as_deref(), Some(""), "the equation is there, empty");
    // An operator ending another one's operand (`∫∫`) takes what is typed next.
    let s = typed(&[r"\int", " ", r"\int", " ", " ", "f"]);
    let inner = nary_of(&s).and_then(|_| {
        nodes_of(&s, &s.math.as_ref()?.at)?.iter().find_map(|n| match n {
            MNode::Nary { e, .. } => match e.as_slice() {
                [MNode::Nary { e, .. }] => Some(to_linear(e)),
                _ => None,
            },
            _ => None,
        })
    });
    assert_eq!(inner.as_deref(), Some("f"), "f is the inner operator's operand");
    // Space after an operator that was already there (from the gallery, its operand left empty)
    // doesn't send the caret back into it: what is typed next follows the operator.
    let mut s = session();
    s.run("insert.equation", &json!({})).unwrap();
    s.run("equation.insertStructure", &json!({"id": "nary.sumLimits"})).unwrap();
    s.run("equation.type", &json!({"text": "k"})).unwrap();
    if let Some(m) = s.math.as_mut() {
        m.pos = MathPos::new(Vec::new(), 1);
    }
    s.run("equation.type", &json!({"text": " x"})).unwrap();
    assert_eq!(nary_of(&s).map(|n| n.3), Some(String::new()), "the operand stays empty");
    assert_eq!(s.math.as_ref().unwrap().pos.path, Vec::new(), "the caret stays after the operator");
}

#[test]
fn a_math_name_is_corrected_by_any_character_that_cannot_continue_it() {
    // Observed in Word for Windows: `\int_0^1` typed in one go gives ∫ as soon as `_` is
    // typed, so Space then builds the integral with its limits; `\alpha` + `+` gives α+, and a
    // letter or digit leaves the name as typed.
    let typed = |keys: &[&str]| {
        let mut s = session();
        s.run("insert.equation", &json!({})).unwrap();
        for t in keys {
            s.run("equation.type", &json!({"text": t})).unwrap();
        }
        s
    };
    let s = typed(&[r"\int_0^1", " ", "x"]);
    assert_eq!(nary_of(&s), Some(('∫', Some("0".into()), Some("1".into()), "x".into())));
    let s = typed(&[r"\alpha+\beta\gamma1"]);
    assert_eq!(linear(&s), r"α+β\gamma1");
    let s = typed(&[r"\alpha(x)"]);
    assert_eq!(linear(&s), "α(x)");
    // LaTeX input keeps its commands until they are built up.
    let mut s = session();
    s.run("equation.inputFormat", &json!({"format": "latex"})).unwrap();
    s.run("insert.equation", &json!({})).unwrap();
    s.run("equation.type", &json!({"text": r"\alpha+"})).unwrap();
    assert_eq!(linear(&s), r"\alpha+");
}

/// Paste Formatting keeps an open equation open (matching other formatting commands and
/// `cmd::column`), whereas content-pasting commands leave the equation first.
#[test]
fn paste_formatting_keeps_an_open_equation_open() {
    let mut s = session();
    s.run("text.insert", &json!({"text": "source "})).unwrap();
    s.run("select.text", &json!({"text": "source"})).unwrap();
    s.run("format.bold", &json!({})).unwrap();
    s.run("edit.copyFormat", &json!({})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.equation", &json!({"linear": "x"})).unwrap();
    let before = s.math.clone();
    assert!(before.is_some());

    s.run("edit.pasteFormat", &json!({})).unwrap();
    assert_eq!(s.math, before, "edit.pasteFormat keeps the open equation open");

    s.run("edit.pasteText", &json!({"text": "y"})).unwrap();
    assert!(s.math.is_none(), "edit.pasteText closes the open equation");
}
