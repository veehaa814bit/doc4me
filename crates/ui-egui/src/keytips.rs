//! Word-style keytips: Alt (or F10) shows letter badges over ribbon tabs, then over a tab's
//! controls; numbered badges also reach the customized Quick Access Toolbar. Typing never
//! reaches the document while active.

use egui::{Align2, CornerRadius, Rect, Stroke, Ui, Vec2};

use crate::WordApp;
use crate::theme::{Tokens, semibold};

/// egui ids the ribbon publishes its keytip state under (accessors, since `Id::new` isn't const).
pub fn phase_id() -> egui::Id {
    egui::Id::unique("wc_keytips_phase")
}
pub fn tab_id() -> egui::Id {
    egui::Id::unique("wc_keytips_tab")
}
pub fn letters_id() -> egui::Id {
    egui::Id::unique("wc_keytips_letters")
}
pub fn rects_id() -> egui::Id {
    egui::Id::unique("wc_keytips_rects")
}

/// A bare Alt press (either Alt key) arms or cancels keytips.
fn is_alt(key: egui::Key) -> bool {
    matches!(key, egui::Key::AltLeft | egui::Key::AltRight)
}

/// What the keytip state machine is showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Keytips off; the ribbon behaves normally.
    #[default]
    Off,
    /// Badges over the tabs.
    Tabs,
    /// Badges over one tab's groups and buttons.
    Commands,
    /// Badges over the File page's list (Alt, F).
    Backstage,
    /// The items of a control's list, picked by their own letters ([`menu_items`]).
    Menu(&'static str),
}

/// Which ribbon item a letter is bound to, and what pressing it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Run a command, optionally with parameters.
    Cmd { id: &'static str, params: serde_json::Value },
    /// Open a dialog by name.
    Dialog { name: &'static str },
    /// Show a list's items, each with its own letter ([`menu_items`]).
    Menu(&'static str),
}

impl Target {
    fn run(self, app: &mut WordApp) {
        match self {
            Target::Cmd { id, params } => {
                let _ = app.run(id, params);
            }
            Target::Dialog { name } => {
                let _ = app.run("ui.dialog", serde_json::json!({ "name": name }));
            }
            Target::Menu(menu) => app.ui.keytips = Phase::Menu(menu),
        }
    }
}

/// The items of a list a keytip opens, with their letters (Word: Alt, R, P, 1, then L for the
/// comments as a list).
fn menu_items(menu: &str) -> Vec<(&'static str, &'static str, Target)> {
    let cmd = |id: &'static str, params: serde_json::Value| Target::Cmd { id, params };
    match menu {
        // Review › Show Comments: beside the text (the balloons) or as a list (the Comments pane).
        "comments" => vec![
            ("C", "Contextual", cmd("view.commentsPane", serde_json::json!({"value": false}))),
            ("L", "List", cmd("view.commentsPane", serde_json::json!({"value": true}))),
        ],
        // Mailings › Finish & Merge.
        "finish" => vec![
            ("E", "Edit Individual Documents…", cmd("mailings.finish", serde_json::json!({}))),
            ("P", "Print Documents…", cmd("mailings.print", serde_json::json!({}))),
        ],
        // Layout › Align.
        "align" => [
            ("L", "Align Left", "left"),
            ("C", "Align Center", "center"),
            ("R", "Align Right", "right"),
            ("T", "Align Top", "top"),
            ("M", "Align Middle", "middle"),
            ("B", "Align Bottom", "bottom"),
        ]
        .into_iter()
        .map(|(letter, label, v)| (letter, label, cmd("arrange.align", serde_json::json!({ "value": v }))))
        .collect(),
        // Review › Language.
        "language" => vec![
            ("L", "Set Proofing Language…", Target::Dialog { name: "language" }),
            ("P", "Language Preferences…", cmd("file.options", serde_json::json!({"pane": "language"}))),
        ],
        _ => Vec::new(),
    }
}

/// Word for Windows' tab letters (Microsoft's keyboard shortcut list: Alt, F opens the File page,
/// G Design, S References, R Review, W View, L Developer). `Help` (dialog-only content) has none;
/// Alt, Q goes to the search box and Alt, F1 opens Help.
const TAB_LETTERS: [(&str, &str); 12] = [
    ("File", "F"),
    ("Home", "H"),
    ("Insert", "N"),
    ("Draw", "D"),
    ("Design", "G"),
    ("Layout", "P"),
    ("References", "S"),
    ("Mailings", "M"),
    ("Review", "R"),
    ("View", "W"),
    ("Developer", "L"),
    ("Help", ""),
];

/// Word's own keytips for controls whose letters don't follow from their names: Home › Clipboard's
/// launcher (F, O); Insert › Object (J, J), SmartArt (M) and WordArt (W); Review › Show Comments
/// (P, 1), Language (U) and Language Preferences (L); View › Read Mode (F).
fn word_letter(tab: &str, tip: &str) -> Option<&'static str> {
    let letters: &[(&str, &str)] = match tab {
        "Home" => &[
            ("Clipboard", "FO"),
            ("Paste", "V"),
            ("Cut", "X"),
            ("Copy", "C"),
            ("Format Painter", "FP"),
            ("Font", "FF"),
            ("Font Size", "FS"),
            ("Increase Font Size", "FG"),
            ("Decrease Font Size", "FK"),
            ("Change Case", "7"),
            ("Clear All Formatting", "E"),
            ("Bold", "1"),
            ("Italic", "2"),
            ("Underline", "3"),
            ("Strikethrough", "4"),
            ("Subscript", "5"),
            ("Superscript", "6"),
            ("Text Effects and Typography", "FT"),
            ("Text Highlight Color", "I"),
            ("Font Color", "FC"),
            ("Font settings", "FN"),
            ("Bullets", "U"),
            ("Numbering", "N"),
            ("Multilevel List", "M"),
            ("Decrease Indent", "AO"),
            ("Increase Indent", "AI"),
            ("Sort", "SO"),
            ("Show/Hide ¶", "8"),
            ("Align Left", "AL"),
            ("Center", "AC"),
            ("Align Right", "AR"),
            ("Justify", "AJ"),
            ("Line and Paragraph Spacing", "K"),
            ("Shading", "H"),
            ("Borders", "B"),
            ("Paragraph settings", "PG"),
            ("More Styles", "L"),
            ("Styles Pane", "FY"),
            ("Find", "FD"),
            ("Replace", "R"),
            ("Select", "SL"),
            ("Dictate", "D"),
        ],
        "Insert" => &[
            ("Cover Page", "V"),
            ("Blank Page", "NP"),
            ("Page Break", "B"),
            ("Table", "T"),
            ("Pictures", "P"),
            ("Shapes", "SH"),
            ("SmartArt", "M"),
            ("Chart", "C"),
            ("Screenshot", "SC"),
            ("Link", "I"),
            ("Bookmark", "K"),
            ("Cross-reference", "RF"),
            ("Header", "H"),
            ("Footer", "O"),
            ("Page Number", "NU"),
            ("Text Box", "X"),
            ("Quick Parts", "Q"),
            ("WordArt", "W"),
            ("Drop Cap", "RC"),
            ("Signature Line", "G"),
            ("Date & Time", "D"),
            ("Object", "JJ"),
            ("Equation", "E"),
            ("Symbol", "U"),
        ],
        "Design" => &[
            ("Themes", "TH"),
            ("Theme Colors", "TC"),
            ("Theme Fonts", "TF"),
            ("Effects", "TE"),
            ("Watermark", "PW"),
            ("Page Color", "PC"),
            ("Page Borders", "PB"),
        ],
        "Layout" => &[
            ("Margins", "M"),
            ("Orientation", "O"),
            ("Size", "SZ"),
            ("Columns", "J"),
            ("Breaks", "B"),
            ("Line Numbers", "LN"),
            ("Hyphenation", "H"),
            ("Page Setup settings", "SP"),
            ("Paragraph settings", "PG"),
            ("Position", "PO"),
            ("Wrap Text", "TW"),
            ("Bring Forward", "AF"),
            ("Send Backward", "AE"),
            ("Selection Pane", "AP"),
            ("Align", "AA"),
            ("Group", "AG"),
            ("Rotate", "AY"),
        ],
        "References" => &[
            ("Table of Contents", "T"),
            ("Add Text", "A"),
            ("Update Table", "U"),
            ("Insert Footnote", "F"),
            ("Insert Endnote", "E"),
            ("Next Footnote", "O"),
            ("Show Notes", "H"),
            ("Footnotes settings", "Q"),
            ("Insert Citation", "C"),
            ("Manage Sources", "M"),
            ("Citation Style", "L"),
            ("Bibliography", "B"),
            ("Insert Caption", "P"),
            ("Insert Table of Figures", "G"),
            ("Update Table of Figures", "V"),
            ("Cross-reference", "RF"),
            ("Mark Entry", "N"),
            ("Insert Index", "X"),
            ("Update Index", "D"),
            ("Mark Citation", "I"),
        ],
        "Mailings" => &[
            ("Envelopes", "E"),
            ("Labels", "L"),
            ("Start Mail Merge", "S"),
            ("Select Recipients", "R"),
            ("Edit Recipient List", "D"),
            ("Highlight Merge Fields", "H"),
            ("Address Block", "A"),
            ("Greeting Line", "G"),
            ("Insert Merge Field", "I"),
            ("Rules", "U"),
            ("Match Fields", "T"),
            ("Preview Results", "P"),
            ("Find Recipient", "N"),
            ("Check for Errors", "K"),
            ("Finish & Merge", "F"),
        ],
        "Review" => &[("Show Comments", "P1"), ("Language", "U"), ("Language Preferences", "L"), ("Track Changes", "G")],
        "View" => &[
            ("Read Mode", "F"),
            ("Print Layout", "P"),
            ("Web Layout", "L"),
            ("Outline", "U"),
            ("Draft", "E"),
            ("Zoom", "Q"),
            ("100%", "J"),
            ("One Page", "1"),
            ("Multiple Pages", "2"),
            ("Page Width", "I"),
            ("New Window", "N"),
            ("Arrange All", "A"),
            ("Split", "S"),
            ("View Side by Side", "B"),
            ("Synchronous Scrolling", "VS"),
            ("Switch Windows", "W"),
            ("Macros", "M"),
        ],
        "Developer" => &[
            ("Rich Text Content Control", "Q"),
            ("Plain Text Content Control", "E"),
            ("Design Mode", "DM"),
            ("Legacy Tools", "N"),
            ("Properties", "L"),
        ],
        "Table Design" => &[("Table Styles", "S"), ("Shading", "H"), ("Borders", "B")],
        "Picture Format" | "Shape Format" => &[
            ("Corrections", "R"),
            ("Color", "I"),
            ("Reset Picture", "Q"),
            ("Picture Styles", "K"),
            ("Picture Border", "SO"),
            ("Shape Fill", "SF"),
            ("Shape Outline", "SO"),
            ("Shape Effects", "SE"),
            ("Text Fill", "TI"),
            ("Text Outline", "TO"),
            ("Text Effects", "TX"),
            ("Position", "PO"),
            ("Wrap Text", "TW"),
            ("Align", "AA"),
            ("Group", "AG"),
            ("Rotate", "AY"),
        ],
        "Table Layout" => &[
            ("Select", "K"),
            ("View Gridlines", "TG"),
            ("Properties", "O"),
            ("Delete", "D"),
            ("Insert Above", "A"),
            ("Insert Below", "E"),
            ("Insert Left", "L"),
            ("Insert Right", "R"),
            ("Merge Cells", "M"),
            ("Split Cells", "P"),
            ("Split Table", "Q"),
            ("AutoFit", "F"),
            ("Align Top Left", "TL"),
            ("Align Top Center", "TC"),
            ("Align Top Right", "TR"),
            ("Align Center Left", "CL"),
            ("Align Center", "CC"),
            ("Align Center Right", "CR"),
            ("Align Bottom Left", "BL"),
            ("Align Bottom Center", "BC"),
            ("Align Bottom Right", "BR"),
            ("Text Direction", "G"),
            ("Cell Margins", "N"),
            ("Sort", "SO"),
            ("Repeat Header Rows", "J"),
            ("Convert to Text", "V"),
            ("Formula", "UL"),
        ],
        _ => &[],
    };
    letters.iter().find(|(name, _)| *name == tip).map(|(_, l)| *l)
}

/// Word's contextual tabs take two letters (Alt, J, T for Table Design), while they show.
const CONTEXT_TAB_LETTERS: [(&str, &str); 8] = [
    ("Table Design", "JT"),
    ("Table Layout", "JL"),
    ("Picture Format", "JP"),
    ("Shape Format", "JD"),
    ("SmartArt Design", "JS"),
    ("Chart Design", "JC"),
    ("Equation", "JE"),
    ("Outlining", "U"),
];

/// Old menu keys: sequences of Word 2003's menus that Word for Windows still takes after Alt, with
/// the command, or the dialog when it starts with `:`. They have no badges, as there, and start
/// only on letters that no tab uses.
const OLD_MENU_KEYS: [(&str, &str); 18] = [
    ("VU", "view.fullScreenView"),
    ("VP", "view.printLayout"),
    ("VW", "view.webLayout"),
    ("VO", "view.outline"),
    ("VN", "view.draft"),
    ("VD", "view.navigationPane"),
    ("VL", "view.ruler"),
    ("VZ", ":zoom"),
    ("EL", "select.all"),
    ("EF", ":find"),
    ("EE", ":replace"),
    ("EG", ":goto"),
    ("IS", ":symbol"),
    ("IPF", "insert.picture"),
    ("OF", ":font"),
    ("OP", ":paragraph"),
    ("TW", "review.wordCount"),
    ("AIT", ":insertTable"),
];

/// The old menu keys that go on from `typed`. Option types accents on a Mac, where there are none.
fn old_menu_keys(typed: &str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let typed = typed.to_string();
    OLD_MENU_KEYS.into_iter().filter(move |(keys, _)| !cfg!(target_os = "macos") && !typed.is_empty() && keys.starts_with(&typed))
}

/// The letter badge for a tab (empty when it has none).
pub fn tab_letter(tab: &str) -> &'static str {
    TAB_LETTERS.iter().chain(&CONTEXT_TAB_LETTERS).find(|(t, _)| *t == tab).map(|(_, l)| *l).unwrap_or("")
}

