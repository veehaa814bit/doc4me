//! Dialogs: Font, Paragraph, Find & Replace, Go To, Insert Table, Page Setup, Link, Bookmark,
//! Word Count, Zoom, Watermark, New/Modify Style, Manage Styles, New/Modify Table Style, Table
//! Properties, Enclose Characters, Command search, Icons, Paste Special, About, Save Changes, the password to open a
//! document and Encrypt with Password, and the mail-merge Recipient List, Insert Merge Field, Find
//! Recipient, merge rules, Match Fields, Check for Errors and Select Table (a workbook's sheet) (Customize Keyboard is in
//! `dialogs_keyboard`, Customize Ribbon in `dialogs_ribbon`). Every dialog ends by running a
//! command (or shows one's result), so agents get the same result without the dialog.

use crate::widgets::SteadyPick as _;
use egui::{Sense, Ui, vec2};
use serde::Serialize;
use serde_json::{Value, json};

use doc4me_engine::Password;

use crate::theme::{Tokens, semibold};
use crate::{WordApp, options::MeasureExt as _};

/// The Find and Replace dialog's search options beyond the first row (#543).
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FindExtra {
    pub wildcards: bool,
    pub prefix: bool,
    pub suffix: bool,
    pub ignore_punct: bool,
    pub ignore_space: bool,
    /// Sounds like (Japanese).
    pub fuzzy: bool,
    /// Whole words by the Thai dictionary.
    pub thai_words: bool,
    /// Words whose inside isn't matched, as typed: separated by commas or spaces.
    pub except: String,
    /// The document's words Find what is part of, to pick exceptions from.
    #[serde(skip)]
    pub containing: Option<Vec<(String, u64)>>,
    /// The search options are shown.
    pub more: bool,
    /// Special ▾ inserts into Replace with (it last had the focus), not Find what.
    pub to_replace: bool,
    /// Find what takes the keyboard with its text selected: the dialog has just opened.
    #[serde(skip)]
    pub focus: bool,
}

/// The Special ▾ menu: (name, code) for Find what, without and with wildcards.
const SPECIAL_FIND: &[(&str, &str)] = &[
    ("Paragraph Mark", "^p"),
    ("Tab Character", "^t"),
    ("Any Character", "^?"),
    ("Any Digit", "^#"),
    ("Any Letter", "^$"),
    ("Caret Character", "^^"),
    ("Section Character", "^%"),
    ("Paragraph Character", "^v"),
    ("Column Break", "^n"),
    ("Em Dash", "^+"),
    ("En Dash", "^="),
    ("Graphic", "^g"),
    ("Manual Line Break", "^l"),
    ("Manual Page Break", "^m"),
    ("Nonbreaking Hyphen", "^~"),
    ("Nonbreaking Space", "^s"),
    ("Optional Hyphen", "^-"),
    ("Section Break", "^b"),
    ("White Space", "^w"),
];
const SPECIAL_FIND_WILD: &[(&str, &str)] = &[
    ("Any Character", "?"),
    ("Character in Range", "[-]"),
    ("Beginning of Word", "<"),
    ("End of Word", ">"),
    ("Expression", "()"),
    ("Not", "[!]"),
    ("Num Occurrences", "{,}"),
    ("Previous 1 or More", "@"),
    ("0 or More Characters", "*"),
    ("Paragraph Mark", "^13"),
    ("Tab Character", "^t"),
    ("Caret Character", "^^"),
    ("Section Character", "^%"),
    ("Paragraph Character", "^v"),
    ("Column Break", "^n"),
    ("Em Dash", "^+"),
    ("En Dash", "^="),
    ("Graphic", "^g"),
    ("Manual Line Break", "^l"),
    ("Manual Page Break", "^m"),
    ("Nonbreaking Hyphen", "^~"),
    ("Nonbreaking Space", "^s"),
    ("Optional Hyphen", "^-"),
];
/// Replace with; with wildcards, "Find What Expression" (`\1`) comes first.
const SPECIAL_REPLACE: &[(&str, &str)] = &[
    ("Paragraph Mark", "^p"),
    ("Tab Character", "^t"),
    ("Caret Character", "^^"),
    ("Section Character", "^%"),
    ("Paragraph Character", "^v"),
    ("Clipboard Contents", "^c"),
    ("Column Break", "^n"),
    ("Em Dash", "^+"),
    ("En Dash", "^="),
    ("Find What Text", "^&"),
    ("Manual Line Break", "^l"),
    ("Manual Page Break", "^m"),
    ("Nonbreaking Hyphen", "^~"),
    ("Nonbreaking Space", "^s"),
    ("Optional Hyphen", "^-"),
];

/// The Special ▾ menu button; returns the code picked.
fn special_menu(ui: &mut Ui, extra: &FindExtra) -> Option<&'static str> {
    let mut picked = None;
    ui.menu_button(
        format!("{} ▾", tl!("Special")),
        crate::rtl::inside(|ui| {
            let wild_replace: &[(&str, &str)] = &[("Find What Expression", "\\1")];
            let lists: [&[(&str, &str)]; 2] = match (extra.to_replace, extra.wildcards) {
                (false, false) => [SPECIAL_FIND, &[]],
                (false, true) => [SPECIAL_FIND_WILD, &[]],
                (true, false) => [SPECIAL_REPLACE, &[]],
                (true, true) => [wild_replace, SPECIAL_REPLACE],
            };
            for (name, code) in lists.into_iter().flatten() {
                if ui.button(format!("{}   {code}", tl!(name))).clicked() {
                    picked = Some(*code);
                    ui.close();
                }
            }
        }),
    );
    picked
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "dialog", rename_all = "camelCase")]
#[allow(clippy::large_enum_variant)]
pub enum Dialog {
    RenameDocument {
        name: String,
        message: String,
        focus: bool,
    },
    Font {
        /// The font (Latin text) and the Asian text font, as the font lists name them, and their
        /// values when the dialog opened: OK changes only the ones changed (#505).
        font: String,
        font_was: String,
        font_ea: String,
        font_ea_was: String,
        /// Show the Asian text font box: a Chinese or Japanese interface, or East Asian text or
        /// an Asian font in the selection.
        asian: bool,
        size: String,
        bold: bool,
        italic: bool,
        /// OOXML underline style (`none`, `single`, `double`…). The checkbox is retained for
        /// the original Font page; this value lets Font Effects edit the full style.
        underline_style: String,
        underline_color: String,
        underline: bool,
        strike: bool,
        double_strike: bool,
        sup: bool,
        sub: bool,
        small_caps: bool,
        caps: bool,
        hidden: bool,
        outline: bool,
        shadow: bool,
        emboss: bool,
        engrave: bool,
        color: String,
        /// Raised/lowered position and horizontal scale, points and percent; `None` where the text
        /// differs, as for the spacing and the kerning.
        position: Option<f32>,
        scale: Option<f32>,
        spacing: Option<f32>,
        /// Shading behind the characters, separate from highlight.
        shading: String,
        /// One border around the run of characters.
        border_enabled: bool,
        border_style: String,
        border_width: f32,
        border_color: String,
        /// The language and complex-script font properties.
        lang: String,
        lang_bidi: String,
        font_cs: String,
        size_cs: String,
        bold_cs: bool,
        italic_cs: bool,
        /// Kerning for fonts: the size in points and above (0 = off), and the `w14:ligatures` value.
        kern: Option<f32>,
        ligatures: String,
        /// The on/off settings (as `format.set` names them) only part of the text has: their boxes
        /// are filled halfway, and OK leaves them until they are clicked.
        mixed: Vec<String>,
        /// Page: 0 Font, 1 Advanced, 2 Font Effects, 3 Position, 4 Background, 5 Border.
        tab: u8,
        /// The properties the fields stood for when the dialog opened: OK sends only what the
        /// user changed, so formatting the dialog can't show (a double underline) or left
        /// alone stays as it is.
        #[serde(skip)]
        start: serde_json::Map<String, Value>,
        /// The original form fields for Reset. The copy does not recursively keep another copy.
        #[serde(skip)]
        start_form: Option<Box<Dialog>>,
    },
    /// Paragraph, or its Asian Typography page.
    Paragraph {
        #[serde(flatten)]
        form: Box<crate::dialogs_paragraph::ParagraphForm>,
    },
    /// Sort Paragraphs: the order, and the text of the paragraphs it opened over (OK sorts no others).
    ParagraphSort {
        descending: bool,
        #[serde(skip)]
        over: Option<Vec<String>>,
        message: String,
    },
    /// Tabs (#320).
    Tabs {
        form: Box<crate::dialogs_para::TabsForm>,
    },
    /// Borders and Shading (#320).
    Borders {
        form: Box<crate::dialogs_para::BordersForm>,
    },
    Find {
        query: String,
        replace: String,
        match_case: bool,
        whole_word: bool,
        regex: bool,
        /// Search options under "Search Options" (#543).
        extra: FindExtra,
        replace_mode: bool,
        message: String,
    },
    Goto {
        page: String,
    },
    InsertTable {
        rows: u32,
        cols: u32,
    },
    PageSetup {
        #[serde(flatten)]
        form: Box<crate::dialogs_page::PageForm>,
    },
    /// File › Info › Advanced Properties.
    Properties {
        form: Box<crate::dialogs_properties::PropertiesForm>,
    },
    Link {
        #[serde(flatten)]
        form: Box<crate::dialogs_link::LinkForm>,
    },
    WordCount {
        stats: Value,
    },
    Zoom {
        percent: f32,
    },
    Watermark {
        form: Box<crate::dialogs_watermark::WatermarkForm>,
    },
    /// Home › Font › Phonetic Guide: ruby text over the selected text (`format.phonetic`).
    Phonetic {
        base: String,
        ruby: String,
        /// OOXML alignment name (`center`, `distributeLetter`…).
        align: String,
        size: f32,
        offset: f32,
        /// The selection already has a phonetic guide (Remove is offered).
        existing: bool,
    },
    /// Home › Paragraph › Asian Layout › Fit Text: the selected text's width (`format.fitText`).
    FitText {
        /// Points.
        width: f32,
        /// The selection is already fitted text (Remove is offered).
        existing: bool,
    },
    /// Home › Paragraph › Asian Layout › Two Lines in One (`format.twoLinesInOne`).
    TwoLinesInOne {
        on: bool,
        /// `none`, `round`, `square`, `angle` or `curly`.
        brackets: String,
        /// The selection already is two lines in one (Remove is offered).
        existing: bool,
    },
    /// Home › Paragraph › Asian Layout: Horizontal in Vertical (`format.horizontalInVertical`).
    HorizontalInVertical {
        value: bool,
    },
    NewStyle {
        name: String,
        based_on: String,
        /// Opened from Manage Styles, which comes back when this closes.
        #[serde(skip)]
        back: bool,
    },
    ModifyStyle {
        #[serde(skip)]
        back: bool,
        /// The dialog that comes back when this closes (Table of Contents › Modify…).
        #[serde(skip)]
        resume: Option<Box<Dialog>>,
        id: String,
        name: String,
        font: String,
        size: f32,
        bold: bool,
        italic: bool,
        color: String,
        before: f32,
        after: f32,
        /// What Format › Font…, Paragraph…, Tabs…, Border… and Language… set (`styles.modify`'s
        /// `chr` and `para`), applied with the fields above on OK.
        #[serde(skip)]
        extra_chr: serde_json::Map<String, Value>,
        #[serde(skip)]
        extra_para: serde_json::Map<String, Value>,
        form: Box<crate::dialogs_style::StyleForm>,
    },
    /// Manage Styles: every style with its preview and description; modify, create, delete and
    /// show or hide them.
    ManageStyles {
        alphabetical: bool,
        selected: String,
    },
    /// Table Design › New / Modify Table Style: one part of the table at a time.
    TableStyle(crate::dialogs_table_style::TableStyleForm),
    Commands {
        query: String,
    },
    /// Columns, Symbol and Field ([`crate::dialogs_insert`], #321).
    Insert(Box<crate::dialogs_insert::InsertDialog>),
    /// Caption, Index, Mark Index Entry, Table of Contents, Source Manager and Create / Edit
    /// Source ([`crate::dialogs_refs`], #402).
    Refs(Box<crate::dialogs_refs::RefsDialog>),
    /// Insert › Icons: the icon library, searchable and filtered by category (empty for all).
    Icons {
        query: String,
        category: String,
        selected: String,
    },
    /// Paste Special: the clipboard's formats and the chosen one. The clipboard payload stays out
    /// of the serialized dialog state (it can be megabytes).
    PasteSpecial {
        formats: Vec<String>,
        choice: usize,
        #[serde(skip)]
        payload: Value,
    },
    /// Help › About: version, developer, and license information.
    About,
    /// Help › Check for Updates: checking, then the answer or why the request failed.
    UpdateStatus {
        status: crate::updates::Status,
    },
    /// Asked once at first start: may Doc4Me check for a newer release each day?
    UpdatePermission,
    /// "Do you want to save changes?" before a user's New, Open, Close, Envelopes, Labels or
    /// Finish & Merge replaces the document (see [`WordApp::run`]); `then` runs once it is
    /// answered (`ui.saveChanges`), and only while the document it asked about
    /// (`Session::document_id`) is still the one open.
    SaveChanges {
        name: String,
        then: String,
        #[serde(skip)]
        params: Value,
        #[serde(skip)]
        document: u64,
        /// Why a cancelled or failed save left the document open.
        message: String,
    },
    /// Radio groups go into a Word copy as locked labels: asked for the document and revision the
    /// copy was chosen for, before anything is written.
    ExportRadioChoices {
        path: String,
        #[serde(skip)]
        document: u64,
        #[serde(skip)]
        revision: u64,
    },
    /// Confirm before permanently removing an unsaved recovery copy.
    DiscardRecovery {
        id: String,
        name: String,
    },
    ReclaimRecovery,
    /// What to do with an embedded object's file: open it with another app or save it. `part` says
    /// which object it was asked about, whatever is selected by the time of the answer.
    EmbeddedFile {
        name: String,
        part: String,
        open_with: bool,
    },
    /// Mailings › Select Recipients / Edit Recipient List: a table of recipients to type or
    /// edit (field names on top), or a file to load instead (#240).
    RecipientList {
        fields: Vec<String>,
        rows: Vec<Vec<String>>,
        message: String,
        view: RecipientView,
    },
    /// Mailings › Select Recipients › Use an Existing List… picked a workbook with several sheets
    /// (#334): which sheet holds the recipients, and whether its first row names the fields.
    /// OK runs `mailings.recipients` with `params` (the file) plus `sheet` and `headers`.
    SelectTable {
        sheets: Vec<String>,
        selected: usize,
        headers: bool,
        message: String,
        #[serde(skip)]
        params: Value,
    },
    /// Mailings › Insert Merge Field: one of the recipient list's fields (or a typed name).
    InsertMergeField {
        fields: Vec<String>,
        field: String,
    },
    /// A field's code: a new field (Ctrl+F9, `edit` false) or the selected field's code to edit
    /// (double-click a field showing its code, right-click › Edit Field…).
    FieldCode {
        code: String,
        edit: bool,
        message: String,
    },
    /// Mailings › Find Recipient.
    FindRecipient {
        text: String,
        message: String,
    },
    /// Mailings › Rules › If…Then…Else… (`IF`) or Skip Record If… (`SKIPIF`): the condition, and
    /// for If the text to insert either way.
    MergeRule {
        rule: String,
        fields: Vec<String>,
        field: String,
        value: String,
        then: String,
        els: String,
    },
    /// Mailings › Match Fields: which recipient-list field fills each address part.
    MatchFields {
        fields: Vec<String>,
        address: Value,
    },
    /// Mailings › Check for Errors: merge fields the recipient list doesn't have.
    CheckErrors {
        unknown: Vec<String>,
        records: u64,
    },
    /// Table Layout › Properties: the table, the caret's row, column and cell. Only what changed
    /// from `basis` (the values when it opened) is applied, as one `table.properties` step.
    TableProperties {
        form: Box<TableForm>,
        #[serde(skip)]
        basis: Box<TableForm>,
    },
    /// Opening a password-protected document (#55): the password, then `command` (`file.open`, or
    /// `file.newFromTemplate`) with `params` again. The password is never serialised or printed.
    Password {
        name: String,
        #[serde(skip)]
        command: String,
        #[serde(skip)]
        params: Value,
        #[serde(skip)]
        password: Password,
        message: String,
    },
    /// File › Info › Protect Document › Encrypt with Password: a password typed twice
    /// (`file.encrypt`); left empty, it removes the password.
    EncryptPassword {
        #[serde(skip)]
        password: Password,
        #[serde(skip)]
        confirm: Password,
        message: String,
    },
    /// Home › Paragraph › Multilevel List › Define New Multilevel List (#328).
    DefineList {
        form: Box<crate::dialogs_lists::ListForm>,
    },
    /// Home › Paragraph › Bullets › Define New Bullet.
    DefineBullet {
        form: Box<crate::dialogs_bullet::DefineBulletForm>,
    },
    /// Review › Tracking › Track Changes Options (#328).
    TrackOptions {
        form: Box<crate::dialogs_lists::TrackForm>,
    },
    /// Compare / Combine Documents and AutoCorrect Options ([`crate::dialogs_review`], #412).
    Review(Box<crate::dialogs_review::ReviewDialog>),
    /// Tools › Customize Keyboard (#368).
    CustomizeKeyboard {
        form: Box<crate::dialogs_keyboard::KeyboardForm>,
    },
    /// Drawing Grid, Compatibility Options, Font Substitution, Insert Rows / Cells, Number and
    /// Placeholder Name ([`crate::dialogs_misc`]).
    Misc(Box<crate::dialogs_misc::MiscDialog>),
    /// Bookmark, Macros, and the table Formula and Sort dialogs ([`crate::dialogs_tools`]).
    Tools(Box<crate::dialogs_tools::ToolDialog>),
    Data(Box<crate::dialogs_data::DataDialog>),
    /// Word's List Commands: every command, or those with a shortcut.
    ListCommands {
        all: bool,
    },
    /// Tools › Customize Ribbon and the Quick Access Toolbar (#379).
    CustomizeRibbon {
        form: Box<crate::dialogs_ribbon::RibbonForm>,
    },
    /// Developer › Controls › Properties.
    Control {
        form: Box<crate::dialogs_controls::ControlForm>,
    },
    /// Home › Font › Enclose Characters: the style (`none` takes the enclosure away, `shrink`,
    /// `enlarge`), the text and the shape (`circle`, `square`, `triangle`, `diamond`).
    Enclose {
        style: String,
        text: String,
        shape: String,
    },
    /// References › Footnotes › Footnote and Endnote (#385).
    NoteOptions {
        form: Box<crate::dialogs_notes::NoteForm>,
    },
    /// View › Templates › Templates and Add-ins (#377).
    Templates {
        form: Box<crate::dialogs_templates::TemplatesForm>,
    },
    /// Templates and Add-ins › Organizer: copy, delete and rename styles (#377).
    Organizer {
        form: Box<crate::dialogs_templates::OrganizerForm>,
    },
    /// Line Numbers, Hyphenation, Language, Envelopes and Labels (#407).
    Layout(Box<crate::dialogs_layout::LayoutDialog>),
    /// Layout (Position, Text Wrapping, Size), Format Picture and Format Shape for the selected
    /// object ([`crate::dialogs_object`]).
    Object(Box<crate::dialogs_object::ObjectDialog>),
    /// Developer › Legacy Tools: Form Field, Form Field Options and Help Text.
    Forms(Box<crate::dialogs_forms::FormDialog>),
    /// Legacy HTML Frameset Properties with safe editing of the modeled frameset part.
    Frameset(Box<crate::dialogs_frameset::FramesetDialog>),
    /// Offline WordPerfect-style command help and its display options.
    WordPerfectHelp(Box<crate::dialogs_wphelp::WordPerfectHelpDialog>),
    /// Bounded custom XML schema, element-attribute and options editors.
    CustomXml(Box<crate::dialogs_custom_xml::CustomXmlDialog>),
    /// Publisher links for fonts missing from the current document.
    FontDownload {
        fonts: Vec<crate::font_download::Row>,
        dont_show: bool,
        /// A download page was opened: the box says where to look for it.
        requested: bool,
    },
}

/// The Table Properties dialog's fields. Lengths are in the interface unit
/// ([`doc4me_geom::Unit`], inches by default).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableForm {
    pub width_on: bool,
    pub width: f32,
    /// `left`, `center` or `right`.
    pub align: String,
    pub indent: f32,
    /// Table direction: right to left (`w:bidiVisual`).
    pub rtl: bool,
    /// Text wrapping Around: a floating table (`w:tblpPr`).
    pub wrap_around: bool,
    pub row_height_on: bool,
    pub row_height: f32,
    pub row_exact: bool,
    pub allow_break: bool,
    pub header_row: bool,
    /// Every paragraph of the table keeps with the next one.
    pub keep_with_next: bool,
    pub column_width: f32,
    pub cell_width_on: bool,
    pub cell_width: f32,
    /// `top`, `center` or `bottom`; empty while the selected cells differ.
    pub valign: String,
    /// The settings the selected rows and cells differ in, by their `table.properties` names. Left
    /// alone they stay as they are; one that is set is for all of them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mixed: Vec<String>,
}

impl TableForm {
    /// The caret's table, row, column and cell as the dialog shows them.
    pub fn read(app: &WordApp) -> Option<TableForm> {
        use doc4me_doc::props::{Align, HeightRule, VAlign};
        let s = &app.session;
        let (tp, r, c) = s.sel.focus.path.cell()?;
        let t = s.doc.table(s.sel.focus.story, &tp)?;
        let k = crate::options::unit().pt_per_unit();
        let row = t.rows.get(r).map(|x| x.props.clone()).unwrap_or_default();
        let cell = t.rows.get(r).and_then(|x| x.cells.get(c)).map(|x| x.props.clone()).unwrap_or_default();
        let tw = doc4me_engine::cmd::page::sect(s).text_width();
        let width = t.props.width_pct.filter(|p| *p > 0.0).map(|p| tw * p.min(100.0) / 100.0).or(t.props.width.filter(|w| *w > 0.0));
        let fin = |v: f32| if v.is_finite() { v } else { 0.0 };
        // What the selected rows and cells don't agree on.
        let cells = doc4me_engine::cmd::table::selected_cells(s);
        let rows: std::collections::BTreeSet<usize> = cells.iter().map(|(r, _)| *r).collect();
        let row_differs = |same: &dyn Fn(&doc4me_doc::props::RowProps) -> bool| rows.iter().any(|r| t.rows.get(*r).is_some_and(|x| !same(&x.props)));
        let height = |p: &doc4me_doc::props::RowProps| p.height.filter(|_| p.height_rule != HeightRule::Auto).map(|h| (h, p.height_rule));
        let at = doc4me_layout::cell_valign(&s.doc, t, r, c);
        let differs = [
            ("allowBreak", row_differs(&|p| p.cant_split == row.cant_split)),
            ("headerRow", row_differs(&|p| p.header == row.header)),
            ("rowHeight", row_differs(&|p| height(p) == height(&row))),
            ("cellWidth", cells.iter().any(|(r, c)| t.rows.get(*r).and_then(|x| x.cells.get(*c)).is_some_and(|x| x.props.width != cell.width))),
            ("valign", cells.iter().any(|(r, c)| doc4me_layout::cell_valign(&s.doc, t, *r, *c) != at)),
        ];
        let mixed: Vec<String> = differs.into_iter().filter(|(_, d)| *d).map(|(k, _)| k.to_string()).collect();
        // A click on a box that is mixed switches the setting on, for all.
        let whole = |k: &str| !mixed.iter().any(|m| m == k);
        Some(TableForm {
            width_on: width.is_some(),
            width: fin(width.unwrap_or(tw)) / k,
            align: match t.props.align {
                Some(Align::Center) => "center",
                Some(Align::Right) => "right",
                _ => "left",
            }
            .into(),
            indent: fin(s.doc.table_indent(t)) / k,
            rtl: t.props.bidi_visual,
            wrap_around: t.props.float.is_some(),
            row_height_on: whole("rowHeight") && row.height.is_some() && row.height_rule != HeightRule::Auto,
            row_height: fin(row.height.unwrap_or(18.0)) / k,
            row_exact: row.height_rule == HeightRule::Exact,
            allow_break: whole("allowBreak") && !row.cant_split,
            header_row: whole("headerRow") && row.header,
            keep_with_next: doc4me_engine::cmd::table::keeps_with_next(t),
            column_width: fin(t.grid.get(t.grid_col(r, c)).copied().unwrap_or(72.0)) / k,
            cell_width_on: whole("cellWidth") && cell.width.is_some(),
            cell_width: fin(cell.width.unwrap_or(72.0)) / k,
            valign: match at {
                _ if !whole("valign") => "",
                VAlign::Center => "center",
                VAlign::Bottom => "bottom",
                _ => "top",
            }
            .into(),
            mixed,
        })
    }

