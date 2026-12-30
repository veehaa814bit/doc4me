//! Insert › Text › Stamp (ตรายาง): the blue boxes Thai government
//! offices stamp on official documents (receive stamp เลขรับ/วันที่/เวลา, ร่าง/พิมพ์/ทาน, routing
//! and assignment check boxes…), as ordinary floating text boxes in front of the text: the text
//! stays editable, the check boxes are check box content controls that tick with a click, and Word
//! opens them as text boxes. Our own layouts, written from the everyday forms of
//! ระเบียบสำนักนายกรัฐมนตรีว่าด้วยงานสารบรรณ; nothing copied from any product.
//!
//! The unit name (`{unit}`) comes from `stamp.options` (saved) or the
//! command's `unit`; without one the stamp shows "(ชื่อหน่วยงาน)" to type over.

use doc4me_doc::control::{ContentControl, ControlKind};
use doc4me_doc::para::{Anchor, Float, FloatAlign, InlineObject, ShapeKind, Wrap};
use doc4me_doc::props::{Align, CharProps, LineSpacing, ParaProps, Rgb, TabAlign, TabLeader, TabStop, TextColor};
use doc4me_doc::{Paragraph, PartKind, StoryRef, TextBody, para_block};
use serde_json::{Value, json};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// Stamp-pad blue.
pub const INK: Rgb = Rgb(0x1D, 0x2F, 0x8F);
/// The font stamps are written in (the font of Thai official documents).
pub const FONT: &str = "TH Sarabun New";
/// Shown where the unit name goes when none is set.
pub const NO_UNIT: &str = "(ชื่อหน่วยงาน)";
/// Longest unit name kept (characters).
pub const MAX_UNIT_CHARS: usize = 120;
/// A text box's left and right margins together (Word's 0.1" each), points.
const INSET_LR: f32 = 14.4;
/// A text box's top and bottom margins together (Word's 0.05" each), points.
const INSET_TB: f32 = 7.2;

/// Where a stamp lands on the page when inserted (the user drags it from there).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    /// Top right of the text area: the receive stamp's place on a received letter.
    TopRight,
    BottomRight,
    /// Bottom left: ร่าง/พิมพ์/ทาน on the office copy.
    BottomLeft,
}

/// The places a stamp can be put, by name (the Stamp pane's "Place at", `insert.stamp`'s `place`).
pub const PLACES: [(&str, Corner); 3] = [("topRight", Corner::TopRight), ("bottomRight", Corner::BottomRight), ("bottomLeft", Corner::BottomLeft)];

/// The stamp-pad inks, by name: blue (the usual), red, black.
pub const INKS: [(&str, Rgb); 3] = [("blue", INK), ("red", Rgb(0xC6, 0x28, 0x28)), ("black", Rgb(0x1A, 0x1A, 0x1A))];

/// The place named `name`, if it is one.
pub fn place_named(name: &str) -> Option<Corner> {
    PLACES.iter().find(|(n, _)| n.eq_ignore_ascii_case(name.trim())).map(|(_, c)| *c)
}

/// The ink named `name`, if it is one.
pub fn ink_named(name: &str) -> Option<Rgb> {
    INKS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name.trim())).map(|(_, c)| *c)
}

/// The ink the built-in stamps are written in: File › Options' (the Stamp pane's), else blue.
pub fn ink_of(s: &Session) -> Rgb {
    s.prefs.stamp_ink.as_deref().and_then(ink_named).unwrap_or(INK)
}

/// One line of a stamp. In `text`: `[]` is a check box, `{unit}` the unit name, `~` dots up to the
/// right edge (a dot-leader tab) and `|` a tab to the middle of the box.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub text: &'static str,
    pub align: Align,
    pub bold: bool,
    /// Left indent, points.
    pub indent: f32,
}

const fn l(text: &'static str) -> Line {
    Line { text, align: Align::Left, bold: false, indent: 0.0 }
}
const fn c(text: &'static str) -> Line {
    Line { text, align: Align::Center, bold: false, indent: 0.0 }
}
const fn r(text: &'static str) -> Line {
    Line { text, align: Align::Right, bold: false, indent: 0.0 }
}
const fn head(text: &'static str) -> Line {
    Line { text, align: Align::Center, bold: true, indent: 0.0 }
}
const fn ind(text: &'static str, indent: f32) -> Line {
    Line { text, align: Align::Left, bold: false, indent }
}

/// A built-in stamp.
#[derive(Clone, Copy, Debug)]
pub struct Stamp {
    pub id: &'static str,
    /// English name (the interface translates it).
    pub name: &'static str,
    pub category: &'static str,
    /// Width, points.
    pub width: f32,
    /// Text size, points.
    pub size: f32,
    /// A border round the box.
    pub border: bool,
    /// Where `|` tabs to, as a share of the width inside the box.
    pub mid: f32,
    pub corner: Corner,
    pub lines: &'static [Line],
}

/// The stamp categories, in gallery order (English; the interface translates them).
pub const CATEGORIES: [&str; 4] = ["Receive", "Draft and Check", "Assignment", "Route and Sign"];

const CM: f32 = 28.346_457;