/// The tabs that carry a badge, in display order.
pub fn badge_tabs(app: &WordApp) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = TAB_LETTERS.iter().filter(|(_, l)| !l.is_empty()).map(|(t, _)| *t).collect();
    v.extend(crate::ribbon::contextual_tabs(&app.session).into_iter().filter(|t| !tab_letter(t).is_empty()));
    v
}

/// Letters Alt+letter already drives elsewhere; only Alt-only (or bare) shortcuts count, so
/// Mod+/Ctrl+/Shift+ shortcuts like ⌘B don't reserve the alphabet.
fn reserved_letters(app: &WordApp) -> Vec<char> {
    let mut v = Vec::new();
    for spec in app.session.registry.all() {
        let Some(sc) = spec.shortcut.split(" / ").next() else { continue };
        if sc.contains("Mod+") || sc.contains("Ctrl+") || sc.contains("Shift+") {
            continue;
        }
        let Some(last) = sc.rsplit('+').next() else { continue };
        let mut cs = last.chars();
        if let Some(c) = cs.next()
            && cs.next().is_none()
            && c.is_ascii_alphanumeric()
        {
            v.push(c.to_ascii_uppercase());
        }
    }
    v
}

/// A command's shortcut letter, but only for Alt+letter shortcuts (the kind a keytip triggers).
fn shortcut_letter(app: &WordApp, id: &str) -> Option<char> {
    let sc = app.session.registry.get(id)?.shortcut;
    let sc = sc.split(" / ").next()?;
    if sc.contains("Mod+") || sc.contains("Ctrl+") || sc.contains("Shift+") {
        return None;
    }
    let mut cs = sc.rsplit('+').next()?.chars();
    let c = cs.next()?;
    (cs.next().is_none() && c.is_ascii_alphanumeric()).then(|| c.to_ascii_uppercase())
}

/// One ribbon control: what it is called and what it does.
struct Control {
    tip: &'static str,
    target: Target,
    /// It is a menu, or has a list that its command needs a choice from.
    menu: bool,
}