    /// `table.properties` parameters for what differs from `basis` (empty when nothing does).
    pub fn changes(&self, basis: &TableForm) -> Value {
        let k = crate::options::unit().pt_per_unit();
        let moved = |a: f32, b: f32| (a - b).abs() > 1e-4;
        // The rows differed, and now have one setting.
        let settled = |k: &str| basis.mixed.iter().any(|m| m == k) && !self.mixed.iter().any(|m| m == k);
        let mut v = serde_json::Map::new();
        if self.width_on != basis.width_on || (self.width_on && moved(self.width, basis.width)) {
            v.insert("width".into(), if self.width_on { json!(self.width * k) } else { Value::Null });
        }
        if self.align != basis.align {
            v.insert("align".into(), json!(self.align));
        }
        if moved(self.indent, basis.indent) {
            v.insert("indent".into(), json!(self.indent * k));
        }
        if self.rtl != basis.rtl {
            v.insert("rtl".into(), json!(self.rtl));
        }
        if settled("rowHeight")
            || self.row_height_on != basis.row_height_on
            || (self.row_height_on && (moved(self.row_height, basis.row_height) || self.row_exact != basis.row_exact))
        {
            v.insert("rowHeight".into(), if self.row_height_on { json!(self.row_height * k) } else { Value::Null });
            v.insert("rowHeightRule".into(), json!(if self.row_exact { "exact" } else { "atLeast" }));
        }
        if settled("allowBreak") || self.allow_break != basis.allow_break {
            v.insert("allowBreak".into(), json!(self.allow_break));
        }
        if settled("headerRow") || self.header_row != basis.header_row {
            v.insert("headerRow".into(), json!(self.header_row));
        }
        if self.keep_with_next != basis.keep_with_next {
            v.insert("keepWithNext".into(), json!(self.keep_with_next));
        }
        if moved(self.column_width, basis.column_width) {
            v.insert("columnWidth".into(), json!(self.column_width * k));
        }
        if settled("cellWidth") || self.cell_width_on != basis.cell_width_on || (self.cell_width_on && moved(self.cell_width, basis.cell_width)) {
            v.insert("cellWidth".into(), if self.cell_width_on { json!(self.cell_width * k) } else { Value::Null });
        }
        if self.valign != basis.valign {
            v.insert("valign".into(), json!(self.valign));
        }
        Value::Object(v)
    }
}

/// The address parts Match Fields lists, with their keys in `mailings.matchFields`' `address`.
pub const ADDRESS_PARTS: [(&str, &str); 9] = [
    ("Courtesy Title", "title"),
    ("First Name", "firstName"),
    ("Last Name", "lastName"),
    ("Company", "company"),
    ("Address", "address"),
    ("City", "city"),
    ("State", "state"),
    ("Postal Code", "postal"),
    ("Country", "country"),
];

/// The `mailings.rules` parameters a Merge Rule dialog stands for, once it names a field.
pub fn rule_params(d: &Dialog) -> Option<Value> {
    let Dialog::MergeRule { rule, field, value, then, els, .. } = d else { return None };
    let field = field.trim();
    if field.is_empty() {
        return None;
    }
    Some(if rule == "SKIPIF" {
        json!({"rule": "SKIPIF", "field": field, "value": value})
    } else {
        json!({"rule": "IF", "field": field, "value": value, "then": then, "else": els})
    })
}

/// The fields a new recipient list starts with.
pub const NEW_LIST_FIELDS: [&str; 5] = ["First Name", "Last Name", "Address", "City", "Postal Code"];

/// A typed recipient list ready for `mailings.recipients`: field names trimmed, blank rows
/// dropped. An error says what to fix.
pub fn recipient_table(fields: &[String], rows: &[Vec<String>]) -> Result<Value, &'static str> {
    let fields: Vec<&str> = fields.iter().map(|f| f.trim()).collect();
    if fields.is_empty() {
        return Err("Add at least one field.");
    }
    if fields.iter().any(|f| f.is_empty()) {
        return Err("Every field needs a name.");
    }
    for (i, f) in fields.iter().enumerate() {
        if fields.iter().skip(i + 1).any(|g| g.eq_ignore_ascii_case(f)) {
            return Err("Field names must be different.");
        }
    }
    let rows: Vec<&Vec<String>> = rows.iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
    if rows.is_empty() {
        return Err("Type at least one recipient.");
    }
    Ok(json!({"fields": fields, "rows": rows}))
}

/// The style of the table at the caret, when it is a table style.
pub(crate) fn current_table_style(app: &WordApp) -> Option<String> {
    let s = &app.session;
    let (tp, _, _) = s.sel.focus.path.cell()?;
    let id = s.doc.table(s.sel.focus.story, &tp)?.props.style.clone()?;
    s.doc.styles.get(&id).filter(|st| st.kind == doc4me_doc::StyleKind::Table).map(|st| st.id.clone())
}

/// A colour menu: a swatch with the colour grid and No Color. `value` is hex, empty for none.
/// Find and Replace's exception words: typed, or picked from the document's words that Find what
/// is part of.
fn exception_words(app: &mut WordApp, ui: &mut Ui, query: &str, match_case: bool, extra: &mut FindExtra) {
    ui.horizontal(|ui| {
        let label = ui.label(tl!("Exceptions (optional)"));
        ui.add(crate::widgets::text_line(&mut extra.except).desired_width(200.0)).labelled_by(label.id);
        if ui.add_enabled(!query.trim().is_empty(), egui::Button::new(tl!("Suggestions"))).clicked() {
            let r = app.run("edit.containingWords", json!({"text": query, "matchCase": match_case})).unwrap_or_default();
            let words = r["words"].as_array().cloned().unwrap_or_default();
            extra.containing = Some(words.iter().filter_map(|w| Some((w["word"].as_str()?.to_string(), w["count"].as_u64()?))).collect());
        }
    });
    let Some(words) = &extra.containing else { return };
    if words.is_empty() {
        ui.label(egui::RichText::new(tl!("No matches")).small().weak());
        return;
    }
    let mut chosen = doc4me_engine::thai_find::parse_list(&extra.except);
    let mut changed = false;
    egui::ScrollArea::vertical().id_salt("containing_words").max_height(90.0).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.set_max_width(340.0);
            for (w, n) in words {
                let mut on = chosen.contains(w);
                if ui.checkbox(&mut on, format!("{w} ({n})")).changed() {
                    changed = true;
                    if on { chosen.push(w.clone()) } else { chosen.retain(|c| c != w) }
                }
            }
        });
    });
    if changed {
        extra.except = chosen.join(", ");
    }
}

pub(crate) fn color_menu(ui: &mut Ui, name: &str, theme: &[doc4me_doc::Rgb], value: &mut String) {
    color_field(ui, name, theme, value, "No Color", "");
}

/// A colour field: a swatch and a drop-down with `none_label` (which sets `none_value`), the
/// colour grid, Recent Colors and More Colors… (#606). `value` is hex or `none_value`; `name` is the
/// caption beside it, as shown, for screen readers.
pub(crate) fn color_field(ui: &mut Ui, name: &str, theme: &[doc4me_doc::Rgb], value: &mut String, none_label: &str, none_value: &str) {
    ui.horizontal(|ui| {
        let id = ui.scope_id().with("colorField");
        crate::colors::take_field(ui.ctx(), id, value);
        let c = doc4me_doc::Rgb::parse(value);
        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
        let t = Tokens::get(ui.ctx());
        match c {
            Some(c) => {
                ui.painter().rect_filled(r, 2.0, crate::theme::c32(c));
            }
            None => {
                ui.painter().line_segment([r.left_bottom(), r.right_top()], egui::Stroke::new(1.0, t.text_dim));
            }
        }
        ui.painter().rect_stroke(r, 2.0, egui::Stroke::new(1.0, t.border_strong), egui::StrokeKind::Inside);
        let label = if c.is_some() { value.clone() } else { tl!(none_label).to_string() };
        let full = format!("{}: {label}", name.trim_end_matches([':', '：', ' ']));
        let menu = ui.menu_button(
            label,
            crate::rtl::inside(|ui| {
                if ui.button(tl!(none_label)).clicked() {
                    *value = none_value.to_string();
                    ui.close();
                }
                crate::colors::field_menu(ui, theme, id, value);
            }),
        );
        crate::widgets::name_field(&menu.response, &full);
    });
}

impl Dialog {
    /// Whether the document can be worked on beside the dialog, as in Word: Find, Replace and Go To,
    /// and those that put something at the caret time after time. One that opens by itself doesn't
    /// take the keyboard from the text either. The others are answered first.
    pub fn modeless(&self) -> bool {
        match self {
            Dialog::Find { .. } | Dialog::Goto { .. } | Dialog::InsertMergeField { .. } => true,
            // (Picking the character of a bullet blocks the window as Define New Bullet does.)
            Dialog::Insert(d) => matches!(d.name(), "symbol" | "crossReference") && d.bullet().is_none(),
            Dialog::Refs(d) => matches!(d.name(), "markEntry" | "markTocEntry" | "markCitation"),
            _ => self.is_notice(),
        }
    }

    /// The dialog this one was opened from, back with what was chosen here once this one closes.
    fn opener(self) -> Option<Dialog> {
        match self {
            Dialog::Insert(d) => d.bullet().map(|form| Dialog::DefineBullet { form: Box::new(form.clone()) }),
            _ => None,
        }
    }

    /// One that comes up by itself and leaves the keyboard where it is.
    fn is_notice(&self) -> bool {
        matches!(self, Dialog::FontDownload { .. } | Dialog::UpdateStatus { .. } | Dialog::UpdatePermission)
    }

    pub fn name(&self) -> &'static str {
        match self {
            Dialog::RenameDocument { .. } => "renameDocument",
            Dialog::Font { .. } => "font",
            Dialog::Paragraph { .. } => "paragraph",
            Dialog::ParagraphSort { .. } => "paragraphSort",
            Dialog::Tabs { .. } => "tabs",
            Dialog::Borders { .. } => "borders",
            Dialog::Find { replace_mode: false, .. } => "find",
            Dialog::Find { .. } => "replace",
            Dialog::Goto { .. } => "goto",
            Dialog::InsertTable { .. } => "insertTable",
            Dialog::PageSetup { .. } => "pageSetup",
            Dialog::Properties { .. } => "customProperties",
            Dialog::Link { .. } => "link",
            Dialog::WordCount { .. } => "wordCount",
            Dialog::Zoom { .. } => "zoom",
            Dialog::Watermark { .. } => "watermark",
            Dialog::Phonetic { .. } => "phonetic",
            Dialog::FitText { .. } => "fitText",
            Dialog::TwoLinesInOne { .. } => "twoLinesInOne",
            Dialog::HorizontalInVertical { .. } => "horizontalInVertical",
            Dialog::NewStyle { .. } => "newStyle",
            Dialog::ModifyStyle { .. } => "modifyStyle",
            Dialog::ManageStyles { .. } => "manageStyles",
            Dialog::TableStyle(f) => f.name(),
            Dialog::Commands { .. } => "commands",
            Dialog::Insert(d) => d.name(),
            Dialog::Refs(d) => d.name(),
            Dialog::Icons { .. } => "icons",
            Dialog::PasteSpecial { .. } => "pasteSpecial",
            Dialog::About => "about",
            Dialog::UpdateStatus { .. } => "updateStatus",
            Dialog::UpdatePermission => "updatePermission",
            Dialog::FontDownload { .. } => "fontDownload",
            Dialog::SaveChanges { .. } => "saveChanges",
            Dialog::ExportRadioChoices { .. } => "exportRadioChoices",
            Dialog::DiscardRecovery { .. } => "discardRecovery",
            Dialog::ReclaimRecovery => "reclaimBackups",
            Dialog::EmbeddedFile { .. } => "embeddedFile",
            Dialog::RecipientList { .. } => "recipientList",
            Dialog::SelectTable { .. } => "selectTable",
            Dialog::InsertMergeField { .. } => "insertMergeField",
            Dialog::FindRecipient { .. } => "findRecipient",
            Dialog::FieldCode { edit: false, .. } => "fieldCode",
            Dialog::FieldCode { .. } => "editFieldCode",
            Dialog::MergeRule { rule, .. } if rule == "SKIPIF" => "ruleSkipIf",
            Dialog::MergeRule { .. } => "ruleIf",
            Dialog::MatchFields { .. } => "matchFields",
            Dialog::CheckErrors { .. } => "checkErrors",
            Dialog::TableProperties { .. } => "tableProperties",
            Dialog::Password { .. } => "password",
            Dialog::EncryptPassword { .. } => "encryptPassword",
            Dialog::DefineList { .. } => "defineList",
            Dialog::DefineBullet { .. } => "defineBullet",
            Dialog::TrackOptions { .. } => "trackChangesOptions",
            Dialog::Review(d) => d.name(),
            Dialog::CustomizeKeyboard { .. } => "customizeKeyboard",
            Dialog::ListCommands { .. } => "listCommands",
            Dialog::Misc(d) => d.name(),
            Dialog::Tools(d) => d.name(),
            Dialog::Data(d) => d.name(),
            Dialog::CustomizeRibbon { .. } => "customizeRibbon",
            Dialog::Control { .. } => "controlProperties",
            Dialog::Enclose { .. } => "enclose",
            Dialog::NoteOptions { .. } => "noteOptions",
            Dialog::Templates { .. } => "templates",
            Dialog::Organizer { .. } => "organizer",
            Dialog::Layout(d) => d.name(),
            Dialog::Object(d) => d.name(),
            Dialog::Forms(d) => d.name(),
            Dialog::Frameset(d) => d.name(),
            Dialog::WordPerfectHelp(d) => d.name(),
            Dialog::CustomXml(d) => d.name(),
        }
    }

    /// The dialog that shows a report command's result: Match Fields, Check for Errors.
    pub fn report(id: &str, v: &Value) -> Option<Dialog> {
        let strings = |k: &str| -> Vec<String> {
            v.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default()
        };
        match id {
            "mailings.matchFields" => {
                Some(Dialog::MatchFields { fields: strings("fields"), address: v.get("address").cloned().unwrap_or(Value::Null) })
            }
            "mailings.checkErrors" => {
                Some(Dialog::CheckErrors { unknown: strings("unknownFields"), records: v.get("records").and_then(Value::as_u64).unwrap_or(0) })
            }
            _ => None,
        }
    }

    pub fn open(name: &str, app: &mut WordApp) -> Option<Dialog> {
        if name == "renameDocument" {
            return Some(Dialog::RenameDocument { name: app.title_stem(), message: String::new(), focus: true });
        }
        if name == "fontDownload" {
            return Some(crate::font_download::open(app));
        }
        if let Some(d) = crate::dialogs_insert::open(name, app) {
            return Some(Dialog::Insert(Box::new(d)));
        }
        if let Some(d) = crate::dialogs_refs::open(name, app) {
            return Some(Dialog::Refs(Box::new(d)));
        }
        if let Some(d) = crate::dialogs_layout::open(name, app) {
            return Some(Dialog::Layout(Box::new(d)));
        }
        if let Some(d) = crate::dialogs_misc::open(name, app) {
            return Some(Dialog::Misc(Box::new(d)));
        }
        if let Some(d) = crate::dialogs_tools::open(name, app) {
            return Some(Dialog::Tools(Box::new(d)));
        }
        if let Some(d) = crate::dialogs_data::open(name, app) {
            return Some(Dialog::Data(Box::new(d)));
        }
        if let Some(d) = crate::dialogs_object::open(name, app) {
            return Some(Dialog::Object(Box::new(d)));
        }
        if let Some(d) = crate::dialogs_frameset::open(name, app) {
            return Some(Dialog::Frameset(Box::new(d)));
        }
        if let Some(d) = crate::dialogs_wphelp::open(name, app) {
            return Some(Dialog::WordPerfectHelp(Box::new(d)));
        }
        if let Some(d) = crate::dialogs_custom_xml::open(name, app) {
            return Some(Dialog::CustomXml(Box::new(d)));
        }
        if matches!(
            name,
            "insertFormField"
                | "formFieldOptions"
                | "formFieldHelp"
                | "sectionProtection"
                | "autoSummarize"
                | "formatFrame"
                | "chineseConversion"
                | "consistencyChecker"
                | "showRepairs"
                | "letterWizard"
                | "editLinks"
                | "hangulHanja"
        ) {
            return crate::dialogs_forms::open(name, app).map(|d| Dialog::Forms(Box::new(d)));
        }
        if matches!(name, "compare" | "combine" | "autoCorrect" | "smartTags" | "restrictEditing" | "acceptRejectChanges" | "highlightChanges") {
            return crate::dialogs_review::open(name, app).map(|d| Dialog::Review(Box::new(d)));
        }
        let st = app.session.run("format.state", &json!({})).unwrap_or_default();
        let s = |k: &str| st.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let b = |k: &str| st.get(k).and_then(Value::as_bool).unwrap_or(false);
        let n = |k: &str| st.get(k).and_then(Value::as_f64).map(|v| v as f32);
        Some(match name {
            "font" => {
                let font = app.previews.font_shown(&s("font"));
                let font_ea = app.previews.font_shown(&s("fontEastAsia"));
                let font_cs = app.previews.font_shown(&s("fontCs"));
                // Empty while the text has several styles, or only part of it is underlined.
                let underline_style = s("underlineStyle");
                let border_line = st.get("borderLine").filter(|v| !v.is_null());
                let border_style = border_line.and_then(|v| v.get("style")).and_then(Value::as_str).unwrap_or("single").to_string();
                let border_color = border_line
                    .and_then(|v| v.get("color"))
                    .and_then(|v| serde_json::from_value::<doc4me_doc::Rgb>(v.clone()).ok())
                    .map_or_else(|| "auto".to_string(), |c| c.hex());
                let shading =
                    st.get("shading").and_then(|v| serde_json::from_value::<doc4me_doc::Rgb>(v.clone()).ok()).map_or_else(String::new, |c| c.hex());
                let lang = crate::i18n::current().code();
                let text = app.session.selected_text();
                let text = if text.is_empty() {
                    app.session.doc.para_at(&app.session.sel.focus).map(|p| p.plain_text().to_string()).unwrap_or_default()
                } else {
                    text
                };
                let asian = ["zh", "ja", "ko"].iter().any(|l| lang.starts_with(l)) || b("namedEastAsianFont") || text.chars().any(east_asian_char);
                let mixed: Vec<String> = st.get("mixed").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
                let mut d = Dialog::Font {
                    font_was: font.clone(),
                    font,
                    font_ea_was: font_ea.clone(),
                    font_ea,
                    asian,
                    size: st.get("size").and_then(Value::as_f64).map(|v| v.to_string()).unwrap_or_default(),
                    size_cs: st.get("sizeCs").and_then(Value::as_f64).map(|v| v.to_string()).unwrap_or_default(),
                    bold: b("bold"),
                    italic: b("italic"),
                    underline_style,
                    underline_color: s("underlineColor"),
                    underline: b("underline"),
                    strike: b("strike"),
                    double_strike: b("doubleStrike"),
                    sup: b("superscript"),
                    sub: b("subscript"),
                    small_caps: b("smallCaps"),
                    caps: b("caps"),
                    hidden: b("hidden"),
                    outline: b("outline"),
                    shadow: b("shadow"),
                    emboss: b("emboss"),
                    engrave: b("engrave"),
                    color: s("color"),
                    position: n("position"),
                    scale: n("scale"),
                    spacing: n("spacing"),
                    shading,
                    border_enabled: b("border"),
                    border_style,
                    border_width: border_line.and_then(|v| v.get("width")).and_then(Value::as_f64).map_or(0.5, |v| v as f32),
                    border_color,
                    lang: s("lang"),
                    lang_bidi: {
                        let lang = s("langBidi");
                        if lang.is_empty() && !mixed.iter().any(|m| m == "langBidi") { "th-TH".into() } else { lang }
                    },
                    font_cs,
                    bold_cs: b("boldCs"),
                    italic_cs: b("italicCs"),
                    kern: n("kern"),
                    ligatures: s("ligatures"),
                    mixed,
                    tab: 0,
                    start: serde_json::Map::new(),
                    start_form: None,
                };
                let props = font_props(&d);
                if let Dialog::Font { start, .. } = &mut d {
                    *start = props;
                }
                let mut snapshot = d.clone();
                if let Dialog::Font { start_form, .. } = &mut snapshot {
                    *start_form = None;
                }
                if let Dialog::Font { start_form, .. } = &mut d {
                    *start_form = Some(Box::new(snapshot));
                }
                d
            }
            "paragraph" | "asianTypography" => {
                let tab = if name == "asianTypography" { 2 } else { 0 };
                Dialog::Paragraph { form: Box::new(crate::dialogs_paragraph::ParagraphForm::read(app, tab)?) }
            }
            "paragraphSort" => Dialog::ParagraphSort { descending: false, over: crate::dialogs_para::sort_basis(app), message: String::new() },
            "tabs" => Dialog::Tabs { form: Box::new(crate::dialogs_para::TabsForm::read(app)?) },
            "borders" | "pageBorders" | "shading" => {
                let tab = match name {
                    "pageBorders" => 1,
                    "shading" => 2,
                    _ => 0,
                };
                Dialog::Borders { form: Box::new(crate::dialogs_para::BordersForm::read(app, tab)?) }
            }
            // Find Options (Japanese) are part of Advanced Find's search options.
            "find" | "replace" | "fuzzyOptions" => Dialog::Find {
                query: if app.session.sel.is_collapsed() { app.session.find.query.clone() } else { app.session.selected_text() },
                replace: app.session.find.replace.clone(),
                match_case: app.session.find.match_case,
                whole_word: app.session.find.whole_word,
                regex: app.session.find.regex,
                extra: FindExtra {
                    wildcards: app.session.find.wildcards,
                    prefix: app.session.find.match_prefix,
                    suffix: app.session.find.match_suffix,
                    ignore_punct: app.session.find.ignore_punct,
                    ignore_space: app.session.find.ignore_space,
                    fuzzy: app.session.find.fuzzy.on,
                    thai_words: app.session.find.thai_words,
                    except: app.session.find.except.join(", "),
                    containing: None,
                    more: name == "fuzzyOptions"
                        || app.session.find.fuzzy.on
                        || app.session.find.wildcards
                        || app.session.find.match_prefix
                        || app.session.find.match_suffix
                        || app.session.find.ignore_punct
                        || app.session.find.ignore_space
                        || app.session.find.thai_words
                        || !app.session.find.except.is_empty(),
                    to_replace: false,
                    focus: true,
                },
                replace_mode: name == "replace",
                message: String::new(),
            },
            "goto" => Dialog::Goto { page: String::new() },
            "customProperties" => Dialog::Properties { form: Box::new(crate::dialogs_properties::PropertiesForm::read(app)) },
            "insertTable" => Dialog::InsertTable { rows: 2, cols: 5 },
            // More Paper Sizes… opens the dialog at its paper.
            "pageSetup" | "paperSize" => {
                let tab = if name == "paperSize" { crate::dialogs_page::PAPER_TAB } else { 0 };
                Dialog::PageSetup { form: Box::new(crate::dialogs_page::PageForm::read(app, tab)) }
            }
            "link" => Dialog::Link { form: Box::new(crate::dialogs_link::LinkForm::read(app)) },
            "wordCount" => Dialog::WordCount { stats: app.session.run("review.wordCount", &json!({})).unwrap_or_default() },
            "zoom" => Dialog::Zoom { percent: (app.session.view.zoom * 100.0).round() },
            "watermark" => Dialog::Watermark { form: Box::new(crate::dialogs_watermark::WatermarkForm::new(app)) },
            "phonetic" => {
                let v = doc4me_engine::cmd::phonetic::state(&app.session);
                let f = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                Dialog::Phonetic {
                    base: s("base"),
                    ruby: s("ruby"),
                    align: s("align"),
                    size: f("size"),
                    offset: f("offset"),
                    existing: v.get("existing").and_then(Value::as_bool).unwrap_or(false),
                }
            }
            "fitText" => {
                let v = doc4me_engine::cmd::asian_layout::state(&app.session);
                let width = v.get("fitText").and_then(Value::as_f64);
                Dialog::FitText { width: width.unwrap_or(72.0) as f32, existing: width.is_some() }
            }
            "twoLinesInOne" => {
                let v = doc4me_engine::cmd::asian_layout::state(&app.session);
                let existing = v.get("twoLinesInOne").and_then(Value::as_bool).unwrap_or(false);
                let brackets = v.get("brackets").and_then(Value::as_str).unwrap_or("none").to_string();
                Dialog::TwoLinesInOne { on: true, brackets, existing }
            }
            "horizontalInVertical" => {
                let v = doc4me_engine::cmd::asian_layout::state(&app.session);
                Dialog::HorizontalInVertical { value: v.get("horizontalInVertical").and_then(Value::as_bool).unwrap_or(false) }
            }
            "newStyle" => Dialog::NewStyle { name: "Style1".into(), based_on: "Normal".into(), back: false },
            "manageStyles" => Dialog::ManageStyles { alphabetical: false, selected: s("style") },
            "newTableStyle" => crate::dialogs_table_style::open(app, "newTableStyle")?,
            "modifyTableStyle" => crate::dialogs_table_style::open(app, "modifyTableStyle")?,
            "commands" => Dialog::Commands { query: String::new() },
            "icons" => Dialog::Icons { query: String::new(), category: String::new(), selected: String::new() },
            "tableProperties" => {
                let form = Box::new(TableForm::read(app)?);
                Dialog::TableProperties { basis: form.clone(), form }
            }
            "enclose" => {
                // The selection's text and its enclosure, if it has one.
                let t = doc4me_engine::cmd::format::enclose_target(&app.session).ok();
                let cur = t.as_ref().and_then(|t| t.current.clone());
                Dialog::Enclose {
                    style: cur.as_ref().map_or("shrink", |e| e.style.name()).into(),
                    shape: cur.as_ref().map_or("circle", |e| e.shape.name()).into(),
                    text: t.map(|t| t.text).unwrap_or_default(),
                }
            }
            "pasteSpecial" => Dialog::paste_special(app, &json!({})),
            "about" => Dialog::About,
            // The current list to edit, or a new one to type.
            "recipientList" | "newRecipientList" => {
                let m = &app.session.merge;
                if name == "recipientList" && !m.headers.is_empty() {
                    // Every record, also those Filter and Sort leaves out of the merge: OK writes the whole
                    // list back.
                    let rows = m.all_rows.as_ref().unwrap_or(&m.rows).clone();
                    let view = RecipientView { existing: true, ..Default::default() };
                    Dialog::RecipientList { fields: m.headers.clone(), rows, message: String::new(), view }
                } else {
                    let fields: Vec<String> = NEW_LIST_FIELDS.iter().map(|f| f.to_string()).collect();
                    let rows = vec![vec![String::new(); fields.len()]];
                    Dialog::RecipientList { fields, rows, message: String::new(), view: RecipientView::default() }
                }
            }
            "insertMergeField" => {
                let fields = app.session.merge.headers.clone();
                Dialog::InsertMergeField { field: fields.first().cloned().unwrap_or_default(), fields }
            }
            "findRecipient" => Dialog::FindRecipient { text: String::new(), message: String::new() },
            "fieldCode" => Dialog::FieldCode { code: String::new(), edit: false, message: String::new() },
            "editFieldCode" => {
                let field = doc4me_engine::cmd::fields::selected(&app.session).into_iter().next()?;
                Dialog::FieldCode { code: field.instr, edit: true, message: String::new() }
            }
            "encryptPassword" => Dialog::EncryptPassword { password: Password::default(), confirm: Password::default(), message: String::new() },
            "ruleIf" | "ruleSkipIf" => {
                let fields = app.session.merge.headers.clone();
                Dialog::MergeRule {
                    rule: if name == "ruleSkipIf" { "SKIPIF" } else { "IF" }.into(),
                    field: fields.first().cloned().unwrap_or_default(),
                    fields,
                    value: String::new(),
                    then: String::new(),
                    els: String::new(),
                }
            }
            "matchFields" | "checkErrors" => {
                let id = if name == "matchFields" { "mailings.matchFields" } else { "mailings.checkErrors" };
                return Self::report(id, &app.session.run(id, &json!({})).unwrap_or_default());
            }
            "defineList" => Dialog::DefineList { form: Box::new(crate::dialogs_lists::ListForm::read(app)) },
            "defineBullet" => Dialog::DefineBullet { form: Box::new(crate::dialogs_bullet::DefineBulletForm::new(app)) },
            "trackChangesOptions" => Dialog::TrackOptions { form: Box::new(crate::dialogs_lists::TrackForm::read(app)) },
            "customizeKeyboard" => Dialog::CustomizeKeyboard { form: Box::new(crate::dialogs_keyboard::KeyboardForm::read(app)) },
            "listCommands" => Dialog::ListCommands { all: false },
            // Modify Style for the style of the paragraph at the caret.
            "modifyStyle" => {
                let id = app.session.doc.para_at(&app.session.sel.focus).and_then(|p| p.props.style.clone()).unwrap_or_else(|| "Normal".into());
                return Dialog::modify_style(app, &id);
            }
            "customizeRibbon" => {
                Dialog::CustomizeRibbon { form: Box::new(crate::dialogs_ribbon::RibbonForm::read(app, crate::dialogs_ribbon::Page::Ribbon)) }
            }
            "customizeQuickAccess" => {
                Dialog::CustomizeRibbon { form: Box::new(crate::dialogs_ribbon::RibbonForm::read(app, crate::dialogs_ribbon::Page::QuickAccess)) }
            }
            "noteOptions" => Dialog::NoteOptions { form: Box::new(crate::dialogs_notes::NoteForm::read(app)) },
            "templates" => Dialog::Templates { form: Box::new(crate::dialogs_templates::TemplatesForm::read(app)) },
            "organizer" => Dialog::Organizer { form: Box::new(crate::dialogs_templates::OrganizerForm::read(app, None)) },
            "controlProperties" => match crate::dialogs_controls::ControlForm::read(app) {
                Some(form) => Dialog::Control { form: Box::new(form) },
                None => {
                    app.status(tl!("Put the caret in a content control first."));
                    return None;
                }
            },
            _ => return None,
        })
    }

    /// Paste Special for a clipboard payload (`text`, `html`, `rtf`; empty = Doc4Me's own copy).
    pub fn paste_special(app: &WordApp, payload: &Value) -> Dialog {
        let formats: Vec<String> = doc4me_engine::cmd::paste::available(&app.session, payload).into_iter().map(str::to_string).collect();
        let mut kept = json!({});
        for k in ["text", "html", "rtf"] {
            if let Some(t) = payload.get(k).and_then(Value::as_str) {
                kept[k] = json!(t);
            }
        }
        Dialog::PasteSpecial { formats, choice: 0, payload: kept }
    }

    pub fn modify_style(app: &WordApp, id: &str) -> Option<Dialog> {
        let st = app.session.doc.styles.get(id)?;
        let form = crate::dialogs_style::StyleForm::read(app, id)?;
        let rc = app.session.doc.styles.resolve_char(
            if st.kind == doc4me_doc::StyleKind::Paragraph { Some(id) } else { None },
            &doc4me_doc::CharProps { style: if st.kind == doc4me_doc::StyleKind::Character { Some(id.into()) } else { None }, ..Default::default() },
        );
        let rp = app.session.doc.styles.resolve_para(&doc4me_doc::ParaProps { style: Some(id.into()), ..Default::default() });
        Some(Dialog::ModifyStyle {
            back: false,
            resume: None,
            id: id.into(),
            name: st.name.clone(),
            font: rc.font,
            size: rc.size,
            bold: rc.bold,
            italic: rc.italic,
            color: match rc.color {
                doc4me_doc::TextColor::Rgb(c) => c.hex(),
                doc4me_doc::TextColor::Auto => "auto".into(),
            },
            before: rp.space_before,
            after: rp.space_after,
            extra_chr: serde_json::Map::new(),
            extra_para: serde_json::Map::new(),
            form: Box::new(form),
        })
    }
}

