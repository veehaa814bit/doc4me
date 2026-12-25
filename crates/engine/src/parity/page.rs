use super::*;

fn doc() -> Session {
    Session::new(doc4me_doc::Document::from_text("one\ntwo\nthree"))
}

/// #5855: `layout.margins` refreshes layout before reading existing edges when editing a header/footer.
#[test]
fn margins_from_inherited_footer_targets_active_section() {
    let mut s = Session::new(doc4me_doc::Document::from_text("front\nbody"));
    s.run("select.text", &json!({"text": "front"})).unwrap();
    s.run("caret.end", &json!({})).unwrap();
    s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
    s.run("layout.margins", &json!({"top": 108.0})).unwrap();

    s.run("insert.editFooter", &json!({"page": 0})).unwrap();
    s.run("text.insert", &json!({"text": "Shared footer"})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();

    s.run("insert.editFooter", &json!({"page": 1})).unwrap();
    s.run("layout.margins", &json!({"left": 90.0})).unwrap();
    let secs = s.doc.sections();
    assert_eq!(secs[0].1.margin_left, SectionProps::default().margin_left);
    assert_eq!(secs[1].1.margin_left, 90.0);
    assert_eq!(secs[1].1.margin_top, 108.0);
}

/// An exact (negative) top or bottom margin survives Margins and Orientation: changing another
/// margin keeps it exact, and turning the page moves its size, as a plain margin, to the side it
/// goes to.
#[test]
fn exact_margins_survive_margins_and_orientation() {
    let mut s = doc();
    s.doc.last_section.margin_top = -60.0;
    s.doc.last_section.margin_bottom = -40.0;
    s.run("layout.margins", &json!({"left": 80.0})).unwrap();
    let x = &s.doc.last_section;
    assert_eq!((x.margin_top, x.margin_bottom, x.margin_left), (-60.0, -40.0, 80.0));
    // A negative margin given still counts as zero.
    s.run("layout.margins", &json!({"top": -30.0})).unwrap();
    assert_eq!((s.doc.last_section.margin_top, s.doc.last_section.margin_bottom), (0.0, -40.0));
    s.doc.last_section.margin_top = -60.0;
    s.run("layout.orientation", &json!({"value": "landscape"})).unwrap();
    let x = &s.doc.last_section;
    assert!(x.margin_left >= 0.0 && x.margin_right >= 0.0, "{x:?}");
    let mut sides = [x.margin_left, x.margin_right];
    sides.sort_by(f32::total_cmp);
    assert_eq!(sides, [40.0, 60.0], "the exact margins' sizes go to the sides");
}