/// A tab's controls in the order they are drawn; mirrors `ribbon.rs`, so badges land in order.
fn controls(tab: &str) -> Vec<Control> {
    let c = |tip: &'static str, id: &'static str| Control { tip, target: Target::Cmd { id, params: serde_json::json!({}) }, menu: false };
    // A menu.
    let m = |tip: &'static str, id: &'static str| Control { menu: true, ..c(tip, id) };
    let d = |tip: &'static str, name: &'static str| Control { tip, target: Target::Dialog { name }, menu: false };
    let p = |tip: &'static str, id: &'static str, params: serde_json::Value| Control { tip, target: Target::Cmd { id, params }, menu: false };
    let align = |tip: &'static str, value: &'static str| p(tip, "table.cellAlign", serde_json::json!({ "value": value }));
    match tab {
        "Home" => vec![
            // The Clipboard group's launcher: the Clipboard pane.
            c("Clipboard", "edit.clipboardPane"),
            c("Font", "format.font"),
            c("Font Size", "format.size"),
            c("Increase Font Size", "format.growFont"),
            c("Decrease Font Size", "format.shrinkFont"),
            m("Change Case", "format.changeCase"),
            c("Convert to Thai Digits", "format.thaiDigits"),
            c("Convert to Arabic Digits", "format.arabicDigits"),
            c("Clear All Formatting", "format.clear"),
            c("Phonetic Guide", "format.phonetic"),
            c("Character Border", "format.border"),
            c("Enclose Characters", "format.enclose"),
            m("Character Spacing", "format.spacing"),
            c("Font settings", "format.fontDialog"),
            c("Paragraph settings", "para.dialog"),
            c("Distributed", "para.distribute"),
            c("Thai Distributed", "para.thaiDistribute"),
            c("Asian Layout", "format.horizontalInVertical"),
            c("Left-to-Right Text Direction", "para.ltr"),
            c("Right-to-Left Text Direction", "para.rtl"),
            m("More Styles", "para.style"),
            c("Styles Pane", "styles.pane"),
            c("Paste", "edit.paste"),
            c("Cut", "edit.cut"),
            c("Copy", "edit.copy"),
            c("Format Painter", "edit.formatPainter"),
            c("Bold", "format.bold"),
            c("Italic", "format.italic"),
            c("Underline", "format.underline"),
            c("Strikethrough", "format.strikethrough"),
            c("Subscript", "format.subscript"),
            c("Superscript", "format.superscript"),
            m("Text Effects and Typography", "format.outline"),
            c("Text Highlight Color", "ui.highlighter"),
            m("Font Color", "format.color"),
            c("Bullets", "para.bullets"),
            c("Numbering", "para.numbering"),
            c("Multilevel List", "para.multilevel"),
            c("Decrease Indent", "para.outdent"),
            c("Increase Indent", "para.indent"),
            c("Sort", "para.sort"),
            c("Show/Hide ¶", "view.marks"),
            c("Align Left", "para.alignLeft"),
            c("Center", "para.alignCenter"),
            c("Align Right", "para.alignRight"),
            c("Justify", "para.justify"),
            m("Line and Paragraph Spacing", "para.lineSpacing"),
            m("Shading", "para.shading"),
            m("Borders", "para.borders"),
            d("Find", "find"),
            d("Replace", "replace"),
            m("Select", "select.all"),
            c("Dictate", "tools.dictate"),
            c("Editor", "review.spelling"),
        ],
        "Insert" => vec![
            m("Cover Page", "insert.coverPage"),
            c("Blank Page", "insert.blankPage"),
            c("Page Break", "insert.pageBreak"),
            m("Table", "insert.table"),
            m("Pictures", "insert.picture"),
            m("Shapes", "insert.shape"),
            c("Icons", "insert.icon"),
            c("3D Models", "insert.model3d"),
            c("SmartArt", "insert.smartArt"),
            c("Chart", "insert.chart"),
            m("Screenshot", "insert.screenshot"),
            c("Get Add-ins", "addins.get"),
            c("Online Video", "insert.video"),
            d("Link", "link"),
            d("Bookmark", "bookmark"),
            c("Cross-reference", "insert.crossReference"),
            c("QR Code", "insert.qrCode"),
            c("Comment", "review.newComment"),
            m("Header", "insert.header"),
            m("Footer", "insert.footer"),
            m("Page Number", "insert.pageNumber"),
            c("Text Box", "insert.textBox"),
            m("Quick Parts", "insert.quickParts"),
            m("WordArt", "insert.wordArt"),
            m("Drop Cap", "insert.dropCap"),
            c("Signature Line", "insert.signatureLine"),
            d("Date & Time", "dateTime"),
            c("Object", "insert.object"),
            m("Stamp", "insert.stamp"),
            c("Equation", "insert.equation"),
            m("Symbol", "insert.symbol"),
        ],
        "Draw" => vec![
            c("Select", "draw.select"),
            c("Lasso", "draw.lasso"),
            c("Eraser", "draw.eraser"),
            c("Pen", "draw.pen"),
            c("Pencil", "draw.pencil"),
            c("Highlighter", "draw.highlighter"),
            m("Add Pen", "draw.addPen"),
            m("Thickness", "draw.pen"),
            m("Color", "draw.pen"),
            c("Ink to Shape", "draw.inkToShape"),
            c("Ink to Math", "draw.inkToMath"),
            c("Drawing Canvas", "insert.canvas"),
            c("Ink Replay", "draw.replay"),
        ],
        "Design" => vec![
            m("Themes", "design.theme"),
            m("Theme Colors", "design.themeColors"),
            m("Theme Fonts", "design.themeFonts"),
            m("Paragraph Spacing", "design.paragraphSpacing"),
            m("Scale Font Sizes", "design.scaleFontSizes"),
            c("Effects", "design.effects"),
            c("Set as Default", "design.setDefault"),
            m("Watermark", "design.watermark"),
            m("Page Color", "design.pageColor"),
            c("Page Borders", "design.pageBorders"),
            m("Secrecy and Urgency", "design.officialMarks"),
        ],
        "Layout" => vec![
            c("Page Setup settings", "layout.pageSetup"),
            c("Paragraph settings", "para.dialog"),
            c("Fit One Page", "layout.fitOnePage"),
            c("Object order", "arrange.bringToFront"),
            m("Text Direction", "layout.textDirection"),
            m("Margins", "layout.margins"),
            m("Orientation", "layout.orientation"),
            m("Size", "layout.size"),
            m("Columns", "layout.columns"),
            m("Breaks", "layout.break"),
            m("Line Numbers", "layout.lineNumbers"),
            m("Hyphenation", "layout.hyphenation"),
            m("Position", "arrange.position"),
            m("Wrap Text", "arrange.wrap"),
            c("Bring Forward", "arrange.bringForward"),
            c("Send Backward", "arrange.sendBackward"),
            c("Selection Pane", "ui.selectionPane"),
            Control { tip: "Align", target: Target::Menu("align"), menu: false },
            m("Group", "arrange.group"),
            m("Rotate", "arrange.rotate"),
        ],
        "References" => vec![
            m("Table of Contents", "references.toc"),
            m("Add Text", "references.addText"),
            c("Update Table", "references.updateToc"),
            c("Insert Footnote", "references.footnote"),
            c("Insert Endnote", "references.endnote"),
            c("Next Footnote", "references.nextFootnote"),
            c("Show Notes", "references.notes"),
            c("Footnotes settings", "references.noteOptions"),
            c("Researcher", "references.researcher"),
            m("Insert Citation", "references.citation"),
            c("Manage Sources", "references.sources"),
            m("Citation Style", "references.citationStyle"),
            c("Bibliography", "references.bibliography"),
            c("Insert Caption", "references.caption"),
            c("Insert Table of Figures", "references.tableOfFigures"),
            c("Update Table of Figures", "references.updateFigures"),
            c("Manage Lists", "ui.listsPane"),
            c("Cross-reference", "insert.crossReference"),
            c("Mark Entry", "references.markEntry"),
            c("Insert Index", "references.index"),
            c("Update Index", "references.updateIndex"),
            c("Mark Citation", "references.markCitation"),
            c("Insert Table of Authorities", "references.tableOfAuthorities"),
            c("Update Table", "references.updateAuthorities"),
        ],
        "Mailings" => vec![
            c("Envelopes", "mailings.envelopes"),
            c("Labels", "mailings.labels"),
            m("Start Mail Merge", "mailings.start"),
            m("Select Recipients", "mailings.recipients"),
            c("Edit Recipient List", "mailings.editRecipients"),
            c("Highlight Merge Fields", "mailings.highlightFields"),
            c("Address Block", "mailings.addressBlock"),
            c("Greeting Line", "mailings.greetingLine"),
            c("Insert Merge Field", "mailings.insertField"),
            m("Rules", "mailings.rules"),
            c("Match Fields", "mailings.matchFields"),
            c("Preview Results", "mailings.preview"),
            p("First Record", "mailings.first", serde_json::json!({})),
            p("Previous Record", "mailings.previous", serde_json::json!({})),
            p("Next Record", "mailings.next", serde_json::json!({})),
            p("Last Record", "mailings.last", serde_json::json!({})),
            c("Find Recipient", "mailings.findRecipient"),
            c("Check for Errors", "mailings.checkErrors"),
            Control { tip: "Finish & Merge", target: Target::Menu("finish"), menu: false },
        ],
        "Review" => vec![
            c("Spelling & Grammar", "review.spelling"),
            c("Thesaurus", "review.thesaurus"),
            d("Word Count", "wordCount"),
            c("Read Aloud", "review.readAloud"),
            c("Check Accessibility", "file.accessibility"),
            c("Translate", "review.translate"),
            Control { tip: "Language", target: Target::Menu("language"), menu: false },
            // Not a button of its own (it is in the Language list), but Word gives it a keytip.
            p("Language Preferences", "file.options", serde_json::json!({"pane": "language"})),
            c("New Comment", "review.newComment"),
            m("Delete Comment", "review.deleteComment"),
            c("Previous", "review.previousComment"),
            c("Next", "review.nextComment"),
            Control { tip: "Show Comments", target: Target::Menu("comments"), menu: false },
            c("Track Changes", "review.trackChanges"),
            c("Tracking settings", "review.trackingOptions"),
            m("Display for Review", "review.markup"),
            c("Reviewing Pane", "view.reviewingPane"),
            c("Accept", "review.acceptAndNext"),
            c("Reject", "review.rejectAndNext"),
            c("Previous", "review.previousChange"),
            c("Next", "review.nextChange"),
            c("Compare", "review.compare"),
            c("Restrict Editing", "review.restrict"),
            c("Hide Ink", "review.hideInk"),
        ],
        "View" => vec![
            c("Read Mode", "view.readMode"),
            c("Print Layout", "view.printLayout"),
            c("Web Layout", "view.webLayout"),
            c("Outline", "view.outline"),
            c("Draft", "view.draft"),
            c("Markdown Source", "view.markdownSource"),
            c("Focus", "view.focus"),
            c("Immersive Reader", "view.immersive"),
            c("Vertical", "view.vertical"),
            c("Side to Side", "view.sideToSide"),
            d("Zoom", "zoom"),
            c("100%", "view.zoom100"),
            c("Zoom In", "view.zoomIn"),
            c("Zoom Out", "view.zoomOut"),
            c("Book Pages", "view.bookPages"),
            c("One Page", "view.onePage"),
            c("Multiple Pages", "view.multiplePages"),
            c("Page Width", "view.pageWidth"),
            c("Switch Modes", "view.darkMode"),
            m("Screen Paper Color", "view.paperColor"),
            m("Screen Text Smoothing", "view.textSmoothing"),
            m("Interface Theme", "ui.theme"),
            c("Full Screen View", "view.fullScreenView"),
            c("New Window", "view.newWindow"),
            c("Arrange All", "view.arrangeAll"),
            c("Split", "view.split"),
            c("Full Screen", "view.fullScreen"),
            c("View Side by Side", "view.sideBySide"),
            c("Synchronous Scrolling", "view.syncScroll"),
            m("Switch Windows", "view.switchWindows"),
            c("Macros", "tools.macros"),
            c("Templates", "tools.templates"),
        ],
        "Help" => vec![d("Help", "about"), d("Commands", "commands")],
        "Developer" => vec![
            c("Rich Text Content Control", "developer.richText"),
            c("Plain Text Content Control", "developer.plainText"),
            c("Picture Content Control", "developer.picture"),
            c("Building Block Gallery Content Control", "developer.buildingBlock"),
            c("Check Box Content Control", "developer.checkBox"),
            c("Combo Box Content Control", "developer.comboBox"),
            c("Drop-Down List Content Control", "developer.dropDown"),
            c("Date Picker Content Control", "developer.datePicker"),
            c("Repeating Section Content Control", "developer.repeatingSection"),
            m("Legacy Tools", "developer.formField"),
            c("Design Mode", "developer.designMode"),
            c("Properties", "developer.properties"),
        ],
        "Table Design" => vec![
            m("Table Styles", "table.style"),
            m("Shading", "table.shading"),
            m("Borders", "table.borders"),
            c("Border Painter", "table.borderPainter"),
        ],
        "Picture Format" => vec![
            m("Corrections", "picture.corrections"),
            m("Color", "picture.color"),
            m("Icon Color", "picture.iconColor"),
            m("Transparency", "picture.transparency"),
            c("Change Picture", "ui.changePicture"),
            c("Reset Picture", "picture.reset"),
            m("Picture Styles", "picture.style"),
            m("Picture Border", "picture.border"),
            c("Alt Text", "view.altTextPane"),
            m("Position", "arrange.position"),
            m("Wrap Text", "arrange.wrapText"),
            m("Rotate", "arrange.rotate"),
            m("Align", "arrange.align"),
            m("Group", "arrange.group"),
            c("Size settings", "picture.size"),
        ],
        "Shape Format" => vec![
            m("Shape Fill", "shape.fill"),
            m("Shape Outline", "shape.outline"),
            m("Shape Effects", "shape.effects"),
            c("Alt Text", "view.altTextPane"),
            m("Drawing Canvas", "canvas.fit"),
            m("WordArt Styles", "wordArt.style"),
            m("Text Fill", "wordArt.textFill"),
            m("Text Outline", "wordArt.textOutline"),
            m("Text Effects", "wordArt.transform"),
            m("Text Direction", "shape.textDirection"),
            m("Align Text", "shape.alignText"),
            c("Create Link", "ui.linkTextBox"),
            m("Position", "arrange.position"),
            m("Wrap Text", "arrange.wrapText"),
            m("Rotate", "arrange.rotate"),
            m("Align", "arrange.align"),
            c("Lock", "shape.lock"),
            c("Size settings", "shape.size"),
        ],
        "SmartArt Design" => vec![
            m("Add Shape", "smartArt.addShape"),
            c("Promote", "smartArt.promote"),
            c("Demote", "smartArt.demote"),
            c("Text Pane", "smartArt.textPane"),
            m("Change Layout", "smartArt.layout"),
            m("Change Colors", "smartArt.colors"),
            c("Reset Graphic", "smartArt.reset"),
        ],
        "Chart Design" => vec![
            m("Chart Title", "chart.title"),
            m("Legend", "chart.legend"),
            m("Data Labels", "chart.dataLabels"),
            c("Edit Data", "chart.editData"),
            c("Change Chart Type", "chart.type"),
        ],
        "Equation" => vec![
            m("Equation", "insert.equation"),
            p("Type equations in the linear format (UnicodeMath)", "equation.inputFormat", serde_json::json!({"format": "unicode"})),
            p("Type equations in LaTeX", "equation.inputFormat", serde_json::json!({"format": "latex"})),
            m("Convert", "equation.convert"),
            c("Normal Text", "equation.normalText"),
            m("All symbol sets", "equation.insertSymbol"),
            p("Show the equation on a line of its own", "equation.display", serde_json::json!({"value": true})),
            p("Show the equation in the line of text", "equation.display", serde_json::json!({"value": false})),
            c("Number", "equation.number"),
            m("Justification", "equation.justify"),
            d("Recognized Functions…", "mathFunctions"),
            c("Close Equation", "equation.exit"),
        ]
        .into_iter()
        .chain(doc4me_engine::math_gallery::STRUCTURES.iter().map(|g| m(g.label, "equation.insertStructure")))
        .collect(),
        "Outlining" => vec![
            c("Promote to Heading 1", "outline.promoteToHeading1"),
            c("Promote", "outline.promote"),
            c("Level", "outline.level"),
            c("Demote", "outline.demote"),
            c("Demote to Body Text", "outline.demoteToBody"),
            c("Move Up", "outline.moveUp"),
            c("Move Down", "outline.moveDown"),
            c("Expand", "outline.expand"),
            c("Collapse", "outline.collapse"),
            c("Show Level", "outline.showLevel"),
            c("Close Outline View", "outline.close"),
        ],
        "Table Layout" => vec![
            m("Select", "table.selectCell"),
            c("View Gridlines", "table.viewGridlines"),
            c("Properties", "table.properties"),
            c("Draw Table", "table.draw"),
            c("Eraser", "table.eraser"),
            m("Delete", "table.deleteCells"),
            c("Insert Above", "table.insertRowAbove"),
            c("Insert Below", "table.insertRowBelow"),
            c("Insert Left", "table.insertColumnLeft"),
            c("Insert Right", "table.insertColumnRight"),
            c("Merge Cells", "table.merge"),
            c("Split Cells", "table.split"),
            c("Split Table", "table.splitTable"),
            m("AutoFit", "table.autofit"),
            c("Distribute Rows", "table.distributeRows"),
            c("Distribute Columns", "table.distributeColumns"),
            align("Align Top Left", "topLeft"),
            align("Align Top Center", "topCenter"),
            align("Align Top Right", "topRight"),
            align("Align Center Left", "centerLeft"),
            align("Align Center", "center"),
            align("Align Center Right", "centerRight"),
            align("Align Bottom Left", "bottomLeft"),
            align("Align Bottom Center", "bottomCenter"),
            align("Align Bottom Right", "bottomRight"),
            c("Text Direction", "table.textDirection"),
            c("Cell Margins", "table.cellMargins"),
            c("Sort", "table.sort"),
            c("Repeat Header Rows", "table.repeatHeader"),
            c("Convert to Text", "table.toText"),
            c("Formula", "table.formula"),
        ],
        _ => Vec::new(),
    }
}