/// Grid picker for Insert › Table (hover to size, click to insert).
pub fn table_grid_picker(ui: &mut Ui, app: &mut WordApp) {
    let t = Tokens::get(ui.ctx());
    let id = egui::Id::unique("table_picker_hover");
    let hover: (usize, usize) = ui.data(|d| d.get_temp(id)).unwrap_or((0, 0));
    ui.label(if hover.0 > 0 {
        crate::i18n::fmt(tl!("{cols}×{rows} Table"), &[("cols", &hover.1.to_string()), ("rows", &hover.0.to_string())])
    } else {
        tl!("Insert Table").to_string()
    });
    let mut new_hover = (0, 0);
    let mut clicked = None;
    crate::rtl::Grid::new("tgp").spacing(vec2(2.0, 2.0)).min_col_width(16.0).min_row_height(16.0).show(ui, |ui| {
        for r in 1..=8 {
            for c in 1..=10 {
                let (rect, resp) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
                resp.widget_info(|| {
                    let name = crate::i18n::fmt(tl!("{cols}×{rows} Table"), &[("cols", &c.to_string()), ("rows", &r.to_string())]);
                    egui::WidgetInfo::labeled(egui::Role::Button, true, name)
                });
                let on = r <= hover.0 && c <= hover.1;
                ui.painter().rect(
                    rect,
                    1.0,
                    if on { t.checked } else { t.input },
                    egui::Stroke::new(1.0, if on { t.accent } else { t.border_strong }),
                    egui::StrokeKind::Inside,
                );
                // Halfway into the gaps too: between two squares the size stays shown.
                if ui.rect_contains_pointer(rect.expand(1.0)) {
                    new_hover = (r, c);
                }
                if resp.clicked() {
                    clicked = Some((r, c));
                }
            }
            ui.end_row();
        }
    });
    ui.data_mut(|d| d.insert_temp(id, new_hover));
    // The page shows the table meanwhile, as in Word.
    app.canvas.table_preview = (new_hover.0 > 0 && clicked.is_none()).then_some(new_hover);
    if let Some((r, c)) = clicked {
        let _ = app.run("insert.table", json!({"rows": r, "cols": c}));
        ui.close();
    }
}

/// Takes the clicks and drags beside a window that has to be answered first; drawn just before it.
/// (egui's modal layer keeps the keyboard and hovering from what is behind, not the clicks.)
pub(crate) fn backdrop(ctx: &egui::Context, window: egui::Id) {
    let screen = ctx.content_rect();
    let id = window.with("backdrop");
    egui::Area::new(id).order(egui::Order::Middle).fixed_pos(screen.min).constrain(false).sense(egui::Sense::hover()).show(ctx, |ui| {
        ui.allocate_rect(screen, egui::Sense::CLICK | egui::Sense::DRAG);
    });
}

/// How long a dialog shakes after a press beside it, in seconds.
const SHAKE_SECS: f64 = 0.4;

/// Where a shaking dialog is at `t` (0 to 1) of its shake: three swings to the sides, dying away.
fn shake_offset(t: f32) -> f32 {
    6.0 * (t * 3.0 * std::f32::consts::TAU).sin() * (1.0 - t)
}

/// A press beside a dialog that has to be answered first shakes it; with animation effects off its
/// edge flashes instead. `shown`: it was open before this frame, as a press may have opened it.
fn shake(ctx: &egui::Context, layer: egui::LayerId, rect: egui::Rect, shown: bool, animate: bool) {
    let key = layer.id.with("shake");
    let now = ctx.input(|i| i.time);
    let running = |start: &f64| (0.0..SHAKE_SECS).contains(&(now - start));
    let mut start = ctx.data(|d| d.get_temp::<f64>(key)).filter(running).filter(|_| shown);
    let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
    // (A list that hangs out of the dialog is a layer of its own.)
    let beside = pressed.is_some_and(|p| !rect.contains(p) && ctx.layer_id_at(p).is_none_or(|l| l == layer || l.order == egui::Order::Background));
    if start.is_none() && shown && beside {
        start = Some(now);
    }
    let Some(start) = start else {
        ctx.data_mut(|d| d.remove::<f64>(key));
        return;
    };
    ctx.data_mut(|d| d.insert_temp(key, start));
    ctx.request_repaint();
    let t = ((now - start) / SHAKE_SECS) as f32;
    if animate {
        ctx.transform_layer_shapes(layer, egui::emath::TSTransform::from_translation(vec2(shake_offset(t), 0.0)));
    } else if ((t * 4.0) as u32).is_multiple_of(2) {
        let edge = egui::Stroke::new(2.0, crate::theme::Tokens::get(ctx).accent);
        ctx.layer_painter(layer).rect_stroke(rect, 6.0, edge, egui::StrokeKind::Inside);
    }
}

/// The open dialog, as (window id, frames it has been centred for).
fn dialog_top_key() -> egui::Id {
    egui::Id::unique("dialog_top")
}

/// Frames a dialog stays centred: the first one measures it, the second centres that size.
const DIALOG_CENTRED_FRAMES: u8 = 2;

/// Places a dialog: centred for its first frames, then left where it is with its top-centre point
/// as the pivot, so a taller or shorter tab (Paragraph, Font, Borders and Shading…) only moves
/// the bottom edge and the tab strip stays under the mouse (#507). It is no longer anchored after
/// that, so dragging the title bar moves it (#732). egui keeps it on screen if it grows past the
/// bottom.
fn place_dialog<'a>(ctx: &egui::Context, id: egui::Id, w: egui::Window<'a>) -> egui::Window<'a> {
    let w = w.pivot(egui::Align2::CENTER_TOP);
    match ctx.data(|d| d.get_temp::<(egui::Id, u8)>(dialog_top_key())) {
        Some((open, frames)) if open == id && frames >= DIALOG_CENTRED_FRAMES => w,
        _ => w.anchor(egui::Align2::CENTER_CENTER, vec2(0.0, -40.0)),
    }
}

/// After a frame of a dialog: counts the frames it has been centred for.
/// Gives how many there were before this one.
fn count_dialog_frame(ctx: &egui::Context, id: egui::Id) -> u8 {
    let frames = match ctx.data(|d| d.get_temp::<(egui::Id, u8)>(dialog_top_key())) {
        Some((open, frames)) if open == id => frames,
        _ => 0,
    };
    if frames < DIALOG_CENTRED_FRAMES {
        ctx.data_mut(|d| d.insert_temp(dialog_top_key(), (id, frames + 1)));
    }
    frames
}

/// The dialog's name in its title bar (English).
fn window_title(d: &Dialog) -> &'static str {
    match d {
        Dialog::RenameDocument { .. } => "Rename Document",
        Dialog::Font { .. } => "Font",
        Dialog::Paragraph { .. } => "Paragraph",
        Dialog::ParagraphSort { .. } => "Sort Paragraphs",
        Dialog::Tabs { .. } => "Tabs",
        Dialog::Borders { .. } => "Borders and Shading",
        Dialog::Find { replace_mode: false, .. } => "Find",
        Dialog::Find { .. } => "Find and Replace",
        Dialog::Goto { .. } => "Go To",
        Dialog::InsertTable { .. } => "Insert Table",
        Dialog::PageSetup { .. } => "Page Setup",
        Dialog::Properties { .. } => "Custom Properties",
        Dialog::Link { form } if form.editing => "Edit Hyperlink",
        Dialog::Link { .. } => "Insert Hyperlink",
        Dialog::WordCount { .. } => "Word Count",
        Dialog::Zoom { .. } => "Zoom",
        Dialog::Watermark { .. } => "Custom Watermark",
        Dialog::Phonetic { .. } => "Phonetic Guide",
        Dialog::FitText { .. } => "Fit Text",
        Dialog::HorizontalInVertical { .. } => "Horizontal",
        Dialog::TwoLinesInOne { .. } => "Two Lines in One",
        Dialog::NewStyle { .. } => "Create New Style",
        Dialog::ModifyStyle { .. } => "Modify Style",
        Dialog::ManageStyles { .. } => "Manage Styles",
        Dialog::TableStyle(f) => f.title(),
        Dialog::Commands { .. } => "Search Commands",
        Dialog::Insert(d) => d.title(),
        Dialog::Refs(d) => d.title(),
        Dialog::Icons { .. } => "Icons",
        Dialog::PasteSpecial { .. } => "Paste Special",
        Dialog::About => "About Doc4Me",
        Dialog::UpdateStatus { .. } => "Check for Updates",
        Dialog::UpdatePermission => "Updates",
        Dialog::FontDownload { .. } => "Get the Missing Fonts",
        Dialog::SaveChanges { .. } => "Doc4Me",
        Dialog::ExportRadioChoices { .. } => "Export",
        Dialog::DiscardRecovery { .. } => "Discard recovery copy",
        Dialog::ReclaimRecovery => "Reclaim recovery backups",
        Dialog::EmbeddedFile { .. } => "Embedded File",
        Dialog::RecipientList { .. } => "Recipient List",
        Dialog::SelectTable { .. } => "Select Table",
        Dialog::InsertMergeField { .. } => "Insert Merge Field",
        Dialog::FindRecipient { .. } => "Find Recipient",
        Dialog::FieldCode { edit: false, .. } => "Field",
        Dialog::FieldCode { .. } => "Edit Field Code",
        Dialog::MergeRule { rule, .. } if rule == "SKIPIF" => "Skip Record If",
        Dialog::MergeRule { .. } => "If…Then…Else",
        Dialog::MatchFields { .. } => "Match Fields",
        Dialog::CheckErrors { .. } => "Check for Errors",
        Dialog::TableProperties { .. } => "Table Properties",
        Dialog::Password { .. } => "Password",
        Dialog::EncryptPassword { .. } => "Encrypt with Password",
        Dialog::DefineList { .. } => "Define New Multilevel List",
        Dialog::DefineBullet { .. } => "Define New Bullet",
        Dialog::TrackOptions { .. } => "Track Changes Options",
        Dialog::Review(d) => d.title(),
        Dialog::CustomizeKeyboard { .. } => "Customize Keyboard",
        Dialog::ListCommands { .. } => "List Commands",
        Dialog::Misc(d) => d.title(),
        Dialog::Tools(d) => d.title(),
        Dialog::Data(d) => d.title(),
        Dialog::CustomizeRibbon { .. } => "Customize Ribbon",
        Dialog::Control { .. } => "Content Control Properties",
        Dialog::Enclose { .. } => "Enclose Characters",
        Dialog::NoteOptions { .. } => "Footnote and Endnote",
        Dialog::Templates { .. } => "Templates and Add-ins",
        Dialog::Organizer { .. } => "Organizer",
        Dialog::Layout(d) => d.title(),
        Dialog::Object(d) => d.title(),
        Dialog::Forms(d) => d.title(),
        Dialog::Frameset(d) => d.title(),
        Dialog::WordPerfectHelp(d) => d.title(),
        Dialog::CustomXml(d) => d.title(),
    }
}

/// The id of the window a dialog is drawn in.
pub(crate) fn window_id(d: &Dialog) -> egui::Id {
    egui::Id::unique(("dialog", window_title(d)))
}

pub fn show(app: &mut WordApp, ctx: &egui::Context) {
    let Some(mut d) = app.dialog.take() else {
        ctx.data_mut(|d| d.remove::<(egui::Id, u8)>(dialog_top_key()));
        // A Format dialog of Modify Style closed some other way: back to Modify Style.
        if let Some(sc) = app.style_scratch.take() {
            crate::style_format::finish(app, sc);
        }
        return;
    };
    // Modify Style › Format…: its dialog formats the scratch document (swapped in to draw).
    let mut scratch = app.style_scratch.take().filter(|_| crate::style_format::uses_scratch(d.name()));
    let parked = if scratch.is_none() { app.style_scratch.take() } else { None };
    let mut open = true;
    let mut close = false;
    let title = window_title(&d);
    let id = window_id(&d);
    let modal = !d.modeless();
    let shown_before = ctx.data(|d| d.get_temp::<(egui::Id, u8)>(dialog_top_key())).is_some_and(|(open, _)| open == id);
    if modal && !shown_before {
        // A menu of the page or the ribbon goes away.
        egui::Popup::close_all(ctx);
    }
    if modal {
        backdrop(ctx, id);
    }
    let layer = egui::LayerId::new(egui::Order::Middle, id);
    let keys = crate::dialog_keys::before(ctx, layer, modal);
    let shown = place_dialog(ctx, id, egui::Window::new(tl!(title)).id(id).collapsible(false).resizable(false)).open(&mut open).show(
        ctx,
        crate::rtl::inside(|ui| {
            ui.set_min_width(340.0);
            ctx.accesskit_node_builder(ui.unique_id(), |node| {
                node.set_role(egui::accesskit::Role::Dialog);
                node.set_label(tl!(title));
                if modal {
                    node.set_modal();
                }
            });
            if let Some(sc) = scratch.as_mut() {
                std::mem::swap(&mut app.session, &mut sc.session);
            }
            close = body(app, ui, &mut d);
            if let Some(sc) = scratch.as_mut() {
                std::mem::swap(&mut app.session, &mut sc.session);
            }
        }),
    );
    crate::dialog_keys::after(ctx, keys);
    if let Some(shown) = shown {
        // The first frame only measures it: nothing in it can take the keyboard yet.
        if count_dialog_frame(ctx, id) == 1 && !d.is_notice() {
            crate::dialog_keys::focus_first(ctx, layer, modal);
        }
        if modal {
            let layer = shown.response.layer_id;
            ctx.memory_mut(|m| m.set_modal_layer(layer));
            shake(ctx, layer, shown.response.rect, shown_before, app.animations_on());
        }
    }
    // Format… in Modify Style has just made a new scratch; otherwise this one stays.
    if app.style_scratch.is_none() {
        app.style_scratch = scratch.or(parked);
    }
    if open && !close {
        app.dialog = Some(d);
    } else {
        app.canvas.want_focus = true;
        if app.dialog.is_none() {
            app.dialog = d.opener();
        }
        // The Format dialog is done (and opened no other): back to Modify Style.
        if app.dialog.is_none()
            && let Some(sc) = app.style_scratch.take()
        {
            crate::style_format::finish(app, sc);
        }
    }
}

/// The ScreenTip of the hyperlink at the selection, for Insert Hyperlink.
pub(crate) fn buttons(ui: &mut Ui, ok: &str) -> (bool, bool) {
    let mut r = (false, false);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.with_layout(crate::rtl::far_side(ui, egui::Align::Center), |ui| {
            if ui.button(tl!("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                r.1 = true;
            }
            let okb = ui.add(crate::widgets::primary_button(ui, ok));
            r.0 = crate::dialog_keys::answered(&okb);
        });
    });
    r
}

/// The Font dialog preview's size: the Size box's points between 6 and 72, else 12. `"NaN"` and
/// `"inf"` parse as floats too, and a NaN font size trips epaint's glyph assertion (#3663).
fn preview_size(size: &str) -> f32 {
    crate::numfield::parse_plain(size).map_or(12.0, |pt| pt.clamp(6.0, 72.0) as f32)
}

