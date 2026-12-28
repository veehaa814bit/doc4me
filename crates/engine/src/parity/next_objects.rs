//! Tests that came with WordCraft 9c2d5b45, from `crates/engine/src/cmd/objects/tests.rs`.
#[allow(unused_imports)] // PRE
use super::*;
#[allow(unused_imports)]
use crate::cmd::objects::all_objects;
#[allow(unused_imports)]
use crate::{CmdError, Selection};
#[allow(unused_imports)]
use doc4me_doc::para::InlineObject;
#[allow(unused_imports)]
use doc4me_doc::props::Align;
#[allow(unused_imports)]
use doc4me_doc::{Block, CharProps, Document, Paragraph, Path, para_block};
/// #6644: editing a single parameter in the pane preserves each shape's other
/// parameters. The original command still accepts a replacement effect.
#[test]
fn shape_effect_fields_preserve_each_targets_other_settings() {
    let mut s = Session::new(doc4me_doc::Document::new());
    for (angle, color) in [(12, "112233"), (68, "445566")] {
        s.sel = Selection::caret(s.doc.end_of(StoryRef::Body));
        s.run("insert.shape", &json!({"kind": "rectangle"})).unwrap();
        s.run("shape.effects", &json!({"shadow": {"angle": angle, "color": color}, "glow": {"size": 6, "color": color}, "softEdge": 2})).unwrap();
    }
    s.run("select.objects", &json!({"index": 0})).unwrap();
    s.run("select.addObject", &json!({"index": 1})).unwrap();
    let effects = |s: &Session| {
        all_objects(s)
            .into_iter()
            .map(|(_, o)| {
                let InlineObject::Shape { effects, float, .. } = o else { panic!("expected a shape") };
                assert_eq!(float.effect, effects.extent());
                effects
            })
            .collect::<Vec<_>>()
    };
    let before = effects(&s);
    assert_ne!(before[0], before[1]);
    s.run("shape.effects", &json!({"merge": true, "shadow": {"blur": 13}, "glow": {"size": 16}})).unwrap();
    for (old, new) in before.iter().zip(effects(&s)) {
        let mut expected = *old;
        expected.shadow.as_mut().unwrap().blur = 13.0;
        expected.glow.as_mut().unwrap().size = 16.0;
        assert_eq!(new, expected);
    }
    assert!(s.undo());
    assert_eq!(effects(&s), before);
    s.run("shape.effects", &json!({"shadow": {"blur": 13}})).unwrap();
    let replaced = effects(&s);
    assert_eq!(replaced[0].shadow, replaced[1].shadow);
    assert_eq!(replaced[0].shadow.unwrap().angle, doc4me_doc::effects::Shadow::default().angle);
}
