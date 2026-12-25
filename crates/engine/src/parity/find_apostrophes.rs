use super::*;

/// #7307: with smart quotes on, a quote typed in Replace with goes in curly by the character
/// before the match, as typing curls it, so finding a straight quote and replacing it with a
/// typed one curls a manuscript's stray quotes in bulk.
#[test]
fn a_quote_typed_in_replace_with_is_curled_by_smart_quotes() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "He said \"hi\" (\"no\") and 'bye' -- don't"}));
    assert_eq!(run(&mut s, "edit.replaceAll", json!({"text": "^034", "with": "\""}))["replaced"], 4);
    assert_eq!(text(&s), "He said “hi” (“no”) and 'bye' -- don't");
    assert_eq!(run(&mut s, "edit.replaceAll", json!({"text": "^039", "with": "'"}))["replaced"], 3);
    assert_eq!(text(&s), "He said “hi” (“no”) and ‘bye’ -- don’t");
    // One undo step each.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(text(&s), "He said “hi” (“no”) and 'bye' -- don't");

    // A match touching the one before it curls by that one's replacement: after an opening
    // double quote a single quote opens too.
    let mut s = super::s();
    run(&mut s, "document.setText", json!({"text": "xx"}));
    assert_eq!(run(&mut s, "edit.replaceAll", json!({"text": "x", "with": "'\""}))["replaced"], 2);
    assert_eq!(text(&s), "‘“‘“");

    // Replace (one at a time) changes only the selected match, so the text before it as it is
    // decides: the second `x` follows an unreplaced `x` and closes.
    let mut s = super::s();
    run(&mut s, "document.setText", json!({"text": "xx"}));
    run(&mut s, "select.range", json!({"anchor": doc4me_doc::Pos::body(0, 1), "focus": doc4me_doc::Pos::body(0, 2)}));
    assert_eq!(run(&mut s, "edit.replace", json!({"text": "x", "with": "'\""}))["replaced"], 1);
    assert_eq!(text(&s), "x’”");
}