/// The character properties the Font dialog's fields stand for.
fn font_props(d: &Dialog) -> serde_json::Map<String, Value> {
    let Dialog::Font {
        font,
        font_ea,
        font_cs,
        size_cs,
        size,
        bold,
        italic,
        bold_cs,
        italic_cs,
        underline_style,
        underline_color,
        strike,
        double_strike,
        sup,
        sub,
        small_caps,
        caps,
        hidden,
        outline,
        shadow,
        emboss,
        engrave,
        color,
        position,
        scale,
        spacing,
        shading,
        border_enabled,
        border_style,
        border_width,
        border_color,
        lang,
        lang_bidi,
        kern,
        ligatures,
        mixed,
        ..
    } = d
    else {
        return serde_json::Map::new();
    };
    let mut props = serde_json::Map::new();
    props.insert("bold".into(), json!(*bold));
    props.insert("italic".into(), json!(*italic));
    props.insert("boldCs".into(), json!(*bold_cs));
    props.insert("italicCs".into(), json!(*italic_cs));
    props.insert("strike".into(), json!(*strike));
    props.insert("doubleStrike".into(), json!(*double_strike));
    if !underline_style.is_empty() {
        props.insert("underline".into(), json!(underline_style));
    }
    if let Some(c) = doc4me_doc::Rgb::parse(underline_color) {
        props.insert("underlineColor".into(), json!(c));
    }
    let vert = if *sup {
        "superscript"
    } else if *sub {
        "subscript"
    } else {
        "baseline"
    };
    props.insert("vertAlign".into(), json!(vert));
    props.insert("smallCaps".into(), json!(*small_caps));
    props.insert("caps".into(), json!(*caps));
    props.insert("hidden".into(), json!(*hidden));
    props.insert("outline".into(), json!(*outline));
    props.insert("shadow".into(), json!(*shadow));
    props.insert("emboss".into(), json!(*emboss));
    props.insert("engrave".into(), json!(*engrave));
    for (key, value) in [("position", position), ("scale", scale), ("spacing", spacing), ("kern", kern)] {
        if let Some(value) = value {
            props.insert(key.into(), json!(value));
        }
    }
    if !ligatures.is_empty() {
        props.insert("ligatures".into(), json!(ligatures));
    }
    if !font.trim().is_empty() {
        props.insert("font".into(), json!(font.trim()));
    }
    if !font_ea.trim().is_empty() {
        props.insert("fontEa".into(), json!(font_ea.trim()));
    }
    if !font_cs.trim().is_empty() {
        props.insert("fontCs".into(), json!(font_cs.trim()));
    }
    if let Some(s) = crate::numfield::parse_plain(size) {
        props.insert("size".into(), json!(s));
    }
    if let Some(s) = crate::numfield::parse_plain(size_cs) {
        props.insert("sizeCs".into(), json!(s));
    }
    if !lang.trim().is_empty() {
        props.insert("lang".into(), json!(lang.trim()));
    }
    if !lang_bidi.trim().is_empty() {
        props.insert("langBidi".into(), json!(lang_bidi.trim()));
    }
    if let Some(c) = doc4me_doc::Rgb::parse(color) {
        props.insert("color".into(), json!({"Rgb": [c.0, c.1, c.2]}));
    } else if color.eq_ignore_ascii_case("auto") {
        // Automatic, from the colour field's drop-down (#606).
        props.insert("color".into(), json!("Auto"));
    }
    if let Some(c) = doc4me_doc::Rgb::parse(shading) {
        props.insert("shading".into(), json!(c));
    }
    if *border_enabled {
        let color = doc4me_doc::Rgb::parse(border_color).map_or(Value::Null, |c| json!(c));
        props.insert("border".into(), json!({"style": border_style, "width": border_width, "color": color, "space": 0.0}));
    }
    // The complex-script language is empty while it differs, and picked like the rest.
    for key in mixed.iter().filter(|k| *k != "langBidi") {
        props.remove(key);
    }
    props
}

/// The Font dialog's preview: sample letters in the font, size, colour and effects of its fields, drawn as the document
/// draws them, on the document's page colour.
fn font_sample(app: &mut WordApp, ui: &mut Ui, d: &Dialog) {
    const HEIGHT: f32 = 56.0;
    let Dialog::Font { size, hidden, .. } = d else { return };
    let fields = Value::Object(font_props(d));
    let mut props = serde_json::from_value::<doc4me_doc::CharProps>(fields).unwrap_or_default();
    props.size = Some(preview_size(size).min(40.0));
    props.size_cs = props.size_cs.map(|s| s.clamp(6.0, 40.0));
    let paper = app.session.doc.settings.page_color.unwrap_or(doc4me_doc::Rgb::WHITE);
    let dark = crate::canvas::dark_page(app);
    let ctx = ui.ctx().clone();
    let ppp = ctx.pixels_per_point();
    let width = ui.available_width().min(400.0).floor();
    let sample = tl!("AaBbYyZz");
    let key = format!("fontdlg:{sample}:{props:?}:{paper:?}:{dark}:{width}:{ppp}:{}", doc4me_fonts::FontDb::global().generation());
    let picture = app.previews.get_or(&ctx, &key, || crate::previews::font_sample(sample, &props, (width, HEIGHT, ppp), paper, dark));
    let t = crate::theme::Tokens::get(&ctx);
    let (r, resp) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
    if let Some(picture) = picture {
        let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(picture.id(), r, whole, egui::Color32::WHITE);
    }
    ui.painter().rect_stroke(r, 0.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, sample));
    if *hidden {
        ui.label(egui::RichText::new(tl!("Hidden text is not shown unless you display it.")).small().weak());
    }
}