/// The badge letter for every control of a tab, in drawing order.
/// A command keeps its own `Alt+letter` shortcut letter; the rest take a free name/word
/// initial, then any free letter — never a reserved or already-assigned one.
fn letters_for(app: &WordApp, tab: &str) -> Vec<String> {
    let reserved = reserved_letters(app);
    let ctrls = controls(tab);
    let n = ctrls.len();
    let mut out: Vec<Option<String>> = vec![None; n];
    // A badge no other one starts with, or starts: the first would act before the second is typed.
    fn free(out: &[Option<String>], badge: &str) -> bool {
        !out.iter().flatten().any(|o| o.starts_with(badge) || badge.starts_with(o.as_str()))
    }

    // Candidate letters for a control: its own shortcut letter, then its name's letters, then
    // the initials of its words — all uppercase, alphanumeric only.
    let candidates = |ctl: &Control, own: Option<char>| -> Vec<char> {
        let mut v = Vec::new();
        v.extend(own);
        let words: Vec<&str> = ctl.tip.split_whitespace().filter(|w| w.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())).collect();
        if let Some(w) = words.first() {
            v.extend(w.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()));
        }
        if words.len() > 1 {
            v.extend(words.iter().map(|w| w.chars().next().unwrap_or(' ')).filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()));
        }
        v
    };

    let id_of = |ctl: &Control| match &ctl.target {
        Target::Cmd { id, .. } => *id,
        Target::Dialog { .. } => "ui.dialog",
        Target::Menu(_) => "ui.menu",
    };

    // Pass 0: Word's own keytips.
    for (i, ctl) in ctrls.iter().enumerate() {
        if let Some(l) = word_letter(tab, ctl.tip)
            && free(&out, l)
        {
            out[i] = Some(l.to_string());
        }
    }
    // Pass 1: own shortcut letters. First-come keeps it if two commands somehow share a letter.
    for (i, ctl) in ctrls.iter().enumerate() {
        if out[i].is_some() {
            continue;
        }
        if let Some(c) = shortcut_letter(app, id_of(ctl))
            && free(&out, &c.to_string())
        {
            out[i] = Some(c.to_string());
        }
    }
    // Pass 2: name-derived letters for everything still unassigned.
    for (i, ctl) in ctrls.iter().enumerate() {
        if out[i].is_some() {
            continue;
        }
        let own = shortcut_letter(app, id_of(ctl));
        // With more controls to come than letters left, one letter stays to start two-letter badges.
        let left = ('A'..='Z').filter(|c| free(&out, &c.to_string()) && !reserved.contains(c)).count();
        let crowded = out.iter().filter(|o| o.is_none()).count() > left;
        let chosen = candidates(ctl, own)
            .into_iter()
            .find(|c| free(&out, &c.to_string()) && !reserved.contains(c) && (left > 1 || !crowded))
            .or_else(|| ('A'..='Z').find(|c| free(&out, &c.to_string()) && !reserved.contains(c) && (left > 1 || !crowded)));
        match chosen {
            Some(c) => out[i] = Some(c.to_string()),
            None => {
                // Two letters: the name's own where they are free. The "?n" form keeps assignment
                // total rather than panicking.
                let name: Vec<char> = candidates(ctl, own);
                let first = |a: &char| !reserved.contains(a);
                let two = name
                    .iter()
                    .filter(|a| first(a))
                    .flat_map(|a| name.iter().map(move |b| format!("{a}{b}")))
                    .chain(('A'..='Z').filter(first).flat_map(|a| ('A'..='Z').map(move |b| format!("{a}{b}"))))
                    .find(|s| free(&out, s));
                out[i] = Some(two.unwrap_or_else(|| format!("?{}", out.iter().flatten().count())));
            }
        }
    }
    out.into_iter().map(|o| o.unwrap_or_default()).collect()
}

