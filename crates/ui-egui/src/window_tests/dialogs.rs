
/// Scripts and every command that opens a dialog name it: each name opens one.
#[test]
fn every_dialog_name_opens_its_dialog() {
    #[rustfmt::skip]
    let names = [
        "bookmark", "macros", "commands", "icons", "goto", "newLabel", "mergeRecords", "pageSetup", "font", "paragraph", "wordCount",
        "insertTable", "symbol", "crossReference", "markEntry", "insertMergeField", "defineBullet", "customProperties", "recipientList",
        "newRecipientList", "columns", "enclose", "phonetic", "asianTypography", "paragraphSort", "tabs", "borders", "pageBorders", "shading",
        "defineList", "trackChangesOptions", "link", "pasteSpecial", "watermark", "renameDocument", "zoom", "noteOptions", "customizeKeyboard",
        "newStyle", "manageStyles", "templates", "about", "compare", "envelopes", "labels", "dropCap", "hyphenation", "lineNumbers", "language",
        "pageNumbers", "insertChart", "smartArt", "field", "index", "toc", "find", "replace", "customizeRibbon", "customizeQuickAccess",
        "organizer", "dateTime", "caption", "tableOfFigures", "combine",
    ];
    let shut: Vec<&str> = names
        .into_iter()
        .filter(|name| {
            let mut a = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("x")), Default::default());
            crate::dialogs::Dialog::open(name, &mut a).is_none()
        })
        .collect();
    assert!(shut.is_empty(), "no dialog opens for {shut:?}");
}