/// Is `c` Chinese, Japanese or Korean text (ideographs, kana, Hangul, CJK punctuation, fullwidth
/// forms)?
fn east_asian_char(c: char) -> bool {
    matches!(u32::from(c), 0x1100..=0x11FF | 0x2E80..=0x9FFF | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

/// The `para.align` value of an alignment as seen on the page.
pub(crate) fn align_value(a: doc4me_doc::Align) -> &'static str {
    use doc4me_doc::Align as A;
    match a {
        A::Left => "left",
        A::Center => "center",
        A::Right => "right",
        A::Justify => "justify",
        A::Distribute => "distribute",
        A::ThaiDistribute => "thaiDistribute",
    }
}

/// The Font dialog's Spacing choice for a character spacing in points: 0 Normal, 1 Expanded,
/// 2 Condensed.
fn spacing_kind(points: f32) -> usize {
    if points > 0.0 {
        1
    } else if points < 0.0 {
        2
    } else {
        0
    }
}

/// The "By" amount after one click of its ▲ or ▼ arrow: a tenth of a point either way, within
/// Word's 0 to 1584 pt (rounded to a hundredth, so repeated clicks don't drift).
#[cfg(test)]
fn step_spacing_by(by: f32, up: bool) -> f32 {
    let by = if by.is_finite() { by } else { 0.0 };
    (((by + if up { 0.1 } else { -0.1 }) * 100.0).round() / 100.0).clamp(0.0, 1584.0)
}

/// The character spacing for a Spacing choice ([`spacing_kind`]) and its "By" amount.
fn spacing_value(kind: usize, by: f32) -> f32 {
    match kind {
        1 => by,
        2 => -by,
        _ => 0.0,
    }
}

/// The Font dialog's OK: one formatting step that sets only the properties the user changed, so
/// formatting the dialog can't show or left alone stays as it is. Fonts are set by their stored
/// (English) names, the Latin font for Persian/Arabic text too (as `format.font`).
fn apply_font(app: &mut WordApp, d: &Dialog) {
    let Dialog::Font { start, start_form, shading, border_enabled, underline_color, mixed, .. } = d else { return };
    // Only part of the text had it when the dialog opened.
    let differed = |key: &str| matches!(start_form.as_deref(), Some(Dialog::Font { mixed, .. }) if mixed.iter().any(|m| m == key));
    let still = |key: &str| mixed.iter().any(|m| m == key);
    let mut changed: serde_json::Map<String, Value> = font_props(d).into_iter().filter(|(k, v)| start.get(k) != Some(v)).collect();
    if let Some(f) = changed.get("font").and_then(Value::as_str).map(str::to_string) {
        let f = app.previews.font_stored(&f);
        changed.insert("font".into(), json!(f));
        if !changed.contains_key("fontCs") {
            changed.insert("fontCs".into(), json!(f));
        }
    }
    if let Some(f) = changed.get("fontEa").and_then(Value::as_str).map(str::to_string) {
        changed.insert("fontEa".into(), json!(app.previews.font_stored(&f)));
    }
    if let Some(f) = changed.get("fontCs").and_then(Value::as_str).map(str::to_string) {
        changed.insert("fontCs".into(), json!(app.previews.font_stored(&f)));
    }
    let mut clear = Vec::new();
    if shading.is_empty() && (start.contains_key("shading") || differed("shading") && !still("shading")) {
        clear.push("shading");
    }
    if !border_enabled && (start.contains_key("border") || differed("border") && !still("border")) {
        clear.push("border");
    }
    // The box is empty over several colours.
    let several = matches!(start_form.as_deref(), Some(Dialog::Font { underline_color, .. }) if underline_color.is_empty());
    if underline_color.eq_ignore_ascii_case("auto") && (start.contains_key("underlineColor") || several) {
        clear.push("underlineColor");
    }
    if !changed.is_empty() || !clear.is_empty() {
        let _ = app.run("format.set", json!({"props": changed, "clear": clear}));
    }
}

/// A check box of the Font dialog, filled halfway while only part of the text has `key`: a click
/// gives it to all of the text, the next takes it from all.
fn part_check(ui: &mut Ui, mixed: &mut Vec<String>, key: &str, on: &mut bool, label: &str) -> bool {
    let part = mixed.iter().any(|m| m == key);
    let clicked = ui.add(egui::Checkbox::new(on, label).indeterminate(part)).changed();
    if clicked {
        settle(mixed, key);
    }
    clicked
}

/// The dialog has a value of its own for `key` now, for all of the text.
fn settle(mixed: &mut Vec<String>, key: &str) {
    mixed.retain(|m| m != key);
}

/// Give a text field the keyboard with all its text selected.
pub(crate) fn select_field(ui: &Ui, field: &egui::Response, text: &str) {
    field.request_focus();
    let mut state = egui::text_edit::TextEditState::load(ui.ctx(), field.id).unwrap_or_default();
    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
    state.cursor.set_char_range(Some(all));
    state.store(ui.ctx(), field.id);
}

/// Returns true to close.
fn body(app: &mut WordApp, ui: &mut Ui, d: &mut Dialog) -> bool {
    match d {
        Dialog::RenameDocument { name, message, focus } => {
            ui.label(tl!("Document name"));
            let r = ui.add(egui::TextEdit::singleline(name).desired_width(320.0).char_limit(200));
            if *focus {
                // The name is there to be typed over.
                select_field(ui, &r, name);
                *focus = false;
            }
            if !message.is_empty() {
                ui.colored_label(ui.visuals().error_fg_color, crate::i18n::refusal(message.as_str()));
            }
            let (ok, cancel) = buttons(ui, tl!("Rename"));
            if cancel {
                return true;
            }
            if ok && name.trim() == app.title_stem() {
                return true;
            }
            if ok {
                match app.run("file.rename", json!({"name": name})) {
                    Ok(_) => return true,
                    Err(e) => *message = e,
                }
            }
            false
        }
        Dialog::Font {
            font,
            font_ea,
            font_cs,
            asian,
            size,
            size_cs,
            bold,
            italic,
            bold_cs,
            italic_cs,
            lang,
            underline_style,
            underline_color,
            underline,
            strike,
            double_strike,
            sup,
            sub,
            small_caps,
            caps,
            hidden,
            outline,
            shadow,
            emboss,
            engrave,
            color,
            position,
            scale,
            spacing,
            shading,
            border_enabled,
            border_style,
            border_width,
            border_color,
            kern,
            ligatures,
            lang_bidi,
            mixed,
            tab,
            ..
        } => {
            ui.horizontal_wrapped(|ui| {
                crate::dialog_keys::tabs(ui, tab, &["Font", "Advanced", "Font Effects", "Position", "Background", "Border"]);
            });
            ui.separator();
            if *tab == 0 {
                crate::rtl::Grid::new("fontdlg").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                    // Word's two font boxes when East Asian text is in use: the Latin text font and
                    // the Asian text font, each with its own list (type to find a font).
                    let latin_warning = app.font_dialog_warning(font);
                    let asian_warning = if *asian { app.east_asian_font_box_warning(font_ea, font) } else { None };
                    let prev = app.previews.font_preview_fn();
                    if *asian {
                        ui.label(tl!("Asian text font:"));
                        let fams = app.previews.east_asian_families();
                        if let Some(f) =
                            crate::widgets::font_combo_warned(ui, "fontdlg_asian", 220.0, font_ea, &fams, Some(&*prev), asian_warning.as_deref())
                        {
                            if f == crate::widgets::ADD_FONT {
                                let _ = app.run("font.add", json!({}));
                            } else if f == crate::widgets::LOAD_SYSTEM_FONTS {
                                let _ = app.run("font.loadSystem", json!({}));
                            } else {
                                *font_ea = f;
                            }
                        }
                        ui.end_row();
                    }
                    ui.label(if *asian { tl!("Latin text font:") } else { tl!("Font:") });
                    let fams = app.previews.families();
                    if let Some(f) = crate::widgets::font_combo_warned(ui, "fontdlg_font", 220.0, font, &fams, Some(&*prev), latin_warning.as_deref())
                    {
                        if f == crate::widgets::ADD_FONT {
                            let _ = app.run("font.add", json!({}));
                        } else if f == crate::widgets::LOAD_SYSTEM_FONTS {
                            let _ = app.run("font.loadSystem", json!({}));
                        } else {
                            *font = f;
                        }
                    }
                    ui.end_row();
                    ui.label(tl!("Size:"));
                    ui.add(crate::widgets::text_line(size));
                    ui.end_row();
                    ui.label(tl!("Complex-script font:"));
                    let cs_warning = app.font_dialog_warning(font_cs);
                    if let Some(f) =
                        crate::widgets::font_combo_warned(ui, "fontdlg_complex", 220.0, font_cs, &fams, Some(&*prev), cs_warning.as_deref())
                    {
                        if f == crate::widgets::ADD_FONT {
                            let _ = app.run("font.add", json!({}));
                        } else if f == crate::widgets::LOAD_SYSTEM_FONTS {
                            let _ = app.run("font.loadSystem", json!({}));
                        } else {
                            *font_cs = f;
                        }
                    }
                    ui.end_row();
                    ui.label(tl!("Complex-script size:"));
                    ui.add(crate::widgets::text_line(size_cs));
                    ui.end_row();
                    ui.label(tl!("Complex-script style:"));
                    ui.horizontal(|ui| {
                        part_check(ui, mixed, "boldCs", bold_cs, tl!("Bold"));
                        part_check(ui, mixed, "italicCs", italic_cs, tl!("Italic"));
                    });
                    ui.end_row();
                    ui.label(tl!("Language:"));
                    let lang_name = if lang.is_empty() { tl!("Automatic").to_string() } else { crate::language_names::shown(Some(lang)) };
                    egui::ComboBox::from_id_salt("fontdlg_language").selected_text(lang_name).show_ui(
                        ui,
                        crate::rtl::inside(|ui| {
                            if ui.pick_label(lang.is_empty(), tl!("Automatic")).clicked() {
                                lang.clear();
                            }
                            for (tag, name) in crate::language_names::named() {
                                if ui.pick_label(crate::language_names::same(lang, tag), name).clicked() {
                                    *lang = tag.to_string();
                                }
                            }
                        }),
                    );
                    ui.end_row();
                    ui.label(tl!("Complex-script language:"));
                    let complex_languages = [("th-TH", "Thai"), ("ar-SA", "Arabic"), ("he-IL", "Hebrew")];
                    let complex_name = complex_languages
                        .iter()
                        .find(|(tag, _)| tag.eq_ignore_ascii_case(lang_bidi))
                        .map_or_else(|| lang_bidi.clone(), |(_, name)| tl!(name).to_string());
                    egui::ComboBox::from_id_salt("fontdlg_complex_language").selected_text(complex_name).show_ui(
                        ui,
                        crate::rtl::inside(|ui| {
                            for (tag, name) in complex_languages {
                                ui.pick_value(lang_bidi, tag.to_string(), tl!(name));
                            }
                        }),
                    );
                    ui.end_row();
                    ui.label(tl!("Font color:"));
                    let theme = app.session.doc.settings.theme_colors.clone();
                    color_field(ui, tl!("Font color:"), &theme, color, "Automatic", "auto");
                    ui.end_row();
                });
                ui.separator();
                ui.label(egui::RichText::new(tl!("Effects")).font(semibold(12.5)));
                crate::rtl::Grid::new("fx").num_columns(2).show(ui, |ui| {
                    part_check(ui, mixed, "bold", bold, tl!("Bold"));
                    part_check(ui, mixed, "italic", italic, tl!("Italic"));
                    ui.end_row();
                    if part_check(ui, mixed, "underline", underline, tl!("Underline")) {
                        *underline_style = if *underline { "single" } else { "none" }.into();
                    }
                    if part_check(ui, mixed, "strike", strike, tl!("Strikethrough")) && *strike {
                        *double_strike = false;
                        settle(mixed, "doubleStrike");
                    }
                    ui.end_row();
                    if part_check(ui, mixed, "vertAlign", sup, tl!("Superscript")) && *sup {
                        *sub = false;
                    }
                    if part_check(ui, mixed, "vertAlign", sub, tl!("Subscript")) && *sub {
                        *sup = false;
                    }
                    ui.end_row();
                    if part_check(ui, mixed, "smallCaps", small_caps, tl!("Small caps")) && *small_caps {
                        *caps = false;
                        settle(mixed, "caps");
                    }
                    if part_check(ui, mixed, "caps", caps, tl!("All caps")) && *caps {
                        *small_caps = false;
                        settle(mixed, "smallCaps");
                    }
                    ui.end_row();
                    part_check(ui, mixed, "hidden", hidden, tl!("Hidden"));
                    ui.end_row();
                });
            } else if *tab == 1 {
                crate::rtl::Grid::new("fontdlg_adv").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                    // Only what the user enters is held to a box's range: egui clamps the value
                    // already there by default, which would change the text just by showing the page.
                    // Word's Spacing box: Normal, Expanded or Condensed by an amount up to 1584 pt
                    // (the most `w:spacing` holds, ±31680 twips); the document keeps one signed value.
                    ui.label(tl!("Spacing:"));
                    ui.horizontal(|ui| {
                        let was = spacing.map(spacing_kind);
                        let mut kind = was;
                        let names = [crate::i18n::tc("spacing", "Normal"), tl!("Expanded"), tl!("Condensed")];
                        let shown = kind.and_then(|k| names.get(k)).copied().unwrap_or_default();
                        egui::ComboBox::from_id_salt("fontdlg_spacing").selected_text(shown).show_ui(
                            ui,
                            crate::rtl::inside(|ui| {
                                for (k, n) in names.iter().enumerate() {
                                    ui.pick_value(&mut kind, Some(k), *n);
                                }
                            }),
                        );
                        let mut by = spacing.map(f32::abs);
                        if kind != was && by.unwrap_or(0.0) == 0.0 {
                            // Word starts a new expansion or condensing at 1 pt.
                            by = Some(1.0);
                        }
                        ui.label(tl!("By:"));
                        let edited = ui
                            .add_enabled(
                                kind.is_some_and(|k| k != 0),
                                crate::numfield::NumField::maybe(&mut by, 1.0)
                                    .speed(0.1)
                                    .range(0.0..=1584.0)
                                    .suffix(crate::options::suffix(doc4me_geom::Unit::Points))
                                    .spinner()
                                    .width(76.0),
                            )
                            .changed();
                        if (kind != was || edited)
                            && let (Some(kind), Some(by)) = (kind, by)
                        {
                            *spacing = Some(spacing_value(kind, by));
                        }
                    });
                    ui.end_row();
                    // Kerning for fonts: a box that turns pair kerning on from a size up (Word's default is off).
                    ui.label(tl!("Kerning for fonts:"));
                    ui.horizontal(|ui| {
                        let mut on = kern.is_some_and(|k| k > 0.0);
                        let kerned = ui.add(egui::Checkbox::without_text(&mut on).indeterminate(kern.is_none()));
                        ui.ctx().accesskit_node_builder(kerned.id, |node| node.set_label(tl!("Kerning for fonts:")));
                        if kerned.changed() {
                            *kern = Some(if on { 1.0 } else { 0.0 });
                        }
                        // Off is 0, below the range.
                        ui.add_enabled(
                            on || kern.is_none(),
                            crate::numfield::NumField::maybe(kern, 1.0)
                                .speed(0.5)
                                .range(0.5..=1638.0)
                                .suffix(format!(" {}", tl!("points and above"))),
                        );
                    });
                    ui.end_row();
                    ui.label(tl!("Ligatures:"));
                    let ligature_names = [
                        ("none", tl!("None")),
                        ("standard", tl!("Standard Only")),
                        ("standardContextual", tl!("Standard and Contextual")),
                        ("historicalDiscretional", tl!("Historical and Discretional")),
                        ("all", tl!("All")),
                    ];
                    let shown = ligature_names
                        .iter()
                        .find(|(v, _)| *v == ligatures.as_str())
                        .map(|(_, n)| n.to_string())
                        .unwrap_or_else(|| ligatures.clone());
                    egui::ComboBox::from_id_salt("fontdlg_ligatures").selected_text(shown).show_ui(
                        ui,
                        crate::rtl::inside(|ui| {
                            for (v, n) in ligature_names {
                                ui.pick_value(ligatures, v.to_string(), n);
                            }
                        }),
                    );
                    ui.end_row();
                });
            } else if *tab == 2 {
                ui.label(egui::RichText::new(tl!("Text Decoration")).font(semibold(12.5)));
                crate::rtl::Grid::new("fontdlg_effects_decoration").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
                    ui.label(tl!("Underlining:"));
                    let styles = [
                        ("none", "(none)"),
                        ("single", "Single"),
                        ("words", "Words only"),
                        ("double", "Double"),
                        ("thick", "Thick"),
                        ("dotted", "Dotted"),
                        ("dash", "Dashed"),
                        ("dotDash", "Dot dash"),
                        ("dotDotDash", "Dot dot dash"),
                        ("wave", "Wave"),
                        ("doubleWave", "Double wave"),
                    ];
                    ui.horizontal(|ui| {
                        if crate::line_looks::names(ui, egui::Id::unique("fontdlg_underline_style"), 140.0, underline_style, &styles) {
                            *underline = underline_style != "none";
                            settle(mixed, "underline");
                        }
                        let theme = app.session.doc.settings.theme_colors.clone();
                        color_field(ui, tl!("Underline color:"), &theme, underline_color, "Automatic", "auto");
                    });
                    ui.end_row();
                    ui.label(tl!("Strikethrough:"));
                    let several = mixed.iter().any(|m| m == "strike" || m == "doubleStrike");
                    let kind = (!several).then_some(if *double_strike { 2 } else { usize::from(*strike) });
                    let names = ["(none)", "Single", "Double"];
                    let shown = kind.and_then(|k| names.get(k)).copied().unwrap_or_default();
                    egui::ComboBox::from_id_salt("fontdlg_strike").selected_text(tl!(shown)).show_ui(
                        ui,
                        crate::rtl::inside(|ui| {
                            for (k, label) in names.into_iter().enumerate() {
                                if ui.pick_label(kind == Some(k), tl!(label)).clicked() {
                                    (*strike, *double_strike) = (k == 1, k == 2);
                                    settle(mixed, "strike");
                                    settle(mixed, "doubleStrike");
                                }
                            }
                        }),
                    );
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new(tl!("Effects")).font(semibold(12.5)));
                crate::rtl::Grid::new("fontdlg_effects_flags").num_columns(3).spacing(vec2(14.0, 6.0)).show(ui, |ui| {
                    if part_check(ui, mixed, "caps", caps, tl!("All caps")) && *caps {
                        *small_caps = false;
                        settle(mixed, "smallCaps");
                    }
                    if part_check(ui, mixed, "smallCaps", small_caps, tl!("Small caps")) && *small_caps {
                        *caps = false;
                        settle(mixed, "caps");
                    }
                    part_check(ui, mixed, "hidden", hidden, tl!("Hidden"));
                    ui.end_row();
                    part_check(ui, mixed, "outline", outline, tl!("Outline"));
                    part_check(ui, mixed, "shadow", shadow, tl!("Shadow"));
                    if part_check(ui, mixed, "emboss", emboss, tl!("Emboss")) && *emboss {
                        *engrave = false;
                        settle(mixed, "engrave");
                    }
                    ui.end_row();
                    if part_check(ui, mixed, "engrave", engrave, tl!("Engrave")) && *engrave {
                        *emboss = false;
                        settle(mixed, "emboss");
                    }
                    ui.end_row();
                });
            } else if *tab == 3 {
                ui.label(egui::RichText::new(tl!("Position")).font(semibold(12.5)));
                let vertical = if mixed.iter().any(|m| m == "vertAlign") {
                    None
                } else if *sup {
                    Some(1)
                } else {
                    Some(if *sub { 2 } else { 0 })
                };
                crate::rtl::Grid::new("fontdlg_position_vertical").num_columns(2).spacing(vec2(10.0, 7.0)).show(ui, |ui| {
                    for (value, label) in [(0, "Normal"), (1, "Superscript"), (2, "Subscript")] {
                        if ui.radio(vertical == Some(value), tl!(label)).clicked() {
                            (*sup, *sub) = (value == 1, value == 2);
                            settle(mixed, "vertAlign");
                        }
                        if value == 0 {
                            ui.label(tl!("Raise (+) or lower (−) by (pt):"));
                            ui.add(crate::numfield::NumField::maybe(position, 1.0).range(-1584.0..=1584.0).speed(0.5).max_decimals(1).width(76.0));
                            ui.end_row();
                        } else {
                            ui.end_row();
                        }
                    }
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new(tl!("Scale and Spacing")).font(semibold(12.5)));
                crate::rtl::Grid::new("fontdlg_position_scale").num_columns(2).spacing(vec2(10.0, 7.0)).show(ui, |ui| {
                    ui.label(tl!("Scale width (%):"));
                    ui.add(crate::numfield::NumField::maybe(scale, 1.0).range(1.0..=600.0).speed(1.0).max_decimals(0).width(76.0));
                    ui.end_row();
                    ui.label(tl!("Character spacing (pt):"));
                    ui.add(crate::numfield::NumField::maybe(spacing, 1.0).range(-1584.0..=1584.0).speed(0.1).spinner().width(76.0));
                    ui.end_row();
                });
            } else if *tab == 4 {
                ui.label(egui::RichText::new(tl!("Background")).font(semibold(12.5)));
                ui.horizontal(|ui| {
                    let several = mixed.iter().any(|m| m == "shading");
                    if ui.pick_label(shading.is_empty() && !several, tl!("None")).clicked() {
                        shading.clear();
                        settle(mixed, "shading");
                    }
                    if ui.pick_label(!shading.is_empty(), tl!("Color")).clicked() && shading.is_empty() {
                        *shading = "D9D9D9".into();
                        settle(mixed, "shading");
                    }
                });
                if !shading.is_empty() {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(tl!("Color:"));
                        let theme = app.session.doc.settings.theme_colors.clone();
                        color_field(ui, tl!("Color:"), &theme, shading, "No Color", "");
                    });
                }
                ui.add_space(6.0);
                ui.label(egui::RichText::new(tl!("Shading behind the selected characters (not the highlight color).")).small().weak());
            } else {
                ui.label(egui::RichText::new(tl!("Line Arrangement")).font(semibold(12.5)));
                ui.horizontal(|ui| {
                    let several = mixed.iter().any(|m| m == "border");
                    if ui.pick_label(!*border_enabled && !several, tl!("None")).clicked() {
                        *border_enabled = false;
                        settle(mixed, "border");
                    }
                    if ui.pick_label(*border_enabled && !several, tl!("Box")).clicked() {
                        *border_enabled = true;
                        settle(mixed, "border");
                    }
                });
                ui.add_space(6.0);
                ui.add_enabled_ui(*border_enabled && !mixed.iter().any(|m| m == "border"), |ui| {
                    ui.label(egui::RichText::new(tl!("Line")).font(semibold(12.5)));
                    crate::rtl::Grid::new("fontdlg_character_border").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
                        ui.label(tl!("Style:"));
                        let styles = [
                            ("single", "Single"),
                            ("double", "Double"),
                            ("dotted", "Dotted"),
                            ("dashed", "Dashed"),
                            ("dotDash", "Dot dash"),
                            ("thick", "Thick"),
                            ("triple", "Triple"),
                            ("wave", "Wave"),
                        ];
                        crate::line_looks::names(ui, egui::Id::unique("fontdlg_character_border_style"), 140.0, border_style, &styles);
                        ui.end_row();
                        ui.label(tl!("Color:"));
                        let theme = app.session.doc.settings.theme_colors.clone();
                        color_field(ui, tl!("Color:"), &theme, border_color, "Automatic", "auto");
                        ui.end_row();
                        ui.label(tl!("Width:"));
                        let widths = [0.25_f32, 0.5, 0.75, 1.0, 1.5, 2.25];
                        egui::ComboBox::from_id_salt("fontdlg_character_border_width")
                            .selected_text(format!("{} {}", border_width, tl!("pt")))
                            .show_ui(
                                ui,
                                crate::rtl::inside(|ui| {
                                    for width in widths {
                                        ui.pick_value(border_width, width, format!("{width} {}", tl!("pt")));
                                    }
                                }),
                            );
                        ui.end_row();
                    });
                });
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(tl!("Word files keep one border all round the characters, so there are no separate sides.")).small().weak(),
                );
            }
            ui.separator();
            ui.label(egui::RichText::new(tl!("Preview")).small().weak());
            font_sample(app, ui, d);
            let mut reset = false;
            let mut default_for = None;
            let mut result = (false, false);
            ui.horizontal(|ui| {
                reset = ui.button(tl!("Reset")).on_hover_text(tl!("Back to the formatting the text had when this opened")).clicked();
                default_for = set_default_menu(ui);
                ui.with_layout(crate::rtl::far_side(ui, egui::Align::Center), |ui| {
                    let ok = crate::dialog_keys::answered(&ui.add(crate::widgets::primary_button(ui, tl!("OK"))));
                    let cancel = ui.button(tl!("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                    result = (ok, cancel);
                });
            });
            if reset
                && let Dialog::Font { start_form, tab, .. } = &mut *d
                && let Some(mut opened) = start_form.as_deref().cloned()
            {
                if let Dialog::Font { start_form: kept, tab: page, .. } = &mut opened {
                    (*kept, *page) = (start_form.take(), *tab);
                }
                *d = opened;
                return false;
            }
            let (ok, cancel) = result;
            if ok {
                apply_font(app, d);
            }
            let saved = default_for.is_some_and(|scope| set_default(app, "format.setDefault", font_props(d).into(), scope));
            ok || cancel || saved
        }
        Dialog::Paragraph { form } => crate::dialogs_paragraph::show(app, ui, form),
        Dialog::ParagraphSort { descending, over, message } => crate::dialogs_para::sort(app, ui, descending, over.as_deref(), message),
        Dialog::Tabs { form } => crate::dialogs_para::tabs(app, ui, form),
        Dialog::Borders { form } => crate::dialogs_para::borders(app, ui, form),
        Dialog::Find { query, replace, match_case, whole_word, regex, extra, replace_mode, message } => {
            ui.horizontal(|ui| {
                if ui.pick_label(!*replace_mode, tl!("Find")).clicked() {
                    *replace_mode = false;
                }
                if ui.pick_label(*replace_mode, tl!("Replace")).clicked() {
                    *replace_mode = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label(tl!("Find what:"));
                let r = ui.add(crate::widgets::text_line(query).desired_width(240.0));
                crate::widgets::name_field(&r, tl!("Find what:"));
                if std::mem::take(&mut extra.focus) {
                    select_field(ui, &r, query);
                }
                if r.gained_focus() {
                    extra.to_replace = false;
                }
            });
            if *replace_mode {
                ui.horizontal(|ui| {
                    ui.label(tl!("Replace with:"));
                    let r = ui.add(crate::widgets::text_line(replace).desired_width(228.0));
                    crate::widgets::name_field(&r, tl!("Replace with:"));
                    if r.gained_focus() {
                        extra.to_replace = true;
                    }
                });
            } else {
                extra.to_replace = false;
            }
            // Word greys out Match case and the word options with wildcards (they always match case).
            let plain = !extra.wildcards;
            ui.horizontal(|ui| {
                ui.add_enabled(plain, egui::Checkbox::new(match_case, tl!("Match case")));
                ui.add_enabled(plain, egui::Checkbox::new(whole_word, tl!("Whole words")));
                ui.checkbox(&mut extra.wildcards, tl!("Use wildcards"));
            });
            let arrow = if extra.more { "▾" } else { "▸" };
            if ui.pick_label(extra.more, format!("{arrow} {}", tl!("Search Options"))).clicked() {
                extra.more = !extra.more;
            }
            if extra.more {
                ui.horizontal(|ui| {
                    ui.add_enabled(plain, egui::Checkbox::new(&mut extra.prefix, tl!("Match prefix")));
                    ui.add_enabled(plain, egui::Checkbox::new(&mut extra.suffix, tl!("Match suffix")));
                });
                ui.horizontal(|ui| {
                    ui.add_enabled(plain, egui::Checkbox::new(&mut extra.ignore_punct, tl!("Ignore punctuation characters")));
                    ui.add_enabled(plain, egui::Checkbox::new(&mut extra.ignore_space, tl!("Ignore white-space characters")));
                });
                ui.add_enabled(plain, egui::Checkbox::new(&mut extra.fuzzy, tl!("Sounds like (Japanese)")));
                if extra.fuzzy && plain {
                    // Find Options (Japanese): what reads alike.
                    let f = app.session.find.fuzzy;
                    ui.indent("fuzzy_options", |ui| {
                        for (label, key, on) in [
                            ("Match full/half width", "width", f.width),
                            ("Match hiragana/katakana", "kana", f.kana),
                            ("Match small kana", "smallKana", f.small_kana),
                            ("Match prolonged sound marks and dashes", "longVowel", f.long_vowel),
                        ] {
                            let mut v = on;
                            if ui.checkbox(&mut v, tl!(label)).changed() {
                                let _ = app.run("edit.fuzzyOptions", json!({ key: v }));
                            }
                        }
                    });
                }
                ui.add_enabled(plain && !*regex, egui::Checkbox::new(&mut extra.thai_words, format!("{} ({})", tl!("Whole words"), tl!("Thai"))));
                exception_words(app, ui, query, *match_case, extra);
                ui.horizontal(|ui| {
                    ui.checkbox(regex, tl!("Regular expressions"));
                    if let Some(code) = special_menu(ui, extra) {
                        if extra.to_replace { replace.push_str(code) } else { query.push_str(code) }
                    }
                });
            }
            let opts = json!({
                "text": query,
                "with": replace,
                "matchCase": *match_case,
                "wholeWord": *whole_word,
                "regex": *regex,
                "wildcards": extra.wildcards,
                "matchPrefix": extra.prefix,
                "matchSuffix": extra.suffix,
                "ignorePunct": extra.ignore_punct,
                "ignoreSpace": extra.ignore_space,
                "fuzzy": extra.fuzzy,
                "thaiWords": extra.thai_words && plain && !*regex,
                "except": extra.except,
            });
            if !*replace_mode {
                ui.horizontal(|ui| {
                    let lit = app.session.find.highlight;
                    if ui.pick_label(lit, tl!("Reading Highlight")).clicked() {
                        let mut v = opts.clone();
                        v["highlight"] = json!(!lit);
                        match app.run("edit.advancedFind", v) {
                            Ok(r) if !lit => *message = crate::i18n::fmt(tl!("{count} items highlighted"), &[("count", &r["count"].to_string())]),
                            Ok(_) => message.clear(),
                            Err(e) => *message = e,
                        }
                    }
                });
            }
            if !message.is_empty() {
                ui.label(egui::RichText::new(crate::i18n::refusal(message.as_str())).weak());
            }
            let mut close = false;
            ui.horizontal(|ui| {
                if *replace_mode {
                    if ui.button(tl!("Replace All")).clicked() {
                        match app.run("edit.replaceAll", opts.clone()) {
                            Ok(r) => {
                                let n = r["replaced"].to_string();
                                *message = match r["skipped"].as_u64().unwrap_or(0) {
                                    0 => crate::i18n::fmt(tl!("All done. We made {n} replacements."), &[("n", &n)]),
                                    k => format!(
                                        "{} {}: {k}",
                                        crate::i18n::fmt(tl!("All done. We made {n} replacements."), &[("n", &n)]),
                                        tl!("Exceptions (optional)")
                                    ),
                                }
                            }
                            Err(e) => *message = e,
                        }
                    }
                    if ui.button(tl!("Replace")).clicked() {
                        let _ = app.run("edit.replace", opts.clone());
                    }
                }
                if ui.button(tl!("Find Next")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    // One step per click: `edit.find` would select a match itself, and the step after it skip one.
                    match app.run("edit.findNext", opts.clone()) {
                        Ok(r) => {
                            *message = {
                                let n = r["index"].as_u64().unwrap_or(0).saturating_add(1).to_string();
                                crate::i18n::fmt(tl!("Match {n} of {count}"), &[("n", &n), ("count", &r["count"].to_string())])
                            }
                        }
                        Err(e) => *message = e,
                    }
                }
                if ui.button(tl!("Close")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
            });
            close
        }
        Dialog::Goto { page } => {
            ui.horizontal(|ui| {
                ui.label(tl!("Enter page number:"));
                ui.add(crate::widgets::text_line(page));
            });
            ui.label(egui::RichText::new(tl!("Also: s2 (section), l10 (line), +2 or -1 (from here), %50 (halfway).")).small().weak());
            let (ok, cancel) = buttons(ui, tl!("Go To"));
            // Word's destinations as well as a page number: p3, s2, l10, s2p3, +2, -1, %50.
            if ok && let Err(e) = app.run("edit.goto", goto_params(page)) {
                app.status(e);
                return false;
            }
            ok || cancel
        }
        Dialog::Enclose { style, text, shape } => {
            ui.label(egui::RichText::new(tl!("Style")).font(semibold(12.5)));
            ui.horizontal(|ui| {
                for (v, l) in [("none", "None"), ("shrink", "Shrink text"), ("enlarge", "Enlarge symbol")] {
                    ui.radio_value(style, v.to_string(), tl!(l));
                }
            });
            ui.add_space(6.0);
            crate::rtl::horizontal_top(ui, |ui| {
                crate::rtl::vertical(ui, |ui| {
                    ui.label(tl!("Text:"));
                    ui.add(crate::widgets::text_line(text).desired_width(110.0).char_limit(2));
                    ui.add_space(6.0);
                    enclose_preview(ui, style, text, shape);
                });
                ui.add_space(12.0);
                crate::rtl::vertical(ui, |ui| {
                    ui.label(tl!("Enclosure"));
                    for (v, l) in [("circle", "Circle"), ("square", "Square"), ("triangle", "Triangle"), ("diamond", "Diamond")] {
                        ui.add_enabled_ui(style != "none", |ui| ui.pick_value(shape, v.to_string(), tl!(l)));
                    }
                });
            });
            let (ok, cancel) = buttons(ui, tl!("OK"));
            if ok {
                let params = if style == "none" { json!({"shape": null}) } else { json!({"shape": shape, "style": style, "text": text}) };
                let _ = app.run("format.enclose", params);
            }
            ok || cancel
        }
        Dialog::TableProperties { form, basis } => {
            let sub = table_properties(ui, form);
            let (ok, cancel) = buttons(ui, tl!("OK"));
            if ok || sub.is_some() {
                let changes = form.changes(basis);
                if changes.as_object().is_some_and(|m| !m.is_empty()) {
                    let _ = app.run("table.properties", changes);
                }
                if form.wrap_around != basis.wrap_around {
                    let _ = app.run("table.positioning", json!({"around": form.wrap_around}));
                }
            }
            // Positioning… and Options… keep what was set here and move on to their dialogs.
            if let Some(name) = sub {
                app.dialog = Dialog::open(name, app);
            }
            ok || cancel || sub.is_some()
        }
        Dialog::InsertTable { rows, cols } => {
            crate::rtl::Grid::new("it").num_columns(2).show(ui, |ui| {
                ui.label(tl!("Number of columns:"));
                ui.add(egui::DragValue::new(cols).range(1..=63).clamp_existing_to_range(false));
                ui.end_row();
                ui.label(tl!("Number of rows:"));
                ui.add(egui::DragValue::new(rows).range(1..=1000).clamp_existing_to_range(false));
                ui.end_row();
            });
            let (ok, cancel) = buttons(ui, tl!("OK"));
            if ok {
                let _ = app.run("insert.table", json!({"rows": *rows, "cols": *cols}));
            }
            ok || cancel
        }
        Dialog::PageSetup { form } => crate::dialogs_page::show(app, ui, form),
        Dialog::Properties { form } => crate::dialogs_properties::show(app, ui, form),
        Dialog::Link { form } => crate::dialogs_link::show(app, ui, form),
        Dialog::WordCount { stats } => {
            // The setting can be changed meanwhile (the control channel).
            if stats.get("includeTextBoxes").and_then(Value::as_bool).is_some_and(|on| on != app.session.prefs.count_notes)
                && let Ok(v) = app.session.run("review.wordCount", &json!({}))
            {
                *stats = v;
            }
            crate::rtl::Grid::new("wc").num_columns(2).spacing(vec2(30.0, 6.0)).show(ui, |ui| {
                for (l, k) in [
                    ("Pages", "pages"),
                    ("Words", "words"),
                    ("Characters (no spaces)", "characters"),
                    ("Characters (with spaces)", "charactersWithSpaces"),
                    ("Paragraphs", "paragraphs"),
                    ("Lines", "lines"),
                ] {
                    ui.label(tl!(l));
                    ui.label(stats.get(k).map(|v| v.to_string()).unwrap_or_default());
                    ui.end_row();
                }
            });
            let mut include = stats.get("includeTextBoxes").and_then(Value::as_bool).unwrap_or(true);
            if ui.checkbox(&mut include, tl!("Count words in text boxes and notes")).changed()
                && let Ok(v) = app.run("review.wordCount", json!({"includeTextBoxes": include}))
            {
                *stats = v;
            }
            let (ok, cancel) = buttons(ui, tl!("Close"));
            ok || cancel
        }
        Dialog::Zoom { percent } => {
            ui.horizontal(|ui| {
                for p in [200.0, 100.0, 75.0] {
                    ui.radio_value(percent, p, format!("{p}%"));
                }
            });
            // Logarithmic like the status bar slider, and wide enough to aim: the default 100 pt
            // linear slider jumped from 100% to 480% within a short drag (issue #67).
            ui.spacing_mut().slider_width = 220.0;
            ui.horizontal(|ui| {
                let slider = ui.add(egui::Slider::new(percent, 10.0..=500.0).logarithmic(true).step_by(1.0).show_value(false));
                crate::widgets::name_field(&slider, tl!("Zoom"));
                let value = egui::DragValue::new(percent).range(10.0..=500.0).clamp_existing_to_range(false).max_decimals(0).suffix("%");
                crate::widgets::name_field(&ui.add(value), tl!("Zoom"));
            });
            let mut fit = None;
            ui.horizontal(|ui| {
                if ui.button(tl!("Page width")).clicked() {
                    fit = Some("pageWidth");
                }
                if ui.button(tl!("Whole page")).clicked() {
                    fit = Some("onePage");
                }
                if ui.button(tl!("Many pages")).clicked() {
                    fit = Some("multiplePages");
                }
            });
            if let Some(f) = fit {
                let _ = app.run("view.zoom", json!({"value": f}));
                return true;
            }
            let (ok, cancel) = buttons(ui, tl!("OK"));
            if ok {
                let _ = app.run("view.zoom", json!({"value": *percent}));
            }
            ok || cancel
        }
        Dialog::Watermark { form } => crate::dialogs_watermark::body(app, ui, form),
        Dialog::Phonetic { base, ruby, align, size, offset, existing } => {
            // Base and ruby text are usually Chinese or Japanese: fonts for them load from the next frame.
            app.want_system_cjk = true;
            const ALIGNS: [(&str, &str); 6] = [
                ("center", "Center"),
                ("distributeLetter", "Distribute letters"),
                ("distributeSpace", "Distribute spacing"),
                ("left", "Left"),
                ("right", "Right"),
                ("rightVertical", "Right (vertical)"),
            ];
            crate::rtl::Grid::new("phonetic").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                ui.label(tl!("Base text:"));
                ui.label(egui::RichText::new(base.as_str()).strong());
                ui.end_row();
                ui.label(tl!("Ruby text:"));
                ui.add(crate::widgets::text_line(ruby));
                ui.end_row();
                ui.label(tl!("Alignment:"));
                let shown = ALIGNS.iter().find(|(k, _)| k == align).map_or("Center", |(_, l)| l);
                egui::ComboBox::from_id_salt("phonetic_align").selected_text(tl!(shown)).show_ui(
                    ui,
                    crate::rtl::inside(|ui| {
                        for (k, l) in ALIGNS {
                            ui.pick_value(align, k.to_string(), tl!(l));
                        }
                    }),
                );
                ui.end_row();
                ui.label(tl!("Offset (pt):"));
                ui.add(egui::DragValue::new(offset).speed(0.5).range(-100.0..=100.0).clamp_existing_to_range(false));
                ui.end_row();
                ui.label(tl!("Size (pt):"));
                ui.add(egui::DragValue::new(size).speed(0.5).range(1.0..=200.0).clamp_existing_to_range(false));
                ui.end_row();
            });
            let mut remove = false;
            if *existing {
                ui.add_space(4.0);
                remove = ui.button(tl!("Remove")).clicked();
            }
            let (ok, cancel) = buttons(ui, tl!("OK"));
            if remove {
                let _ = app.run("format.phonetic", json!({"ruby": null}));
            } else if ok {
                let _ = app.run("format.phonetic", json!({"ruby": ruby, "align": align, "size": *size, "offset": *offset}));
            }
            ok || cancel || remove
        }
        Dialog::FitText { width, existing } => {
            crate::rtl::Grid::new("fit_text").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                ui.label(tl!("New text width (pt):"));
                ui.add(egui::DragValue::new(width).speed(0.5).range(1.0..=doc4me_doc::props::MAX_FIT_TEXT).clamp_existing_to_range(false));
                ui.end_row();
            });
            let mut remove = false;
            if *existing {
                ui.add_space(4.0);
                remove = ui.button(tl!("Remove")).clicked();
            }
            let (ok, cancel) = buttons(ui, tl!("OK"));
            if remove {
                let _ = app.run("format.fitText", json!({"width": null}));
            } else if ok {
                let _ = app.run("format.fitText", json!({"width": *width}));
            }
            ok || cancel || remove
        }
        Dialog::HorizontalInVertical { value } => {
            ui.checkbox(value, tl!("Horizontal"));
            let (ok, cancel) = buttons(ui, tl!("OK"));
            if ok {
                let _ = app.run("format.horizontalInVertical", json!({"value": *value}));
            }
            ok || cancel
        }
        Dialog::TwoLinesInOne { on, brackets, existing } => {
            const PAIRS: [(&str, &str); 4] = [("round", "( )"), ("square", "[ ]"), ("angle", "< >"), ("curly", "{ }")];
            ui.checkbox(on, tl!("Two Lines in One"));
            let mut enclose = brackets.as_str() != "none";
            ui.add_enabled_ui(*on, |ui| {
                if ui.checkbox(&mut enclose, tl!("Enclose in brackets")).changed() {
                    *brackets = if enclose { "round" } else { "none" }.into();
                }
                ui.add_enabled_ui(enclose, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tl!("Bracket pair:"));
                        let shown = PAIRS.iter().find(|(k, _)| k == brackets).map_or("( )", |(_, l)| l);
                        egui::ComboBox::from_id_salt("two_lines_brackets").selected_text(shown).show_ui(
                            ui,
                            crate::rtl::inside(|ui| {
                                for (k, l) in PAIRS {
                                    ui.pick_value(brackets, k.to_string(), l);
                                }
                            }),
                        );
                    });
                });
            });
            let mut remove = false;
            if *existing {
                ui.add_space(4.0);
                remove = ui.button(tl!("Remove")).clicked();
            }
            let (ok, cancel) = buttons(ui, tl!("OK"));
            if remove {
                let _ = app.run("format.twoLinesInOne", json!({"value": false}));
            } else if ok {
                let b = if *on { brackets.as_str() } else { "none" };
                let _ = app.run("format.twoLinesInOne", json!({"value": *on, "brackets": b}));
            }
            ok || cancel || remove
        }
        Dialog::NewStyle { name, based_on, back } => {
            crate::rtl::Grid::new("ns").num_columns(2).show(ui, |ui| {
                ui.label(tl!("Name:"));
                ui.add(crate::widgets::text_line(name));
                ui.end_row();
                ui.label(tl!("Style based on:"));
                ui.add(crate::widgets::text_line(based_on));
                ui.end_row();
            });
            ui.label(egui::RichText::new(tl!("The new style takes the formatting of the current paragraph.")).small().weak());
            let (ok, cancel) = buttons(ui, tl!("OK"));
            let mut created = None;
            if ok {
                created =
                    app.run("styles.create", json!({"name": name, "basedOn": based_on})).ok().and_then(|v| v.get("id")?.as_str().map(str::to_string));
            }
            if (ok || cancel) && *back {
                app.dialog = Some(Dialog::ManageStyles { alphabetical: false, selected: created.unwrap_or_default() });
            }
            ok || cancel
        }
        Dialog::ModifyStyle { back, resume, form, .. } => {
            let close = crate::dialogs_style::body(app, ui, form, back, resume);
            if close && app.dialog.is_none() && *back {
                app.dialog = Some(Dialog::ManageStyles { alphabetical: false, selected: form.id.clone() });
            }
            if close
                && app.dialog.is_none()
                && let Some(r) = resume.take()
            {
                app.dialog = Some(*r);
            }
            close
        }
        Dialog::ManageStyles { alphabetical, selected } => manage_styles(app, ui, alphabetical, selected),
        Dialog::TableStyle(f) => crate::dialogs_table_style::body(app, ui, f),
        Dialog::Insert(f) => crate::dialogs_insert::body(app, ui, f),
        Dialog::Refs(f) => crate::dialogs_refs::body(app, ui, f),
        Dialog::Commands { query } => crate::command_search::show(app, ui, query),
        Dialog::Icons { query, category, selected } => icons_body(app, ui, query, category, selected),
        Dialog::PasteSpecial { formats, choice, payload } => {
            ui.label(egui::RichText::new(tl!("Paste as:")).font(semibold(12.5)));
            if formats.is_empty() {
                ui.label(egui::RichText::new(tl!("The clipboard is empty.")).weak());
            }
            for (i, f) in formats.iter().enumerate() {
                let label = doc4me_engine::cmd::paste::FORMATS.iter().find(|(id, _)| id == f).map(|(_, l)| *l).unwrap_or(f.as_str());
                ui.radio_value(choice, i, tl!(label));
            }
            if let Some(f) = formats.get(*choice) {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(tl!("Result")).font(semibold(12.5)));
                let hint = match f.as_str() {
                    "formatted" => "Keeps the fonts and formatting of the copied text.",
                    "rtf" => "Reads the clipboard's rich text and keeps its formatting.",
                    "html" => "Reads the clipboard's web content and keeps its formatting.",
                    _ => "Drops all formatting and pastes plain text.",
                };
                ui.label(egui::RichText::new(tl!(hint)).weak());
            }
            let (ok, cancel) = buttons(ui, tl!("OK"));
            if ok && let Some(f) = formats.get(*choice) {
                let mut params = payload.clone();
                params["as"] = json!(f);
                let _ = app.run("edit.pasteSpecial", params);
            }
            ok || cancel
        }
        Dialog::About => {
            ui.set_width(660.0);
            ui.label(egui::RichText::new(tl!("Doc4Me")).font(semibold(22.0)));
            // The version and/or the commit, or nothing, as the build's `about` field chose (build_info::about_line).
            match doc4me_engine::build_info::about_line() {
                doc4me_engine::build_info::AboutLine::VersionCommit { version, build } => {
                    let build = build.unwrap_or(tl!("development build"));
                    ui.label(crate::i18n::fmt(tl!("Version {version} ({build})"), &[("version", version), ("build", build)]));
                }
                doc4me_engine::build_info::AboutLine::Version(version) => {
                    ui.label(crate::i18n::fmt(tl!("Version {version}"), &[("version", version)]));
                }
                doc4me_engine::build_info::AboutLine::Commit(Some(commit)) => {
                    ui.label(crate::i18n::fmt(tl!("Commit {commit}"), &[("commit", commit)]));
                }
                doc4me_engine::build_info::AboutLine::Commit(None) => {
                    ui.label(tl!("development build"));
                }
                doc4me_engine::build_info::AboutLine::Hidden => {}
            }
            ui.label(tl!("A free, open-source word processor written from scratch in Rust.\nBased on WordCraft by the ArtCraft team."));
            ui.add_space(6.0);
            // The developer's name, the same in every language (its row in each catalog is the name itself).
            ui.label(egui::RichText::new(tl!("Chatrawichai Chanprom (veevie55)")).font(semibold(15.0)));
            ui.add_space(6.0);
            ui.label(egui::RichText::new(tl!("MIT OR Apache-2.0. Copyright (c) 2026 ArtCraft Team and the WordCraft contributors.")).small().weak());
            let (ok, cancel) = buttons(ui, tl!("Close"));
            ok || cancel
        }
        Dialog::UpdateStatus { status } => crate::updates::status_box(app, ui, status),
        Dialog::UpdatePermission => crate::updates::permission_box(app, ui),
        Dialog::ExportRadioChoices { path, document, revision } => {
            ui.set_max_width(440.0);
            ui.label(tl!("Word files cannot keep editable radio groups. Make a copy with the choices as locked labels? This document stays as it is; save it as ODT to keep the groups."));
            let (ok, cancel) = buttons(ui, tl!("Export"));
            if ok {
                app.finish_radio_export(*document, *revision, path);
            }
            ok || cancel
        }
        Dialog::SaveChanges { name, message, .. } => {
            ui.label(egui::RichText::new(crate::i18n::fmt(tl!("Do you want to save changes to {name}?"), &[("name", name)])).font(semibold(15.0)));
            ui.label(tl!("Your changes will be lost if you don't save them."));
            if !message.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(crate::i18n::refusal(message.as_str())).color(ui.visuals().error_fg_color));
            }
            ui.add_space(8.0);
            let buttons = ui.horizontal(|ui| {
                ui.with_layout(crate::rtl::far_side(ui, egui::Align::Center), |ui| {
                    let cancel = ui.button(tl!("Cancel"));
                    let dont_save = ui.button(tl!("Don't Save"));
                    let save = ui.add(crate::widgets::primary_button(ui, tl!("Save")));
                    [(cancel, "cancel"), (dont_save, "dontSave"), (save, "save")]
                })
                .inner
            });
            let buttons = buttons.inner;
            // The keyboard alone answers, as in Word (#861): Save has focus when the prompt opens,
            // so Enter saves, and the arrow keys (egui's focus navigation) or Tab move between the
            // buttons, shown as Save, Don't Save, Cancel.
            if ui.memory(|m| m.focused().is_none())
                && let Some((save, _)) = buttons.get(2)
            {
                save.request_focus();
            }
            // Enter clicks the focused button; it means Save only when none of them has focus.
            let focused = buttons.iter().any(|(b, _)| b.has_focus());
            let answer = if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                Some("cancel")
            } else if let Some((_, a)) = buttons.iter().find(|(b, _)| b.clicked()) {
                Some(*a)
            } else if !focused && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                Some("save")
            } else {
                None
            };
            let Some(answer) = answer else { return false };
            // `ui.saveChanges` reads the prompt from `app.dialog`, which `show` has taken out.
            app.dialog = Some(d.clone());
            let _ = app.run("ui.saveChanges", json!({"answer": answer}));
            true
        }
        Dialog::EmbeddedFile { name, open_with, .. } => {
            ui.label(crate::i18n::fmt(tl!("What do you want to do with {name}?"), &[("name", name)]));
            ui.label(tl!("Files inside a document can come from anyone. Open only those you trust."));
            let answer = ui
                .horizontal(|ui| {
                    let open = ui.add_enabled(*open_with, egui::Button::new(tl!("Open With…"))).clicked();
                    let save = ui.button(tl!("Save As…")).clicked();
                    let cancel = ui.button(tl!("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                    if cancel {
                        Some("cancel")
                    } else if open {
                        Some("openWith")
                    } else {
                        save.then_some("saveAs")
                    }
                })
                .inner;
            let Some(answer) = answer else { return false };
            app.dialog = Some(d.clone());
            let _ = app.run("ui.embeddedFile", json!({"answer": answer}));
            true
        }
        Dialog::ReclaimRecovery => {
            ui.label(tl!("Remove older recovery backups while keeping the most recent readable copy?"));
            ui.label(tl!("This cannot be undone. Your original file stays unchanged."));
            let (reclaim, cancel) = buttons(ui, "Reclaim");
            if !reclaim && !cancel {
                return false;
            }
            app.dialog = Some(d.clone());
            app.run("ui.recoveryReclaim", json!({"answer": if reclaim { "reclaim" } else { "cancel" }})).is_ok()
        }
        Dialog::DiscardRecovery { name, .. } => {
            ui.label(crate::i18n::fmt(tl!("Discard the recovery copy of {name}?"), &[("name", name)]));
            ui.label(tl!("This cannot be undone. Your original file stays unchanged."));
            let answer = ui
                .horizontal(|ui| {
                    let cancel = ui.button(tl!("Cancel"));
                    let discard = ui.button(tl!("Discard"));
                    if cancel.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        Some("cancel")
                    } else if discard.clicked() {
                        Some("discard")
                    } else {
                        None
                    }
                })
                .inner;
            if let Some(answer) = answer {
                app.dialog = Some(d.clone());
                let result = app.run("ui.recoveryDiscard", json!({"answer": answer}));
                if let Err(e) = &result {
                    app.status(e.clone());
                }
                return result.is_ok();
            }
            false
        }
        Dialog::FontDownload { fonts, dont_show, requested } => crate::font_download::body(app, ui, fonts, dont_show, requested),
        Dialog::RecipientList { fields, rows, message, view } => recipient_list(app, ui, fields, rows, message, view),
        Dialog::InsertMergeField { fields, field } => {
            if fields.is_empty() {
                ui.label(egui::RichText::new(tl!("Select recipients first to choose from their fields.")).small().weak());
            } else {
                ui.label(tl!("Fields:"));
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    for f in fields.iter() {
                        let resp = ui.pick_label(field == f, f);
                        if resp.clicked() {
                            field.clone_from(f);
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label(tl!("Field:"));
                ui.add(crate::widgets::text_line(field));
            });
            let (ok, cancel) = buttons(ui, tl!("Insert"));
            if ok && !field.trim().is_empty() {
                let _ = app.run("mailings.insertField", json!({"field": field.trim()}));
                return true;
            }
            cancel
        }
        Dialog::Password { name, command, params, password, message } => {
            ui.label(crate::i18n::fmt(tl!("{name} is protected with a password."), &[("name", name)]));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(tl!("Password:"));
                ui.add(egui::TextEdit::singleline(password.as_mut_string()).password(true).desired_width(220.0));
            });
            if !message.is_empty() {
                ui.label(egui::RichText::new(crate::i18n::refusal(message.as_str())).small().color(ui.visuals().error_fg_color));
            }
            let (ok, cancel) = buttons(ui, tl!("OK"));
            if ok && !password.is_empty() {
                let mut p = params.clone();
                if let Some(o) = p.as_object_mut() {
                    o.insert("password".into(), json!(password.as_str()));
                }
                // `execute`, not `run`: Save Changes was asked when the open began.
                match app.execute(command, p) {
                    Ok(_) => {
                        app.ui.backstage = false;
                        return true;
                    }
                    Err(e) if doc4me_engine::io::wrong_password(&e) => {
                        *message = tl!("That password isn't right. Check it (passwords are case-sensitive) and try again.").to_string();
                        password.as_mut_string().clear();
                    }
                    Err(e) => *message = e,
                }
            }
            cancel
        }
        Dialog::EncryptPassword { password, confirm, message } => {
            ui.label(tl!("Anyone who opens the document will need this password."));
            ui.add_space(4.0);
            crate::rtl::Grid::new("encrypt_password").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                ui.label(tl!("Password:"));
                ui.add(egui::TextEdit::singleline(password.as_mut_string()).password(true).desired_width(220.0));
                ui.end_row();
                ui.label(tl!("Confirm password:"));
                ui.add(egui::TextEdit::singleline(confirm.as_mut_string()).password(true).desired_width(220.0));
                ui.end_row();
            });
            ui.label(
                egui::RichText::new(tl!(
                    "Keep the password somewhere safe: without it nobody, Doc4Me included, can open the document. Leave both boxes empty to remove the password."
                ))
                .small()
                .weak(),
            );
            if !message.is_empty() {
                ui.label(egui::RichText::new(crate::i18n::refusal(message.as_str())).small().color(ui.visuals().error_fg_color));
            }
            let (ok, cancel) = buttons(ui, tl!("OK"));
            if ok {
                if password != confirm {
                    *message = tl!("The passwords don't match.").to_string();
                    confirm.as_mut_string().clear();
                    return false;
                }
                let pw = if password.is_empty() { Value::Null } else { json!(password.as_str()) };
                match app.run("file.encrypt", json!({"password": pw})) {
                    Ok(_) => {
                        app.status(if password.is_empty() {
                            tl!("The password is removed. Save the document to keep the change.")
                        } else {
                            tl!("The document will be saved with a password. Save it to protect it.")
                        });
                        return true;
                    }
                    Err(e) => *message = e,
                }
            }
            cancel
        }
        Dialog::DefineList { form } => crate::dialogs_lists::define_list(app, ui, form),
        Dialog::DefineBullet { form } => crate::dialogs_bullet::body(app, ui, form),
        Dialog::TrackOptions { form } => crate::dialogs_lists::track_options(app, ui, form),
        Dialog::Review(d) => crate::dialogs_review::body(app, ui, d),
        Dialog::CustomizeKeyboard { form } => crate::dialogs_keyboard::customize_keyboard(app, ui, form),
        Dialog::Misc(d) => crate::dialogs_misc::body(app, ui, d),
        Dialog::Tools(d) => crate::dialogs_tools::body(app, ui, d),
        Dialog::Data(d) => crate::dialogs_data::body(app, ui, d),
        Dialog::ListCommands { all } => {
            ui.radio_value(all, false, tl!("Current keyboard settings"));
            ui.radio_value(all, true, tl!("All Commands"));
            ui.label(egui::RichText::new(tl!("A new document lists the commands with their shortcuts.")).small().weak());
            let (ok, cancel) = buttons(ui, tl!("OK"));
            if ok {
                // Asks to save first when the document has changes (it is replaced).
                let _ = app.run("tools.listCommands", json!({"all": *all}));
            }
            ok || cancel
        }
        Dialog::CustomizeRibbon { form } => crate::dialogs_ribbon::customize_ribbon(app, ui, form),
        Dialog::FieldCode { code, edit, message } => {
            ui.label(tl!("Field codes:"));
            ui.add(egui::TextEdit::singleline(code).desired_width(320.0).font(egui::TextStyle::Monospace));
            ui.label(egui::RichText::new("PAGE · NUMPAGES · DATE \\@ \"MMMM d, yyyy\" · AUTHOR · TITLE · SEQ Figure").small().weak());
            if !message.is_empty() {
                ui.label(egui::RichText::new(crate::i18n::refusal(message.as_str())).small().weak());
            }
            let (ok, cancel) = buttons(ui, tl!("OK"));
            if ok && !code.trim().is_empty() {
                let r = if *edit {
                    app.run("fields.setCode", json!({"code": code.trim()}))
                } else {
                    app.run("insert.field", json!({"instr": code.trim()}))
                };
                match r {
                    Ok(_) => return true,
                    Err(e) => *message = e,
                }
            }
            cancel
        }
        Dialog::Control { form } => crate::dialogs_controls::body(app, ui, form),
        Dialog::SelectTable { sheets, selected, headers, message, params } => {
            ui.label(tl!("Choose the sheet that holds the recipients."));
            ui.add_space(4.0);
            // A double-click picks the sheet as OK does.
            let mut picked = false;
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_width(300.0);
                egui::ScrollArea::vertical().id_salt("select_table").max_height(220.0).show(ui, |ui| {
                    for (i, name) in sheets.iter().enumerate() {
                        let r = ui.pick_label(*selected == i, name.as_str());
                        if r.clicked() || r.double_clicked() {
                            *selected = i;
                        }
                        picked |= r.double_clicked();
                    }
                });
            });
            ui.checkbox(headers, tl!("First row of data contains column headers"));
            if !message.is_empty() {
                ui.label(egui::RichText::new(crate::i18n::refusal(message.as_str())).color(Tokens::get(ui.ctx()).red));
            }
            let (ok, cancel) = buttons(ui, tl!("OK"));
            if ok || picked {
                let mut p = params.clone();
                if let Some(o) = p.as_object_mut() {
                    o.insert("sheet".into(), json!(*selected + 1));
                    o.insert("headers".into(), json!(*headers));
                }
                match app.load_recipients(p) {
                    Ok(_) => return true,
                    Err(e) => *message = e,
                }
            }
            cancel
        }
        Dialog::NoteOptions { form } => crate::dialogs_notes::note_options(app, ui, form),
        Dialog::Templates { form } => crate::dialogs_templates::templates(app, ui, form),
        Dialog::Organizer { form } => crate::dialogs_templates::organizer(app, ui, form),
        Dialog::Layout(d) => crate::dialogs_layout::body(app, ui, d),
        Dialog::Object(d) => crate::dialogs_object::body(app, ui, d),
        Dialog::Forms(d) => crate::dialogs_forms::body(app, ui, d),
        Dialog::Frameset(d) => crate::dialogs_frameset::body(app, ui, d),
        Dialog::WordPerfectHelp(d) => crate::dialogs_wphelp::body(app, ui, d),
        Dialog::CustomXml(d) => crate::dialogs_custom_xml::body(app, ui, d),
        Dialog::FindRecipient { text, message } => {
            ui.horizontal(|ui| {
                ui.label(tl!("Find:"));
                ui.add(crate::widgets::text_line(text));
            });
            if !message.is_empty() {
                ui.label(egui::RichText::new(crate::i18n::refusal(message.as_str())).small().weak());
            }
            let (ok, cancel) = buttons(ui, tl!("Find"));
            if ok && !text.trim().is_empty() {
                match app.run("mailings.findRecipient", json!({"text": text.trim()})) {
                    Ok(_) => return true,
                    Err(e) => *message = e,
                }
            }
            cancel
        }
        Dialog::MergeRule { rule, fields, field, value, then, els } => {
            let skip = rule == "SKIPIF";
            ui.label(tl!(if skip {
                "Leave a recipient out of the merge when a field has this value."
            } else {
                "Insert one text or another, depending on a field's value."
            }));
            ui.add_space(4.0);
            crate::rtl::Grid::new("merge_rule").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                ui.label(tl!("Field:"));
                if fields.is_empty() {
                    ui.add(crate::widgets::text_line(field));
                } else {
                    egui::ComboBox::from_id_salt("merge_rule_field").selected_text(field.as_str()).width(200.0).show_ui(
                        ui,
                        crate::rtl::inside(|ui| {
                            for f in fields.iter() {
                                ui.pick_value(field, f.clone(), f);
                            }
                        }),
                    );
                }
                ui.end_row();
                ui.label(tl!("Equals:"));
                ui.add(crate::widgets::text_line(value));
                ui.end_row();
                if !skip {
                    ui.label(tl!("Then insert:"));
                    ui.add(crate::widgets::text_line(then));
                    ui.end_row();
                    ui.label(tl!("Otherwise insert:"));
                    ui.add(crate::widgets::text_line(els));
                    ui.end_row();
                }
            });
            let (ok, cancel) = buttons(ui, tl!("OK"));
            let params = rule_params(d);
            if ok && let Some(params) = params {
                let _ = app.run("mailings.rules", params);
                return true;
            }
            cancel
        }
        Dialog::MatchFields { fields, address } => {
            if fields.is_empty() {
                ui.label(egui::RichText::new(tl!("Select recipients first to match their fields.")).small().weak());
            } else {
                ui.label(tl!("The recipient-list field that fills each part of an address block and greeting line."));
                ui.add_space(4.0);
                crate::rtl::Grid::new("match_fields").num_columns(2).spacing(vec2(24.0, 6.0)).striped(true).show(ui, |ui| {
                    for (part, key) in ADDRESS_PARTS {
                        ui.label(tl!(part));
                        match address.get(key).and_then(Value::as_str) {
                            Some(f) => ui.label(egui::RichText::new(f).strong()),
                            None => ui.label(egui::RichText::new(tl!("(not matched)")).weak()),
                        };
                        ui.end_row();
                    }
                });
            }
            let (ok, cancel) = buttons(ui, tl!("Close"));
            ok || cancel
        }
        Dialog::CheckErrors { unknown, records } => {
            if unknown.is_empty() {
                ui.label(tl!("No errors found: every merge field is in the recipient list."));
            } else {
                ui.label(tl!("These merge fields aren't in the recipient list:"));
                egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                    for f in unknown.iter() {
                        ui.label(egui::RichText::new(format!("• {f}")).color(Tokens::get(ui.ctx()).red));
                    }
                });
            }
            ui.add_space(4.0);
            ui.label(egui::RichText::new(crate::i18n::fmt(tl!("Recipients: {count}"), &[("count", &records.to_string())])).weak());
            let (ok, cancel) = buttons(ui, tl!("Close"));
            ok || cancel
        }
    }
}