/// Pure letter assignment `(tab letters, per-tab control letters)`, for tests without a window.
#[cfg(test)]
fn letters(app: &WordApp) -> (Vec<(&'static str, String)>, Vec<(String, Vec<String>)>) {
    let tabs = badge_tabs(app).into_iter().map(|t| (t, tab_letter(t).to_string())).collect();
    let cmds = crate::ribbon::TABS
        .iter()
        .filter(|t| !tab_letter(t).is_empty() || crate::ribbon::in_table_public(app))
        .map(|t| ((*t).to_string(), letters_for(app, t)))
        .collect();
    (tabs, cmds)
}

/// A tab's controls by name with their badges.
#[cfg(test)]
pub(crate) fn tips(app: &WordApp, tab: &str) -> Vec<(&'static str, String)> {
    controls(tab).iter().map(|c| c.tip).zip(letters_for(app, tab)).collect()
}

/// The badge of one of a tab's controls.
#[cfg(test)]
pub(crate) fn letter(app: &WordApp, tab: &str, control: &str) -> String {
    tips(app, tab).into_iter().find(|(tip, _)| *tip == control).map(|(_, l)| l).unwrap_or_default()
}

/// A keytip control as the ribbon needs to see it: its tooltip and its command id.
pub struct ControlInfo {
    pub tip: &'static str,
    pub id: &'static str,
}

/// A tab's badgeable controls in drawing order, for the widgets to find their own badges.
pub fn controls_public(tab: &str) -> Vec<ControlInfo> {
    controls(tab)
        .into_iter()
        .map(|c| ControlInfo {
            tip: c.tip,
            id: match &c.target {
                Target::Cmd { id, .. } => id,
                Target::Dialog { .. } => "ui.dialog",
                Target::Menu(_) => "ui.menu",
            },
        })
        .collect()
}

/// Which of the tab's controls a ribbon button is: the one with its command and name, else with one
/// of them. `name` is the English one: what is drawn is translated.
pub(crate) fn control_at(tab: &str, id: &str, name: &str) -> Option<usize> {
    let controls = controls_public(tab);
    let same_id = |c: &ControlInfo| c.id == id && !matches!(id, "" | "ui.dialog");
    controls
        .iter()
        .position(|c| same_id(c) && c.tip == name)
        .or_else(|| controls.iter().position(|c| c.tip == name))
        .or_else(|| controls.iter().position(same_id))
}

/// A control of the open tab chosen by its keytip or in the command search: the ribbon does what a
/// click on it does when it draws it next. So a menu opens (its command alone would fail, or put the
/// first of its choices in), and Font Color gives the colour the button shows.
#[derive(Clone)]
struct Press {
    tab: String,
    at: usize,
    /// Open the list beside a split button instead of running its command.
    list: bool,
    /// Passes left to be drawn in; then the command runs by itself.
    left: u8,
}

fn press_id() -> egui::Id {
    egui::Id::unique("wc_keytips_press")
}

fn press(app: &mut WordApp, ctx: &egui::Context, tab: String, at: usize, list: bool) {
    // Focus hides the ribbon again when the keytips end; the menu needs it.
    app.ribbon_dropped = app.session.view.focus_mode;
    ctx.data_mut(|d| d.insert_temp(press_id(), Press { tab, at, list, left: 3 }));
    ctx.request_repaint();
}

/// How the button being drawn was chosen, once: `Some(true)` opens its list.
pub(crate) fn pressed(ctx: &egui::Context, id: &str, name: &str) -> Option<bool> {
    let p = ctx.data(|d| d.get_temp::<Press>(press_id()))?;
    // The same buttons also make the floating toolbar.
    if !crate::ribbon_keys::is_recording(ctx) || control_at(&p.tab, id, name) != Some(p.at) {
        return None;
    }
    ctx.data_mut(|d| d.remove::<Press>(press_id()));
    Some(p.list)
}

/// A chosen control that the ribbon hasn't drawn (it has no button, or is off): its command runs.
fn finish_press(app: &mut WordApp, ctx: &egui::Context) {
    let Some(mut p) = ctx.data(|d| d.get_temp::<Press>(press_id())) else { return };
    if p.left > 0 {
        p.left -= 1;
        ctx.data_mut(|d| d.insert_temp(press_id(), p));
        ctx.request_repaint();
        return;
    }
    ctx.data_mut(|d| d.remove::<Press>(press_id()));
    if let Some(control) = controls(&p.tab).into_iter().nth(p.at) {
        control.target.run(app);
    }
}

/// Opens the ribbon menu of a command that is one, on the tab it is on. False when it has none.
pub(crate) fn open_menu(app: &mut WordApp, id: &str) -> bool {
    let at = menu_of(app, id);
    open_list(app, id, at)
}

/// Opens the list beside a command's button (Multilevel List runs by itself, and has one).
pub(crate) fn open_list_of(app: &mut WordApp, id: &str) -> bool {
    let at = button_of(app, id);
    open_list(app, id, at)
}

fn open_list(app: &mut WordApp, id: &str, at: Option<(&'static str, usize)>) -> bool {
    if let Some(ctx) = app.ctx.clone()
        && !app.session.view.full_screen_view
        && !app.session.view.read_mode
        && crate::widgets::enabled(app, id)
        && let Some((tab, at)) = at
    {
        let _ = app.run("ui.tab", serde_json::json!({ "tab": tab }));
        if app.ui.tab == tab {
            press(app, &ctx, tab.to_string(), at, true);
            return true;
        }
    }
    false
}

/// The tab, of those that show, with a menu for the command, and which of its controls that is.
pub(crate) fn menu_of(app: &WordApp, id: &str) -> Option<(&'static str, usize)> {
    button_of(app, id).filter(|(tab, at)| controls(tab).get(*at).is_some_and(|c| c.menu))
}

/// The tab, of those that show, with a button for the command, and which of its controls that is.
fn button_of(app: &WordApp, id: &str) -> Option<(&'static str, usize)> {
    let hidden: Vec<String> = app.session.ribbon.tabs().iter().filter(|t| t.hidden).map(|t| t.name.clone()).collect();
    badge_tabs(app).into_iter().filter(|tab| !hidden.iter().any(|h| h == tab)).find_map(|tab| {
        // The first is the command's own: Pen is no menu, though Thickness beside it is about the pen too.
        let at = controls(tab).iter().position(|c| matches!(c.target, Target::Cmd { id: i, .. } if i == id))?;
        Some((tab, at))
    })
}

/// A keytip badge: letters or toolbar numbers, high contrast in both themes.
pub fn badge(ui: &Ui, rect: Rect, letter: &str) {
    let count = letter.chars().count();
    if count == 0 || count > 4 {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let font = semibold(if count > 3 { 8.5 } else { 10.0 });
    let width = ui.ctx().fonts_mut(|f| f.layout_no_wrap(letter.to_string(), font.clone(), t.on_accent).size().x);
    let r = Rect::from_min_size(rect.min + Vec2::new(2.0, 1.0), Vec2::new((width + 4.0).max(15.0), 15.0));
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(3), t.accent);
    p.rect_stroke(r, CornerRadius::same(3), Stroke::new(1.0, t.menu), egui::StrokeKind::Inside);
    p.text(r.center(), Align2::CENTER_CENTER, letter, font, t.on_accent);
}

/// Record a tab badge over a tab's real rect, called as each tab is laid out.
pub fn record_tab(rect: Rect, tab: &str, out: &mut Vec<(Rect, String)>) {
    let l = tab_letter(tab);
    if !l.is_empty() {
        out.push((rect, l.to_string()));
    }
}

/// Handle a key while keytips are showing. Returns true when the key was consumed.
pub fn handle_key(app: &mut WordApp, key: egui::Key) -> bool {
    if app.ui.keytips != Phase::Off {
        match key {
            egui::Key::Escape => {
                app.ui.keytips = Phase::Off;
            }
            k if is_alt(k) => {
                let first = first_phase(app);
                app.ui.keytips = if app.ui.keytips == first { Phase::Off } else { first };
            }
            k => {
                let Some(name) = keys::key_name(k).map(|n| n.to_ascii_uppercase()) else {
                    // A key with no keytip cancels the mode.
                    app.ui.keytips = Phase::Off;
                    app.ui.keytip_prefix.clear();
                    return true;
                };
                // The title bar: Alt, Z, A switches AutoSave and Alt, Z, F AutoFormat; Alt, B saves
                // under another name or in another place (Word renames the document there).
                if app.ui.keytips == Phase::Tabs && app.ui.keytip_prefix == "Z" {
                    app.ui.keytips = Phase::Off;
                    app.ui.keytip_prefix.clear();
                    if name == "A" {
                        crate::chrome::press_autosave(app);
                    } else if name == "F" {
                        crate::chrome::press_autoformat(app);
                    }
                    return true;
                }
                if app.ui.keytips == Phase::Tabs && app.ui.keytip_prefix.is_empty() && name == "Z" {
                    app.ui.keytip_prefix = name;
                    return true;
                }
                if app.ui.keytips == Phase::Tabs && app.ui.keytip_prefix.is_empty() && name == "B" {
                    app.ui.keytips = Phase::Off;
                    let _ = app.save_as(crate::file_dialogs::AfterSave::Nothing);
                    return true;
                }
                let first = app.ui.keytip_prefix.chars().next().or_else(|| name.chars().next());
                if app.ui.keytips == Phase::Tabs && first.is_some_and(|c| c.is_ascii_digit()) {
                    qat_key(app, &name);
                    return true;
                }
                // Alt, Q: the search box; Alt, F1: Help.
                if app.ui.keytips == Phase::Tabs && (name == "Q" || name == "F1") {
                    app.ui.keytips = Phase::Off;
                    app.ui.keytip_prefix.clear();
                    let _ = app.run("ui.dialog", serde_json::json!({ "name": if name == "Q" { "commands" } else { "about" } }));
                    return true;
                }
                match app.ui.keytips {
                    Phase::Tabs => {
                        let typed = format!("{}{name}", app.ui.keytip_prefix);
                        let tabs = badge_tabs(app);
                        if let Some(tab) = tabs.iter().copied().find(|tab| tab_letter(tab) == typed) {
                            let _ = app.run("ui.tab", serde_json::json!({ "tab": tab }));
                            app.ui.keytips = match tab {
                                "File" => Phase::Backstage,
                                _ if controls(tab).is_empty() => Phase::Off,
                                _ => Phase::Commands,
                            };
                            // A tab whose commands have no letters takes the focus: the arrow keys go through them.
                            if tab != "File"
                                && app.ui.keytips == Phase::Off
                                && let Some(ctx) = &app.ctx
                            {
                                crate::ribbon_keys::enter(ctx, egui::Key::ArrowUp, false);
                            }
                        } else if let Some((_, id)) = old_menu_keys(&typed).find(|(keys, _)| *keys == typed) {
                            app.ui.keytips = Phase::Off;
                            let _ = match id.strip_prefix(':') {
                                Some(dialog) => app.run("ui.dialog", serde_json::json!({ "name": dialog })),
                                None => app.run(id, serde_json::json!({})),
                            };
                        } else {
                            // A letter that leads nowhere does nothing, as in Word: the badges stay,
                            // and the next letter isn't typed into the text.
                            if tabs.iter().any(|tab| tab_letter(tab).starts_with(&typed)) || old_menu_keys(&typed).next().is_some() {
                                app.ui.keytip_prefix = typed;
                            }
                            return true;
                        }
                    }
                    Phase::Commands => {
                        // Two-letter badges (Object is J, J) wait for their second letter.
                        let tab = app.ui.tab.clone();
                        let typed = format!("{}{name}", app.ui.keytip_prefix);
                        let ls = letters_for(app, &tab);
                        let ctrls = controls(&tab);
                        let pending = ls.iter().any(|l| l.len() > typed.len() && l.starts_with(&typed));
                        let hit = ctrls.into_iter().zip(ls).enumerate().find(|(_, (_, l))| *l == typed).map(|(at, (ctl, _))| (at, ctl.target));
                        let Some((at, t)) = hit else {
                            if pending {
                                app.ui.keytip_prefix = typed;
                            }
                            return true;
                        };
                        app.ui.keytips = Phase::Off;
                        match (&t, app.ctx.clone()) {
                            (Target::Cmd { .. }, Some(ctx)) => press(app, &ctx, tab, at, false),
                            _ => t.run(app),
                        }
                    }
                    Phase::Backstage => {
                        // Enter, Home and the like are for the page.
                        if name.chars().count() > 1 {
                            app.ui.keytips = Phase::Off;
                            return false;
                        }
                        // V, the old Print Preview, goes to Print too.
                        let letter = if name == "V" { "P" } else { name.as_str() };
                        // A letter without a page does nothing: the badges stay.
                        let Some((page, _)) = crate::backstage::KEYTIPS.iter().find(|(_, l)| *l == letter) else { return true };
                        app.ui.keytips = Phase::Off;
                        crate::backstage::go(app, page);
                    }
                    Phase::Menu(menu) => {
                        let Some((_, _, t)) = menu_items(menu).into_iter().find(|(l, _, _)| *l == name) else { return true };
                        app.ui.keytips = Phase::Off;
                        t.run(app);
                    }
                    Phase::Off => {}
                }
            }
        }
        app.ui.keytip_prefix.clear();
        return true;
    }
    false
}

/// The first nine buttons use one digit. Further buttons use a leading zero and equally wide
/// numbers, so no complete badge is the prefix of another, even for the maximum-size toolbar.
pub(crate) fn qat_label(index: usize, count: usize) -> String {
    if index < 9 {
        (index + 1).to_string()
    } else {
        let width = count.saturating_sub(9).to_string().len();
        format!("0{:0width$}", index.saturating_sub(8))
    }
}

fn qat_key(app: &mut WordApp, name: &str) {
    app.ui.keytip_prefix.push_str(name);
    let ids = app.session.ribbon.qat();
    let mut hit = None;
    let mut pending = false;
    for (index, id) in ids.iter().enumerate() {
        let label = qat_label(index, ids.len());
        if label == app.ui.keytip_prefix {
            hit = Some((*id).to_string());
            break;
        }
        pending |= label.starts_with(&app.ui.keytip_prefix);
    }
    if hit.is_some() || !pending {
        app.ui.keytips = Phase::Off;
        app.ui.keytip_prefix.clear();
        if let Some(id) = hit
            && crate::chrome::qat_enabled(app, &id)
        {
            let _ = app.run(&id, serde_json::json!({}));
        }
    }
}

/// Alt (or F10) turns keytips on: the first press shows the tab badges.
pub fn activate(app: &mut WordApp) {
    if app.ui.keytips == Phase::Backstage && !app.ui.backstage {
        app.ui.keytips = Phase::Off;
    }
    if app.ui.keytips_enabled && app.ui.keytips == Phase::Off {
        app.ui.keytip_prefix.clear();
        app.ui.keytips = first_phase(app);
    }
}

use crate::keys;

/// Whether `key` pressed with Alt starts a KeyTip sequence: a letter of a tab, of the File page or
/// of an old menu, when Alt with it is no shortcut of its own.
fn leads_somewhere(app: &WordApp, key: egui::Key) -> bool {
    let Some(name) = keys::key_name(key).filter(|_| keys::is_letter(key)) else { return false };
    let name = name.to_ascii_uppercase();
    if app.session.keymap.resolve(&app.session.registry, &format!("Alt+{name}")).is_some() {
        return false;
    }
    if app.ui.backstage {
        return name == "V" || crate::backstage::KEYTIPS.iter().any(|(_, letter)| *letter == name);
    }
    badge_tabs(app).into_iter().any(|tab| tab_letter(tab).starts_with(&name)) || old_menu_keys(&name).next().is_some()
}

/// What Alt shows first: the File page's own badges while it covers the tabs.
fn first_phase(app: &WordApp) -> Phase {
    if app.ui.backstage { Phase::Backstage } else { Phase::Tabs }
}

/// Keytips are suppressed while a modal dialog is open (over the File page also a file dialog), or
/// while a text field (not the canvas) has focus; the canvas lets Alt open keytips and
/// `canvas_events` swallows typing while they show. On the File page Alt is no part of a text.
pub fn suppressed(app: &WordApp, ctx: &egui::Context) -> bool {
    if app.ui.backstage {
        return !app.ui.keytips_enabled || app.modal_open() || app.file_dialog_open();
    }
    // (A button or a menu with the keyboard types nothing.)
    !app.ui.keytips_enabled || app.dialog.is_some() || (ctx.text_edit_focused() && !app.canvas.focused)
}

/// Native backends report Alt through both key and modifier events, in either order. Track
/// the transition once; the key-up event can still carry the old `alt: true` modifier state.
/// `dragging`: a mouse button is held, so Alt belongs to the drag (it frees an object from the
/// guides) and is no tap.
fn alt_transition(app: &mut WordApp, pressed: bool, modifiers: egui::Modifiers, dragging: bool) -> bool {
    let other_modifier = modifiers.ctrl || modifiers.shift || modifiers.command || modifiers.mac_cmd;
    if pressed {
        if !app.ui.alt_pressed {
            app.ui.alt_chord_used = false;
        }
        app.ui.alt_pressed = true;
        app.ui.alt_chord_used |= other_modifier || dragging;
        false
    } else {
        let released = std::mem::take(&mut app.ui.alt_pressed);
        released && !std::mem::take(&mut app.ui.alt_chord_used) && !other_modifier
    }
}

/// Read keytip input every frame, before layout, so the frame paints the new state. Suppression
/// cancels keytips so letters reach the text; Alt still reaches the rest of the UI (the
/// registry's Alt+letter shortcuts are untouched).
///
/// Keytips arm on a bare Alt *release* with no key pressed in between — the same chord Word
/// uses. On macOS they never arm from Alt at all, because Option is how you type accented
/// characters there and hijacking it would swallow the next letter.
pub fn logic(app: &mut WordApp, ctx: &egui::Context) {
    finish_press(app, ctx);
    if suppressed(app, ctx) || !ctx.input(|i| i.focused) {
        app.ui.keytips = Phase::Off;
        app.ui.keytip_prefix.clear();
        app.ui.alt_pressed = false;
        app.ui.alt_chord_used = false;
        app.keytip_rects.clear();
        ctx.data_mut(|d| {
            d.insert_temp(phase_id(), Phase::Off);
            d.remove::<Vec<(Rect, String)>>(rects_id());
        });
        return;
    }
    // Opening or closing the File page ends the badges of what it covered or was: the next letter is typed.
    if app.ui.keytips != Phase::Off && (app.ui.keytips == Phase::Backstage) != app.ui.backstage {
        app.ui.keytips = Phase::Off;
        app.ui.keytip_prefix.clear();
    }
    // On a Mac, in a browser too, Option+key types accents: Alt must never arm keytips there.
    let alt_arms = keys::alt_codes_supported(ctx);
    let events: Vec<egui::Event> = ctx.input(|i| i.events.clone());
    let dragging = ctx.input(|i| i.pointer.any_down());
    let mut other_key = false;
    let mut alt_released = false;
    let mut f10 = false;
    for e in &events {
        match e {
            egui::Event::Key { key, pressed, modifiers, .. } => {
                if *key == egui::Key::AltRight && *pressed && !modifiers.alt {
                    // AltGr on most layouts: the third level of the keys, not Alt. Where the
                    // right key is Alt, the modifiers event that comes with it says so.
                } else if is_alt(*key) {
                    alt_released |= alt_transition(app, *pressed, *modifiers, dragging);
                } else if *pressed {
                    other_key = true;
                    app.ui.alt_chord_used = true;
                    if *key == egui::Key::F10 && !modifiers.any() {
                        f10 = true;
                    }
                }
            }
            egui::Event::ModifiersChanged(modifiers) => {
                alt_released |= alt_transition(app, modifiers.alt, *modifiers, dragging);
            }
            egui::Event::PointerButton { pressed: true, .. } => {
                other_key = true;
                app.ui.alt_chord_used = true;
            }
            _ => {}
        }
    }
    // Route letter/navigation keys to the keytips while they are showing. Tab and the arrow keys
    // leave them for the ribbon's own keyboard focus (`ribbon_keys`).
    let mut consumed = Vec::new();
    for e in &events {
        if let egui::Event::Key { key: egui::Key::F10, pressed: true, modifiers, .. } = e
            && app.ui.keytips != Phase::Off
            && modifiers.alt
            && modifiers.shift
            && !modifiers.command
            && !modifiers.ctrl
            && app.canvas.focused
            && app.dialog.is_none()
        {
            app.ui.keytips = Phase::Off;
            app.ui.keytip_prefix.clear();
            continue;
        }
        if let egui::Event::Key { key, pressed: true, modifiers, .. } = e
            && app.ui.keytips != Phase::Off
            && crate::ribbon_keys::enters_ribbon(*key)
            && !modifiers.alt
            && !modifiers.command
            && !modifiers.ctrl
        {
            // On the File page these keys go through its own list and controls.
            let page = std::mem::take(&mut app.ui.keytips) == Phase::Backstage;
            app.ui.keytip_prefix.clear();
            if page {
                continue;
            }
            crate::ribbon_keys::enter(ctx, *key, modifiers.shift);
            consumed.push(*key);
            continue;
        }
        // Alt kept down with a tab's letter goes there at once: Alt+F, Alt+H.
        if let egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } = e
            && alt_arms
            && app.ui.keytips == Phase::Off
            && modifiers.alt
            && !(modifiers.shift || modifiers.ctrl || modifiers.command)
            && leads_somewhere(app, *key)
        {
            activate(app);
            egui::Popup::close_all(ctx);
        }
        if let egui::Event::Key { key, pressed: true, modifiers, .. } = e
            && app.ui.keytips != Phase::Off
            && !is_alt(*key)
            && (*key != egui::Key::F10 || modifiers.any())
            && handle_key(app, *key)
        {
            consumed.push(*key);
        }
    }
    // A badge can turn the mode off before canvas_events runs. Consume both the key and its
    // text event now, or the digit/letter would also be typed into the document (#620).
    if !consumed.is_empty() {
        ctx.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Key { key, pressed: true, .. } => !consumed.contains(key),
                egui::Event::Text(_) => false,
                _ => true,
            });
        });
    }
    if alt_arms && alt_released && !other_key {
        let first = first_phase(app);
        app.ui.keytips = if app.ui.keytips == first { Phase::Off } else { first };
        app.ui.keytip_prefix.clear();
        // An open menu goes: the letters are for the ribbon.
        egui::Popup::close_all(ctx);
    } else if f10 {
        activate(app);
        egui::Popup::close_all(ctx);
    }
    if app.ui.keytips == Phase::Off {
        app.ui.keytip_prefix.clear();
    }
    // A list a keytip opened shows its letters under its control (whose badge was drawn last
    // frame).
    match app.ui.keytips {
        Phase::Menu(menu) if app.keytip_menu_at.is_none() => {
            let tab = app.ui.tab.clone();
            let letter = controls(&tab).iter().position(|c| c.target == Target::Menu(menu)).and_then(|i| letters_for(app, &tab).get(i).cloned());
            let rects: Vec<(Rect, String)> = ctx.data(|d| d.get_temp::<Vec<(Rect, String)>>(rects_id())).unwrap_or_default();
            app.keytip_menu_at = rects.iter().find(|(_, l)| Some(l) == letter.as_ref()).map(|(r, _)| r.left_bottom() + Vec2::new(0.0, 2.0));
        }
        Phase::Menu(_) => {}
        _ => app.keytip_menu_at = None,
    }
    // Publish the state the ribbon widgets read to place their badges, and clear last frame's.
    ctx.data_mut(|d| {
        d.insert_temp(phase_id(), app.ui.keytips);
        d.insert_temp(tab_id(), app.ui.tab.clone());
        if matches!(app.ui.keytips, Phase::Commands) {
            d.insert_temp(letters_id().with(&app.ui.tab), letters_for(app, &app.ui.tab));
            d.insert_temp(rects_id(), Vec::<(egui::Rect, String)>::new());
        } else {
            d.remove::<Vec<(egui::Rect, String)>>(rects_id());
        }
    });
    app.keytip_rects.clear();
}