/// The built-in stamps, in gallery order.
pub const STAMPS: &[Stamp] = &[
    Stamp {
        id: "receive",
        name: "Receive Stamp",
        category: "Receive",
        width: 5.0 * CM,
        size: 16.0,
        border: true,
        mid: 0.5,
        corner: Corner::TopRight,
        lines: &[head("{unit}"), l("เลขรับ~"), l("วันที่~"), l("เวลา~")],
    },
    Stamp {
        id: "receiveRoute",
        name: "Receive Stamp with Sections",
        category: "Receive",
        width: 6.0 * CM,
        size: 16.0,
        border: true,
        mid: 0.5,
        corner: Corner::TopRight,
        lines: &[head("{unit}"), l("เลขที่รับ~"), l("วันที่~"), l("[] บริหารทั่วไป|[] บริหารบุคคล"), l("[] วิชาการ|[] งบประมาณ")],
    },
    Stamp {
        id: "draft",
        name: "Draft, Type, Proofread",
        category: "Draft and Check",
        width: 4.5 * CM,
        size: 16.0,
        border: false,
        mid: 0.5,
        corner: Corner::BottomLeft,
        lines: &[l("ร่าง~"), l("พิมพ์~"), l("ทาน~")],
    },
    Stamp {
        id: "draftRight",
        name: "Draft, Type, Proofread (Right)",
        category: "Draft and Check",
        width: 4.5 * CM,
        size: 16.0,
        border: false,
        mid: 0.5,
        corner: Corner::BottomLeft,
        lines: &[r("...............................ร่าง"), r("...........................พิมพ์"), r("...............................ทาน")],
    },
    Stamp {
        id: "draftCenter",
        name: "Draft, Type, Proofread (Centred)",
        category: "Draft and Check",
        width: 4.5 * CM,
        size: 16.0,
        border: false,
        mid: 0.5,
        corner: Corner::BottomLeft,
        lines: &[c("..............ร่าง.............."), c("............พิมพ์............"), c("..............ทาน..............")],
    },
    Stamp {
        id: "typeCheck",
        name: "Type, Proofread, Check",
        category: "Draft and Check",
        width: 4.5 * CM,
        size: 16.0,
        border: false,
        mid: 0.5,
        corner: Corner::BottomLeft,
        lines: &[l("พิมพ์~"), l("ทาน~"), l("ตรวจ~")],
    },
    Stamp {
        id: "assign",
        name: "Assign for Action",
        category: "Assignment",
        width: 7.8 * CM,
        size: 15.0,
        border: true,
        mid: 0.6,
        corner: Corner::BottomRight,
        lines: &[l("- มอบพิจารณาดำเนินการ"), l("[] รองผู้อำนวยการสถานศึกษา"), l("[] งานวิชาการ|[] งานบุคคล"), l("[] งานแผนและงบประมาณ|[] งานทั่วไป")],
    },
    Stamp {
        id: "toDirector",
        name: "Note to the Director",
        category: "Route and Sign",
        width: 8.0 * CM,
        size: 15.0,
        border: false,
        mid: 0.5,
        corner: Corner::BottomRight,
        lines: &[
            l("เรียน ผู้อำนวยการ{unit}"),
            ind("- เพื่อโปรดทราบ", 10.0),
            ind("- เห็นควรมอบ [] กลุ่มบริหารงานวิชาการ", 10.0),
            ind("[] กลุ่มบริหารงานบุคคล", 74.0),
            ind("[] กลุ่มบริหารงานทั่วไป", 74.0),
            ind("[] กลุ่มบริหารงานงบประมาณ", 74.0),
            ind("[] อื่น ๆ~", 74.0),
            c(""),
            c("(ลงชื่อ)......................................"),
            c("(......................................)"),
            c("ตำแหน่ง......................................"),
            c("........../........../.........."),
        ],
    },
    Stamp {
        id: "order",
        name: "Director's Order",
        category: "Route and Sign",
        width: 8.0 * CM,
        size: 15.0,
        border: false,
        mid: 0.5,
        corner: Corner::BottomRight,
        lines: &[
            l("[] ทราบ"),
            l("[] แจ้งคณะครูและบุคลากรทางการศึกษา"),
            l("[] ดำเนินการ"),
            l("มอบ~"),
            l("~"),
            c(""),
            c("(ลงชื่อ)......................................"),
            c("(......................................)"),
            c("........../........../.........."),
        ],
    },
    Stamp {
        id: "trueCopy",
        name: "Certified True Copy",
        category: "Route and Sign",
        width: 6.5 * CM,
        size: 16.0,
        border: true,
        mid: 0.5,
        corner: Corner::BottomRight,
        lines: &[
            head("สำเนาถูกต้อง"),
            c(""),
            c("(ลงชื่อ)................................"),
            c("(................................)"),
            c("ตำแหน่ง................................"),
        ],
    },
];

fn in_text_box(s: &Session) -> Option<&'static str> {
    caret_in_text_box(s).then_some("text boxes can't go inside a text box")
}

