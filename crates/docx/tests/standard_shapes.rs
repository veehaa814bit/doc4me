//! Standard DrawingML shapes Doc4Me has no kind of its own for keep their shape and their adjust
//! values through opening and saving.

use doc4me_doc::Document;
use doc4me_doc::para::{InlineObject, Paragraph, ShapeKind};
use doc4me_doc::preset::{Adjust, PresetId};

fn with_shape(kind: ShapeKind, adjust: Vec<Adjust>) -> Document {
    let mut d = Document::new();
    let mut p = Paragraph::default();
    let extra = doc4me_doc::connector::ShapeExtra { adjust, ..Default::default() };
    p.insert_object(
        0,
        InlineObject::Shape {
            kind,
            w: 90.0,
            h: 60.0,
            fill: Some(doc4me_doc::Rgb(0xFA, 0xC7, 0x75)),
            stroke: Some(doc4me_doc::Rgb::BLACK),
            stroke_width: 1.0,
            float: Default::default(),
            story: None,
            freeform: None,
            effects: Default::default(),
            extra,
        },
        &Default::default(),
    )
    .unwrap();
    d.body = vec![doc4me_doc::para_block(p)];
    d
}

fn shape(d: &Document) -> (ShapeKind, Vec<Adjust>, bool) {
    let p = d.body.first().and_then(|b| b.as_para()).unwrap();
    match p.objects.first().unwrap() {
        InlineObject::Shape { kind, extra, fill, .. } => (*kind, extra.adjust.clone(), fill.is_some()),
        o => panic!("{o:?}"),
    }
}

#[test]
fn every_standard_shape_survives_saving() {
    for info in craft_drawingml::preset::CATALOG {
        let Some(kind @ ShapeKind::Preset(id)) = ShapeKind::from_preset(info.name) else { continue };
        // Lines and connectors keep their own kinds when a file is opened.
        if matches!(info.name, "lineInv" | "bentConnector2") {
            continue;
        }
        let again = doc4me_docx::read(&doc4me_docx::write(&with_shape(kind, Vec::new())).unwrap()).unwrap();
        assert_eq!(shape(&again), (kind, Vec::new(), true), "{}", id.name());
    }
}

#[test]
fn a_callouts_pointer_stays_where_it_was() {
    let kind = ShapeKind::Preset(PresetId::from_name("wedgeRoundRectCallout").unwrap());
    let adjust: Vec<Adjust> = [("adj1", -70_000), ("adj2", 130_000), ("adj3", 16_667)].map(|(n, value)| Adjust { name: n.into(), value }).into();
    let bytes = doc4me_docx::write(&with_shape(kind, adjust.clone())).unwrap();
    assert_eq!(shape(&doc4me_docx::read(&bytes).unwrap()), (kind, adjust, true));
}
