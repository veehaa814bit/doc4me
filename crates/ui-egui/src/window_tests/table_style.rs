use super::*;

/// The border picker sets and toggles edges with the pen, and only changed edges are sent.
#[test]
fn border_picker_sends_only_changed_edges() {
    let pen = BorderPen { style: BorderStyle::Double, width: 1.5, color: "FF0000".into() };
    let basis = TableRegion::default();
    let mut r = basis.clone();
    pick_edges(&mut r.borders, "outside", &pen);
    pick_edges(&mut r.borders, "left", &pen);
    assert!(edges_on(&r.borders, "top") && !edges_on(&r.borders, "left") && !edges_on(&r.borders, "inside"));
    r.align = "bottomRight".into();
    let v = region_changes(&r, &basis);
    let edges: Vec<&str> = v["borders"].as_array().unwrap().iter().map(|e| e["edges"].as_str().unwrap()).collect();
    // Left was turned off again: an explicit "no line" now, not the inherited one.
    assert_eq!(edges, ["top", "bottom", "left", "right"]);
    assert_eq!(v["borders"][0]["style"], "double");
    assert_eq!(v["borders"][2]["style"], "none");
    assert_eq!(v["cellAlign"], "bottomRight");
    assert_eq!(align_name(Some(Align::Center), Some(VAlign::Bottom)), "bottomCenter");
    assert_eq!(align_name(None, None), "");
}