/// Whether the caret is in a text box's text.
pub fn caret_in_text_box(s: &Session) -> bool {
    matches!(s.sel.focus.story, StoryRef::Part(id) if s.doc.parts.get(&id).is_some_and(|p| p.kind == PartKind::TextBox))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("insert.stamp", "Stamp", "Insert › Text", insert)
            .params(r#"{"id"?: string (a built-in stamp), "mine"?: name (one of your own), "unit"?: string (the unit name; default: stamp.options' unit), "place"?: "topRight|bottomRight|bottomLeft" (default: the Stamp pane's, else the stamp's own), "ink"?: "blue|red|black" (default: the Stamp pane's, else blue)} — with neither, lists the stamps"#)
            .when(in_text_box),
        CommandSpec::new("stamp.options", "Stamp Options", "Insert › Text › Stamp", options)
            .params(r#"{"unit"?: string (the unit name on the built-in stamps), "place"?: "topRight|bottomRight|bottomLeft|auto", "ink"?: "blue|red|black|auto"} — kept with the settings; without any, the current ones"#)
            .pure(),
        CommandSpec::new("stamp.save", "Save Selection as Stamp", "Insert › Text › Stamp", save)
            .params(r#"{"name": string, "category"?: string} — the selected text box, shape, picture or group (or the text box the caret is in), or the selected text; a stamp of that name is replaced"#)
            .when(|s| if stamp_source(s).is_none() { Some("select a text box, shape or picture first") } else { None }),
        CommandSpec::new("stamp.rename", "Rename Stamp", "Insert › Text › Stamp", rename).params(r#"{"name": string, "to": string}"#),
        CommandSpec::new("stamp.delete", "Delete Stamp", "Insert › Text › Stamp", delete).params(r#"{"name": string}"#),
        CommandSpec::new("stamp.export", "Export My Stamps", "Insert › Text › Stamp", export)
            .params(r#"{"names"?: [string] (default: all), "path"?: string (write the file there)} → {"file": text of a .doc4mestamp file, "count"}, or {"path", "count"}"#)
            .pure(),
        CommandSpec::new("stamp.import", "Import Stamps", "Insert › Text › Stamp", import)
            .params(r#"{"data": text of a .doc4mestamp file} | {"path": string} — added to your stamps; a name you already have gets a number"#),
    ]
}

// ---------------------------------------------------------------------------------------------
// The person's own stamps

/// The category the person's own stamps go in unless they name one.
pub const MY_CATEGORY: &str = "My Stamps";
/// Most stamps kept.
pub const MAX_USER_STAMPS: usize = 200;
/// Largest stamp kept (its saved form, pictures included), bytes.
pub const MAX_STAMP_BYTES: usize = 512 * 1024;
/// Largest stamp name, characters.
pub const MAX_NAME_CHARS: usize = 80;
/// Preview lines kept per stamp, and their length.
const PREVIEW_LINES: usize = 14;
const PREVIEW_CHARS: usize = 60;
/// The extension of an exported stamps file.
pub const FILE_EXT: &str = "doc4mestamp";
/// Largest stamps file read, bytes.
const MAX_FILE_BYTES: u64 = 32 << 20;

/// A stamp the person saved: its name, category, what it holds (as
/// [`keep_payload`] keeps it) and enough to draw it in the gallery.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UserStamp {
    pub name: String,
    pub category: String,
    pub data: String,
    /// The text of its first text box, line by line (a check box as `[]`), for the gallery.
    pub lines: Vec<String>,
    /// Its box has an outline.
    pub border: bool,
    /// Its text colour, RRGGBB.
    pub ink: Option<String>,
    /// Width ÷ height of the saved object (0: unknown).
    pub aspect: f32,
}

/// A saved stamp list, dropping what can't be read or is too large.
pub fn lenient_stamps<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<UserStamp>, D::Error> {
    let v = <Value as serde::Deserialize>::deserialize(d)?;
    Ok(clean_stamps(&v))
}

fn clean_stamps(v: &Value) -> Vec<UserStamp> {
    let Some(items) = v.as_array() else { return Vec::new() };
    items
        .iter()
        .filter_map(|x| serde_json::from_value::<UserStamp>(x.clone()).ok())
        .filter_map(|mut st| {
            st.name = clean_name(&st.name)?;
            st.category = clean_name(&st.category).unwrap_or_else(|| MY_CATEGORY.into());
            st.lines.truncate(PREVIEW_LINES);
            for l in &mut st.lines {
                *l = l.chars().take(PREVIEW_CHARS).collect();
            }
            st.aspect = if st.aspect.is_finite() { st.aspect.clamp(0.0, 20.0) } else { 0.0 };
            (st.data.len() <= MAX_STAMP_BYTES && is_kept(&st.data)).then_some(st)
        })
        .take(MAX_USER_STAMPS)
        .collect()
}

/// A name as kept: trimmed, one line, at most [`MAX_NAME_CHARS`]; None when empty.
pub fn clean_name(n: &str) -> Option<String> {
    let t: String = n.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect();
    let t = t.trim().to_string();
    (!t.is_empty()).then_some(t)
}

/// What Save Selection as Stamp keeps: the selected drawing, the text box the caret is in, or
/// the selected text. Its start and end.
fn stamp_source(s: &Session) -> Option<(doc4me_doc::Pos, doc4me_doc::Pos)> {
    let w = doc4me_doc::para::OBJ.len_utf8();
    if let Some((at, _)) = super::objects::object_selection(s) {
        let end = doc4me_doc::Pos { off: at.off + w, ..at.clone() };
        return Some((at, end));
    }
    if let Some((at, _)) = super::objects::text_box_target(s) {
        let end = doc4me_doc::Pos { off: at.off + w, ..at.clone() };
        return Some((at, end));
    }
    let (a, b) = s.sel.ordered();
    (a != b).then_some((a, b))
}

/// The gallery's picture of fragment `f`: its first text box's lines, outline, ink and shape.
fn preview(f: &doc4me_doc::edit::Fragment) -> (Vec<String>, bool, Option<String>, f32) {
    let mut shape = None;
    for b in &f.blocks {
        if let Some(p) = b.as_para() {
            for o in &p.objects {
                if let InlineObject::Shape { story: Some(id), stroke, w, h, .. } = o
                    && shape.is_none()
                {
                    shape = Some((*id, stroke.is_some(), if *h > 0.0 { *w / *h } else { 0.0 }));
                }
            }
        }
    }
    let lines_of = |blocks: &doc4me_doc::Blocks| -> (Vec<String>, Option<String>) {
        let mut lines = Vec::new();
        let mut ink = None;
        for b in blocks.iter() {
            let Some(p) = b.as_para() else { continue };
            let mut line = String::new();
            for ch in p.text.chars() {
                match ch {
                    '\u{2610}' | '\u{2612}' => line.push_str("[]"),
                    '\t' => line.push_str("  "),
                    c if c == doc4me_doc::para::OBJ || c.is_control() => {}
                    c => line.push(c),
                }
            }
            if ink.is_none() {
                ink = p.runs.iter().find_map(|r| match r.props.color {
                    Some(TextColor::Rgb(c)) => Some(c.hex()),
                    _ => None,
                });
            }
            lines.push(line.chars().take(PREVIEW_CHARS).collect());
            if lines.len() >= PREVIEW_LINES {
                break;
            }
        }
        (lines, ink)
    };
    match shape.and_then(|(id, border, aspect)| f.parts.get(&id).map(|p| (p, border, aspect))) {
        Some((part, border, aspect)) => {
            let (lines, ink) = lines_of(&part.blocks);
            (lines, border, ink, aspect)
        }
        None => {
            let blocks: doc4me_doc::Blocks = f.blocks.iter().cloned().map(std::sync::Arc::new).collect();
            let (lines, ink) = lines_of(&blocks);
            (lines, false, ink, 0.0)
        }
    }
}

/// Keep `frag` (from this document) as stamp `name`.
fn keep(frag: &doc4me_doc::edit::Fragment, name: String, category: String) -> Result<UserStamp, CmdError> {
    let data = keep_payload(frag).ok_or_else(|| CmdError::Failed("this is too large to keep as a stamp".into()))?;
    if data.len() > MAX_STAMP_BYTES {
        return Err(CmdError::Failed(format!("a stamp can be at most {} KB (pictures included)", MAX_STAMP_BYTES / 1024)));
    }
    let (lines, border, ink, aspect) = preview(frag);
    Ok(UserStamp { name, category, data, lines, border, ink, aspect })
}

fn put(s: &mut Session, st: UserStamp) -> Result<(), CmdError> {
    if let Some(old) = s.prefs.user_stamps.iter_mut().find(|x| x.name == st.name) {
        *old = st;
        return Ok(());
    }
    if s.prefs.user_stamps.len() >= MAX_USER_STAMPS {
        return Err(CmdError::Failed(format!("you can keep up to {MAX_USER_STAMPS} stamps: delete some first")));
    }
    s.prefs.user_stamps.push(st);
    Ok(())
}

fn mine(s: &Session) -> Value {
    json!(s.prefs.user_stamps.iter().map(|x| json!({"name": x.name, "category": x.category})).collect::<Vec<_>>())
}

fn save(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::str(v, "name").and_then(clean_name).ok_or_else(|| CmdError::Params("`name`: the stamp's name".into()))?;
    let category = p::str(v, "category").and_then(clean_name).unwrap_or_else(|| MY_CATEGORY.into());
    let (a, b) = stamp_source(s).ok_or_else(|| CmdError::Disabled("select a text box, shape or picture first".into()))?;
    // Of selected cells, those cells as a table. (An object's own ends are not the selection's.)
    let frag = match super::table::copy_selection(s)?.filter(|_| s.sel.ordered() == (a.clone(), b.clone())) {
        Some(cells) => cells,
        None => s.doc.copy_range(&a, &b),
    };
    let st = keep(&frag, name.clone(), category)?;
    put(s, st)?;
    Ok(json!({"saved": name, "mine": mine(s)}))
}

fn rename(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::str(v, "name").unwrap_or("");
    let to = p::str(v, "to").and_then(clean_name).ok_or_else(|| CmdError::Params("`to`: the new name".into()))?;
    if to != name && s.prefs.user_stamps.iter().any(|x| x.name == to) {
        return Err(CmdError::Params(format!("you already have a stamp named `{to}`")));
    }
    let st = s.prefs.user_stamps.iter_mut().find(|x| x.name == name).ok_or_else(|| CmdError::Params(format!("no stamp `{name}`")))?;
    st.name = to;
    Ok(json!({"mine": mine(s)}))
}

fn delete(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::str(v, "name").unwrap_or("");
    let before = s.prefs.user_stamps.len();
    s.prefs.user_stamps.retain(|x| x.name != name);
    if s.prefs.user_stamps.len() == before {
        return Err(CmdError::Params(format!("no stamp `{name}`")));
    }
    Ok(json!({"mine": mine(s)}))
}

/// The text of a stamps file holding `stamps`.
pub fn file_text(stamps: &[UserStamp]) -> String {
    serde_json::to_string_pretty(&json!({"Doc4Me": "stamps", "version": 1, "stamps": stamps})).unwrap_or_default()
}

fn export(s: &mut Session, v: &Value) -> CmdResult {
    let names: Option<Vec<String>> =
        v.get("names").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect());
    let picked: Vec<UserStamp> = s.prefs.user_stamps.iter().filter(|x| names.as_ref().is_none_or(|n| n.contains(&x.name))).cloned().collect();
    if picked.is_empty() {
        return Err(CmdError::Failed("there are no stamps of yours to export".into()));
    }
    let text = file_text(&picked);
    if let Some(path) = p::str(v, "path").filter(|x| !x.trim().is_empty()) {
        // Always a stamps file, so a mistyped path never replaces a document.
        let named = std::path::Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case(FILE_EXT));
        let path = if named { path.to_string() } else { format!("{path}.{FILE_EXT}") };
        crate::io::write_file(&path, text.as_bytes()).map_err(CmdError::Failed)?;
        return Ok(json!({"path": path, "count": picked.len()}));
    }
    Ok(json!({"file": text, "count": picked.len()}))
}

fn import(s: &mut Session, v: &Value) -> CmdResult {
    let text = match (p::str(v, "data"), p::str(v, "path")) {
        (Some(d), _) => d.to_string(),
        (None, Some(path)) => {
            let bytes = crate::io::read_file(path).map_err(CmdError::Failed)?;
            if bytes.len() as u64 > MAX_FILE_BYTES {
                return Err(CmdError::Failed(format!("the stamps file is larger than {} MB", MAX_FILE_BYTES >> 20)));
            }
            String::from_utf8_lossy(&bytes).into_owned()
        }
        _ => return Err(CmdError::Params("`data` (the file's text) or `path`".into())),
    };
    let file: Value = serde_json::from_str(&text).map_err(|_| CmdError::Failed("this isn't a Doc4Me stamps file".into()))?;
    if file.get("Doc4Me").and_then(Value::as_str) != Some("stamps") {
        return Err(CmdError::Failed("this isn't a Doc4Me stamps file".into()));
    }
    let stamps = clean_stamps(file.get("stamps").unwrap_or(&Value::Null));
    let mut added = Vec::new();
    for mut st in stamps {
        // The same stamp again is skipped; another one with a name already used gets a number.
        if s.prefs.user_stamps.iter().any(|x| x.name == st.name && x.data == st.data) {
            continue;
        }
        let base = st.name.clone();
        let mut n = 2;
        while s.prefs.user_stamps.iter().any(|x| x.name == st.name) {
            st.name = format!("{base} ({n})");
            n += 1;
        }
        if s.prefs.user_stamps.len() >= MAX_USER_STAMPS {
            break;
        }
        added.push(st.name.clone());
        s.prefs.user_stamps.push(st);
    }
    Ok(json!({"added": added, "mine": mine(s)}))
}

/// Put in the person's stamp `name` where the caret is, on top of the other floating objects.
fn insert_mine(s: &mut Session, name: &str) -> CmdResult {
    let data =
        s.prefs.user_stamps.iter().find(|x| x.name == name).map(|x| x.data.clone()).ok_or_else(|| CmdError::Params(format!("no stamp `{name}`")))?;
    let frag = kept_fragment(&data).ok_or_else(|| CmdError::Failed(format!("stamp `{name}` can't be read")))?;
    let at = insert_point(s)?;
    s.sel = Selection::caret(at);
    super::paste::insert_spaced(s, frag, false)?;
    // A stamp that is one drawing is left selected, ready to drag into place.
    let end = s.sel.focus.clone();
    if let Some(off) = end.off.checked_sub(doc4me_doc::para::OBJ.len_utf8())
        && s.doc.para_at(&end).and_then(|p| p.object_at(off)).is_some_and(InlineObject::is_drawing)
    {
        s.sel = Selection { anchor: doc4me_doc::Pos { off, ..end.clone() }, focus: end };
        to_front(s);
    }
    sel_result(s)
}

/// The built-in stamp `id`.
pub fn stamp(id: &str) -> Option<&'static Stamp> {
    STAMPS.iter().find(|s| s.id == id)
}

/// A unit name as kept: trimmed, one line, at most [`MAX_UNIT_CHARS`]; None when empty.
pub fn clean_unit(u: &str) -> Option<String> {
    let t: String = u.trim().chars().filter(|c| !c.is_control()).take(MAX_UNIT_CHARS).collect();
    let t = t.trim().to_string();
    (!t.is_empty()).then_some(t)
}

/// Where a stamp goes in: after the selection, which stays (the last stamp put in is selected).
fn insert_point(s: &mut Session) -> Result<doc4me_doc::Pos, CmdError> {
    super::controls::prepare_edit(s)?;
    Ok(s.sel.ordered().1)
}

/// Put the selected drawing on top of its page's other floating objects.
fn to_front(s: &mut Session) {
    let sel = s.sel.clone();
    if let Err(e) = super::objects::bring_to_front(s) {
        log::debug!("the stamp keeps its place in the stack: {e}");
    }
    s.sel = sel;
}

/// A stamp's content as text: the clipboard's lossless copy (a Word document in a comment).
fn keep_payload(frag: &doc4me_doc::edit::Fragment) -> Option<String> {
    crate::clip_transfer::marker(frag, "stamp")
}

/// Is `data` a stamp's content as [`keep_payload`] writes it?
fn is_kept(data: &str) -> bool {
    data.starts_with(&format!("<!--{} v1 ", crate::clip_transfer::MARKER)) && data.ends_with("-->")
}

fn kept_fragment(data: &str) -> Option<doc4me_doc::edit::Fragment> {
    let payload = crate::clip_transfer::payload_from_html(data)?;
    crate::clip_transfer::fragment_from_payload(&payload).ok()
}

/// `stamp.options`: the unit name, place and ink the built-in stamps use; "auto" clears one.
fn options(s: &mut Session, v: &Value) -> CmdResult {
    let auto = |t: &str| t.trim().is_empty() || t.trim().eq_ignore_ascii_case("auto");
    let place = match p::str(v, "place") {
        Some(n) if auto(n) => Some(None),
        Some(n) => {
            let known = PLACES.iter().find(|(k, _)| k.eq_ignore_ascii_case(n.trim()));
            Some(Some(known.ok_or_else(|| CmdError::Params(format!("no place `{n}`: topRight, bottomRight, bottomLeft or auto")))?.0.to_string()))
        }
        None => None,
    };
    let ink = match p::str(v, "ink") {
        Some(n) if auto(n) => Some(None),
        Some(n) => {
            let known = INKS.iter().find(|(k, _)| k.eq_ignore_ascii_case(n.trim()));
            Some(Some(known.ok_or_else(|| CmdError::Params(format!("no ink `{n}`: blue, red, black or auto")))?.0.to_string()))
        }
        None => None,
    };
    if let Some(u) = p::str(v, "unit") {
        s.prefs.stamp_unit = if auto(u) { None } else { clean_unit(u) };
    }
    if let Some(place) = place {
        s.prefs.stamp_place = place;
    }
    if let Some(ink) = ink {
        s.prefs.stamp_ink = ink;
    }
    Ok(json!({"unit": s.prefs.stamp_unit, "place": s.prefs.stamp_place, "ink": s.prefs.stamp_ink}))
}

fn list(s: &Session) -> Value {
    json!({
        "categories": CATEGORIES,
        "stamps": STAMPS.iter().map(|s| json!({"id": s.id, "name": s.name, "category": s.category})).collect::<Vec<_>>(),
        "mine": mine(s),
    })
}

/// The text of one line with `{unit}` filled in (for previews and tests); `[]` stays.
pub fn line_text(line: &Line, unit: Option<&str>) -> String {
    let u = unit.unwrap_or(NO_UNIT);
    // "เรียน ผู้อำนวยการ{unit}": without a unit the line ends at ผู้อำนวยการ.
    if line.text.starts_with("เรียน") && unit.is_none() {
        return line.text.replace("{unit}", "");
    }
    line.text.replace("{unit}", u)
}

/// The paragraphs of stamp `st`, with its check boxes as content controls numbered from `ids`.
fn paragraphs(st: &Stamp, unit: Option<&str>, ink: Rgb, ids: &mut impl Iterator<Item = i64>) -> Result<Vec<Paragraph>, CmdError> {
    let inner = (st.width - INSET_LR).max(10.0);
    let mut out = Vec::with_capacity(st.lines.len());
    for line in st.lines {
        let text = line_text(line, unit);
        let props = CharProps {
            font: Some(FONT.into()),
            size: Some(st.size),
            bold: line.bold.then_some(true),
            // Thai is complex script in Word: its font, size and bold are the `Cs` ones.
            font_cs: Some(FONT.into()),
            size_cs: Some(st.size),
            bold_cs: line.bold.then_some(true),
            lang_bidi: Some("th-TH".into()),
            color: Some(TextColor::Rgb(ink)),
            ..Default::default()
        };
        let mut tabs = Vec::new();
        if text.contains('|') {
            tabs.push(TabStop { pos: inner * st.mid, align: TabAlign::Left, leader: TabLeader::None });
        }
        if text.contains('~') {
            tabs.push(TabStop { pos: inner - line.indent, align: TabAlign::Right, leader: TabLeader::Dot });
        }
        let mut para = Paragraph::new();
        para.props = ParaProps {
            align: Some(line.align),
            indent_left: Some(line.indent),
            indent_right: Some(0.0),
            indent_first: Some(0.0),
            space_before: Some(0.0),
            space_after: Some(0.0),
            line_spacing: Some(LineSpacing::Multiple(1.0)),
            tabs: (!tabs.is_empty()).then_some(tabs),
            ..Default::default()
        };
        para.mark = props.clone();
        let mut rest = text.as_str();
        while !rest.is_empty() {
            let cut = rest.find(['[', '|', '~']).unwrap_or(rest.len());
            if cut > 0 {
                let at = para.len();
                para.insert_text(at, &rest[..cut], &props).map_err(|e| CmdError::Failed(e.to_string()))?;
                rest = &rest[cut..];
                continue;
            }
            if let Some(after) = rest.strip_prefix("[]") {
                let mut ctl = ContentControl::new(ControlKind::check_box());
                ctl.id = ids.next();
                let mark = match &ctl.kind {
                    ControlKind::CheckBox { unchecked_char, .. } => unchecked_char.to_string(),
                    _ => String::new(),
                };
                let at = para.len();
                para.insert_object(at, InlineObject::ControlStart { control: Box::new(ctl) }, &props).map_err(|e| CmdError::Failed(e.to_string()))?;
                let at = para.len();
                para.insert_text(at, &mark, &props).map_err(|e| CmdError::Failed(e.to_string()))?;
                let at = para.len();
                para.insert_object(at, InlineObject::ControlEnd, &props).map_err(|e| CmdError::Failed(e.to_string()))?;
                rest = after;
            } else {
                // `|` and `~` are tabs (to the middle; dots to the right edge); a lone `[` is text.
                let (t, n) = if rest.starts_with('[') { ("[", 1) } else { ("\t", 1) };
                let at = para.len();
                para.insert_text(at, t, &props).map_err(|e| CmdError::Failed(e.to_string()))?;
                rest = &rest[n..];
            }
        }
        out.push(para);
    }
    Ok(out)
}

/// How tall stamp `st` is: its lines at single spacing in TH Sarabun New (TH Sarabun New's single
/// line is about 1.5 em, measured in Doc4Me) and the box's margins. The box also grows to its
/// text in Word (`auto_fit`).
pub fn height(st: &Stamp) -> f32 {
    st.lines.len() as f32 * st.size * 1.53 + INSET_TB + 2.0
}

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(name) = p::str(v, "mine") {
        return insert_mine(s, name);
    }
    let Some(id) = p::str(v, "id") else {
        return Ok(list(s));
    };
    let st = stamp(id).ok_or_else(|| CmdError::Params(format!("no stamp `{id}`; omit `id` to list them")))?;
    let unit = match p::str(v, "unit") {
        Some(u) => clean_unit(u),
        None => s.prefs.stamp_unit.as_deref().and_then(clean_unit),
    };
    let boxes = st.lines.iter().map(|l| l.text.matches("[]").count()).sum();
    let mut ids = super::controls::new_ids(s, boxes).into_iter();
    let ink = match p::str(v, "ink") {
        Some(n) => ink_named(n).ok_or_else(|| CmdError::Params(format!("no ink `{n}`: blue, red or black")))?,
        None => ink_of(s),
    };
    let corner = match p::str(v, "place") {
        Some(n) => place_named(n).ok_or_else(|| CmdError::Params(format!("no place `{n}`: topRight, bottomRight or bottomLeft")))?,
        None => s.prefs.stamp_place.as_deref().and_then(place_named).unwrap_or(st.corner),
    };
    let paras = paragraphs(st, unit.as_deref(), ink, &mut ids)?;
    let part = s.doc.add_part(PartKind::TextBox, paras.into_iter().map(para_block).collect());
    if let Some(p) = s.doc.parts.get_mut(&part) {
        p.body = TextBody { auto_fit: true, ..Default::default() };
    }
    let (h_align, v_align) = match corner {
        Corner::TopRight => (FloatAlign::End, FloatAlign::Start),
        Corner::BottomRight => (FloatAlign::End, FloatAlign::End),
        Corner::BottomLeft => (FloatAlign::Start, FloatAlign::End),
    };
    let float = Float {
        wrap: Wrap::InFrontOfText,
        h_rel: Anchor::Margin,
        v_rel: Anchor::Margin,
        h_align: Some(h_align),
        v_align: Some(v_align),
        ..Default::default()
    };
    let obj = InlineObject::Shape {
        kind: ShapeKind::TextBox,
        w: st.width,
        h: height(st),
        fill: None,
        stroke: st.border.then_some(ink),
        stroke_width: 1.5,
        float,
        story: Some(part),
        freeform: None,
        effects: Default::default(),
        extra: Default::default(),
    };
    let props = s.typing_props();
    let at = insert_point(s)?;
    let end = s.doc.insert_object(&at, obj, &props)?;
    // The new stamp is selected, ready to drag into place, and on top of the page's other
    // floating objects (a template's title box, an earlier stamp).
    s.sel = Selection { anchor: at, focus: end };
    to_front(s);
    let mut out = sel_result(s)?;
    if let Some(o) = out.as_object_mut() {
        o.insert("story".into(), json!(part));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use doc4me_doc::Document;

    fn session() -> Session {
        Session::new(Document::from_text("ข้อความ"))
    }

    fn box_text(s: &Session, part: u32) -> String {
        s.doc.parts[&part].blocks.iter().filter_map(|b| b.as_para()).map(|p| p.text.clone()).collect::<Vec<_>>().join("\n")
    }

    fn checks(s: &Session, part: u32) -> Vec<i64> {
        let mut ids = Vec::new();
        doc4me_doc::control::walk_controls(&s.doc.parts[&part].blocks, &mut |c| {
            if matches!(c.kind, ControlKind::CheckBox { .. }) {
                ids.extend(c.id);
            }
        });
        ids
    }

    #[test]
    fn without_an_id_it_lists_the_stamps() {
        let mut s = session();
        let v = s.run("insert.stamp", &json!({})).unwrap();
        assert_eq!(v["stamps"].as_array().unwrap().len(), STAMPS.len());
        assert!(STAMPS.len() >= 10);
        for st in STAMPS {
            assert!(CATEGORIES.contains(&st.category), "{} has a listed category", st.id);
        }
    }

    #[test]
    fn every_stamp_goes_in_as_a_floating_blue_text_box() {
        for st in STAMPS {
            let mut s = session();
            let v = s.run("insert.stamp", &json!({"id": st.id, "unit": "โรงเรียนบ้านตัวอย่าง"})).unwrap();
            let part = v["story"].as_u64().unwrap() as u32;
            assert_eq!(s.doc.parts[&part].kind, PartKind::TextBox);
            let para = s.doc.para(StoryRef::Body, &s.sel.focus.path).unwrap();
            let shape = para.objects.iter().find_map(|o| match o {
                InlineObject::Shape { kind: ShapeKind::TextBox, story: Some(p), float, stroke, .. } if *p == part => Some((float.clone(), *stroke)),
                _ => None,
            });
            let (float, stroke) = shape.unwrap_or_else(|| panic!("{}: a text box in the body", st.id));
            assert_eq!(float.wrap, Wrap::InFrontOfText, "{}", st.id);
            assert_eq!(stroke, st.border.then_some(INK), "{}", st.id);
            assert_eq!(checks(&s, part).len(), st.lines.iter().map(|l| l.text.matches("[]").count()).sum::<usize>(), "{}", st.id);
            let text = box_text(&s, part);
            assert!(!text.contains("{unit}") && !text.contains('~') && !text.contains('|'), "{}: {text}", st.id);
        }
    }

    /// The new stamp's float and outline.
    fn placed(s: &Session, part: u32) -> (Float, Option<Rgb>) {
        let para = s.doc.para(StoryRef::Body, &s.sel.focus.path).unwrap();
        para.objects
            .iter()
            .find_map(|o| match o {
                InlineObject::Shape { story: Some(p), float, stroke, .. } if *p == part => Some((float.clone(), *stroke)),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn place_and_ink_come_from_the_pane_or_the_call() {
        let mut s = session();
        // receive: its own place is top right, blue.
        let v = s.run("insert.stamp", &json!({"id": "receive"})).unwrap();
        let (f, stroke) = placed(&s, v["story"].as_u64().unwrap() as u32);
        assert_eq!((f.h_align, f.v_align), (Some(FloatAlign::End), Some(FloatAlign::Start)));
        assert_eq!(stroke, Some(INK));
        s.run("stamp.options", &json!({"place": "BOTTOMLEFT", "ink": "red"})).unwrap();
        assert_eq!(s.prefs.stamp_place.as_deref(), Some("bottomLeft"));
        let v = s.run("insert.stamp", &json!({"id": "receive"})).unwrap();
        let part = v["story"].as_u64().unwrap() as u32;
        let (f, stroke) = placed(&s, part);
        assert_eq!((f.h_align, f.v_align), (Some(FloatAlign::Start), Some(FloatAlign::End)));
        assert_eq!(stroke, ink_named("red"));
        let first = s.doc.parts[&part].blocks.iter().find_map(|b| b.as_para()).unwrap();
        assert_eq!(first.mark.color, Some(TextColor::Rgb(Rgb(0xC6, 0x28, 0x28))));
        // The call's own place and ink win.
        let v = s.run("insert.stamp", &json!({"id": "receive", "place": "bottomRight", "ink": "black"})).unwrap();
        let (f, stroke) = placed(&s, v["story"].as_u64().unwrap() as u32);
        assert_eq!((f.h_align, f.v_align), (Some(FloatAlign::End), Some(FloatAlign::End)));
        assert_eq!(stroke, ink_named("black"));
        assert!(s.run("insert.stamp", &json!({"id": "receive", "ink": "green"})).is_err());
        assert!(s.run("stamp.options", &json!({"place": "middle"})).is_err());
        s.run("stamp.options", &json!({"place": "auto", "ink": "auto"})).unwrap();
        assert_eq!((s.prefs.stamp_place.clone(), s.prefs.stamp_ink.clone()), (None, None));
    }

    #[test]
    fn the_unit_name_comes_from_options_or_the_placeholder() {
        let mut s = session();
        let v = s.run("insert.stamp", &json!({"id": "receive"})).unwrap();
        assert!(box_text(&s, v["story"].as_u64().unwrap() as u32).starts_with(NO_UNIT));
        s.run("stamp.options", &json!({"unit": "  โรงเรียนบ้านลิมุด  "})).unwrap();
        assert_eq!(s.prefs.stamp_unit.as_deref(), Some("โรงเรียนบ้านลิมุด"));
        let v = s.run("insert.stamp", &json!({"id": "receive"})).unwrap();
        assert!(box_text(&s, v["story"].as_u64().unwrap() as u32).starts_with("โรงเรียนบ้านลิมุด"));
        let v = s.run("insert.stamp", &json!({"id": "toDirector"})).unwrap();
        assert!(box_text(&s, v["story"].as_u64().unwrap() as u32).starts_with("เรียน ผู้อำนวยการโรงเรียนบ้านลิมุด"));
        s.run("stamp.options", &json!({"unit": "auto"})).unwrap();
        assert_eq!(s.prefs.stamp_unit, None);
        let v = s.run("insert.stamp", &json!({"id": "toDirector"})).unwrap();
        assert!(box_text(&s, v["story"].as_u64().unwrap() as u32).starts_with("เรียน ผู้อำนวยการ\n"));
    }

    #[test]
    fn check_boxes_get_their_own_ids_and_tick() {
        let mut s = session();
        let a = s.run("insert.stamp", &json!({"id": "assign"})).unwrap()["story"].as_u64().unwrap() as u32;
        let b = s.run("insert.stamp", &json!({"id": "assign"})).unwrap()["story"].as_u64().unwrap() as u32;
        let mut all = checks(&s, a);
        all.extend(checks(&s, b));
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), n, "no id twice");
        // Tick the first box of the first stamp.
        s.sel = Selection::caret(doc4me_doc::Pos { story: StoryRef::Part(a), path: doc4me_doc::Path::top(1), off: 0 });
        s.run("developer.toggleCheckBox", &json!({"value": true})).unwrap();
        assert!(box_text(&s, a).contains(doc4me_doc::control::CHECKED));
    }

    #[test]
    fn one_undo_takes_the_stamp_away() {
        let mut s = session();
        let before = s.doc.clone();
        s.run("insert.stamp", &json!({"id": "receiveRoute"})).unwrap();
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc.body, before.body);
    }

    #[test]
    fn not_inside_a_text_box_and_unknown_ids_fail() {
        let mut s = session();
        assert!(s.run("insert.stamp", &json!({"id": "nope"})).is_err());
        s.run("insert.stamp", &json!({"id": "receive"})).unwrap();
        s.run("insert.textBox", &json!({"text": "x"})).unwrap();
        assert!(s.run("insert.stamp", &json!({"id": "receive"})).is_err());
    }

    #[test]
    fn stamps_survive_a_word_round_trip() {
        let mut s = session();
        s.run("stamp.options", &json!({"unit": "โรงเรียนบ้านลิมุด"})).unwrap();
        for st in STAMPS {
            s.sel = Selection::caret(s.doc.end_of(StoryRef::Body));
            s.run("insert.stamp", &json!({"id": st.id})).unwrap();
        }
        let bytes = doc4me_docx::write(&s.doc).unwrap();
        let back = doc4me_docx::read(&bytes).unwrap();
        let mut boxes = 0;
        let mut ticks = 0;
        for p in back.parts.values().filter(|p| p.kind == PartKind::TextBox) {
            boxes += 1;
            doc4me_doc::control::walk_controls(&p.blocks, &mut |c| {
                if matches!(c.kind, ControlKind::CheckBox { .. }) {
                    ticks += 1;
                }
            });
        }
        assert_eq!(boxes, STAMPS.len());
        assert_eq!(ticks, STAMPS.iter().flat_map(|s| s.lines).map(|l| l.text.matches("[]").count()).sum::<usize>());
    }
}

#[cfg(test)]
mod mine_tests {
    use super::*;
    use doc4me_doc::Document;

    fn session() -> Session {
        Session::new(Document::from_text("ข้อความ"))
    }

    fn stamp_text(s: &Session) -> Vec<String> {
        s.doc
            .parts
            .values()
            .filter(|p| p.kind == PartKind::TextBox)
            .map(|p| p.blocks.iter().filter_map(|b| b.as_para()).map(|p| p.text.clone()).collect::<Vec<_>>().join("\n"))
            .collect()
    }

    /// A session with a stamp of the person's own, made from the built-in receive stamp with
    /// its unit filled in and the text box selected.
    fn with_saved() -> Session {
        let mut s = session();
        s.run("insert.stamp", &json!({"id": "receive", "unit": "โรงเรียนบ้านลิมุด"})).unwrap();
        s.run("stamp.save", &json!({"name": "ตรารับ ร.ร.บ้านลิมุด"})).unwrap();
        s
    }

    #[test]
    fn a_saved_stamp_is_kept_with_the_settings_and_goes_into_another_document() {
        let s = with_saved();
        assert_eq!(s.prefs.user_stamps.len(), 1);
        let st = &s.prefs.user_stamps[0];
        assert_eq!(st.category, MY_CATEGORY);
        assert!(st.border);
        assert_eq!(st.ink.as_deref(), Some("1D2F8F"));
        assert_eq!(st.lines.first().map(String::as_str), Some("โรงเรียนบ้านลิมุด"));
        // Saved and read back as the apps keep settings, then used in a new document.
        let saved = serde_json::to_string(&s.prefs).unwrap();
        let mut t = session();
        t.prefs = serde_json::from_str(&saved).unwrap();
        let v = t.run("insert.stamp", &json!({})).unwrap();
        assert_eq!(v["mine"][0]["name"], "ตรารับ ร.ร.บ้านลิมุด");
        t.run("insert.stamp", &json!({"mine": "ตรารับ ร.ร.บ้านลิมุด"})).unwrap();
        let texts = stamp_text(&t);
        assert_eq!(texts.len(), 1);
        assert!(texts[0].starts_with("โรงเรียนบ้านลิมุด\nเลขรับ"));
        // It floats in front of the text, selected, as saved.
        let (_, o) = crate::cmd::objects::object_selection(&t).expect("the pasted stamp is selected");
        assert!(o.is_floating());
    }

    #[test]
    fn the_caret_in_a_text_box_saves_that_box() {
        let mut s = session();
        let id = s.run("insert.textBox", &json!({"text": "ตรวจแล้ว"})).unwrap()["story"].as_u64().unwrap() as u32;
        assert_eq!(s.sel.focus.story, StoryRef::Part(id));
        s.run("stamp.save", &json!({"name": "ตรวจแล้ว", "category": "งานธุรการ"})).unwrap();
        assert_eq!(s.prefs.user_stamps[0].category, "งานธุรการ");
        assert_eq!(s.prefs.user_stamps[0].lines, vec!["ตรวจแล้ว".to_string()]);
    }

    #[test]
    fn nothing_selected_saves_nothing() {
        let mut s = session();
        assert!(s.run("stamp.save", &json!({"name": "x"})).is_err());
        assert!(s.prefs.user_stamps.is_empty());
    }

    #[test]
    fn rename_delete_and_the_same_name_again() {
        let mut s = with_saved();
        // Saving under the same name replaces it.
        s.run("stamp.save", &json!({"name": "ตรารับ ร.ร.บ้านลิมุด"})).unwrap();
        assert_eq!(s.prefs.user_stamps.len(), 1);
        s.run("stamp.save", &json!({"name": "อีกอัน"})).unwrap();
        assert!(s.run("stamp.rename", &json!({"name": "อีกอัน", "to": "ตรารับ ร.ร.บ้านลิมุด"})).is_err(), "no two with one name");
        s.run("stamp.rename", &json!({"name": "อีกอัน", "to": "ตรารับ (สำเนา)"})).unwrap();
        s.run("stamp.delete", &json!({"name": "ตรารับ ร.ร.บ้านลิมุด"})).unwrap();
        let names: Vec<_> = s.prefs.user_stamps.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["ตรารับ (สำเนา)"]);
        assert!(s.run("stamp.delete", &json!({"name": "ไม่มี"})).is_err());
    }

    #[test]
    fn export_then_import_on_another_computer() {
        let mut s = with_saved();
        let file = s.run("stamp.export", &json!({})).unwrap()["file"].as_str().unwrap().to_string();
        let mut other = session();
        let v = other.run("stamp.import", &json!({"data": file})).unwrap();
        assert_eq!(v["added"][0], "ตรารับ ร.ร.บ้านลิมุด");
        other.run("insert.stamp", &json!({"mine": "ตรารับ ร.ร.บ้านลิมุด"})).unwrap();
        assert!(stamp_text(&other)[0].starts_with("โรงเรียนบ้านลิมุด"));
        // The same file again adds nothing; a different stamp of a taken name gets a number.
        let v = other.run("stamp.import", &json!({"data": file})).unwrap();
        assert_eq!(v["added"].as_array().unwrap().len(), 0);
        s.run("insert.stamp", &json!({"id": "draft"})).unwrap();
        s.run("stamp.save", &json!({"name": "ตรารับ ร.ร.บ้านลิมุด"})).unwrap();
        let file = s.run("stamp.export", &json!({})).unwrap()["file"].as_str().unwrap().to_string();
        let v = other.run("stamp.import", &json!({"data": file})).unwrap();
        assert_eq!(v["added"][0], "ตรารับ ร.ร.บ้านลิมุด (2)");
        // Not a stamps file.
        assert!(other.run("stamp.import", &json!({"data": "{\"a\": 1}"})).is_err());
        assert!(other.run("stamp.import", &json!({"data": "not json"})).is_err());
    }

    #[test]
    fn damaged_saved_stamps_read_as_none() {
        let p: crate::session::Prefs = serde_json::from_value(json!({"userStamps": "oops"})).unwrap();
        assert!(p.user_stamps.is_empty());
        let p: crate::session::Prefs =
            serde_json::from_value(json!({"userStamps": [{"name": "", "data": "x"}, {"name": "ok", "data": "not a copy"}, 5]})).unwrap();
        assert!(p.user_stamps.is_empty());
    }
}