/// What the Recipient List dialog shows of its list. View only: nothing here changes the list or
/// the merge.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct RecipientView {
    /// Only records with a cell containing this (any case) are shown.
    pub find: String,
    /// Show only the records the filter keeps.
    pub only_merged: bool,
    /// The current list is edited (it keeps its filter and sort), not a new one typed.
    #[serde(skip)]
    existing: bool,
    /// A cell had the keyboard in the last frame.
    #[serde(skip)]
    in_cell: bool,
    /// The rows held while one of their cells is edited (see [`hold_rows`]).
    #[serde(skip)]
    held: Option<Vec<usize>>,
}

/// The Recipient List's rows on show: indices into `rows`, in list order, matching `find` and,
/// with `only_merged`, kept by the filter (`kept`).
fn visible_recipients(rows: &[Vec<String>], kept: Option<&[bool]>, find: &str, only_merged: bool) -> Vec<usize> {
    let needle = find.trim().to_lowercase();
    let merged = |i: usize| !only_merged || kept.is_none_or(|k| k.get(i) == Some(&true));
    let found = |row: &[String]| needle.is_empty() || row.iter().any(|c| c.to_lowercase().contains(&needle));
    rows.iter().enumerate().filter(|(i, row)| merged(*i) && found(row)).map(|(i, _)| i).collect()
}

/// The rows to show: `fresh`, except while a cell is being edited, when the rows shown as the edit
/// began stay put, so a row the edit stops matching doesn't vanish (or slide another record under
/// the cursor) mid-edit. `rows` is the list's length.
fn hold_rows(fresh: Vec<usize>, held: &mut Option<Vec<usize>>, editing: bool, rows: usize) -> Vec<usize> {
    if !editing {
        *held = None;
        return fresh;
    }
    match held {
        Some(h) => h.iter().copied().filter(|&r| r < rows).collect(),
        None => {
            *held = Some(fresh.clone());
            fresh
        }
    }
}

