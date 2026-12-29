use super::*;
use serde_json::Value;
use serde_json::json;

#[test]
fn inspector_direct_formatting_preserves_script_specific_font_names() {
    let labels = direct_list(&json!([
        {"prop": "font", "value": "Georgia"},
        {"prop": "fontCs", "value": "Noto Sans Arabic"},
        {"prop": "fontEa", "value": "Noto Sans CJK JP"}
    ]));
    assert_eq!(labels, ["Font: Georgia", "Complex-script font: Noto Sans Arabic", "East Asian font: Noto Sans CJK JP"]);
}

#[test]
fn symbol_fonts_and_language_tags_are_shown_as_they_are() {
    assert_eq!(one("symFont", json!("Segoe UI Symbol")), "Symbol font: Segoe UI Symbol");
    assert_eq!(one("langEa", json!("ja-JP")), "East Asian language: ja-JP");
    assert_eq!(one("langBidi", json!("ar-SA")), "Complex-script language: ar-SA");
}

pub(crate) fn one(prop: &str, value: Value) -> String {
    describe_props(&[json!({"prop": prop, "value": value})]).remove(0)
}

#[test]
fn kerning_has_a_label_and_a_unit_and_never_the_raw_key() {
    let on = one("kern", json!(12.0));
    assert!(on.contains("12") && on.contains("pt") && !on.contains("kern"), "{on}");
    assert_ne!(one("kern", json!(0.0)), on);
}

#[test]
fn character_indents_are_not_shown_in_points() {
    for key in ["indentLeftChars", "indentRightChars", "indentFirstChars"] {
        let s = one(key, json!(1.5));
        assert!(s.contains("1.5") && !s.contains(" pt") && !s.contains("Chars"), "{s}");
    }
}

/// The names a type's derived `Deserialize` knows its fields by, which are the keys its serialized form uses.
pub(crate) fn serialized_field_names<T: serde::de::DeserializeOwned>() -> &'static [&'static str] {
    struct Fields(&'static [&'static str]);
    #[derive(Debug)]
    struct Found;
    impl std::fmt::Display for Found {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("found")
        }
    }
    impl std::error::Error for Found {}
    impl serde::de::Error for Found {
        fn custom<M: std::fmt::Display>(_: M) -> Self {
            Found
        }
    }
    struct Probe<'a>(&'a mut Fields);
    impl<'de> serde::Deserializer<'de> for Probe<'_> {
        type Error = Found;
        fn deserialize_any<V: serde::de::Visitor<'de>>(self, _: V) -> Result<V::Value, Found> {
            Err(Found)
        }
        fn deserialize_struct<V: serde::de::Visitor<'de>>(self, _: &'static str, fields: &'static [&'static str], _: V) -> Result<V::Value, Found> {
            self.0.0 = fields;
            Err(Found)
        }
        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option unit
            unit_struct newtype_struct seq tuple tuple_struct map enum identifier ignored_any
        }
    }
    let mut fields = Fields(&[]);
    let _ = T::deserialize(Probe(&mut fields));
    fields.0
}

#[test]
fn every_shown_character_and_paragraph_property_has_a_label() {
    use doc4me_doc::{CharProps, ParaProps};
    // Tracked-change bookkeeping, never listed as a property.
    let never_shown = ["ins", "del", "fmtChange", "numChange"];
    let chr = serialized_field_names::<CharProps>();
    let para = serialized_field_names::<ParaProps>();
    assert!(!chr.is_empty() && !para.is_empty());
    let unlabelled: Vec<_> = chr.iter().chain(para).filter(|k| !never_shown.contains(k) && label_for(k).is_none()).collect();
    assert!(unlabelled.is_empty(), "properties shown under their raw key: {unlabelled:?}");
}

#[test]
fn a_zeroed_character_indent_is_left_out_beside_its_point_indent_only() {
    let list = |items: &[(&str, f64)]| describe_props(&items.iter().map(|(k, v)| json!({"prop": k, "value": v})).collect::<Vec<_>>());
    let both = list(&[("indentLeft", 36.0), ("indentLeftChars", 0.0), ("indentFirst", 18.0), ("indentFirstChars", 0.0)]);
    assert_eq!(both.len(), 2, "{both:?}");
    assert!(both.iter().all(|s| !s.contains("characters")), "{both:?}");
    // Alone, non-zero, or next to a different point indent: it stays.
    assert_eq!(list(&[("indentLeftChars", 0.0)]).len(), 1);
    assert_eq!(list(&[("indentLeft", 36.0), ("indentLeftChars", 2.0)]).len(), 2);
    assert_eq!(list(&[("indentRight", 36.0), ("indentLeftChars", 0.0)]).len(), 2);
}
