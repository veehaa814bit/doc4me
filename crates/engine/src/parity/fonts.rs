//! Fonts added at run time: `font.add`, `font.list`, `font.remove`.

use serde_json::json;

use crate::Session;

/// `font.missing`'s fonts, as "font>shownAs".
fn missing_list(s: &mut Session) -> Vec<String> {
    let m = s.run("font.missing", &json!({})).unwrap();
    m["missing"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let shown: Vec<&str> = f["shownAs"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
            format!("{}>{}", f["font"].as_str().unwrap(), shown.join(","))
        })
        .collect()
}

#[test]
fn fonts_that_are_not_installed_are_reported_with_the_font_shown_instead() {
    // A family no system has, with no Serif/Mono in its name: it's drawn in a sans substitute.
    const MISSING: &str = "Doc4Me Nowhere Face";
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("document.setText", &json!({"text": "Bundled\nMissing"})).unwrap();
    s.run("select.all", &json!({})).unwrap();
    s.run("format.font", &json!({"name": "JetBrains Mono"})).unwrap();
    assert!(s.run("format.state", &json!({})).unwrap()["fontShownAs"].is_null(), "a bundled font is installed");
    assert_eq!(missing_list(&mut s), Vec::<String>::new());

    s.run("select.text", &json!({"text": "Missing"})).unwrap();
    s.run("format.font", &json!({"name": MISSING})).unwrap();
    let st = s.run("format.state", &json!({})).unwrap();
    assert_eq!(st["font"], MISSING);
    let shown = st["fontShownAs"].as_str().unwrap_or_default().to_string();
    assert!(!shown.is_empty() && shown != MISSING, "the font box learns the substitute: {st}");
    assert_eq!(missing_list(&mut s), [format!("{MISSING}>{shown}")], "only the missing font, once");

    // A mixed selection has no single font, so nothing to flag in the font box.
    s.run("select.all", &json!({})).unwrap();
    assert!(s.run("format.state", &json!({})).unwrap()["fontShownAs"].is_null());
}