/// The Recipient List dialog's body: a file button, the editable table, OK/Cancel. True to close.
fn recipient_list(
    app: &mut WordApp,
    ui: &mut Ui,
    fields: &mut Vec<String>,
    rows: &mut Vec<Vec<String>>,
    message: &mut String,
    view: &mut RecipientView,
) -> bool {
    const CELL_W: f32 = 120.0;
    const X_W: f32 = 18.0;
    const ROW_H: f32 = 24.0;
    // Wide enough for every field (up to a limit; more scroll sideways).
    let gap = ui.spacing().item_spacing.x;
    let table_w = fields.len() as f32 * (CELL_W + X_W + 2.0 * gap) + X_W + 2.0 * gap;
    ui.set_min_width(table_w.clamp(340.0, 720.0));
    ui.label(tl!("Type the recipients, or load them from a file."));
    let (existing, refine) = ui
        .horizontal(|ui| {
            // Refine recipient list: Filter and Sort (it shows in place of this dialog).
            (
                ui.button(tl!("Use an Existing List…")).clicked(),
                ui.add_enabled(!app.session.merge.headers.is_empty(), egui::Button::new(tl!("Filter and Sort…"))).clicked(),
            )
        })
        .inner;
    if existing {
        // The picker takes over; the list it loads replaces this one.
        let _ = app.run("ui.openRecipientList", json!({}));
        return true;
    }
    if refine {
        let _ = app.run("ui.dialog", json!({"name": "filterSort"}));
        return true;
    }
    ui.add_space(4.0);
    // Which records the filter keeps, of the list as it stands here.
    let kept = view.existing.then(|| doc4me_engine::cmd::mailings::merged_rows(&app.session, fields, rows)).flatten();
    if kept.is_none() {
        view.only_merged = false;
    }
    let fresh = visible_recipients(rows, kept.as_deref(), &view.find, view.only_merged);
    // A press that ends an edit completes its click on release: the rows stay put until then.
    let held_press = view.held.is_some() && ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
    let visible = hold_rows(fresh, &mut view.held, std::mem::take(&mut view.in_cell) || held_press, rows.len());
    ui.horizontal(|ui| {
        let label = ui.label(tl!("Find:"));
        ui.add(egui::TextEdit::singleline(&mut view.find).desired_width(160.0)).labelled_by(label.id);
        if visible.len() < rows.len() {
            let (n, of) = (visible.len().to_string(), rows.len().to_string());
            ui.label(crate::i18n::fmt(tl!("{n} of {of} recipients"), &[("n", &n), ("of", &of)]));
        }
    });
    if kept.is_some() {
        ui.checkbox(&mut view.only_merged, tl!("Show only records that will be merged"));
    }
    ui.add_space(4.0);
    let mut remove_field = None;
    let can_remove = fields.len() > 1;
    let mut remove_row = None;
    let mut x_w = X_W;
    crate::rtl::left_to_right(ui, |ui| {
        egui::ScrollArea::horizontal().id_salt("recipients_h").max_width(720.0).show(ui, |ui| {
            crate::rtl::vertical(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, f) in fields.iter_mut().enumerate() {
                        let edit = egui::TextEdit::singleline(f).font(egui::TextStyle::Button).hint_text(tl!("Field name"));
                        crate::widgets::name_field(&ui.add_sized([CELL_W, ROW_H - 4.0], edit), tl!("Field name"));
                        let x =
                            ui.add_enabled(can_remove, egui::Button::new("×").small().min_size(vec2(X_W, X_W))).on_hover_text(tl!("Remove field"));
                        crate::widgets::name_button(&x, tl!("Remove field"));
                        x_w = x.rect.width();
                        if x.clicked() {
                            remove_field = Some(i);
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().id_salt("recipients_v").max_height(260.0).show_rows(ui, ROW_H, visible.len(), |ui, range| {
                    for &r in visible.get(range).unwrap_or_default() {
                        let Some(row) = rows.get_mut(r) else { continue };
                        ui.horizontal(|ui| {
                            for (i, c) in row.iter_mut().enumerate() {
                                // A record keeps its boxes' identity whatever rows are shown around it.
                                let id = egui::Id::unique(("recipient_cell", r, i));
                                let cell = ui.add_sized([CELL_W, ROW_H - 4.0], egui::TextEdit::singleline(c).id(id));
                                crate::widgets::name_field(&cell, fields.get(i).map_or("", String::as_str));
                                view.in_cell |= cell.has_focus();
                                // Under the field's remove button.
                                ui.allocate_exact_size(vec2(x_w, X_W), Sense::hover());
                            }
                            let x = ui.add(egui::Button::new("×").small().min_size(vec2(X_W, X_W))).on_hover_text(tl!("Remove recipient"));
                            crate::widgets::name_button(&x, tl!("Remove recipient"));
                            if x.clicked() {
                                remove_row = Some(r);
                            }
                        });
                    }
                });
            });
        })
    });
    if let Some(i) = remove_field.filter(|_| fields.len() > 1) {
        fields.remove(i);
        for r in rows.iter_mut() {
            if i < r.len() {
                r.remove(i);
            }
        }
    }
    if let Some(r) = remove_row.filter(|r| *r < rows.len()) {
        rows.remove(r);
        view.held = None;
    }
    ui.horizontal(|ui| {
        if ui.button(tl!("New Entry")).clicked() {
            rows.push(vec![String::new(); fields.len()]);
            // The new, empty entry must not be hidden by the search.
            view.find.clear();
            view.only_merged = false;
            view.held = None;
        }
        if ui.button(tl!("Add Field")).clicked() {
            fields.push(String::new());
            for r in rows.iter_mut() {
                r.push(String::new());
            }
        }
    });
    if !message.is_empty() {
        ui.label(egui::RichText::new(crate::i18n::refusal(message.as_str())).color(Tokens::get(ui.ctx()).red));
    }
    let (ok, cancel) = buttons(ui, tl!("OK"));
    if !ok {
        return cancel;
    }
    let existing = view.existing;
    let save = |params: Value| {
        // Edited records keep the list's filter and sort.
        if existing { app.run("mailings.editRecipients", params) } else { app.load_recipients(params) }
    };
    match recipient_table(fields, rows).map_err(|e| tl!(e).to_string()).and_then(save) {
        Ok(_) => true,
        Err(e) => {
            *message = e;
            false
        }
    }
}

/// The Table Properties dialog's fields: Table, Row, Column and Cell sections.
/// Draws Table Properties; returns the dialog Positioning… or Options… opens, if one was clicked.
fn table_properties(ui: &mut Ui, f: &mut TableForm) -> Option<&'static str> {
    let mut sub = None;
    let unit = crate::options::unit();
    fn len(v: &mut f32, lo: f32, unit: doc4me_geom::Unit) -> egui::DragValue<'_> {
        egui::DragValue::new(v).speed(0.01).range(lo..=22.0 * 72.0 / unit.pt_per_unit()).clamp_existing_to_range(false).measure(unit).max_decimals(2)
    }
    let heading = |ui: &mut Ui, s: &str| {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(tl!(s)).font(semibold(12.5)));
    };
    heading(ui, "Table");
    crate::rtl::Grid::new("tp_table").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        ui.checkbox(&mut f.width_on, tl!("Preferred width:"));
        ui.add_enabled(f.width_on, len(&mut f.width, 0.1, unit));
        ui.end_row();
        ui.label(tl!("Alignment:"));
        ui.horizontal(|ui| {
            for (v, l) in [("left", "Left"), ("center", "Center"), ("right", "Right")] {
                ui.radio_value(&mut f.align, v.to_string(), tl!(l));
            }
        });
        ui.end_row();
        ui.label(tl!("Indent from left:"));
        ui.add_enabled(
            f.align == "left",
            egui::DragValue::new(&mut f.indent)
                .speed(0.01)
                .range(-11.0 * 72.0 / unit.pt_per_unit()..=22.0 * 72.0 / unit.pt_per_unit())
                .clamp_existing_to_range(false)
                .measure(unit)
                .max_decimals(2),
        );
        ui.end_row();
        ui.label(tl!("Table direction:"));
        ui.horizontal(|ui| {
            ui.radio_value(&mut f.rtl, false, tl!("Left-to-right"));
            ui.radio_value(&mut f.rtl, true, tl!("Right-to-left"));
        });
        ui.end_row();
        ui.label(tl!("Text wrapping:"));
        ui.horizontal(|ui| {
            ui.radio_value(&mut f.wrap_around, false, tl!("None"));
            ui.radio_value(&mut f.wrap_around, true, tl!("Around"));
            if ui.add_enabled(f.wrap_around, egui::Button::new(tl!("Positioning…"))).clicked() {
                sub = Some("tablePositioning");
            }
        });
        ui.end_row();
    });
    ui.checkbox(&mut f.keep_with_next, tl!("Keep with next"));
    heading(ui, "Row");
    crate::rtl::Grid::new("tp_row").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        part_check(ui, &mut f.mixed, "rowHeight", &mut f.row_height_on, tl!("Specify height:"));
        ui.horizontal(|ui| {
            ui.add_enabled(f.row_height_on, len(&mut f.row_height, 0.02, unit));
            ui.add_enabled_ui(f.row_height_on, |ui| {
                egui::ComboBox::from_id_salt("tp_rule").selected_text(tl!(if f.row_exact { "Exactly" } else { "At least" })).show_ui(
                    ui,
                    crate::rtl::inside(|ui| {
                        ui.pick_value(&mut f.row_exact, false, tl!("At least"));
                        ui.pick_value(&mut f.row_exact, true, tl!("Exactly"));
                    }),
                );
            });
        });
        ui.end_row();
    });
    part_check(ui, &mut f.mixed, "allowBreak", &mut f.allow_break, tl!("Allow row to break across pages"));
    part_check(ui, &mut f.mixed, "headerRow", &mut f.header_row, tl!("Repeat as header row on each page"));
    heading(ui, "Column");
    crate::rtl::Grid::new("tp_col").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        ui.label(tl!("Preferred width:"));
        ui.add(len(&mut f.column_width, 0.1, unit));
        ui.end_row();
    });
    heading(ui, "Cell");
    crate::rtl::Grid::new("tp_cell").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        part_check(ui, &mut f.mixed, "cellWidth", &mut f.cell_width_on, tl!("Preferred width:"));
        ui.add_enabled(f.cell_width_on, len(&mut f.cell_width, 0.1, unit));
        ui.end_row();
        ui.label(tl!("Vertical alignment:"));
        ui.horizontal(|ui| {
            for (v, l) in [("top", "Top"), ("center", "Center"), ("bottom", "Bottom")] {
                ui.radio_value(&mut f.valign, v.to_string(), tl!(l));
            }
        });
        ui.end_row();
    });
    if ui.button(tl!("Options…")).clicked() {
        sub = Some("cellOptions");
    }
    sub
}

/// The Set As Default button of the Font and Paragraph dialogs: for this document or for new ones
/// too, as the `scope` of the command.
pub(crate) fn set_default_menu(ui: &mut Ui) -> Option<&'static str> {
    ui.menu_button(
        tl!("Set As Default"),
        crate::rtl::inside(|ui| {
            let mut scope = None;
            for (label, value) in [(tl!("This document"), "document"), (tl!("When creating new documents"), "new")] {
                if ui.button(label).clicked() {
                    scope = Some(value);
                    ui.close();
                }
            }
            scope
        }),
    )
    .inner
    .flatten()
}

/// Runs a Set As Default command; false, with the reason in the status bar, when it is refused.
pub(crate) fn set_default(app: &mut WordApp, id: &str, props: Value, scope: &str) -> bool {
    match app.run(id, if props.is_null() { json!({"scope": scope}) } else { json!({"props": props, "scope": scope}) }) {
        Ok(_) => {
            if scope == "new" {
                app.status(tl!("These settings will be used for new documents."));
            }
            true
        }
        Err(e) => {
            app.status(e);
            false
        }
    }
}

/// Manage Styles' body. Reads the list from `styles.manage`'s data (never re-running the command,
/// which would ask to open this dialog again) and acts through commands.
fn manage_styles(app: &mut WordApp, ui: &mut Ui, alphabetical: &mut bool, selected: &mut String) -> bool {
    let list = doc4me_engine::cmd::para::manage_list(&app.session, *alphabetical);
    let list = list.as_array().cloned().unwrap_or_default();
    let str_of = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    if !list.iter().any(|x| str_of(x, "id") == *selected) {
        *selected = list.first().map(|x| str_of(x, "id")).unwrap_or_default();
    }
    ui.horizontal(|ui| {
        ui.label(tl!("Sort order:"));
        egui::ComboBox::from_id_salt("manage_styles_sort")
            .selected_text(if *alphabetical { tl!("Alphabetical") } else { tl!("As Recommended") })
            .show_ui(
                ui,
                crate::rtl::inside(|ui| {
                    ui.pick_value(alphabetical, false, tl!("As Recommended"));
                    ui.pick_value(alphabetical, true, tl!("Alphabetical"));
                }),
            );
    });
    let t = Tokens::get(ui.ctx());
    let shown = egui::Id::unique("manage_styles_shown");
    egui::Frame::NONE.stroke(egui::Stroke::new(1.0, t.border)).inner_margin(4).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("manage_styles_list").max_height(200.0).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(380.0);
            for st in &list {
                let id = str_of(st, "id");
                let glyph = match st.get("type").and_then(Value::as_str) {
                    Some("character") => "a",
                    Some("linked") => "¶a",
                    Some("table") => "⊞",
                    _ => "¶",
                };
                let hidden = st.get("hidden").and_then(Value::as_bool).unwrap_or(false);
                let mut name = egui::RichText::new(format!("{glyph}  {}", str_of(st, "name")));
                if hidden {
                    name = name.weak();
                }
                let r = ui.pick_label(*selected == id, name);
                // Bring the selection into view once, when it changes (opening, New Style…).
                if *selected == id && ui.data(|d| d.get_temp::<String>(shown)).as_deref() != Some(id.as_str()) {
                    r.scroll_to_me(Some(egui::Align::Center));
                    ui.data_mut(|d| d.insert_temp(shown, id.clone()));
                }
                if r.clicked() {
                    ui.data_mut(|d| d.insert_temp(shown, id.clone()));
                    *selected = id.clone();
                }
                if r.double_clicked() {
                    *selected = id;
                    if let Some(mut d) = Dialog::modify_style(app, selected) {
                        if let Dialog::ModifyStyle { back, .. } = &mut d {
                            *back = true;
                        }
                        app.dialog = Some(d);
                    }
                }
            }
        });
    });
    let leave = |ui: &mut Ui| {
        ui.data_mut(|d| d.remove::<String>(shown));
        true
    };
    if app.dialog.is_some() {
        return leave(ui);
    }
    let Some(cur) = list.iter().find(|x| str_of(x, "id") == *selected).cloned() else { return close_button(ui) && leave(ui) };
    let ty = str_of(&cur, "type");
    ui.add_space(6.0);
    crate::previews::style_preview(app, ui, selected, &ty, vec2(388.0, if ty == "table" { 64.0 } else { 40.0 }));
    ui.add_space(4.0);
    ui.add(egui::Label::new(egui::RichText::new(describe(&cur)).small()).wrap());
    ui.add_space(6.0);
    let builtin = cur.get("builtIn").and_then(Value::as_bool).unwrap_or(true);
    if ty != "table" {
        let mut gallery = cur.get("inGallery").and_then(Value::as_bool).unwrap_or(false);
        if ui.checkbox(&mut gallery, tl!("Show in the Styles gallery")).changed() {
            let _ = app.run("styles.setVisibility", json!({"style": selected, "gallery": gallery}));
        }
    }
    let mut hidden = cur.get("hidden").and_then(Value::as_bool).unwrap_or(false);
    if ui.checkbox(&mut hidden, tl!("Hide from style lists")).changed() {
        let _ = app.run("styles.setVisibility", json!({"style": selected, "hidden": hidden}));
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        // Table styles are edited from Table Design.
        if ui.add_enabled(ty != "table", egui::Button::new(tl!("Modify…"))).clicked()
            && let Some(mut d) = Dialog::modify_style(app, selected)
        {
            if let Dialog::ModifyStyle { back, .. } = &mut d {
                *back = true;
            }
            app.dialog = Some(d);
        }
        if ui.button(tl!("New Style…")).clicked() {
            app.dialog = Some(Dialog::NewStyle { name: "Style1".into(), based_on: str_of(&cur, "name"), back: true });
        }
        let del = ui.add_enabled(!builtin, egui::Button::new(tl!("Delete")));
        let del = if builtin { del.on_disabled_hover_text(tl!("Built-in styles can't be deleted.")) } else { del };
        if del.clicked() {
            let _ = app.run("styles.delete", json!({"style": selected}));
            selected.clear();
        }
    });
    (app.dialog.is_some() || close_button(ui)) && leave(ui)
}

/// A dialog's single Close button (Escape too).
fn close_button(ui: &mut Ui) -> bool {
    ui.add_space(8.0);
    let mut close = ui.input(|i| i.key_pressed(egui::Key::Escape));
    ui.with_layout(crate::rtl::far_side(ui, egui::Align::Center), |ui| {
        close |= ui.add(crate::widgets::primary_button(ui, tl!("Close"))).clicked();
    });
    close
}

/// A style's description: its type, the formatting it sets and what it is based on.
fn describe(st: &Value) -> String {
    let f = st.get("format").cloned().unwrap_or_default();
    let fs = |k: &str| f.get(k).and_then(Value::as_str);
    let fnum = |k: &str| f.get(k).and_then(Value::as_f64);
    let pt = |x: f64| format!("{}", (x * 10.0).round() / 10.0);
    let mut parts: Vec<String> = vec![
        match st.get("type").and_then(Value::as_str) {
            Some("character") => tl!("Character style"),
            Some("linked") => tl!("Linked style (paragraph and character)"),
            Some("table") => tl!("Table style"),
            _ => tl!("Paragraph style"),
        }
        .to_string(),
    ];
    if st.get("builtIn").and_then(Value::as_bool).unwrap_or(false) {
        parts.push(tl!("Built-in style").to_string());
    }
    if let Some(x) = fs("font") {
        parts.push(crate::i18n::fmt(tl!("Font: {font}"), &[("font", x)]));
    }
    if let Some(x) = fnum("size") {
        parts.push(crate::i18n::fmt(tl!("{size} pt"), &[("size", &pt(x))]));
    }
    if f.get("bold").and_then(Value::as_bool) == Some(true) {
        parts.push(tl!("Bold").to_string());
    }
    if f.get("italic").and_then(Value::as_bool) == Some(true) {
        parts.push(tl!("Italic").to_string());
    }
    if let Some(x) = fs("color") {
        parts.push(crate::i18n::fmt(tl!("Color: {color}"), &[("color", &format!("#{x}"))]));
    }
    if let Some(x) = fnum("spaceBefore") {
        parts.push(crate::i18n::fmt(tl!("Space before: {pt} pt"), &[("pt", &pt(x))]));
    }
    if let Some(x) = fnum("spaceAfter") {
        parts.push(crate::i18n::fmt(tl!("Space after: {pt} pt"), &[("pt", &pt(x))]));
    }
    if let Some(b) = st.get("basedOn").and_then(Value::as_str) {
        parts.push(crate::i18n::fmt(tl!("Based on: {style}"), &[("style", b)]));
    }
    parts.join(", ")
}

/// path data; Insert (or a double click) runs `insert.icon`. Returns true to close.
fn icons_body(app: &mut WordApp, ui: &mut Ui, query: &mut String, category: &mut String, selected: &mut String) -> bool {
    use doc4me_render::icon_lib::{self, Category};
    let t = Tokens::get(ui.ctx());
    ui.set_width(560.0);
    let search = ui.add(crate::widgets::text_line(query).hint_text(tl!("Search icons")).desired_width(560.0));
    crate::widgets::name_field(&search, tl!("Search icons"));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        if ui.pick_label(category.is_empty(), tl!("All")).clicked() {
            category.clear();
        }
        for c in Category::ALL {
            if ui.pick_label(*category == c.name(), tl!(c.name())).clicked() {
                *category = c.name().to_string();
            }
        }
    });
    ui.add_space(4.0);
    let hits = icon_lib::search(query, Category::parse(category));
    let mut insert = false;
    egui::ScrollArea::vertical().max_height(300.0).min_scrolled_height(300.0).auto_shrink([true, false]).show(ui, |ui| {
        if hits.is_empty() {
            ui.label(egui::RichText::new(tl!("No icons match your search.")).color(t.text_dim));
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for icon in &hits {
                let (rect, resp) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::click());
                let on = *selected == icon.id;
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, icon.name));
                let fill = if on {
                    t.checked
                } else if resp.hovered() || resp.has_focus() {
                    t.hover
                } else {
                    egui::Color32::TRANSPARENT
                };
                let edge = if on { egui::Stroke::new(1.5, t.accent) } else { egui::Stroke::new(1.0, t.border) };
                ui.painter().rect(rect, 4.0, fill, edge, egui::StrokeKind::Inside);
                crate::icons::library(ui.painter(), rect.shrink(12.0), icon, t.text);
                let resp = resp.on_hover_text(icon.name);
                if resp.clicked() {
                    *selected = icon.id.to_string();
                }
                if resp.double_clicked() {
                    *selected = icon.id.to_string();
                    insert = true;
                }
            }
        });
    });
    let name = icon_lib::find(selected).map(|i| i.name).unwrap_or("");
    ui.add_space(4.0);
    ui.label(egui::RichText::new(name).color(t.text_dim));
    let (ok, cancel) = buttons(ui, tl!("Insert"));
    if (ok || insert) && !selected.is_empty() {
        let _ = app.run("insert.icon", json!({"id": selected.as_str()}));
        return true;
    }
    cancel
}

/// Enclose Characters' preview: the text in the chosen shape, shrunk or with the shape enlarged
/// (drawn, so it doesn't depend on the interface font having ○ □ △ ◇).
fn enclose_preview(ui: &mut Ui, style: &str, text: &str, shape: &str) {
    let t = Tokens::get(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(110.0, 64.0), Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 2.0, t.input);
    p.rect_stroke(r, 2.0, egui::Stroke::new(1.0, t.border_strong), egui::StrokeKind::Inside);
    let ink = ui.visuals().text_color();
    let c = r.center();
    let (box_h, text_px) = match style {
        "none" => (0.0, 26.0),
        "enlarge" => (48.0, 26.0),
        _ => (34.0, 20.0),
    };
    let h = box_h / 2.0;
    let stroke = egui::Stroke::new(1.5, ink);
    match (shape, box_h > 0.0) {
        (_, false) => {}
        ("square", _) => {
            p.rect_stroke(egui::Rect::from_center_size(c, vec2(box_h, box_h)), 0.0, stroke, egui::StrokeKind::Middle);
        }
        ("triangle", _) => {
            let pts = vec![egui::pos2(c.x, c.y - h), egui::pos2(c.x + h * 1.1, c.y + h), egui::pos2(c.x - h * 1.1, c.y + h)];
            p.add(egui::Shape::closed_line(pts, stroke));
        }
        ("diamond", _) => {
            let pts = vec![egui::pos2(c.x, c.y - h), egui::pos2(c.x + h, c.y), egui::pos2(c.x, c.y + h), egui::pos2(c.x - h, c.y)];
            p.add(egui::Shape::closed_line(pts, stroke));
        }
        _ => {
            p.circle_stroke(c, h, stroke);
        }
    }
    let px = match (style, shape) {
        ("shrink", "triangle" | "diamond") => text_px * 0.75,
        _ => text_px,
    };
    let dy = if shape == "triangle" && box_h > 0.0 { h * 0.3 } else { 0.0 };
    p.text(c + vec2(0.0, dy), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(px), ink);
}

/// Page Setup preview: two portrait pages on one landscape booklet sheet.
pub(crate) fn book_fold_preview(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(150.0, 84.0), egui::Sense::hover());
    let t = crate::theme::Tokens::get(ui.ctx());
    let p = ui.painter();
    p.rect_filled(rect, 2.0, t.input);
    p.rect_stroke(rect, 2.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let mid = rect.center().x;
    p.line_segment([egui::pos2(mid, rect.top()), egui::pos2(mid, rect.bottom())], egui::Stroke::new(1.0, t.border));
    for side in [-1.0_f32, 1.0] {
        let (x0, x1) = if side < 0.0 { (rect.left() + 10.0, mid - 14.0) } else { (mid + 14.0, rect.right() - 10.0) };
        let mut y = rect.top() + 10.0;
        while y < rect.bottom() - 10.0 {
            p.line_segment([egui::pos2(x0, y), egui::pos2(x1, y)], egui::Stroke::new(1.0, t.text.gamma_multiply(0.35)));
            y += 6.0;
        }
    }
}