/// Paint the badges for the current phase over the ribbon. Called after the ribbon is laid out,
/// so every badge sits exactly on its own control and can never overlap another one.
pub fn show(app: &mut WordApp, ctx: &egui::Context, ui: &mut Ui) {
    if app.ui.keytips == Phase::Off || suppressed(app, ctx) {
        return;
    }
    // Tab badges were recorded during layout; command badges were published to egui memory by
    // the widgets themselves (they own their rects).
    let tabs = std::mem::take(&mut app.keytip_rects);
    let cmds: Vec<(Rect, String)> = ui.data(|d| d.get_temp::<Vec<(Rect, String)>>(rects_id())).unwrap_or_default();
    for (r, l) in tabs.into_iter().chain(cmds) {
        badge(ui, r, &l);
    }
    // An old menu key sequence waits for its next letter.
    if app.ui.keytips == Phase::Tabs && old_menu_keys(&app.ui.keytip_prefix).next().is_some() {
        let keys: Vec<String> = app.ui.keytip_prefix.chars().map(String::from).collect();
        let text = crate::i18n::fmt(tl!("Old menu keys: Alt, {keys}. Keep typing, or press Esc to cancel."), &[("keys", &keys.join(", "))]);
        egui::Area::new(egui::Id::unique("wc_old_menu_keys")).order(egui::Order::Foreground).fixed_pos(egui::pos2(16.0, 96.0)).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(text));
        });
    }
    // A list's items with their letters, under its control.
    if let Phase::Menu(menu) = app.ui.keytips {
        let at = app.keytip_menu_at.unwrap_or(egui::pos2(16.0, 96.0));
        egui::Area::new(egui::Id::unique("wc_keytip_menu")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                for (letter, label, _) in menu_items(menu) {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(20.0, 17.0), egui::Sense::hover());
                        badge(ui, r, letter);
                        ui.label(tl!(label));
                    });
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> WordApp {
        WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default())
    }

    fn key_event(key: egui::Key, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }
    }

    fn input_frame(ctx: &egui::Context, app: &mut WordApp, events: Vec<egui::Event>) {
        ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| logic(app, ui.ctx())).drop_without_applying_deltas();
    }

    #[test]
    fn native_alt_taps_toggle_once_in_either_event_order() {
        let alt = egui::Modifiers { alt: true, ..Default::default() };
        // Key-up can precede ModifiersChanged and still carry alt=true. Some backends send
        // only modifier events; a fast tap can also fit entirely in a single frame.
        for key in [None, Some(egui::Key::AltLeft), Some(egui::Key::AltRight)] {
            for modifiers_first in [false, true] {
                for same_frame in [false, true] {
                    let ctx = egui::Context::default();
                    let mut a = app();
                    let mut press = vec![egui::Event::ModifiersChanged(alt)];
                    let mut release = vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)];
                    if let Some(key) = key {
                        if modifiers_first {
                            press.push(key_event(key, true, alt));
                            release.push(key_event(key, false, egui::Modifiers::NONE));
                        } else {
                            press.insert(0, key_event(key, true, egui::Modifiers::NONE));
                            release.insert(0, key_event(key, false, alt));
                        }
                    }
                    for expected in [if cfg!(target_os = "macos") { Phase::Off } else { Phase::Tabs }, Phase::Off] {
                        if same_frame {
                            input_frame(&ctx, &mut a, press.iter().chain(&release).cloned().collect());
                        } else {
                            input_frame(&ctx, &mut a, press.clone());
                            input_frame(&ctx, &mut a, release.clone());
                        }
                        assert_eq!(a.ui.keytips, expected, "key={key:?}, modifiers_first={modifiers_first}, same_frame={same_frame}");
                        assert!(!a.ui.alt_pressed);
                    }
                }
            }
        }
    }

    #[test]
    fn native_alt_chords_and_interrupted_taps_do_not_activate() {
        let ctx = egui::Context::default();
        let mut a = app();
        let alt = egui::Modifiers { alt: true, ..Default::default() };
        for modifier in [egui::Modifiers::CTRL, egui::Modifiers::SHIFT, egui::Modifiers::MAC_CMD] {
            input_frame(&ctx, &mut a, vec![egui::Event::ModifiersChanged(modifier | alt)]);
            // Releasing the other modifier first must not turn this into a bare Alt tap.
            input_frame(&ctx, &mut a, vec![egui::Event::ModifiersChanged(alt)]);
            input_frame(&ctx, &mut a, vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
            assert_eq!(a.ui.keytips, Phase::Off);
        }
        for event in [
            key_event(egui::Key::ArrowDown, true, alt),
            egui::Event::PointerButton { pos: egui::pos2(400.0, 300.0), button: egui::PointerButton::Primary, pressed: true, modifiers: alt },
        ] {
            input_frame(&ctx, &mut a, vec![egui::Event::ModifiersChanged(alt)]);
            input_frame(&ctx, &mut a, vec![event]);
            // A repeated key-down must not forget the key/mouse chord.
            input_frame(&ctx, &mut a, vec![key_event(egui::Key::AltLeft, true, alt)]);
            input_frame(&ctx, &mut a, vec![key_event(egui::Key::AltLeft, false, alt), egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
            assert_eq!(a.ui.keytips, Phase::Off);
        }
        input_frame(&ctx, &mut a, vec![egui::Event::ModifiersChanged(alt)]);
        ctx.run_ui(egui::RawInput { focused: false, events: vec![egui::Event::WindowFocused(false)], ..Default::default() }, |ui| {
            logic(&mut a, ui.ctx())
        })
        .drop_without_applying_deltas();
        input_frame(&ctx, &mut a, vec![key_event(egui::Key::AltLeft, false, alt), egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
        assert_eq!(a.ui.keytips, Phase::Off, "returning after Alt+Tab must not arm keytips");
        input_frame(&ctx, &mut a, vec![egui::Event::ModifiersChanged(alt)]);
        a.dialog = Some(crate::dialogs::Dialog::Commands { query: String::new() });
        input_frame(&ctx, &mut a, vec![]);
        a.dialog = None;
        input_frame(&ctx, &mut a, vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
        assert_eq!(a.ui.keytips, Phase::Off, "suppression cancels the pending Alt tap");
    }

    #[test]
    fn tab_letters_match_word() {
        // Microsoft's keyboard shortcut list for Word for Windows.
        for (tab, letter) in [
            ("File", "F"),
            ("Home", "H"),
            ("Insert", "N"),
            ("Design", "G"),
            ("Layout", "P"),
            ("References", "S"),
            ("Mailings", "M"),
            ("Review", "R"),
            ("View", "W"),
            ("Developer", "L"),
            ("Help", ""),
        ] {
            assert_eq!(tab_letter(tab), letter, "{tab}");
        }
        let mut a = app();
        a.canvas.focused = false;
        // Alt, F opens the File page; Alt, Q the command search; Alt, F1 Help.
        activate(&mut a);
        handle_key(&mut a, egui::Key::F);
        assert!(a.ui.backstage);
        a.ui.backstage = false;
        activate(&mut a);
        handle_key(&mut a, egui::Key::Q);
        assert!(matches!(a.dialog, Some(crate::dialogs::Dialog::Commands { .. })), "{:?}", a.dialog.as_ref().map(|_| ()));
        a.dialog = None;
        activate(&mut a);
        handle_key(&mut a, egui::Key::F1);
        assert!(a.dialog.is_some());
    }

    /// Alt, F shows a badge on each entry of the File page; its letter turns to the page, and the
    /// letters never reach the document. Escape puts the badges away and leaves the page.
    #[test]
    fn the_file_page_has_badges_of_its_own() {
        let mut h = crate::window_app::harness(app());
        h.run_steps(4);
        fn press(h: &mut egui_kittest::Harness<'static, WordApp>, key: egui::Key, text: &str) {
            h.event(key_event(key, true, egui::Modifiers::NONE));
            if !text.is_empty() {
                h.event(egui::Event::Text(text.into()));
            }
            h.event(key_event(key, false, egui::Modifiers::NONE));
            h.run_steps(2);
        }
        let state = |h: &egui_kittest::Harness<'static, WordApp>| {
            let ui = &h.state().ui;
            (ui.backstage, ui.keytips, ui.backstage_page.clone())
        };
        fn painted(h: &egui_kittest::Harness<'static, WordApp>) -> Vec<String> {
            h.output()
                .shapes
                .iter()
                .filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t.galley.text().to_string()) } else { None })
                .collect()
        }
        press(&mut h, egui::Key::F10, "");
        press(&mut h, egui::Key::F, "f");
        let (open, phase, page) = state(&h);
        assert_eq!((open, phase), (true, Phase::Backstage));
        let shown = painted(&h);
        for (page, letter) in crate::backstage::KEYTIPS {
            assert!(shown.iter().any(|text| text == letter), "{page}: no {letter} in {shown:?}");
        }
        // A letter of no page waits; Escape ends the badges only.
        press(&mut h, egui::Key::Q, "q");
        assert_eq!(state(&h), (true, Phase::Backstage, page.clone()));
        press(&mut h, egui::Key::Escape, "");
        assert_eq!(state(&h), (true, Phase::Off, page));
        for (key, text, page) in [
            (egui::Key::P, "p", "print"),
            (egui::Key::V, "v", "print"),
            (egui::Key::A, "a", "saveAs"),
            (egui::Key::T, "t", "options"),
            (egui::Key::S, "s", "saveAs"),
            (egui::Key::N, "n", "new"),
        ] {
            // F10 on the File page itself shows its badges.
            press(&mut h, egui::Key::F10, "");
            press(&mut h, key, text);
            assert_eq!(state(&h), (true, Phase::Off, page.to_string()), "{text}");
        }
        // Tab and Enter are for the page, not the badges.
        for key in [egui::Key::Enter, egui::Key::Tab] {
            press(&mut h, egui::Key::F10, "");
            press(&mut h, key, "");
            assert_eq!(state(&h), (true, Phase::Off, "new".to_string()), "{key:?}");
        }
        assert!(h.ctx.memory(|m| m.focused()).is_some());
        // Left with the mouse, the badges go too, and the next letter is typed.
        press(&mut h, egui::Key::F10, "");
        h.state_mut().ui.backstage = false;
        h.state_mut().canvas.want_focus = true;
        h.run_steps(3);
        assert_eq!(state(&h).1, Phase::Off);
        press(&mut h, egui::Key::C, "c");
        assert_eq!(crate::window_app::body_text(h.state()), "c");
    }

    /// Alt+F, Alt+H and the other tabs' letters work with Alt kept down, as in Word for Windows;
    /// a chord that is a shortcut of its own stays one.
    #[test]
    #[cfg(not(target_os = "macos"))]
    fn alt_with_a_tabs_letter_goes_there_at_once() {
        let mut a = app();
        a.run("text.insert", serde_json::json!({"text": "0e01"})).unwrap();
        let mut h = crate::window_app::harness(a);
        h.run_steps(4);
        h.state_mut().canvas.want_focus = true;
        h.run_steps(3);
        let alt = egui::Modifiers::ALT;
        let chord = |h: &mut egui_kittest::Harness<'static, WordApp>, key: egui::Key, text: &str| {
            h.event(egui::Event::ModifiersChanged(alt));
            h.event(key_event(egui::Key::AltLeft, true, alt));
            h.run_steps(1);
            h.event(key_event(key, true, alt));
            h.event(egui::Event::Text(text.into()));
            h.run_steps(1);
            h.event(key_event(key, false, alt));
            h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
            h.event(key_event(egui::Key::AltLeft, false, egui::Modifiers::NONE));
            h.run_steps(2);
        };
        for (key, text, tab) in [(egui::Key::N, "n", "Insert"), (egui::Key::H, "h", "Home")] {
            chord(&mut h, key, text);
            assert_eq!((h.state().ui.tab.as_str(), h.state().ui.keytips), (tab, Phase::Commands), "letting Alt go keeps the badges");
            h.event(key_event(egui::Key::Escape, true, egui::Modifiers::NONE));
            h.run_steps(2);
            assert_eq!(h.state().ui.keytips, Phase::Off);
        }
        // Alt+X is a shortcut: the code in front of the caret becomes its character.
        chord(&mut h, egui::Key::X, "x");
        assert_eq!((crate::window_app::body_text(h.state()).as_str(), h.state().ui.keytips), ("ก", Phase::Off));
        // A letter that leads nowhere does nothing.
        chord(&mut h, egui::Key::Y, "y");
        assert_eq!((crate::window_app::body_text(h.state()).as_str(), h.state().ui.keytips), ("\u{e01}", Phase::Off));
        // The File page, then a page of it.
        chord(&mut h, egui::Key::F, "f");
        assert_eq!((h.state().ui.backstage, h.state().ui.keytips), (true, Phase::Backstage));
        h.event(key_event(egui::Key::Escape, true, egui::Modifiers::NONE));
        h.run_steps(2);
        chord(&mut h, egui::Key::P, "p");
        assert_eq!((h.state().ui.backstage_page.as_str(), h.state().ui.keytips), ("print", Phase::Off));
    }

    #[test]
    fn word_keytips_reach_object_smartart_wordart_and_read_mode() {
        let mut a = app();
        a.canvas.focused = false;
        let ls = letters_for(&a, "Insert");
        let at = |tip: &str| controls("Insert").iter().position(|c| c.tip == tip).unwrap();
        assert_eq!((ls[at("Object")].as_str(), ls[at("SmartArt")].as_str(), ls[at("WordArt")].as_str()), ("JJ", "M", "W"));
        // Alt, N, J, J: the first J waits for the second.
        activate(&mut a);
        handle_key(&mut a, egui::Key::N);
        handle_key(&mut a, egui::Key::J);
        assert_eq!(a.ui.keytips, Phase::Commands);
        handle_key(&mut a, egui::Key::J);
        assert_eq!(a.ui.keytips, Phase::Off);
        // Alt, W, F: Read Mode.
        activate(&mut a);
        handle_key(&mut a, egui::Key::W);
        handle_key(&mut a, egui::Key::F);
        assert!(a.session.view.read_mode);
    }

    #[test]
    fn every_keytip_command_is_registered() {
        // The keytip tables name commands by id; a renamed or removed command must fail here,
        // not silently do nothing when its badge is pressed. Features not built yet are fine
        // when the Word feature catalog lists them (the ribbon shows them too); `ui.*` commands are
        // the app's own (`WordApp::run`).
        let a = app();
        let catalog: Vec<&str> = doc4me_engine::catalog::entries().into_iter().map(|e| e.3).collect();
        let mut missing = Vec::new();
        for (tab, _) in TAB_LETTERS {
            for ctrl in controls(tab) {
                if let Target::Cmd { id, .. } = ctrl.target
                    && a.session.registry.get(id).is_none()
                    && !catalog.contains(&id)
                    && !id.starts_with("ui.")
                {
                    missing.push(format!("{tab}: {id}"));
                }
            }
        }
        assert!(missing.is_empty(), "unregistered: {missing:#?}");
    }

    #[test]
    fn letters_are_unique_inside_every_tab() {
        let a = app();
        let (tabs, cmds) = letters(&a);
        for (_, ls) in &cmds {
            let mut seen = Vec::new();
            for l in ls {
                assert!(!seen.iter().any(|s: &String| s.starts_with(l.as_str()) || l.starts_with(s.as_str())), "badge {l} beside {seen:?}");
                assert!(!l.starts_with('?'), "no letters left: {ls:?}");
                seen.push(l.clone());
            }
        }
        let mut tl = Vec::new();
        for (tab, l) in &tabs {
            assert!(!l.is_empty(), "tab {tab} has no badge");
            assert!(!tl.contains(l), "duplicate tab letter {l}");
            tl.push(l.clone());
        }
    }

    #[test]
    fn keytips_never_reuse_another_commands_shortcut_letter() {
        let a = app();
        let reserved = reserved_letters(&a);
        let (_, cmds) = letters(&a);
        for (tab, ls) in &cmds {
            let ctrls = controls(tab);
            let ids: Vec<String> = ctrls
                .iter()
                .map(|c| match &c.target {
                    Target::Cmd { id, .. } => (*id).to_string(),
                    _ => "ui.dialog".to_string(),
                })
                .collect();
            for (i, l) in ls.iter().enumerate() {
                let id = ids.get(i).map(|s| s.as_str()).unwrap_or("");
                // Word's own come first: a keytip's letter is typed after Alt is let go.
                if ctrls.get(i).is_some_and(|c| word_letter(tab, c.tip).is_some()) {
                    continue;
                }
                if let Some(sc) = shortcut_letter(&a, id) {
                    assert_eq!(l, &sc.to_string(), "{tab}: {id} should keep its shortcut letter {sc}");
                } else if reserved.contains(&l.chars().next().unwrap_or('?')) {
                    panic!("{tab}: badge {l} collides with another command's shortcut");
                }
            }
        }
    }

    /// Alt+drag selects a column (#237); releasing Alt afterwards must not open keytips. A bare
    /// Alt tap still does (off macOS, where Option types accents).
    #[test]
    fn alt_click_or_drag_does_not_arm_keytips_on_release() {
        let ctx = egui::Context::default();
        let mut a = app();
        a.ui.backstage = false;
        a.dialog = None;
        let alt = egui::Modifiers { alt: true, ..Default::default() };
        let key = |pressed, modifiers| egui::Event::Key { key: egui::Key::AltLeft, physical_key: None, pressed, repeat: false, modifiers };
        let pos = egui::pos2(400.0, 300.0);
        let frame = |a: &mut WordApp, events: Vec<egui::Event>| {
            let input = egui::RawInput { events, ..Default::default() };
            ctx.run_ui(input, |ui| logic(a, ui.ctx())).drop_without_applying_deltas();
        };
        // Alt down, drag with the mouse over several frames, Alt up.
        frame(&mut a, vec![key(true, alt)]);
        frame(&mut a, vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: alt }]);
        frame(&mut a, vec![egui::Event::PointerMoved(pos + egui::vec2(60.0, 40.0))]);
        frame(&mut a, vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: alt }]);
        frame(&mut a, vec![key(false, egui::Modifiers::NONE)]);
        assert_eq!(a.ui.keytips, Phase::Off, "Alt+drag then Alt up leaves keytips off");
        // Alt held while a key is pressed in a later frame: also a chord.
        frame(&mut a, vec![key(true, alt)]);
        frame(&mut a, vec![egui::Event::Key { key: egui::Key::ArrowDown, physical_key: None, pressed: true, repeat: false, modifiers: alt }]);
        frame(&mut a, vec![key(false, egui::Modifiers::NONE)]);
        assert_eq!(a.ui.keytips, Phase::Off, "Alt+key then Alt up leaves keytips off");
        // A bare tap (press and release in separate frames) arms them.
        frame(&mut a, vec![key(true, alt)]);
        frame(&mut a, vec![key(false, egui::Modifiers::NONE)]);
        let tap = if cfg!(target_os = "macos") { Phase::Off } else { Phase::Tabs };
        assert_eq!(a.ui.keytips, tap);
    }

    #[test]
    fn keytip_state_machine() {
        let mut a = app();
        a.ui.backstage = false;
        a.dialog = None;
        a.canvas.focused = false;
        activate(&mut a);
        assert_eq!(a.ui.keytips, Phase::Tabs);
        assert!(handle_key(&mut a, egui::Key::Escape));
        assert_eq!(a.ui.keytips, Phase::Off);
        activate(&mut a);
        assert!(handle_key(&mut a, egui::Key::H));
        assert_eq!(a.ui.tab, "Home");
        assert_eq!(a.ui.keytips, Phase::Commands);
        // F waits for its second letter (F, O is the Clipboard launcher), then the mode ends.
        assert!(handle_key(&mut a, egui::Key::F));
        assert_eq!(a.ui.keytips, Phase::Commands);
        assert!(handle_key(&mut a, egui::Key::O));
        assert_eq!(a.ui.keytips, Phase::Off);
    }

    /// ks-102, ks-197, ks-229, ks-230, ks-051, ks-053: Word's keytip sequences for a launcher,
    /// the items of a list, and the title bar.
    #[test]
    fn word_keytip_sequences_reach_lists_launchers_and_the_title_bar() {
        let dir = std::env::temp_dir().join(format!("doc4me-keytips-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("named.docx").to_string_lossy().to_string();
        let picked = path.clone();
        let services = crate::Services { pick_save: Some(Box::new(move |_| Some(picked.clone()))), ..Default::default() };
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Text")), services);
        a.canvas.focused = false;
        let keys = |a: &mut WordApp, ks: &[egui::Key]| {
            activate(a);
            for k in ks {
                assert!(handle_key(a, *k), "{k:?}");
            }
        };
        use egui::Key::*;
        // Alt, H, F, O: the Clipboard pane.
        keys(&mut a, &[H, F, O]);
        assert!(a.session.view.clipboard_pane);
        assert_eq!(a.ui.keytips, Phase::Off);
        // Alt, R, P, 1 shows Show Comments' items; L: the comments as a list, C: beside the text.
        keys(&mut a, &[R, P, Num1]);
        assert_eq!(a.ui.keytips, Phase::Menu("comments"));
        handle_key(&mut a, L);
        assert!(a.session.view.comments_pane);
        assert_eq!(a.ui.keytips, Phase::Off);
        keys(&mut a, &[R, P, Num1, C]);
        assert!(!a.session.view.comments_pane);
        // Alt, R, U, L: Set Proofing Language.
        keys(&mut a, &[R, U]);
        assert_eq!(a.ui.keytips, Phase::Menu("language"));
        handle_key(&mut a, L);
        assert!(matches!(&a.dialog, Some(crate::dialogs::Dialog::Layout(d)) if matches!(**d, crate::dialogs_layout::LayoutDialog::Language(_))));
        a.dialog = None;
        // Alt, R, L: Language Preferences.
        keys(&mut a, &[R, L]);
        assert!(a.ui.backstage && a.ui.options_pane == "language");
        a.ui.backstage = false;
        // Alt, B: Save As (here the picker answers at once); then Alt, Z, A switches AutoSave.
        keys(&mut a, &[B]);
        assert_eq!(a.session.path.as_ref().map(|p| p.to_string_lossy().to_string()), Some(path.clone()));
        assert!(std::path::Path::new(&path).exists());
        a.run("file.autosave", serde_json::json!({"value": false})).unwrap();
        keys(&mut a, &[Z]);
        assert_eq!(a.ui.keytips, Phase::Tabs, "Z waits for A");
        handle_key(&mut a, A);
        assert!(a.autosaves());
        keys(&mut a, &[Z, A]);
        assert!(!a.autosaves());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Alt, Z, F switches AutoFormat, the title-bar switch beside AutoSave: on, the document's
    /// digits turn Thai and typed digits follow; off again, nothing converts back.
    #[test]
    fn alt_z_f_switches_autoformat() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Room 12")), crate::Services::default());
        a.canvas.focused = false;
        let press = |a: &mut WordApp, ks: &[egui::Key]| {
            activate(a);
            for k in ks {
                assert!(handle_key(a, *k), "{k:?}");
            }
        };
        assert!(!a.session.prefs.auto_thai_digits);
        press(&mut a, &[egui::Key::Z]);
        assert_eq!(a.ui.keytips, Phase::Tabs, "Z waits for A or F");
        handle_key(&mut a, egui::Key::F);
        assert_eq!(a.ui.keytips, Phase::Off);
        assert!(a.session.prefs.auto_thai_digits);
        assert_eq!(a.session.doc.plain_text(doc4me_doc::StoryRef::Body), "Room ๑๒");
        press(&mut a, &[egui::Key::Z, egui::Key::F]);
        assert!(!a.session.prefs.auto_thai_digits);
        assert_eq!(a.session.doc.plain_text(doc4me_doc::StoryRef::Body), "Room ๑๒", "turning it off converts nothing back");
        assert!(a.prefs().editing.auto_thai_digits == a.session.prefs.auto_thai_digits, "saved with the other preferences");
    }

    #[test]
    fn qat_keytips_follow_custom_order_and_skip_disabled_commands() {
        let mut a = app();
        a.run("tools.customizeRibbon", serde_json::json!({"qatAdd": "format.bold"})).unwrap();
        a.run("tools.customizeRibbon", serde_json::json!({"qatAdd": "format.italic"})).unwrap();
        a.run("tools.customizeRibbon", serde_json::json!({"qatMove": {"command": "format.bold", "by": -4}})).unwrap();
        let bold_index = a.session.ribbon.qat().iter().position(|id| *id == "format.bold").unwrap();
        assert_eq!(bold_index, 0);
        activate(&mut a);
        handle_key(&mut a, egui::Key::Num1);
        assert_eq!(a.session.run("format.state", &serde_json::json!({})).unwrap()["bold"], true);
        assert_eq!(a.ui.keytips, Phase::Off);

        let mut b = app();
        let before = b.session.doc.clone();
        activate(&mut b);
        handle_key(&mut b, egui::Key::Num2); // Undo is disabled in an untouched document.
        assert_eq!(b.session.doc, before);
        assert!(!b.session.can_redo());
        assert_eq!(b.ui.keytips, Phase::Off);
    }

    #[test]
    fn long_qat_badges_wait_for_the_complete_number_and_escape_cancels() {
        let mut a = app();
        let mut commands: Vec<String> =
            a.session.registry.all().iter().filter(|s| s.id != "format.bold").take(19).map(|s| s.id.to_string()).collect();
        commands.insert(9, "format.bold".into());
        a.session.ribbon.qat = Some(commands);
        activate(&mut a);
        handle_key(&mut a, egui::Key::Num0);
        handle_key(&mut a, egui::Key::Num0);
        assert_eq!(a.ui.keytips, Phase::Tabs);
        assert_eq!(a.session.run("format.state", &serde_json::json!({})).unwrap()["bold"], false);
        handle_key(&mut a, egui::Key::Num1); // 001: first button after the first nine.
        assert_eq!(a.session.run("format.state", &serde_json::json!({})).unwrap()["bold"], true);
        assert_eq!(a.ui.keytips, Phase::Off);
        activate(&mut a);
        handle_key(&mut a, egui::Key::Num0);
        handle_key(&mut a, egui::Key::Escape);
        assert!(a.ui.keytip_prefix.is_empty());
        assert_eq!(a.ui.keytips, Phase::Off);

        for count in [9, 10, 18, 19, 100, 200] {
            let labels: Vec<_> = (0..count).map(|i| qat_label(i, count)).collect();
            for (i, label) in labels.iter().enumerate() {
                assert!(
                    !labels.iter().enumerate().any(|(j, other)| i != j && other.starts_with(label)),
                    "ambiguous label {label} in {count} buttons"
                );
            }
        }
    }

    #[test]
    fn qat_digit_runs_once_and_never_types_into_the_document() {
        let mut a = app();
        a.session.ribbon.qat = Some(vec!["text.insert".into(), "format.bold".into()]);
        a.canvas.focused = true;
        a.canvas.want_focus = true;
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        let key = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        h.input_mut().events.push(key(egui::Key::F10));
        h.step();
        assert_eq!(h.state().ui.keytips, Phase::Tabs);
        h.input_mut().events.extend([key(egui::Key::Num2), egui::Event::Text("2".into())]);
        h.step();
        assert_eq!(h.state().ui.keytips, Phase::Off);
        assert_eq!(h.state_mut().session.run("format.state", &serde_json::json!({})).unwrap()["bold"], true);
        assert!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body).is_empty());
        // Normal typing resumes immediately after the command.
        h.input_mut().events.push(egui::Event::Text("hello".into()));
        h.step();
        assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body).trim(), "hello");
        if !cfg!(target_os = "macos") {
            let alt = egui::Modifiers { alt: true, ..Default::default() };
            h.input_mut().events.extend([key_event(egui::Key::AltLeft, true, egui::Modifiers::NONE), egui::Event::ModifiersChanged(alt)]);
            h.step();
            h.input_mut().events.extend([key_event(egui::Key::AltLeft, false, alt), egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
            h.step();
            assert_eq!(h.state().ui.keytips, Phase::Tabs);
            h.input_mut().events.extend([key(egui::Key::Num2), egui::Event::Text("2".into())]);
            h.step();
            assert_eq!(h.state_mut().session.run("format.state", &serde_json::json!({})).unwrap()["bold"], false);
            assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body).trim(), "hello");
        }
    }

    #[test]
    fn keytips_option_persists_and_disabled_keytips_leave_f10_alone() {
        let mut a = app();
        activate(&mut a);
        a.run("ui.keytips", serde_json::json!({"value": false})).unwrap();
        assert_eq!(a.ui.keytips, Phase::Off);
        assert!(a.run("ui.keytips", serde_json::json!({"value": "false"})).is_err());
        let saved = serde_json::to_vec(&a.prefs()).unwrap();
        let mut b = app();
        b.apply_prefs(serde_json::from_slice(&saved).unwrap());
        activate(&mut b);
        assert_eq!(b.ui.keytips, Phase::Off);
        assert_eq!(b.run("ui.keytips", serde_json::json!({})).unwrap()["enabled"], false);
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::F10,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| logic(&mut b, ui.ctx()),
        );
        output.textures_delta.clear();
        assert_eq!(b.ui.keytips, Phase::Off);
        b.apply_prefs(serde_json::from_str("{}").unwrap());
        assert!(b.ui.keytips_enabled, "older preferences retain enabled KeyTips");
    }
}

#[cfg(test)]
#[path = "window_tests/keytips.rs"]
mod window_keytips;