/// Go To's page box as `edit.goto` parameters: empty goes to the next page, as in Word.
fn goto_params(page: &str) -> Value {
    match page.trim() {
        "" => json!({"pageBy": 1}),
        to => json!({ "to": to }),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_recipient_list_shows_matching_rows_and_holds_them_during_an_edit() {
        use super::{hold_rows, visible_recipients};
        let rows: Vec<Vec<String>> = ["Ada", "Alan", "Émile"].iter().map(|n| vec![n.to_string(), "x".into()]).collect();
        assert_eq!(visible_recipients(&rows, None, " ÉM ", true), [2]);
        assert_eq!(visible_recipients(&rows, Some(&[true, false, true]), "a", true), [0]);
        assert_eq!(visible_recipients(&rows, Some(&[true, false, true]), "", false), [0, 1, 2]);
        let mut held = None;
        assert_eq!(hold_rows(vec![0, 2], &mut held, true, 4), [0, 2]);
        assert_eq!(hold_rows(vec![2], &mut held, true, 4), [0, 2], "an edit doesn't move the rows");
        assert_eq!(hold_rows(vec![], &mut held, true, 1), [0], "a row past the end is dropped");
        assert_eq!(hold_rows(vec![2], &mut held, false, 4), [2]);
        assert_eq!(held, None);
    }

    use super::*;

    /// Go To's page box: a page, +n / -n from the current page (a typographic minus too), empty
    /// for the next page; anything else is refused.
    #[test]
    fn go_to_reads_its_page_box() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        for i in 1..=5 {
            a.run("text.insert", json!({"text": format!("Page {i}")})).unwrap();
            if i < 5 {
                a.run("insert.pageBreak", json!({})).unwrap();
            }
        }
        a.run("edit.goto", json!({"page": 1})).unwrap();
        let mut go = |to: &str| a.run("edit.goto", goto_params(to)).map(|_| a.session.page_hint + 1);
        assert_eq!(go(""), Ok(2), "the next page");
        assert_eq!(go(" +2 "), Ok(4));
        assert_eq!(go("-1"), Ok(3));
        assert_eq!(go("\u{2212}2"), Ok(1));
        assert_eq!(go("5"), Ok(5));
        for junk in ["abc", "+x", "1.5", "99999999999999999999999"] {
            assert!(go(junk).is_err(), "{junk}");
        }
    }
    use doc4me_doc::Pos;
    use doc4me_engine::Session;

    fn app_with(text: &str) -> WordApp {
        let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
        let _ = app.run("document.setText", json!({"text": text}));
        app
    }

    /// Run the open dialog a few frames, press its OK, and give the app back.
    fn press_ok(app: WordApp, before: impl Fn(&mut egui_kittest::Harness<'_, WordApp>)) -> WordApp {
        use egui_kittest::kittest::Queryable;
        let mut h = egui_kittest::Harness::builder().with_size(vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(4);
        before(&mut h);
        h.run_steps(2);
        h.get_by_label(tl!("OK")).click();
        h.run_steps(4);
        let mut out = app_with("");
        std::mem::swap(h.state_mut(), &mut out);
        out
    }

    #[test]
    fn page_setup_puts_the_gutter_at_the_top() {
        use egui_kittest::kittest::Queryable;
        let mut app = app_with("Bound at the top");
        app.run("ui.dialog", json!({"name": "pageSetup"})).unwrap();
        if let Some(Dialog::PageSetup { form }) = app.dialog.as_mut() {
            form.now.gutter = 36.0;
        }
        let app = press_ok(app, |h| h.get_by_role_and_label(egui::accesskit::Role::RadioButton, tl!("Top")).click());
        assert!(app.dialog.is_none());
        assert!(app.session.doc.settings.gutter_at_top);
        assert_eq!(doc4me_engine::cmd::page::sect(&app.session).gutter.round(), 36.0);
    }

    #[test]
    fn insert_hyperlink_takes_and_shows_a_screentip() {
        let mut app = app_with("");
        app.run("ui.dialog", json!({"name": "link"})).unwrap();
        let Some(Dialog::Link { form }) = app.dialog.as_mut() else { panic!("no Link dialog") };
        (form.url, form.text, form.tip) = ("https://example.org/".into(), "here".into(), "More about it".into());
        let mut app = press_ok(app, |_| {});
        let tip = |app: &WordApp| app.session.doc.body[0].as_para().unwrap().props_of_char(0).link_tooltip().map(str::to_string);
        assert_eq!(tip(&app).as_deref(), Some("More about it"));
        app.run("select.text", json!({"text": "here"})).unwrap();
        app.run("ui.dialog", json!({"name": "link"})).unwrap();
        assert!(
            matches!(&app.dialog, Some(Dialog::Link { form }) if form.tip == "More about it" && form.url == "https://example.org/" && form.editing)
        );
    }

    #[test]
    fn create_source_takes_an_organisation() {
        use egui_kittest::kittest::Queryable;
        let mut app = app_with("");
        let mut form = crate::dialogs_refs::SourceForm::new(false, false);
        form.source.title = "Hearing".into();
        form.source.author = "typed first".into();
        form.source.corporate = "World Health Organization".into();
        app.dialog = Some(Dialog::Refs(Box::new(crate::dialogs_refs::RefsDialog::Source(Box::new(form)))));
        let app = press_ok(app, |h| h.get_by_role_and_label(egui::accesskit::Role::CheckBox, tl!("Institution")).click());
        let s = &app.session.doc.sources[0];
        assert_eq!((s.corporate.as_str(), s.author.as_str()), ("World Health Organization", ""));
    }

    #[test]
    fn page_setup_applies_book_fold_and_gutter() {
        use egui_kittest::kittest::Queryable;
        let mut app = app_with("Booklet text");
        app.run("ui.dialog", json!({"name": "pageSetup"})).unwrap();
        let Some(Dialog::PageSetup { form }) = app.dialog.as_mut() else { panic!("Page Setup did not open") };
        (form.now.mirror, form.now.book_fold, form.now.sheets, form.now.gutter) = (true, true, 2, 18.0);
        let mut h = egui_kittest::Harness::builder().with_size(vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        for _ in 0..4 {
            h.step();
        }
        h.get_by_label(tl!("OK")).click();
        for _ in 0..4 {
            h.step();
        }
        assert!(h.state().dialog.is_none());
        assert!(h.state().session.doc.settings.book_fold && h.state().session.doc.settings.mirror_margins);
        assert_eq!(h.state().session.doc.settings.book_fold_sheets, 2);
        let section = doc4me_engine::cmd::page::sect(&h.state().session);
        assert_eq!((section.page_w.round(), section.page_h.round(), section.gutter.round()), (396.0, 612.0, 18.0));
    }

    #[test]
    fn legacy_html_wordperfect_and_custom_xml_requests_route_to_real_dialogs() {
        let mut doc = doc4me_doc::Document::new();
        doc.settings.html_frameset = Some(doc4me_doc::HtmlFrameset { rows: Some("*,*".into()), ..Default::default() });
        let mut app = WordApp::new(Session::new(doc), crate::Services::default());

        for (request, expected) in [
            ("framesetProperties", "framesetProperties"),
            ("wordPerfectHelp", "wordPerfectHelp"),
            ("wordPerfectHelpOptions", "wordPerfectHelpOptions"),
            ("xmlSchemaLibrary", "xmlSchemaLibrary"),
            ("xmlElementAttributes", "xmlElementAttributes"),
            ("xmlOptions", "xmlOptions"),
        ] {
            let dialog = Dialog::open(request, &mut app).unwrap_or_else(|| panic!("{request} did not open"));
            assert_eq!(dialog.name(), expected);
            assert!(serde_json::to_value(dialog).is_ok(), "{request} can be serialized with the active dialog state");
        }

        app.run("help.show", json!({})).unwrap();
        assert_eq!(app.dialog.as_ref().map(Dialog::name), Some("wordPerfectHelp"));
    }

    /// Ordinary Turkish queries must find dotted-I labels, while canonical English labels and
    /// ASCII command IDs retain their old case-insensitive search in every interface language.
    #[test]
    fn command_search_respects_turkish_i_pairs_and_keeps_canonical_matches() {
        use egui_kittest::kittest::Queryable;
        let mut fonts = false;
        let mut h = egui_kittest::Harness::builder().with_size(vec2(1440.0, 900.0)).build_ui_state(
            move |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                crate::i18n::set_current(crate::i18n::Lang::from_pref(&app.ui.language));
                if fonts {
                    show(app, &ctx);
                } else {
                    crate::theme::install_fonts_for(&ctx, false);
                    fonts = true;
                }
            },
            app_with("Unchanged document"),
        );
        let before = serde_json::to_value(&h.state().session.doc).unwrap();
        for (language, query, expected) in [
            ("tr", "italik", "İtalik   —   Giriş › Yazı Tipi"),
            ("tr", "İTALİK", "İtalik   —   Giriş › Yazı Tipi"),
            ("tr", "içindekiler", "İçindekiler Tablosu   —   Başvurular › İçindekiler Tablosu"),
            // Commands with the words in their names fill the list before the rest of their group.
            ("tr", "YAZI TİPİ", "Yazı Tipi Boyutu   —   Giriş › Yazı Tipi"),
            ("tr", "INSERT", "Tablo   —   Ekle › Tablolar"),
            ("tr", "INSERT.TABLE", "Tablo   —   Ekle › Tablolar"),
            ("tr", "FORMAT.ITALIC", "İtalik   —   Giriş › Yazı Tipi"),
            ("tr", "TABLE OF CONTENTS", "İçindekiler Tablosu   —   Başvurular › İçindekiler Tablosu"),
            ("en", "ITALIC", "Italic   —   Home › Font"),
            ("en", "FORMAT.ITALIC", "Italic   —   Home › Font"),
            ("en", "INSERT.TABLE", "Table   —   Insert › Tables"),
            // The box's own example, and words in any order: the command of that name comes first.
            ("en", "insert table", "Table   —   Insert › Tables"),
            ("en", "contents table", "Table of Contents   —   References › Table of Contents"),
            ("en", "font home italic", "Italic   —   Home › Font"),
            ("tr", "tablo ekle", "Tablo   —   Ekle › Tablolar"),
        ] {
            h.state_mut().ui.language = language.into();
            h.state_mut().dialog = Some(Dialog::Commands { query: query.into() });
            h.run_steps(4);
            assert!(
                // Any match: "Custom Table of Contents" ("Özel İçindekiler Tablosu") contains one.
                h.query_all(egui_kittest::kittest::By::new().role(egui::accesskit::Role::Button).label_contains(expected)).next().is_some(),
                "{language}: {query}\n{:?}",
                h.query_all_by_role(egui::accesskit::Role::Button).collect::<Vec<_>>()
            );
            assert_eq!(crate::i18n::lowercase("Iİıi"), if language == "tr" { "ıiıi" } else { "ii\u{307}ıi" });
        }
        assert_eq!(serde_json::to_value(&h.state().session.doc).unwrap(), before, "search does not change the document");
        crate::i18n::set_current(crate::i18n::Lang::EN);
    }

    #[test]
    fn search_commands_runs_the_chosen_row_and_finds_in_the_document() {
        use egui_kittest::kittest::Queryable;
        let mut a = app_with("one needle two");
        a.dialog = Some(Dialog::Commands { query: String::new() });
        let mut h = egui_kittest::Harness::builder().with_size(vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        h.get_by_label("Suggested");
        // Down and up again: back on the first suggestion, which Enter runs (Table asks for its size).
        for key in [egui::Key::ArrowDown, egui::Key::ArrowUp, egui::Key::Enter] {
            h.key_press(key);
            h.run_steps(2);
        }
        assert!(!matches!(h.state().dialog, Some(Dialog::Commands { .. })), "{:?}", h.state().dialog);
        // Tab goes on to the commands found, the box keeping the keyboard, and Shift+Tab goes back.
        h.state_mut().dialog = Some(Dialog::Commands { query: "word count".into() });
        h.run_steps(4);
        for (mods, chosen) in [(egui::Modifiers::NONE, false), (egui::Modifiers::SHIFT, true)] {
            h.key_press_modifiers(mods, egui::Key::Tab);
            h.run_steps(3);
            let first = h.get_by_label_contains("Word Count   —   Review");
            let selected = egui_kittest::kittest::NodeT::accesskit_node(&first).toggled() == Some(egui::accesskit::Toggled::True);
            assert_eq!(selected, chosen, "{mods:?}");
        }
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        assert!(matches!(h.state().dialog, Some(Dialog::WordCount { .. })), "{:?}", h.state().dialog);
        // Nothing is named "needle": Enter searches the document for it.
        h.state_mut().dialog = Some(Dialog::Commands { query: "needle".into() });
        h.run_steps(4);
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        assert!(h.state().dialog.is_none() && h.state().session.view.nav_pane);
        assert_eq!(h.state_mut().session.find_results().len(), 1);
        // A command that can't run now stays listed, and Enter on it does nothing.
        h.state_mut().dialog = Some(Dialog::Commands { query: "table.merge".into() });
        h.run_steps(4);
        h.key_press(egui::Key::ArrowUp);
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        assert!(matches!(h.state().dialog, Some(Dialog::Commands { .. })));
    }

    /// Open the Paragraph dialog and press OK without changing anything.
    #[test]
    fn font_dialog_sets_the_asian_and_latin_fonts_separately() {
        // #505: the Asian text font box and the Latin text font box each set their own font, and
        // OK leaves the one not changed as it was.
        let mut app = app_with("Hello 你好");
        let _ = app.run("select.all", json!({}));
        let fonts = |app: &WordApp| {
            let c = app.session.doc.para_at(&Pos::body(0, 0)).map(|p| p.props_of_char(0).clone()).unwrap_or_default();
            (c.font, c.font_ea)
        };
        let latin = fonts(&app).0;
        let Some(mut d) = Dialog::open("font", &mut app) else { panic!("no font dialog") };
        let Dialog::Font { asian, font_ea, .. } = &mut d else { panic!() };
        assert!(*asian, "Chinese text in the selection shows the Asian text font box");
        *font_ea = "SimSun".into();
        apply_font(&mut app, &d);
        assert_eq!(fonts(&app), (latin, Some("SimSun".into())));
        let Some(mut d) = Dialog::open("font", &mut app) else { panic!() };
        let Dialog::Font { font, font_ea, .. } = &mut d else { panic!() };
        assert_eq!(font_ea, "SimSun");
        *font = "Georgia".into();
        apply_font(&mut app, &d);
        assert_eq!(fonts(&app), (Some("Georgia".into()), Some("SimSun".into())));
        // One undo step each.
        let _ = app.run("edit.undo", json!({}));
        assert_eq!(fonts(&app).1.as_deref(), Some("SimSun"));
        assert_ne!(fonts(&app).0.as_deref(), Some("Georgia"));
    }

    /// Switching the Paragraph dialog's tabs re-centred it, so the tab strip jumped up and down
    /// by half the height difference (#507): the top edge now stays put and only the bottom moves.
    #[test]
    fn switching_paragraph_tabs_keeps_the_top_edge() {
        use egui_kittest::kittest::Queryable;
        let mut app = app_with("Some text");
        app.dialog = Dialog::open("paragraph", &mut app);
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        let mut tops = vec![];
        let mut oks = vec![];
        for page in [0u8, 1, 2, 0] {
            if let Some(Dialog::Paragraph { form }) = &mut h.state_mut().dialog {
                form.tab = page;
            }
            for _ in 0..4 {
                h.step();
            }
            tops.push(h.get_by_label("Indents and Spacing").rect().top());
            oks.push(h.get_by_role_and_label(egui::accesskit::Role::Button, "OK").rect().top());
        }
        assert!((oks[0] - oks[1]).abs() > 10.0, "the tabs differ in height: {oks:?}");
        for t in &tops {
            assert!((t - tops[0]).abs() <= 0.5, "the tab strip stays put: {tops:?}");
        }
    }

    /// #3663: "NaN" in the Font dialog's Size box parses as a float; the preview draws at 12 pt
    /// instead of a NaN size, which tripped epaint's glyph assertion and closed the app.
    #[test]
    fn font_dialog_preview_ignores_a_size_that_is_not_a_number() {
        for (typed, pt) in [("NaN", 12.0), ("nan", 12.0), ("inf", 12.0), ("-infinity", 12.0), ("10.5", 10.5), ("200", 72.0), ("", 12.0)] {
            assert_eq!(preview_size(typed), pt, "{typed:?}");
        }
        let mut app = app_with("Example");
        let _ = app.run("select.all", json!({}));
        app.dialog = Dialog::open("font", &mut app);
        let Some(Dialog::Font { size, .. }) = &mut app.dialog else { panic!("no font dialog") };
        *size = "NaN".into();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        for _ in 0..4 {
            h.step();
        }
        assert!(matches!(&h.state().dialog, Some(Dialog::Font { size, .. }) if size == "NaN"), "the dialog stays open");
    }

    #[test]
    fn font_dialog_ok_keeps_what_the_user_left_alone() {
        // Issue #466: OK sent every field, clearing small caps, spacing and double underline
        // when only the size changed.
        let mut app = app_with("Example");
        let _ = app.run("select.all", json!({}));
        let _ = app.run("format.set", json!({"props": {"smallCaps": true, "caps": true, "hidden": true, "spacing": 2, "underline": "double"}}));
        let Some(mut d) = Dialog::open("font", &mut app) else { panic!("no font dialog") };
        if let Dialog::Font { size, small_caps, spacing, .. } = &mut d {
            assert!(*small_caps, "the dialog shows small caps");
            assert_eq!(*spacing, Some(2.0));
            *size = "14".into();
        }
        apply_font(&mut app, &d);
        let c = app.session.doc.para_at(&doc4me_doc::Pos::body(0, 0)).map(|p| p.props_of_char(0).clone()).unwrap_or_default();
        assert_eq!(c.size, Some(14.0));
        assert_eq!((c.small_caps, c.caps, c.hidden, c.spacing), (Some(true), Some(true), Some(true), Some(2.0)));
        assert_eq!(c.underline, Some(doc4me_doc::props::Underline::Double));
        // A field the user does change still applies.
        let Some(mut d) = Dialog::open("font", &mut app) else { panic!("no font dialog") };
        if let Dialog::Font { small_caps, .. } = &mut d {
            *small_caps = false;
        }
        apply_font(&mut app, &d);
        let c = app.session.doc.para_at(&doc4me_doc::Pos::body(0, 0)).map(|p| p.props_of_char(0).clone()).unwrap_or_default();
        assert_eq!((c.small_caps, c.caps, c.size), (Some(false), Some(true), Some(14.0)));
    }

    #[test]
    fn font_dialog_sets_kerning_and_ligatures_only_when_changed() {
        let mut app = app_with("Example");
        let _ = app.run("select.all", json!({}));
        let Some(mut d) = Dialog::open("font", &mut app) else { panic!("no font dialog") };
        if let Dialog::Font { kern, ligatures, size, .. } = &mut d {
            assert_eq!((*kern, ligatures.as_str()), (Some(0.0), "none"), "Word's defaults: no kerning, no ligatures");
            *size = "14".into();
        }
        apply_font(&mut app, &d);
        let c = app.session.doc.para_at(&doc4me_doc::Pos::body(0, 0)).map(|p| p.props_of_char(0).clone()).unwrap_or_default();
        assert_eq!((c.kern, c.ligatures.clone()), (None, None), "untouched boxes write nothing");
        let Some(mut d) = Dialog::open("font", &mut app) else { panic!("no font dialog") };
        if let Dialog::Font { kern, ligatures, .. } = &mut d {
            *kern = Some(12.0);
            *ligatures = "standardContextual".into();
        }
        apply_font(&mut app, &d);
        let c = app.session.doc.para_at(&doc4me_doc::Pos::body(0, 0)).map(|p| p.props_of_char(0).clone()).unwrap_or_default();
        assert_eq!((c.kern, c.ligatures.as_deref()), (Some(12.0), Some("standardContextual")));
        // The Font dialog opens on its Font page; kerning and ligatures sit on Advanced.
        let Some(Dialog::Font { tab, .. }) = Dialog::open("font", &mut app) else { panic!("no font dialog") };
        assert_eq!(tab, 0);
        // Reopening shows what was set.
        let Some(Dialog::Font { kern, ligatures, .. }) = Dialog::open("font", &mut app) else { panic!("no font dialog") };
        assert_eq!((kern, ligatures.as_str()), (Some(12.0), "standardContextual"));
    }

    /// Showing the Advanced page left its values alone: egui clamps a box's existing value into its
    /// range, so "off" (0, below the 0.5 pt minimum) turned kerning on and 25 pt spacing became 20,
    /// and OK then wrote them to text that never had them.
    #[test]
    fn showing_the_font_advanced_page_changes_nothing() {
        let mut app = app_with("Example");
        let _ = app.run("select.all", json!({}));
        let _ = app.run("format.set", json!({"props": {"spacing": 25}}));
        let Some(mut d) = Dialog::open("font", &mut app) else { panic!("no font dialog") };
        let opened = font_props(&d);
        if let Dialog::Font { tab, .. } = &mut d {
            *tab = 1;
        }
        let ctx = egui::Context::default();
        for _ in 0..2 {
            ctx.run_ui(Default::default(), |ui| {
                body(&mut app, ui, &mut d);
            })
            .drop_without_applying_deltas();
        }
        assert_eq!(font_props(&d), opened);
        assert_eq!((&opened["kern"], &opened["spacing"]), (&json!(0.0), &json!(25.0)));
    }

    /// Word's Spacing box: Normal, Expanded or Condensed by up to 1584 pt. Showing it keeps any
    /// value, and OK writes the signed spacing.
    #[test]
    fn font_spacing_is_normal_expanded_or_condensed_up_to_1584_pt() {
        assert_eq!([spacing_kind(0.0), spacing_kind(2.5), spacing_kind(-1584.0), spacing_kind(-0.0)], [0, 1, 2, 0]);
        assert_eq!([spacing_value(0, 7.0), spacing_value(1, 1584.0), spacing_value(2, 1584.0)], [0.0, 1584.0, -1584.0]);
        // The arrows step a tenth of a point and stop at both ends of the range (and a junk amount starts over).
        assert_eq!([step_spacing_by(1.0, true), step_spacing_by(1.0, false), step_spacing_by(0.05, false)], [1.1, 0.9, 0.0]);
        assert_eq!([step_spacing_by(1584.0, true), step_spacing_by(1583.95, true), step_spacing_by(f32::NAN, true)], [1584.0, 1584.0, 0.1]);
        // Ten clicks from zero land on 1 pt exactly, not 0.99… or 1.00…01.
        assert_eq!((0..10).fold(0.0, |by, _| step_spacing_by(by, true)), 1.0);
        let mut app = app_with("Example");
        let _ = app.run("select.all", json!({}));
        for shown in [-1584.0, 1584.0, -2000.0, 0.0] {
            let Some(mut d) = Dialog::open("font", &mut app) else { panic!("no font dialog") };
            if let Dialog::Font { tab, spacing, .. } = &mut d {
                *tab = 1;
                *spacing = Some(shown);
            }
            let ctx = egui::Context::default();
            for _ in 0..2 {
                ctx.run_ui(Default::default(), |ui| {
                    body(&mut app, ui, &mut d);
                })
                .drop_without_applying_deltas();
            }
            let Dialog::Font { spacing, .. } = &d else { panic!("not the font dialog") };
            assert_eq!(*spacing, Some(shown), "showing the page keeps {shown} pt");
        }
        let Some(mut d) = Dialog::open("font", &mut app) else { panic!("no font dialog") };
        if let Dialog::Font { spacing, .. } = &mut d {
            *spacing = Some(spacing_value(2, 1584.0));
        }
        apply_font(&mut app, &d);
        let c = app.session.doc.para_at(&Pos::body(0, 0)).map(|p| p.props_of_char(0).clone()).unwrap_or_default();
        assert_eq!(c.spacing, Some(-1584.0));
        let _ = app.run("format.spacing", json!({"points": 1584}));
        let c = app.session.doc.para_at(&Pos::body(0, 0)).map(|p| p.props_of_char(0).clone()).unwrap_or_default();
        assert_eq!(c.spacing, Some(1584.0), "format.spacing takes Word's whole range");
    }

    /// A dialog was pinned by its anchor, so dragging its title bar did nothing (#732).
    #[test]
    fn dragging_a_dialog_title_bar_moves_it() {
        let mut app = app_with("Some text");
        app.dialog = Dialog::open("paragraph", &mut app);
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        for _ in 0..4 {
            h.step();
        }
        let id = egui::Id::unique(("dialog", "Paragraph"));
        let before = h.ctx.memory(|m| m.area_rect(id)).expect("dialog is open");
        let screen = h.ctx.content_rect();
        assert!((before.center().x - screen.center().x).abs() <= 1.0, "opens centred: {before:?} in {screen:?}");
        let grab = egui::pos2(before.center().x, before.top() + 10.0);
        let drop = grab + vec2(-200.0, 120.0);
        let button =
            |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        h.event(egui::Event::PointerMoved(grab));
        h.step();
        h.event(button(grab, true));
        h.step();
        h.event(egui::Event::PointerMoved(drop));
        h.step();
        h.event(button(drop, false));
        for _ in 0..4 {
            h.step();
        }
        let after = h.ctx.memory(|m| m.area_rect(id)).expect("dialog is still open");
        assert!((after.min.x - (before.min.x - 200.0)).abs() <= 1.0, "moved left: {before:?} -> {after:?}");
        assert!((after.min.y - (before.min.y + 120.0)).abs() <= 1.0, "moved down: {before:?} -> {after:?}");
    }

    /// Modify Style › Format › Font…: the Font dialog draws on the scratch document while the page
    /// keeps the document, and its OK comes back to Modify Style showing what it set.
    #[test]
    fn modify_style_format_font_comes_back_to_modify_style() {
        use egui_kittest::kittest::Queryable;
        let mut app = app_with("Kilns");
        let doc = app.session.doc.clone();
        let md = Dialog::modify_style(&app, "Heading1").unwrap();
        crate::style_format::open(&mut app, "font", md);
        let Some(Dialog::Font { bold, .. }) = &mut app.dialog else { panic!("{:?}", app.dialog) };
        let want = !*bold;
        *bold = want;
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        for _ in 0..4 {
            h.step();
        }
        assert_eq!(h.state().session.doc, doc, "the page keeps the document");
        assert!(h.state().style_scratch.is_some());
        h.get_by_label(tl!("OK")).click();
        for _ in 0..4 {
            h.step();
        }
        let Some(Dialog::ModifyStyle { bold, extra_chr, .. }) = &h.state().dialog else { panic!("{:?}", h.state().dialog) };
        assert_eq!((*bold, extra_chr.get("bold")), (want, Some(&json!(want))));
        assert!(h.state().style_scratch.is_none());
        assert_eq!(h.state().session.doc, doc, "nothing changes before Modify Style's OK");
    }
}

#[cfg(test)]
#[path = "window_tests/insert_date_time.rs"]
mod window_insert_date_time;
