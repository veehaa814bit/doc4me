//! Insert tab: pages, tables, pictures, shapes, links, bookmarks, headers/footers, text, symbols.

use std::collections::BTreeSet;

use doc4me_doc::para::{Anchor, Float, FloatAlign, InlineObject, ShapeKind, Wrap};
use doc4me_doc::props::{Align, CharProps, FrameProps, FrameWrap, Rgb, TabAlign, TabStop, TextColor};
use doc4me_doc::{Block, Paragraph, PartKind, Path, Pos, StoryRef, Table, para_block};
use serde_json::{Value, json};

use super::{delete_selection, sel_result, type_text};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("insert.pageBreak", "Page Break", "Insert › Pages", |s, v| {
            super::canvas::check_member_replacement(s)?;
            super::text::page_break(s, v)
        }),
        CommandSpec::new("insert.blankPage", "Blank Page", "Insert › Pages", |s, _| {
            super::canvas::check_member_replacement(s)?;
            // Two breaks: the second one fills the page the first one starts.
            super::text::page_break(s, &Value::Null)?;
            super::text::page_break(s, &Value::Null)?;
            sel_result(s)
        }),
        CommandSpec::new("insert.coverPage", "Cover Page", "Insert › Pages", cover_page).params(r#"{"title"?: string, "subtitle"?: string, "author"?: string}"#),
        CommandSpec::new("insert.table", "Table", "Insert › Tables", table).params(r#"{"rows": n, "cols": n, "style"?: string}"#),
        CommandSpec::new("insert.picture", "Pictures", "Insert › Illustrations", picture).params(r#"{"path"?: string, "data"?: base64, "width"?: pt, "alt"?: string}"#),
        // Screen Clipping: the front end starts the system's screen clipping and inserts the clip
        // with `insert.picture`, so starting it changes nothing (no undo step, no unsaved change).
        CommandSpec::new("insert.screenshot", "Screenshot", "Insert › Illustrations", |s, _| {
            s.push_ui_request(json!({"open": "screenClipping"}));
            sel_result(s)
        })
        .pure(),
        CommandSpec::new("insert.onlinePicture", "Online Pictures", "Insert › Illustrations", online_picture).params(
            r#"{"data"?: base64 (the picture; omit to show Online Pictures), "title"?: string, "creator"?: string, "license"?: "by|by-sa|by-nd|by-nc|by-nc-sa|by-nc-nd|cc0|pdm", "licenseVersion"?: string, "licenseUrl"?: url, "source"?: url (the picture's page), "attribution"?: bool (default true: a credit line under the picture), "width"?: pt}"#,
        ),
        CommandSpec::new("insert.model3d", "3D Models", "Insert › Illustrations", model3d).params(
            r#"{"path"?: string, "data"?: base64, "name"?: string (the file's name, for its format), "width"?: pt, "yaw"?: degrees, "pitch"?: degrees; .glb, .stl or .obj}"#,
        ),
        CommandSpec::new("insert.video", "Online Video", "Insert › Media", video)
            .params(r#"{"url"?: string (a video's web address or <iframe> embed code; omit to show Insert Video), "poster"?: base64 PNG/JPEG, "title"?: string}"#),
        CommandSpec::new("insert.icon", "Icons", "Insert › Illustrations", icon)
            .params(r#"{"id"?: string (omit to list the library), "color"?: "RRGGBB", "size"?: pt, "query"?: string, "category"?: string}"#),
        CommandSpec::new("insert.shape", "Shapes", "Insert › Illustrations", shape)
            .params(r#"{"kind": "rectangle|roundedRectangle|ellipse|triangle|diamond|line|arrow|star|heart|straightConnector|elbowConnector|curvedConnector" or the DrawingML name of any standard shape ("star24", "flowChartDecision", "cloudCallout"…), "width"?: pt, "height"?: pt, "fill"?: "RRGGBB", "stroke"?: "RRGGBB", "arrow"?: "none"|"start"|"end"|"both" (lines and connectors; glue a connector's ends with shape.connect)}"#),
        CommandSpec::new("insert.textBox", "Text Box", "Insert › Text", text_box)
            .params(r#"{"text"?: string, "width"?: pt, "height"?: pt}"#)
            .when(|s| {
                // As in Word: no text box inside a text box.
                matches!(s.sel.focus.story, StoryRef::Part(id) if s.doc.parts.get(&id).is_some_and(|p| p.kind == PartKind::TextBox))
                    .then_some("text boxes can't go inside a text box")
            }),
        CommandSpec::new("insert.link", "Link", "Insert › Links", link)
            .key("Mod+K")
            .params(r#"{"url"?: string} | {"bookmark": name} | {"heading": body block} | {"top": true}, "text"?: string, "tooltip"?: string (its ScreenTip; a web link or a place in this document)"#),
        CommandSpec::new("insert.qrCode", "QR Code", "Insert › Links", qr_code).params(
            r#"{"text": string (a link or any text), "size"?: pt (default 4 cm), "color"?: "RRGGBB" (default black), "caption"?: bool (default true: the text in a centred line under the code), "logo"?: base64 PNG/JPG (a logo in the middle; the code is then made at level H), "logoSize"?: 0|1|2 (small, medium (default), large)}"#,
        ),
        CommandSpec::new("link.targets", "Link", "Insert › Links", link_targets).pure(),
        CommandSpec::new("insert.removeLink", "Remove Hyperlink", "Insert › Links", remove_link),
        CommandSpec::new("insert.bookmark", "Bookmark", "Insert › Links", bookmark).params(r#"{"name": string}"#).key("Mod+Shift+F5"),
        CommandSpec::new("insert.deleteBookmark", "Delete Bookmark", "Insert › Links", delete_bookmark).params(r#"{"name": string}"#),
        CommandSpec::new("insert.header", "Header", "Insert › Header & Footer", |s, v| header_footer(s, v, true)).params(r#"{"text"?: string, "preset"?: "blank|blankThree|title"}"#),
        CommandSpec::new("insert.footer", "Footer", "Insert › Header & Footer", |s, v| header_footer(s, v, false)).params(r#"{"text"?: string, "preset"?: "blank|blankThree|pageNumber"}"#),
        CommandSpec::new("layout.pageNumberPosition", "Page Number Position", "Insert › Header & Footer › Page Number", page_number_position)
            .params(r#"{"vertical"?: "top|bottom", "fromEdge"?: pt (from that paper edge to the number's baseline; default 72), "horizontal"?: "left|center|right", "fromSide"?: pt (from that paper edge to the number's near edge; default 72; centred ignores it), "firstPage"?: bool (false: no number on each section's first page; default true)} — the page number in a frame placed from the paper's edges, in the caret's section; replaces one placed before"#),
        CommandSpec::new("insert.pageNumber", "Page Number", "Insert › Header & Footer", page_number).params(r#"{"position"?: "top|bottom|current", "align"?: "left|center|right", "format"?: "x of y"}"#),
        CommandSpec::new("insert.editHeader", "Edit Header", "Insert › Header & Footer › Header", |s, v| edit_hf(s, v, true))
            .params(r#"{"page"?: number (0-based; default: the caret's section)} → {story}; enters the header shown on that page, creating it if missing"#)
            .pure(),
        CommandSpec::new("insert.editFooter", "Edit Footer", "Insert › Header & Footer › Footer", |s, v| edit_hf(s, v, false))
            .params(r#"{"page"?: number (0-based; default: the caret's section)} → {story}; enters the footer shown on that page, creating it if missing"#)
            .pure(),
        CommandSpec::new("insert.createHeader", "Header", "Insert › Header & Footer", |s, v| create_hf(s, v, true))
            .params(r#"{"page"?: number (0-based; default: the caret's section)} → {story}; creates the page's header if missing and enters it"#),
        CommandSpec::new("insert.createFooter", "Footer", "Insert › Header & Footer", |s, v| create_hf(s, v, false))
            .params(r#"{"page"?: number (0-based; default: the caret's section)} → {story}; creates the page's footer if missing and enters it"#),
        CommandSpec::new("insert.removeEmptyHeaders", "Remove Empty New Headers and Footers", "Header & Footer", |s, _| {
            let ids = new_empty_headers(s);
            let removed = strip_headers(&mut s.doc, &ids);
            if removed {
                s.touch();
            }
            Ok(json!({"removed": ids.len()}))
        }),
        CommandSpec::new("insert.closeHeader", "Close Header and Footer", "Header & Footer", |s, _| {
            // Back where the caret was in the body, as Word does, not on page 1.
            let back = s.hf_return.take().filter(|_| s.in_header_footer());
            if !new_empty_headers(s).is_empty() {
                // Its own undo step; a protected document keeps it, and the caret still leaves.
                let _ = s.run("insert.removeEmptyHeaders", &json!({}));
            }
            s.sel = back.unwrap_or_else(|| Selection::caret(s.doc.start_of(StoryRef::Body)));
            s.clamp_selection();
            sel_result(s)
        })
        .pure(),
        CommandSpec::new("insert.removeHeader", "Remove Header", "Insert › Header & Footer › Header", |s, _| {
            if remove_first_hf(s, true)? {
                return sel_result(s);
            }
            s.doc.last_section.headers = Default::default();
            for path in s.doc.para_paths(StoryRef::Body) {
                if s.doc.para(StoryRef::Body, &path).is_some_and(|p| p.section.is_some())
                    && let Ok(p) = s.doc.para_mut(StoryRef::Body, &path)
                    && let Some(sec) = p.section.as_mut()
                {
                    sec.headers = Default::default();
                }
            }
            sel_result(s)
        }),
        CommandSpec::new("insert.removeFooter", "Remove Footer", "Insert › Header & Footer › Footer", |s, _| {
            if remove_first_hf(s, false)? {
                return sel_result(s);
            }
            s.doc.last_section.footers = Default::default();
            for path in s.doc.para_paths(StoryRef::Body) {
                if s.doc.para(StoryRef::Body, &path).is_some_and(|p| p.section.is_some())
                    && let Ok(p) = s.doc.para_mut(StoryRef::Body, &path)
                    && let Some(sec) = p.section.as_mut()
                {
                    sec.footers = Default::default();
                }
            }
            sel_result(s)
        }),
        CommandSpec::new("insert.dateTime", "Date & Time", "Insert › Text", date_time).params(r#"{"format"?: "M/d/yyyy", "update"?: bool, "language"?: BCP 47 tag of the month and day names (th, en, pt, es, fr, de; default the text's own language, else English)}"#),
        CommandSpec::new("insert.alignmentTab", "Insert Alignment Tab", "Header & Footer › Position", alignment_tab).params(
            r#"{"align"?: "left|center|right" (default right), "relativeTo"?: "margin|indent", "leader"?: "none|dot|hyphen|underscore|middleDot"} (a tab to the edge or middle of the margins, wherever they move)"#,
        ),
        CommandSpec::new("insert.symbol", "Symbol", "Insert › Symbols", symbol).params(r#"{"char": string, "font"?: family (the symbol's own font)}"#),
        CommandSpec::new("insert.field", "Field", "Insert › Text › Quick Parts", field).key("Mod+F9").params(r#"{"instr": string, "result"?: string}"#),
        // Word's Ctrl+Alt+L: a LISTNUM field (numbering within a paragraph).
        // Word's Insert Number: a number written out in a numbering style, as an = field with a \*
        // format switch (which Word keeps when the field updates).
        CommandSpec::new("insert.number", "Number", "Insert › Symbols", insert_number).params(
            r#"{"number": 0-999999, "format"?: "Arabic|alphabetic|ALPHABETIC|roman|ROMAN|CardText|OrdText|Ordinal|ThaiArabic|ThaiCardText|ThaiLetter|ChineseNum1|ChineseNum2|ChineseNum3" (default Arabic; letters and Roman numerals from 1)}"#,
        ),
        CommandSpec::new("insert.listNumField", "Insert LISTNUM Field", "Insert › Text › Quick Parts", |s, _| {
            field(s, &json!({"instr": "LISTNUM", "result": "1)"}))
        })
        .key(super::non_mac("Mod+Alt+L")),
        // Word's Alt+Shift+D / T / P (Control+Shift+… in Word for Mac): DATE, TIME and PAGE fields.
        CommandSpec::new("insert.dateField", "Insert Date Field", "Insert › Text › Quick Parts", |s, _| field(s, &json!({"instr": "DATE"})))
            .key(super::mac_or("Ctrl+Shift+D", "Alt+Shift+D")),
        CommandSpec::new("insert.timeField", "Insert Time Field", "Insert › Text › Quick Parts", |s, _| field(s, &json!({"instr": "TIME"})))
            .key(super::mac_or("Ctrl+Shift+T", "Alt+Shift+T")),
        CommandSpec::new("insert.pageField", "Insert Page Field", "Insert › Text › Quick Parts", |s, _| field(s, &json!({"instr": "PAGE"})))
            .key(super::mac_or("Ctrl+Shift+P", "Alt+Shift+P")),
        CommandSpec::new("insert.dropCap", "Drop Cap", "Insert › Text", drop_cap)
            .params(r#"{"position"?: "none" | "dropped" | "margin" (default dropped), "lines"?: 1–10 (default 3; 0 = none), "distance"?: pt from the text (0–1584), "font"?: family (the letter's font; omit to leave it), "keep"?: bool (true: a paragraph that has a drop cap keeps its own lines and distance unless given here)}"#)
            .when(drop_cap_off),
        CommandSpec::new("insert.horizontalLine", "Horizontal Line", "Home › Paragraph › Borders", |s, _| {
            super::para::fmt(s, &|p| {
                p.borders = Some(doc4me_doc::props::Borders { bottom: Some(doc4me_doc::props::Border::single(1.5)), ..Default::default() })
            })
        }),
        CommandSpec::new("insert.textFromFile", "Text from File", "Insert › Text › Object", |s, v| {
            let doc = if let Some(data) = p::str(v, "data") {
                let bytes = base64_decode(data).ok_or_else(|| CmdError::Params("bad base64 data".into()))?;
                crate::io::open_bytes(p::str(v, "path").unwrap_or("file.txt"), &bytes).map_err(CmdError::Failed)?
            } else {
                crate::io::open_path(std::path::Path::new(p::req_str(v, "path")?)).map_err(CmdError::Failed)?
            };
            let mut frag = doc.body_fragment();
            frag.radio_source = Some(0);
            // The file's header and footer ids mean nothing here: its sections link to ours.
            super::paste::unlink_sections(&mut frag.blocks);
            let at = delete_selection(s)?;
            s.separate_radio_forms(&mut frag)?;
            s.doc.adopt_revisions(&mut frag);
            let end = s.doc.insert_fragment(&at, &frag)?;
            s.sel = Selection::caret(end);
            sel_result(s)
        })
        .params(r#"{"path": string} | {"data": base64 (the file itself), "path"?: string (its name, for the format; default file.txt)}"#),
    ]
}

/// Insert a block after the caret's paragraph (splitting it if the caret is mid-paragraph).
pub(crate) fn insert_block_at_caret(s: &mut Session, mut block: Block) -> Result<Path, CmdError> {
    let at = delete_selection(s)?;
    if s.doc.settings.track_changes {
        super::table::mark_rows_inserted(s, std::slice::from_mut(&mut block), None);
    }
    let len = s.doc.para_at(&at).map(|p| p.len()).unwrap_or(0);
    let insert_at = if at.off == 0 {
        at.path.clone()
    } else {
        let new = s.doc.split_paragraph(&at)?;
        if at.off >= len { at.path.with_last(at.path.last() + 1) } else { new.path }
    };
    s.doc.insert_block(at.story, &insert_at, block)?;
    // Word keeps a paragraph after a table.
    let next = insert_at.with_last(insert_at.last() + 1);
    if s.doc.block(at.story, &next).is_none() {
        s.doc.insert_block(at.story, &next, Block::Para(Paragraph::new()))?;
    }
    // An empty paragraph we inserted before? Remove if the table took its place at the start.
    Ok(insert_at)
}

/// Most rows an inserted table has. The table model holds more, but an inserted table starts
/// small: the command that inserts one clamps to this, so the others read it rather than
/// repeating the number.
pub const MAX_TABLE_ROWS: usize = 1_000;

/// The width a new table's columns share, as in Word: the text width of the section the
/// caret is in, or in a section set in columns, the width of the caret's column. Headers,
/// footers and notes take their section's text width.
fn table_width_at_caret(s: &mut Session) -> f32 {
    let sect = crate::cmd::page::sect(s);
    let boxes = sect.column_boxes();
    let Some(&(_, first)) = boxes.first().filter(|_| boxes.len() > 1 && s.sel.focus.story == StoryRef::Body) else {
        return sect.text_width();
    };
    if boxes.iter().all(|(_, w)| (w - first).abs() < 0.01) {
        return first;
    }
    // Unequal columns: the one the caret is laid out in (the first when it isn't laid out). The
    // caret's lines start at their column's left edge whatever their direction; the caret's own x
    // can't tell touching columns apart, as the start of one column is the end of the other.
    let focus = s.sel.focus.clone();
    // Draft, Web, Outline and Read views lay the text out in one column, so the columns are read
    // from a print-view layout of the document, whatever the view.
    let l = if !s.view.read_mode && s.view.mode == doc4me_layout::ViewMode::Print { s.layout() } else { s.export_layout_of(&s.doc, false) };
    let Some((caret, page)) = l.caret(&focus).and_then(|c| Some((c, l.pages.get(c.page)?))) else { return first };
    let lines_x = page.items.iter().find_map(|it| match it {
        doc4me_layout::Placed::Lines { story: StoryRef::Body, path, para, l0, l1, x, .. }
            if *path == focus.path && (*l0..*l1).contains(&para.line_of(focus.off)) =>
        {
            Some(*x)
        }
        _ => None,
    });
    let x = lines_x.unwrap_or(caret.x) - page.body.x;
    // The column with the rightmost left edge at or before x. `column_boxes` is in reading order,
    // which in a right-to-left section runs leftwards, so pick by edge, not by position in it.
    boxes.iter().filter(|(cx, _)| x >= cx - 0.5).max_by(|a, b| a.0.total_cmp(&b.0)).map_or(first, |(_, w)| *w)
}

/// The width a picture, chart or diagram inserted at the caret has to fit: its paragraph's lines
/// (in a table cell, a text box or a column, between the indents), at most the column.
pub(crate) fn room_at_caret(s: &mut Session) -> f32 {
    let pos = s.sel.ordered().0;
    let column = table_width_at_caret(s);
    let l = s.page_layout();
    let lines = l
        .caret(&pos)
        .and_then(|c| l.pages.get(c.page))
        .map(|page| {
            let lines = doc4me_layout::hit::page_lines(page, pos.story);
            lines.iter().filter(|h| *h.path == pos.path).map(|h| h.right - h.left).filter(|w| w.is_finite()).fold(0.0f32, f32::max)
        })
        .unwrap_or(0.0);
    let room = if lines >= 1.0 { lines.min(column) } else { column };
    if room.is_finite() && room >= 1.0 { room } else { 468.0 }
}

fn table(s: &mut Session, v: &Value) -> CmdResult {
    let rows = p::u64(v, "rows").unwrap_or(2).clamp(1, MAX_TABLE_ROWS as u64) as usize;
    let cols = p::u64(v, "cols").unwrap_or(2).clamp(1, 63) as usize;
    let style = match p::str(v, "style") {
        Some(st) => Some(s.doc.styles.find(st).map(|x| x.id.clone()).ok_or_else(|| CmdError::Params(format!("no table style `{st}`")))?),
        None => None,
    };
    // Like Word, a table inserted in a right-to-left paragraph is a right-to-left table:
    // its first cell stands at the right, so Tab, which follows reading order, moves leftwards.
    let bidi = s.doc.para_at(&s.sel.focus).is_some_and(|p| s.doc.styles.resolve_para(&p.props).bidi);
    // The font, size and language of the text the table replaces, read before deleting it.
    let typing = s.typing_props();
    // The table replaces the selection: sized for where it goes once the selection is deleted, as
    // a selection across a section break leaves one section's properties.
    delete_selection(s)?;
    // A new revision, so the caret's column is read from the document after the deletion, not
    // from pages laid out before it.
    s.touch();
    let mut t = Table::new(rows, cols, table_width_at_caret(s));
    if style.is_some() {
        t.props.style = style;
    }
    if bidi {
        t.props.bidi_visual = true;
    }
    format_cell_marks(&mut t, &typing);
    let story = s.sel.focus.story;
    let path = insert_block_at_caret(s, Block::Table(t))?;
    let mut first = path.0.clone();
    first.extend([0, 0, 0]);
    s.sel = Selection::caret(Pos { story, path: Path(first), off: 0 });
    super::references::auto_caption(s, "table")?;
    // The table's path after a caption above it.
    let at = s.sel.focus.path.cell().map_or(path.0, |(tp, _, _)| tp.0);
    Ok(json!({"table": at}))
}

/// Text subsequently typed in each new cell takes its paragraph mark's formatting. Carry the
/// caret's direct font and size, and its proofing languages and no-proof flag.
/// Unset properties remain inherited, so the document and table styles can still supply them.
fn format_cell_marks(t: &mut Table, at: &CharProps) {
    for cell in t.rows.iter_mut().flat_map(|r| r.cells.iter_mut()) {
        for b in &mut cell.blocks {
            if let Block::Para(p) = std::sync::Arc::make_mut(b) {
                let mark = &mut p.mark;
                // The fonts, each with its theme slot.
                mark.overlay(&CharProps {
                    font: at.font.clone(),
                    font_ascii_theme: at.font_ascii_theme,
                    font_hansi_theme: at.font_hansi_theme,
                    font_cs: at.font_cs.clone(),
                    font_cs_theme: at.font_cs_theme,
                    font_ea: at.font_ea.clone(),
                    font_ea_theme: at.font_ea_theme,
                    ..Default::default()
                });
                for (to, from) in [(&mut mark.lang, &at.lang), (&mut mark.lang_bidi, &at.lang_bidi), (&mut mark.lang_ea, &at.lang_ea)] {
                    if from.is_some() {
                        to.clone_from(from);
                    }
                }
                if at.font_ea.is_some() || at.font_ea_theme.is_some() || at.hint_ea.is_some() {
                    mark.hint_ea = at.hint_ea;
                }
                if at.size.is_some() {
                    mark.size = at.size;
                }
                if at.size_cs.is_some() {
                    mark.size_cs = at.size_cs;
                }
                if at.no_proof.is_some() {
                    mark.no_proof = at.no_proof;
                }
            }
        }
    }
}

/// Minimal base64 (standard alphabet, padding optional, whitespace ignored).
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut n = 0;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        } as u32;
        buf = (buf << 6) | v;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((buf >> n) as u8);
            buf &= (1 << n) - 1;
        }
    }
    Some(out)
}

pub fn base64_encode(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for ch in b.chunks(3) {
        let n =
            (ch.first().copied().unwrap_or(0) as u32) << 16 | (ch.get(1).copied().unwrap_or(0) as u32) << 8 | ch.get(2).copied().unwrap_or(0) as u32;
        for i in 0..4 {
            if i <= ch.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub(crate) fn picture(s: &mut Session, v: &Value) -> CmdResult {
    let bytes = if let Some(d) = p::str(v, "data") {
        base64_decode(d).ok_or_else(|| CmdError::Params("bad base64 data".into()))?
    } else if let Some(path) = p::str(v, "path") {
        crate::io::read_file(path).map_err(CmdError::Failed)?
    } else {
        s.push_ui_request(json!({"open": "insertPicture"}));
        return sel_result(s);
    };
    let r = place_picture(s, bytes, p::f32(v, "width"), p::str(v, "alt").unwrap_or(""))?;
    // A picture added to a drawing canvas is part of it, not captioned on its own.
    if r.get("canvasMember").is_none() {
        super::references::auto_caption(s, "picture")?;
    }
    Ok(r)
}

/// Refuse a picture that would never be drawn, whose size can be read all the same (a TIFF with
/// JPEG strips): inserted, it was an empty frame.
pub(crate) fn readable(bytes: &[u8]) -> Result<(), CmdError> {
    match doc4me_geom::picture::probe(bytes) {
        Err(doc4me_geom::picture::Refusal::Unsupported(why)) => Err(CmdError::Failed(why.into())),
        _ => Ok(()),
    }
}

/// The media extension of encoded image bytes accepted by `image_size` (TIFF included).
pub(crate) fn image_ext(bytes: &[u8]) -> &'static str {
    match bytes.get(..4) {
        Some([0x89, b'P', b'N', b'G']) => "png",
        Some([0xFF, 0xD8, ..]) => "jpeg",
        Some([b'G', b'I', b'F', _]) => "gif",
        Some([b'R', b'I', b'F', b'F']) => "webp",
        Some([b'B', b'M', ..]) => "bmp",
        Some([b'I', b'I', 0x2A, 0x00]) | Some([b'M', b'M', 0x00, 0x2A]) => "tiff",
        _ => "png",
    }
}

/// Insert › Online Pictures: a Creative Commons picture the front end found (Openverse) and
/// downloaded, with a credit line under it ("“Title” by Creator is licensed under CC BY 2.0",
/// the title linked to the picture's page and the licence to its deed), as the licences ask.
/// WebP pictures become JPEG or PNG, which every Word reads.
fn online_picture(s: &mut Session, v: &Value) -> CmdResult {
    let Some(data) = p::str(v, "data") else {
        s.push_ui_request(json!({"open": "onlinePictures"}));
        return sel_result(s);
    };
    let mut bytes = base64_decode(data).ok_or_else(|| CmdError::Params("bad base64 data".into()))?;
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        bytes = webp_to_jpeg_or_png(&bytes)?;
    }
    let text = |k: &str| p::str(v, k).map(str::trim).filter(|t| !t.is_empty()).map(|t| t.chars().take(300).collect::<String>());
    let title = text("title");
    let creator = text("creator");
    let licence = text("license").map(|l| licence_name(&l, text("licenseVersion").as_deref()));
    let web = |k: &str| text(k).filter(|u| doc4me_doc::link::is_web_or_mail_link(u) && !u.starts_with("mailto:"));
    let alt = match (&title, &creator) {
        (Some(t), Some(c)) => format!("{t} by {c}"),
        (Some(t), None) => t.clone(),
        (None, Some(c)) => format!("Picture by {c}"),
        (None, None) => "Online picture".to_string(),
    };
    let mut r = place_picture(s, bytes, p::f32(v, "width"), &alt)?;
    // A picture added to a selected Drawing Canvas has no paragraph of its own to credit under.
    if p::bool(v, "attribution").unwrap_or(true)
        && r.get("canvasMember").is_none()
        && let Some(licence) = licence
    {
        let at = s.sel.focus.clone();
        let base = CharProps { size: Some(8.0), ..CharProps::default() };
        let linked = |url: Option<String>| CharProps { link: url, ..base.clone() };
        let mut para = Paragraph::new();
        let mut push = |text: &str, props: CharProps| {
            let off = para.len();
            let _ = para.insert_text(off, text, &props);
        };
        match &title {
            Some(t) => push(&format!("“{t}”"), linked(web("source"))),
            None => push("This picture", linked(web("source"))),
        }
        if let Some(c) = &creator {
            push(&format!(" by {c}"), base.clone());
        }
        push(" is licensed under ", base.clone());
        push(&licence, linked(web("licenseUrl")));
        push(".", base.clone());
        para.mark = base;
        let next = at.path.with_last(at.path.last() + 1);
        s.doc.insert_block(at.story, &next, Block::Para(para))?;
        r["attribution"] = json!(true);
    }
    Ok(r)
}

/// "CC BY-SA 4.0", "CC0 1.0", "Public Domain Mark 1.0" for an Openverse licence code.
fn licence_name(code: &str, version: Option<&str>) -> String {
    let code = code.to_ascii_lowercase();
    let name = match code.as_str() {
        "cc0" => "CC0".to_string(),
        "pdm" => "Public Domain Mark".to_string(),
        c if c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '+') => format!("CC {}", c.to_ascii_uppercase()),
        _ => "a Creative Commons licence".to_string(),
    };
    match version.filter(|v| v.len() <= 8 && v.chars().all(|c| c.is_ascii_digit() || c == '.')) {
        Some(v) => format!("{name} {v}"),
        None => name,
    }
}

/// A WebP picture as JPEG (or PNG when it has transparency), so older Word versions show it.
fn webp_to_jpeg_or_png(bytes: &[u8]) -> Result<Vec<u8>, CmdError> {
    let img =
        doc4me_geom::picture::decode(bytes, doc4me_geom::MAX_DECODED_BYTES).map_err(|e| CmdError::Failed(format!("not a readable picture: {e}")))?;
    let mut out = Vec::new();
    let mut cur = std::io::Cursor::new(&mut out);
    if img.color().has_alpha() {
        img.write_to(&mut cur, image::ImageFormat::Png)
    } else {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cur, 90).encode_image(&img.to_rgb8())
    }
    .map_err(|e| CmdError::Failed(format!("couldn't convert the picture: {e}")))?;
    Ok(out)
}

/// Insert › 3D Models: the model in a glTF binary, STL or OBJ file (`crate::model3d`) as a
/// picture, 3 inches wide unless `width` says otherwise. Without a file it asks the front end to
/// pick one.
fn model3d(s: &mut Session, v: &Value) -> CmdResult {
    let (bytes, name) = if let Some(d) = p::str(v, "data") {
        (base64_decode(d).ok_or_else(|| CmdError::Params("bad base64 data".into()))?, p::str(v, "name").unwrap_or("").to_string())
    } else if let Some(path) = p::str(v, "path") {
        (crate::io::read_file(path).map_err(CmdError::Failed)?, path.to_string())
    } else {
        s.push_ui_request(json!({"open": "insertModel3d"}));
        return sel_result(s);
    };
    // The file name, whichever system's separators the path has.
    let file = name.rsplit(['/', '\\']).next().unwrap_or("");
    let (stem, ext) = match file.rsplit_once('.') {
        Some((stem, ext)) => (stem, Some(ext.to_ascii_lowercase())),
        None => (file, None),
    };
    let mesh = crate::model3d::load(&bytes, ext.as_deref()).map_err(CmdError::Failed)?;
    let yaw = p::f32(v, "yaw").filter(|a| a.is_finite()).unwrap_or(-30.0);
    let pitch = p::f32(v, "pitch").filter(|a| a.is_finite()).unwrap_or(20.0).clamp(-90.0, 90.0);
    let png = crate::model3d::render(&mesh, 800, yaw, pitch);
    if png.is_empty() {
        return Err(CmdError::Failed("couldn't draw the model".into()));
    }
    let alt: String = if stem.is_empty() { "3D model" } else { stem }.chars().take(200).collect();
    let width = p::f32(v, "width").filter(|w| w.is_finite()).unwrap_or(216.0);
    let mut r = place_picture(s, png, Some(width), &alt)?;
    r["triangles"] = json!(mesh.triangles.len());
    Ok(r)
}

/// Insert › Online Video: a picture standing for a video on the web (`doc4me_doc::video`), the
/// poster frame given or drawn here, as wide as the video's player (never wider than the text
/// column). Without a `url` it asks the front end for Insert Video.
fn video(s: &mut Session, v: &Value) -> CmdResult {
    let Some(input) = p::str(v, "url") else {
        s.push_ui_request(json!({"open": "insertVideo"}));
        return sel_result(s);
    };
    let video = doc4me_doc::video::WebVideo::from_input(input).map_err(CmdError::Params)?;
    let poster = match p::str(v, "poster") {
        Some(d) => base64_decode(d).ok_or_else(|| CmdError::Params("bad base64 poster".into()))?,
        None => doc4me_render::video_poster(video.w, video.h),
    };
    let alt = match p::str(v, "title").map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => t.chars().take(1000).collect(),
        None => video.watch_url().unwrap_or_default(),
    };
    let width = video.w as f32 * 0.75;
    let mut r = place(s, poster, Some(width), &alt, Some(std::sync::Arc::new(video)))?;
    r["video"] = json!(true);
    Ok(r)
}

/// Insert › QR Code: `text` as a QR code picture (`crate::qr`, made here,
/// nothing sent anywhere) `size` points square, in a centred paragraph of its own, with the text
/// in a centred line under it (a link when it is a web or mail address). Text after the caret
/// moves to the paragraph after, with the paragraph's own alignment. One undo step.
fn qr_code(s: &mut Session, v: &Value) -> CmdResult {
    let text = crate::qr::clean(p::str(v, "text").unwrap_or("")).to_string();
    let ink = match p::str(v, "color") {
        Some(c) => Rgb::parse(c).ok_or_else(|| CmdError::Params(format!("bad color {c:?}: use RRGGBB")))?,
        None => Rgb::BLACK,
    };
    let size = p::f32(v, "size").unwrap_or(crate::qr::cm_to_pt(4.0)).clamp(18.0, 600.0);
    let caption = p::bool(v, "caption").unwrap_or(true);
    let logo = match p::str(v, "logo") {
        Some(data) => Some(crate::qr::Logo::from_base64(data).map_err(|e| CmdError::Params(e.to_string()))?),
        None => None,
    };
    let logo_size = p::f32(v, "logoSize").map_or(crate::qr::DEFAULT_LOGO_SIZE, |n| n.clamp(0.0, (crate::qr::LOGO_SIZES.len() - 1) as f32) as usize);
    let png = crate::qr::png_with(&text, [ink.0, ink.1, ink.2], crate::qr::PNG_TARGET, logo.as_ref().map(|l| (l, logo_size)))
        .map_err(|e| CmdError::Params(e.to_string()))?;
    // A caret inside a hyperlink (the right-click menu's case) puts the code after the link, not
    // in the middle of it.
    if s.sel.is_collapsed() {
        let at = s.sel.focus.clone();
        if let Some(end) = s.doc.para_at(&at).and_then(|p| {
            p.run_ranges().find(|(r, c)| r.start < at.off && at.off < r.end && c.link.as_deref().is_some_and(|l| !l.is_empty())).map(|(r, _)| r.end)
        }) {
            s.sel = Selection::caret(Pos { off: end, ..at });
        }
    }
    let at = delete_selection(s)?;
    let align = s.doc.para_at(&at).map(|p| p.props.align).ok_or_else(|| CmdError::Failed("no paragraph at caret".into()))?;
    // The code starts a paragraph of its own.
    let at = if at.off > 0 { super::split_para(s, &at)? } else { at };
    s.sel = Selection::caret(at.clone());
    let mut r = place_picture(s, png, Some(size), &text)?;
    set_align(s, &at, Some(Align::Center))?;
    if caption {
        let at = s.sel.focus.clone();
        let line = super::split_para(s, &at)?;
        set_align(s, &line, Some(Align::Center))?;
        let mut props = s.typing_props();
        props.ins = None;
        props.del = None;
        props.fmt_change = None;
        if doc4me_doc::link::is_web_or_mail_link(&text) {
            props.link = Some(text.clone());
            props.style = Some("Hyperlink".to_string());
        }
        let end = s.doc.insert_text(&line, &text, &props)?;
        s.sel = Selection::caret(end);
    }
    // What follows goes on in a paragraph aligned as before.
    let at = s.sel.focus.clone();
    let next = super::split_para(s, &at)?;
    set_align(s, &next, align)?;
    s.sel = Selection::caret(next);
    s.pending = Some(CharProps::default());
    r["qr"] = json!(text);
    Ok(r)
}

fn set_align(s: &mut Session, at: &Pos, align: Option<Align>) -> Result<(), CmdError> {
    let para = s.doc.para_mut(at.story, &at.path)?;
    para.props.align = align;
    para.touch();
    Ok(())
}

/// A picture file as the document keeps it: its bytes, its extension and its natural size in
/// points (pixels at 96 ppi, or a metafile's own frame). Refuses what can't be read.
pub(crate) fn picture_file(bytes: Vec<u8>) -> Result<(Vec<u8>, &'static str, (f32, f32)), CmdError> {
    if bytes.len() > 200 << 20 {
        return Err(CmdError::Failed("image is larger than 200 MB".into()));
    }
    let metafile = doc4me_render::metafile_size(&bytes);
    let size = match (&metafile, doc4me_render::image_size(&bytes)) {
        (Some((w, h, _)), _) => (*w, *h),
        (None, Some((pw, ph))) => (pw as f32 * 0.75, ph as f32 * 0.75),
        (None, None) => return Err(CmdError::Failed("not a supported image (PNG, JPEG, GIF, WebP, BMP, TIFF, WMF, EMF)".into())),
    };
    if metafile.is_none() {
        readable(&bytes)?;
    }
    let ext = metafile.map_or_else(|| image_ext(&bytes), |(_, _, ext)| ext);
    Ok((bytes, ext, size))
}

/// Insert an encoded image at the selection as an inline picture, `width` points wide (default:
/// its natural size at 96 ppi), never wider than the text column.
/// The caret ends after it, so what a script types or inserts next doesn't replace it; the app
/// selects one the person inserts.
fn place_picture(s: &mut Session, bytes: Vec<u8>, width: Option<f32>, alt: &str) -> CmdResult {
    place(s, bytes, width, alt, None)
}

fn place(s: &mut Session, bytes: Vec<u8>, width: Option<f32>, alt: &str, video: Option<std::sync::Arc<doc4me_doc::video::WebVideo>>) -> CmdResult {
    let (bytes, ext, (mut w, mut h)) = picture_file(bytes)?;
    // Fitted to the room where it goes: the table cell, the text box, the column.
    let max_w = room_at_caret(s);
    let key = s.doc.add_media(bytes, ext);
    if let Some(want) = width {
        // At most 22 inches: a huge width made the height of a tall picture infinite.
        let k = want.clamp(4.0, 1584.0) / w.max(1.0);
        w *= k;
        h *= k;
    }
    if w > max_w {
        h *= max_w / w;
        w = max_w;
    }
    let obj = InlineObject::Image { media: key.clone(), w, h, alt: alt.to_string(), float: Float::default(), crop: [0.0; 4], ole: None, video };
    // A selected Drawing Canvas takes it in.
    if let Some(i) = super::canvas::add_member(s, obj.clone())? {
        return Ok(json!({"media": key, "canvasMember": i}));
    }
    let props = s.typing_props();
    let at = delete_selection(s)?;
    let end = s.doc.insert_object(&at, obj, &props)?;
    s.sel = Selection::caret(end);
    Ok(json!({"media": key, "width": w, "height": h}))
}

/// Insert › Icons: a library icon (original artwork drawn in code, `doc4me_render::icon_lib`)
/// rendered to a PNG picture `size` points square (default 1 inch) in `color` (default black).
/// Without an `id` it lists the library (narrowed by `query` and `category`) and asks a front end
/// for its icon picker.
fn icon(s: &mut Session, v: &Value) -> CmdResult {
    use doc4me_render::icon_lib;
    let Some(id) = p::str(v, "id") else {
        let category = p::str(v, "category").and_then(icon_lib::Category::parse);
        let icons: Vec<Value> = icon_lib::search(p::str(v, "query").unwrap_or(""), category)
            .iter()
            .map(|i| json!({"id": i.id, "name": i.name, "category": i.category.name(), "keywords": i.keywords}))
            .collect();
        s.push_ui_request(json!({"open": "icons"}));
        return Ok(json!({"icons": icons}));
    };
    let icon = icon_lib::find(id).ok_or_else(|| CmdError::Params(format!("no icon \"{id}\" (insert.icon without an id lists them)")))?;
    let ink = match p::str(v, "color") {
        Some(c) => Rgb::parse(c).ok_or_else(|| CmdError::Params(format!("bad color \"{c}\": use RRGGBB")))?,
        None => Rgb::BLACK,
    };
    let size = p::f32(v, "size").unwrap_or(72.0).clamp(4.0, 1584.0);
    // About 300 pixels per inch, so it prints sharply.
    let px = (size * 300.0 / 72.0).round().clamp(64.0, 1024.0) as u32;
    let png = icon_lib::render(icon, px, ink).to_png();
    if png.is_empty() {
        return Err(CmdError::Failed("couldn't draw the icon".into()));
    }
    let mut r = place_picture(s, png, Some(size), icon.name)?;
    r["icon"] = json!(icon.id);
    Ok(r)
}

/// The `kind` parameter: one of Doc4Me's own kinds, or a standard DrawingML shape by its name
/// (`star24`, `flowChartDecision`).
pub(super) fn shape_kind(v: &Value) -> Result<ShapeKind, CmdError> {
    let raw = v.get("kind").cloned().unwrap_or(json!("rectangle"));
    let named = raw.as_str().and_then(ShapeKind::from_preset);
    serde_json::from_value(raw).or_else(|e| named.ok_or_else(|| CmdError::Params(e.to_string())))
}

fn shape(s: &mut Session, v: &Value) -> CmdResult {
    let kind = shape_kind(v)?;
    // The standard shapes are drawn for a square box.
    let w = p::f32(v, "width").unwrap_or(if matches!(kind, ShapeKind::Preset(_)) { 72.0 } else { 108.0 }).clamp(4.0, 2000.0);
    let h =
        p::f32(v, "height").unwrap_or(if kind == ShapeKind::Line { 1.0 } else { 72.0 }).clamp(if kind.is_connector() { 0.0 } else { 1.0 }, 2000.0);
    let fill = match p::str(v, "fill") {
        Some(c) => Rgb::parse(c),
        None if kind.is_open() || matches!(kind, ShapeKind::Preset(id) if id.is_lines()) => None,
        None => Some(Rgb(0x15, 0x60, 0x82)),
    };
    // Arrowheads on lines and connectors.
    let (arrow_start, arrow_end) = match p::str(v, "arrow") {
        Some("end") => (false, true),
        Some("start") => (true, false),
        Some("both") => (true, true),
        Some("none") | None => (false, false),
        Some(x) => return Err(CmdError::Params(format!("`arrow`: none, start, end or both, not `{x}`"))),
    };
    let extra = doc4me_doc::connector::ShapeExtra { arrow_start, arrow_end, ..Default::default() };
    // Connectors float in front of the text, so they can be glued to floating shapes.
    let float = if kind.is_connector() {
        Float { wrap: Wrap::InFrontOfText, z_order: super::objects::top_of_stack(&s.doc), ..Default::default() }
    } else {
        Float { wrap: Wrap::Inline, ..Default::default() }
    };
    let stroke = p::str(v, "stroke").and_then(Rgb::parse).or(Some(Rgb(0x0E, 0x40, 0x5A)));
    let obj =
        InlineObject::Shape { kind, w, h, fill, stroke, stroke_width: 1.0, float, story: None, freeform: None, effects: Default::default(), extra };
    // A selected Drawing Canvas takes it in (and stays selected for the next one).
    if super::canvas::add_member(s, obj.clone())?.is_some() {
        return sel_result(s);
    }
    // A new shape goes beside what is selected and never replaces it, as in Word: the shape just
    // inserted (which is selected) stays, and so does selected text. (A picture does replace the
    // selection, as in Word.)
    let props = s.typing_props();
    let (_, at) = s.sel.ordered();
    let end = s.doc.insert_object(&at, obj, &props)?;
    s.sel = Selection { anchor: at, focus: end };
    sel_result(s)
}

fn text_box(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::str(v, "text").unwrap_or("").to_string();
    let w = p::f32(v, "width").unwrap_or(144.0).clamp(18.0, 2000.0);
    let h = p::f32(v, "height").unwrap_or(72.0).clamp(18.0, 2000.0);
    let id = s.doc.add_part(PartKind::TextBox, vec![para_block(Paragraph::with_text(&text, CharProps::default()))]);
    let obj = InlineObject::Shape {
        kind: ShapeKind::TextBox,
        w,
        h,
        fill: Some(Rgb::WHITE),
        stroke: Some(Rgb::BLACK),
        stroke_width: 0.75,
        float: Float::default(),
        story: Some(id),
        freeform: None,
        effects: Default::default(),
        extra: Default::default(),
    };
    // A selected Drawing Canvas takes it in; otherwise it goes at the caret.
    if super::canvas::add_member(s, obj.clone())?.is_none() {
        let props = s.typing_props();
        let at = delete_selection(s)?;
        s.doc.insert_object(&at, obj, &props)?;
    }
    // Like Word, type straight into the new box.
    s.sel = Selection::caret(s.doc.end_of(StoryRef::Part(id)));
    Ok(json!({"story": id}))
}

/// Places a link can point to inside the document, excluding hidden bookmarks.
fn link_targets(s: &mut Session, _: &Value) -> CmdResult {
    let headings: Vec<Value> =
        super::references::headings(s).into_iter().map(|(block, level, text, _)| json!({"block": block, "level": level, "text": text})).collect();
    let mut bookmarks = Vec::new();
    for (name, _) in s.doc.bookmarks() {
        if !name.starts_with('_') && !bookmarks.contains(&name) {
            bookmarks.push(name);
        }
    }
    Ok(json!({"top": true, "headings": headings, "bookmarks": bookmarks}))
}

/// Resolve an internal link destination. A heading gets a hidden `_Toc` bookmark so the
/// destination survives saving and opening in other word processors.
fn place_target(s: &mut Session, v: &Value) -> Result<Option<(String, String)>, CmdError> {
    if p::bool(v, "top") == Some(true) {
        return Ok(Some(("#_top".into(), "Top of the Document".into())));
    }
    if let Some(name) = p::str(v, "bookmark") {
        if !s.doc.bookmarks().iter().any(|(n, _)| n == name) {
            return Err(CmdError::Params(format!("no bookmark `{name}`")));
        }
        return Ok(Some((format!("#{name}"), name.to_string())));
    }
    if let Some(block) = p::u64(v, "heading") {
        let Some((i, _, text, lead)) = super::references::headings(s).into_iter().find(|h| h.0 as u64 == block) else {
            return Err(CmdError::Params(format!("block {block} is not a heading")));
        };
        let name = super::references::toc_bookmark(s, i, lead)?;
        return Ok(Some((format!("#{name}"), text)));
    }
    Ok(None)
}

fn link(s: &mut Session, v: &Value) -> CmdResult {
    let (url, label) = match p::str(v, "url") {
        Some(url) => (url.to_string(), url.to_string()),
        None => match place_target(s, v)? {
            Some(t) => t,
            None => {
                s.push_ui_request(json!({"open": "link"}));
                return sel_result(s);
            }
        },
    };
    if url.is_empty() || url.len() > 4096 {
        return Err(CmdError::Params("`url` must be non-empty and at most 4096 UTF-8 bytes".into()));
    }
    let tip = p::str(v, "tooltip").map(str::trim).filter(|t| !t.is_empty());
    if tip.is_some_and(|t| t.len() > 4096) {
        return Err(CmdError::Params("`tooltip` must be at most 4096 UTF-8 bytes".into()));
    }
    let info = tip.map(|t| std::sync::Arc::new(doc4me_doc::props::LinkInfo { tooltip: Some(t.to_string()), ..Default::default() }));
    let style = Some("Hyperlink".to_string());
    if s.sel.is_collapsed() {
        let text = p::str(v, "text").filter(|t| !t.is_empty()).unwrap_or(&label).to_string();
        let mut props = s.typing_props();
        if !text.is_empty() {
            crate::cmd::mark_inline_insertion(s, &mut props);
        }
        (props.link, props.link_info) = (Some(url.clone()), info);
        props.style = style;
        let at = s.sel.focus.clone();
        let end = s.doc.insert_text(&at, &text, &props)?;
        s.sel = Selection::caret(end);
        s.pending = Some(CharProps::default());
    } else if let Some(text) = retyped_text(s, v) {
        // Text to display changed: the selection is retyped with it, then linked (as in Word).
        crate::cmd::paste_text(s, &text)?;
        let end = s.sel.focus.clone();
        let start = Pos { off: end.off.saturating_sub(text.len()), ..end.clone() };
        s.doc.format_range(&start, &end, &|c| {
            (c.link, c.link_info) = (Some(url.clone()), info.clone());
            c.style = style.clone();
        })?;
        s.sel = Selection::caret(end);
        s.pending = Some(CharProps::default());
    } else {
        // A Text to display that differs from the selection but can't retype it is not applied:
        // the caller is told so rather than left to think it was.
        let kept = p::str(v, "text").is_some_and(|t| !t.is_empty() && one_line_selection(s) != Some(t) && s.selected_text() != t);
        for (a, b) in s.selected_pieces() {
            s.doc.format_range(&a, &b, &|c| {
                (c.link, c.link_info) = (Some(url.clone()), info.clone());
                c.style = style.clone();
            })?;
        }
        if kept {
            const KEPT: &str = "Text to display was not applied: the selection is linked with its own text.";
            s.status = KEPT.into();
            let mut out = sel_result(s)?;
            out["warning"] = json!(KEPT);
            return Ok(out);
        }
    }
    sel_result(s)
}

/// A hyperlink the document has.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkHere {
    /// All of its text, in one paragraph.
    pub from: Pos,
    pub to: Pos,
    pub url: String,
    pub tooltip: Option<String>,
}

/// The hyperlink the caret is in (not at one of its ends), or the one all of the selection is in.
pub fn link_here(s: &Session) -> Option<LinkHere> {
    let (a, b) = s.sel.ordered();
    if a.story != b.story || a.path != b.path || s.column_segments().is_some_and(|segs| !segs.is_empty()) {
        return None;
    }
    let p = s.doc.para(a.story, &a.path)?;
    let (from, to) = if a.off == b.off { (p.prev_boundary(a.off), p.next_boundary(a.off)) } else { (a.off, b.off) };
    if from >= to || (a.off == b.off && (from == a.off || to == a.off)) {
        return None;
    }
    // The runs with their places: the link is the stretch of neighbours that go to the same place.
    let mut found: Option<(usize, usize, &str, Option<&str>)> = None;
    let mut start = 0_usize;
    for run in &p.runs {
        let end = start.saturating_add(run.len);
        let link = run.props.link.as_deref().filter(|l| !l.is_empty());
        found = match (found, link) {
            (Some((x, y, url, tip)), Some(l)) if y == start && l == url && run.props.link_tooltip() == tip => Some((x, end, url, tip)),
            (Some(f), _) if f.0 <= from && f.1 >= to => return Some(link_there(&a, f)),
            (_, Some(l)) => Some((start, end, l, run.props.link_tooltip())),
            (_, None) => None,
        };
        start = end;
    }
    found.filter(|f| f.0 <= from && f.1 >= to).map(|f| link_there(&a, f))
}

fn link_there(at: &Pos, (from, to, url, tip): (usize, usize, &str, Option<&str>)) -> LinkHere {
    LinkHere { from: Pos { off: from, ..at.clone() }, to: Pos { off: to, ..at.clone() }, url: url.into(), tooltip: tip.map(str::to_string) }
}

/// The text stays and goes nowhere: all of the link the caret or the selection is in, else the links
/// in the selection.
fn remove_link(s: &mut Session, _: &Value) -> CmdResult {
    let plain = |c: &mut CharProps| {
        c.set_link(None);
        if c.style.as_deref() == Some("Hyperlink") {
            c.style = None;
        }
    };
    match link_here(s) {
        Some(l) => {
            s.doc.format_range(&l.from, &l.to, &plain)?;
            if let Some(pending) = s.pending.as_mut() {
                plain(pending);
            }
            sel_result(s)
        }
        None => super::format::apply(s, &plain),
    }
}

/// What can't stand in one line of text: breaks, and pictures or fields.
const NOT_ONE_LINE: [char; 7] = {
    use doc4me_doc::para::{COLUMN_BREAK, LINE_BREAK, OBJ, PAGE_BREAK};
    [LINE_BREAK, '\r', '\u{2029}', '\u{b}', PAGE_BREAK, COLUMN_BREAK, OBJ]
};

/// The raw text of the selection when it is one run of one paragraph without breaks, pictures or fields.
fn one_line_selection(s: &Session) -> Option<&str> {
    // A column (block) selection has both ends in one paragraph but holds a piece of each line it
    // covers: it isn't one line of text.
    if s.column_segments().is_some_and(|segs| !segs.is_empty()) {
        return None;
    }
    let (a, b) = s.sel.ordered();
    if a.story != b.story || a.path != b.path {
        return None;
    }
    s.doc.para(a.story, &a.path)?.text.get(a.off..b.off).filter(|t| !t.contains(NOT_ONE_LINE))
}

/// Whether the selection is plain text in one line of one paragraph: otherwise (as Word shows
/// `<<Selection in Document>>`) Text to display can't show it and linking keeps its content.
pub fn selection_is_one_line(s: &Session) -> bool {
    one_line_selection(s).is_some()
}

/// The `text` to retype a selection with before linking it: only when it differs from the selected
/// text and both fit in one line of one paragraph without pictures or fields, outside any field's
/// result. Otherwise (as Word shows `<<Selection in Document>>`) the selection keeps its text.
fn retyped_text(s: &Session, v: &Value) -> Option<String> {
    let text = p::str(v, "text").filter(|t| !t.is_empty() && t.len() <= 4096)?;
    if text.contains(NOT_ONE_LINE) {
        return None;
    }
    let shown = one_line_selection(s)?;
    if shown == text {
        return None;
    }
    let (a, b) = s.sel.ordered();
    // A selection in a field's result (between its markers, which it doesn't hold) is retyped by
    // the next update of the field, not here.
    if s.doc.field_ranges(a.story).iter().any(|r| r.start < b && a <= r.end) {
        return None;
    }
    Some(text.to_string())
}
/// Whether `name` can name a bookmark: starts with a letter or underscore, contains only letters (with the
/// marks Thai and other scripts write over them), digits or underscores, and is at most 40 characters. Word allows leading underscores for hidden bookmarks (_Toc, _Ref).
pub fn bookmark_name_ok(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_' || matches!(c, '\u{E47}'..='\u{E4E}'))
        && name.chars().count() <= 40
}

pub(crate) fn bookmark_end_in_paragraph(para: &doc4me_doc::Paragraph, name: &str, after: Option<usize>) -> Option<usize> {
    para.objects_with_offsets().find_map(|(off, obj)| {
        (after.is_none_or(|start| off > start) && matches!(obj, InlineObject::BookmarkEnd { name: found } if found == name)).then_some(off)
    })
}

fn bookmark(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "name")?.trim().to_string();
    if !bookmark_name_ok(&name) {
        return Err(CmdError::Params(
            "bookmark names start with a letter or underscore, contain only letters, numbers or underscores, and have at most 40 characters".into(),
        ));
    }
    // Replace an existing bookmark of the same name.
    remove_bookmark(s, &name)?;
    let (a, b) = s.sel.ordered();
    let props = CharProps::default();
    let end = s.doc.insert_object(&b, InlineObject::BookmarkEnd { name: name.clone() }, &props)?;
    s.doc.insert_object(&a, InlineObject::BookmarkStart { name: name.clone() }, &props)?;
    let _ = end;
    sel_result(s)
}

fn delete_bookmark(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "name")?.trim();
    if !remove_bookmark(s, name)? {
        return Err(CmdError::Params(format!("no bookmark `{name}`")));
    }
    sel_result(s)
}

/// Where bookmark `name` is: see [`bookmark_span`]. `None` when there is no such bookmark.
pub fn bookmark_range(doc: &doc4me_doc::Document, name: &str) -> Option<(Pos, Pos)> {
    let (_, start) = doc.bookmarks().into_iter().find(|(n, _)| n == name)?;
    Some(bookmark_span(doc, name, &start))
}

/// The text of bookmark `name` whose start mark is at `start`: from just after that mark to its
/// end mark — in a later paragraph when it spans several (the start again when it has no end).
fn bookmark_span(doc: &doc4me_doc::Document, name: &str, start: &Pos) -> (Pos, Pos) {
    let from = Pos { off: start.off.saturating_add(doc4me_doc::para::OBJ.len_utf8()), ..start.clone() };
    let end = doc.para_paths(start.story).into_iter().skip_while(|p| *p != start.path).find_map(|path| {
        let para = doc.para(start.story, &path)?;
        let off = bookmark_end_in_paragraph(para, name, (path == start.path).then_some(start.off))?;
        Some(Pos { story: start.story, path, off })
    });
    let end = end.unwrap_or_else(|| from.clone());
    (from, end)
}

/// Remove a bookmark's marks in any story while keeping the selection on the same text.
fn remove_bookmark(s: &mut Session, name: &str) -> Result<bool, CmdError> {
    let mark_len = doc4me_doc::para::OBJ.len_utf8();
    let mut found = false;
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k))).collect();
    for story in stories {
        for path in s.doc.para_paths(story) {
            let Some(para) = s.doc.para(story, &path) else { continue };
            let mut marks = Vec::new();
            for off in para.object_offsets() {
                match para.object_at(off) {
                    Some(InlineObject::BookmarkStart { name: mark }) if mark == name => {
                        found = true;
                        marks.push(off);
                    }
                    Some(InlineObject::BookmarkEnd { name: mark }) if mark == name => marks.push(off),
                    _ => {}
                }
            }
            if marks.is_empty() {
                continue;
            }
            let para = s.doc.para_mut(story, &path)?;
            for off in marks.into_iter().rev() {
                para.delete(off, off + mark_len)?;
                for at in [&mut s.sel.anchor, &mut s.sel.focus] {
                    if at.story == story && at.path == path && at.off > off {
                        at.off = at.off.saturating_sub(mark_len);
                    }
                }
            }
        }
    }
    s.clamp_selection();
    Ok(found)
}

fn slot_of(slot: doc4me_layout::HfSlot, set: &doc4me_doc::section::HeaderSet) -> Option<u32> {
    match slot {
        doc4me_layout::HfSlot::First => set.first,
        doc4me_layout::HfSlot::Even => set.even,
        doc4me_layout::HfSlot::Default => set.default,
    }
}

fn slot_of_mut(slot: doc4me_layout::HfSlot, set: &mut doc4me_doc::section::HeaderSet) -> &mut Option<u32> {
    match slot {
        doc4me_layout::HfSlot::First => &mut set.first,
        doc4me_layout::HfSlot::Even => &mut set.even,
        doc4me_layout::HfSlot::Default => &mut set.default,
    }
}

/// The header (or footer) of the caret's section in the slot the caret's page uses (first page,
/// even page or the default), made when there is none: with Different First Page on, a header
/// inserted on page 1 is the one page 1 shows.
fn hf_part(s: &mut Session, header: bool) -> u32 {
    let block = super::hf::section_end_of_focus(s);
    let layout = s.layout();
    let page = if s.sel.focus.story == StoryRef::Body { layout.page_of(&s.sel.focus) } else { Some(s.page_hint) };
    let slot = page.and_then(|pg| layout.pages.get(pg)).map(|pg| pg.hf_slot).unwrap_or_default();
    let sections = s.doc.sections();
    let sect = sections.iter().find(|(end, _)| block <= *end).or_else(|| sections.last()).map(|(_, section)| *section);
    let existing = sect.and_then(|sect| slot_of(slot, if header { &sect.headers } else { &sect.footers }));
    if let Some(id) = existing.filter(|id| s.doc.parts.contains_key(id)) {
        return id;
    }
    let style = if header { "Header" } else { "Footer" };
    let id = s.doc.add_part(if header { PartKind::Header } else { PartKind::Footer }, vec![para_block(Paragraph::new().styled(style))]);
    let sect = s.doc.section_mut(block);
    *slot_of_mut(slot, if header { &mut sect.headers } else { &mut sect.footers }) = Some(id);
    s.new_header_parts.push(id);
    id
}

/// The header (or footer) shown on the caret's page/section (including an inherited one from an
/// earlier section), or a newly created one in the caret's section if none exists yet.
fn shown_or_create_hf_part(s: &mut Session, header: bool) -> u32 {
    let sec = super::hf::section_of_focus(s);
    let slot = {
        let layout = s.layout();
        let page = if s.sel.focus.story == StoryRef::Body { layout.page_of(&s.sel.focus) } else { Some(s.page_hint) };
        page.and_then(|pg| layout.pages.get(pg)).map(|pg| pg.hf_slot).unwrap_or_default()
    };
    let sections = s.doc.sections();
    if let Some(id) = sections
        .iter()
        .take(sec + 1)
        .rev()
        .find_map(|(_, sp)| slot_of(slot, if header { &sp.headers } else { &sp.footers }))
        .filter(|id| s.doc.parts.contains_key(id))
    {
        return id;
    }
    hf_part(s, header)
}

fn create_hf(s: &mut Session, v: &Value, header: bool) -> CmdResult {
    let made = s.new_header_parts.len();
    let id = match p::u64(v, "page") {
        Some(page) => {
            let page = usize::try_from(page).unwrap_or(usize::MAX);
            s.page_hint = page;
            page_hf_part(s, page, header)?
        }
        None => hf_part(s, header),
    };
    if s.new_header_parts.len() == made {
        s.only_read();
    }
    s.sel = Selection::caret(s.doc.end_of(StoryRef::Part(id)));
    Ok(json!({"story": id}))
}

/// The story displayed by the page for its selected header/footer slot, if one exists.
fn shown_hf(s: &mut Session, page: usize, header: bool) -> Result<Option<u32>, CmdError> {
    let layout = s.layout();
    let page = layout.pages.get(page).ok_or_else(|| CmdError::Params(format!("no page {page}")))?;
    let id = if header { page.header_story } else { page.footer_story };
    Ok(id.filter(|id| s.doc.parts.contains_key(id)))
}

fn page_hf_part(s: &mut Session, page: usize, header: bool) -> Result<u32, CmdError> {
    let layout = s.layout();
    let pg = layout.pages.get(page).ok_or_else(|| CmdError::Params(format!("no page {page}")))?;
    let shown = if header { pg.header_story } else { pg.footer_story };
    if let Some(id) = shown.filter(|id| s.doc.parts.contains_key(id)) {
        return Ok(id);
    }
    let slot = pg.hf_slot;
    let block = s.doc.sections().first().map(|(end, _)| *end).unwrap_or(0);
    let style = if header { "Header" } else { "Footer" };
    let kind = if header { PartKind::Header } else { PartKind::Footer };
    let id = s.doc.add_part(kind, vec![para_block(Paragraph::new().styled(style))]);
    let section = s.doc.section_mut(block);
    let set = if header { &mut section.headers } else { &mut section.footers };
    match slot {
        doc4me_layout::HfSlot::First => set.first = Some(id),
        doc4me_layout::HfSlot::Even => set.even = Some(id),
        doc4me_layout::HfSlot::Default => set.default = Some(id),
    }
    s.new_header_parts.push(id);
    Ok(id)
}

fn new_empty_headers(s: &Session) -> Vec<u32> {
    s.new_header_parts
        .iter()
        .copied()
        .filter(|id| {
            s.doc.parts.get(id).is_some_and(|part| {
                matches!(part.kind, PartKind::Header | PartKind::Footer)
                    && part.blocks.len() == 1
                    && part.blocks.first().is_some_and(|b| matches!(&**b, Block::Para(p) if p.text.is_empty() && p.objects.is_empty()))
            })
        })
        .collect()
}

/// Takes every header and footer out of the document: the default, first-page and even-page slot
/// of every section, and the parts themselves, wherever the caret is. Whether anything was taken.
pub(crate) fn remove_all_headers_footers(doc: &mut doc4me_doc::Document) -> bool {
    let mut ids: Vec<u32> = doc.parts.iter().filter(|(_, p)| matches!(p.kind, PartKind::Header | PartKind::Footer)).map(|(id, _)| *id).collect();
    // A slot whose part is already gone goes too.
    for (_, sec) in doc.sections() {
        for set in [&sec.headers, &sec.footers] {
            ids.extend([set.default, set.first, set.even].into_iter().flatten());
        }
    }
    ids.sort_unstable();
    ids.dedup();
    strip_headers(doc, &ids)
}

/// Takes headers/footers `ids` out of the document and every section that refers to them;
/// whether anything was taken away: a part removed or a section's slot cleared (a slot may refer
/// to a part that is already gone or is no header or footer: the slot is cleared, but only header
/// and footer parts are removed).
fn strip_headers(doc: &mut doc4me_doc::Document, ids: &[u32]) -> bool {
    if ids.is_empty() {
        return false;
    }
    let clear = |set: &mut doc4me_doc::section::HeaderSet| {
        let mut cleared = false;
        for slot in [&mut set.default, &mut set.first, &mut set.even] {
            if slot.is_some_and(|id| ids.contains(&id)) {
                *slot = None;
                cleared = true;
            }
        }
        cleared
    };
    let mut any = clear(&mut doc.last_section.headers);
    any |= clear(&mut doc.last_section.footers);
    for path in doc.para_paths(StoryRef::Body) {
        if doc.para(StoryRef::Body, &path).is_some_and(|p| p.section.is_some())
            && let Ok(p) = doc.para_mut(StoryRef::Body, &path)
            && let Some(sec) = p.section.as_mut()
        {
            any |= clear(&mut sec.headers);
            any |= clear(&mut sec.footers);
        }
    }
    // A slot may name a part that isn't a header or footer (a note, say): the slot goes, the
    // part stays.
    for id in ids {
        if doc.parts.get(id).is_some_and(|p| matches!(p.kind, PartKind::Header | PartKind::Footer)) {
            any |= doc.parts.remove(id).is_some();
        }
    }
    any
}

/// The document as saved: without the headers/footers just made and still empty, so an unwritten
/// one is never saved (`None` when there are none, to save the document as it is).
pub(crate) fn saved_copy(s: &Session) -> Option<doc4me_doc::Document> {
    let ids = new_empty_headers(s);
    if ids.is_empty() {
        return None;
    }
    let mut doc = s.doc.clone();
    strip_headers(&mut doc, &ids).then_some(doc)
}

/// Remove the first-page variant while it is being edited, keeping the other page variants.
fn remove_first_hf(s: &mut Session, header: bool) -> Result<bool, CmdError> {
    let StoryRef::Part(story) = s.sel.focus.story else { return Ok(false) };
    let page = s.page_hint;
    let layout = s.layout();
    let Some(page) = layout.pages.get(page) else { return Ok(false) };
    let shown = if header { page.header_story } else { page.footer_story };
    if page.hf_slot != doc4me_layout::HfSlot::First || shown != Some(story) {
        return Ok(false);
    }
    let index = page.section;
    let sections = s.doc.sections();
    let Some(&(end, _)) = sections.get(index) else { return Ok(false) };
    let last = index + 1 == sections.len();
    let inherits_first = sections[..index].iter().any(|(_, sec)| if header { sec.headers.first.is_some() } else { sec.footers.first.is_some() });
    // An absent slot would show the previous section's first-page story again.
    let replacement = if inherits_first {
        let (kind, style) = if header { (PartKind::Header, "Header") } else { (PartKind::Footer, "Footer") };
        Some(s.doc.add_part(kind, vec![para_block(Paragraph::new().styled(style))]))
    } else {
        None
    };
    let section = if last { &mut s.doc.last_section } else { s.doc.section_mut(end) };
    let set = if header { &mut section.headers } else { &mut section.footers };
    set.first = replacement;
    s.sel = s.hf_return.take().unwrap_or_else(|| Selection::caret(s.doc.start_of(StoryRef::Body)));
    Ok(true)
}

/// Three independently editable cells spanning the section's text width.
fn three_column_hf(s: &Session, style: &str) -> doc4me_doc::Blocks {
    let block = s.sel.focus.path.0.first().copied().unwrap_or(0) as usize;
    // The section `section_mut` would pick, read without making anything unique.
    let sections = s.doc.sections();
    let own = sections.iter().position(|(end, _)| block <= *end).filter(|i| i + 1 < sections.len()).and_then(|i| sections.get(i));
    let width = own.map_or_else(|| s.doc.last_section.text_width(), |(_, sec)| sec.text_width());
    let mut table = doc4me_doc::Table::new(1, 3, width);
    table.props.style = Some("TableNormal".into());
    table.props.width = Some(width);
    table.props.fixed = true;
    // Explicit nil borders also override borders inherited from the document's table style.
    table.props.borders = Some(doc4me_doc::props::Borders::all(doc4me_doc::props::Border::default()));
    for row in &mut table.rows {
        for (cell, align) in row.cells.iter_mut().zip([Align::Left, Align::Center, Align::Right]) {
            let mut para = Paragraph::new().styled(style);
            para.props.align = Some(align);
            cell.blocks = vec![para_block(para)];
        }
    }
    // Keep a trailing paragraph so the story can also be edited after the table.
    vec![std::sync::Arc::new(Block::Table(table)), para_block(Paragraph::new().styled(style))]
}

fn header_footer(s: &mut Session, v: &Value, header: bool) -> CmdResult {
    let id = hf_part(s, header);
    let style = if header { "Header" } else { "Footer" };
    if let Some(text) = p::str(v, "text") {
        let blocks = text.split('\n').map(|l| para_block(Paragraph::with_text(l, CharProps::default()).styled(style))).collect();
        s.doc.set_story(StoryRef::Part(id), blocks)?;
    } else if p::str(v, "preset") == Some("blankThree") {
        let blocks = three_column_hf(s, style);
        s.doc.set_story(StoryRef::Part(id), blocks)?;
    } else if let Some(preset) = p::str(v, "preset") {
        let mut para = Paragraph::new().styled(style);
        match preset {
            "title" => {
                para.insert_text(0, if s.doc.core.title.is_empty() { "[Document title]" } else { &s.doc.core.title }, &CharProps::default())?;
                para.props.align = Some(Align::Center);
            }
            "pageNumber" => {
                para.props.align = Some(Align::Center);
                para.insert_object(
                    0,
                    InlineObject::Field { instr: "PAGE".into(), result: "1".into(), locked: false, dirty: false, code: false, form: None },
                    &CharProps::default(),
                )?;
            }
            _ => {
                para.insert_text(0, "[Type here]", &CharProps::default())?;
            }
        }
        s.doc.set_story(StoryRef::Part(id), vec![para_block(para)])?;
    }
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Part(id)));
    Ok(json!({"story": id}))
}

/// Edit the header or footer shown on `page`, or at the caret's current body position.
fn edit_hf(s: &mut Session, v: &Value, header: bool) -> CmdResult {
    let mut page = p::u64(v, "page").map(|page| usize::try_from(page).unwrap_or(usize::MAX));
    if page.is_none() && s.sel.focus.story == StoryRef::Body {
        // The caret's page: with Different First Page on, page 1 edits its own header.
        let focus = s.sel.focus.clone();
        page = s.layout().page_of(&focus);
    }
    let shown = match page {
        Some(page) => shown_hf(s, page, header)?,
        None => {
            // The caret's section's own, else the one it is linked to from a section before it, as
            // layout shows it: editing that one keeps the link.
            let section = super::hf::section_of_focus(s);
            let sections = s.doc.sections();
            let set = sections.iter().take(section + 1).rev().find_map(|(_, sp)| if header { sp.headers.default } else { sp.footers.default });
            set.filter(|id| s.doc.parts.contains_key(id))
        }
    };
    let Some(id) = shown else {
        // None yet: made by the mutating command, so it is an undo step and protection applies.
        let cmd = if header { "insert.createHeader" } else { "insert.createFooter" };
        let params = page.map_or_else(|| json!({}), |page| json!({ "page": page }));
        return s.run(cmd, &params);
    };
    if let Some(page) = page {
        s.page_hint = page;
    }
    s.sel = Selection::caret(s.doc.end_of(StoryRef::Part(id)));
    Ok(json!({"story": id}))
}

fn page_number(s: &mut Session, v: &Value) -> CmdResult {
    let position = p::str(v, "position").unwrap_or("bottom");
    let align = match p::str(v, "align").unwrap_or("center") {
        "left" => Align::Left,
        "right" => Align::Right,
        _ => Align::Center,
    };
    let x_of_y = p::str(v, "format").is_some_and(|f| f.contains("of"));
    let field = InlineObject::Field { instr: "PAGE".into(), result: "1".into(), locked: false, dirty: false, code: false, form: None };
    if position == "current" {
        // With AutoFormat on, the page numbers show Thai digits.
        super::format::auto_thai_page_numbers(s);
        insert_inline_field(s, field, s.typing_props())?;
        return sel_result(s);
    }
    let header = position == "top";
    let id = shown_or_create_hf_part(s, header);
    let story = StoryRef::Part(id);
    let style = if header { "Header" } else { "Footer" };
    let numpages = super::format::auto_field_instr(s, "NUMPAGES");
    let mut para = page_number_paragraph(style, align, x_of_y, &numpages)?;
    if story_has_page_field(&s.doc, story, None) {
        // Only a paragraph generated by this command can be replaced. User text and fields in
        // tables or text boxes remain untouched.
        let generated = s.doc.story(story).and_then(|blocks| {
            blocks.iter().enumerate().find_map(|(i, block)| {
                let Block::Para(existing) = &**block else { return None };
                let Some(align @ (Align::Left | Align::Center | Align::Right)) = existing.props.align else { return None };
                [false, true]
                    .into_iter()
                    .any(|x_of_y| {
                        page_number_paragraph(style, align, x_of_y, &numpages)
                            .is_ok_and(|mut sample| matches_generated_page_number(&mut sample, existing))
                    })
                    .then_some((i, existing))
            })
        });
        if let Some((i, existing)) = generated
            && !story_has_page_field(&s.doc, story, Some(i))
        {
            para.mark = existing.mark.clone();
            para.rev = existing.rev;
            copy_page_number_results(&mut para, existing);
            if !matches_generated_page_number(&mut para, existing) {
                // Only change the section numbering when replacing an existing generated number.
                super::format::auto_thai_page_numbers(s);
                let block = s.doc.story_mut(story)?.get_mut(i).ok_or_else(|| CmdError::Failed("page-number paragraph is missing".into()))?;
                *block = para_block(para);
            }
        }
        return Ok(json!({"story": id}));
    }
    // With AutoFormat on, the page numbers show Thai digits. Do this only when adding a number or
    // changing one already generated here; a command that merely finds an existing user field
    // or repeats the same generated number is a true no-op.
    super::format::auto_thai_page_numbers(s);
    let blocks = s.doc.story_mut(story)?;
    if let [block] = blocks.as_slice()
        && let Block::Para(existing) = &**block
    {
        let mut placeholder = Paragraph::new().styled(style);
        placeholder.mark = existing.mark.clone();
        if *existing == placeholder {
            para.mark = existing.mark.clone();
            blocks.clear();
        }
    }
    blocks.push(para_block(para));
    Ok(json!({"story": id}))
}

/// PAGE fields anywhere in this story, including nested tables and text boxes.
fn story_has_page_field(doc: &doc4me_doc::Document, story: StoryRef, except: Option<usize>) -> bool {
    let Some(blocks) = doc.story(story) else { return false };
    let mut seen = BTreeSet::from([story]);
    let mut pending: Vec<&Block> = blocks.iter().enumerate().filter(|(i, _)| Some(*i) != except).map(|(_, block)| &**block).collect();
    while let Some(block) = pending.pop() {
        let para = match block {
            Block::Para(para) => para,
            Block::Table(table) => {
                pending.extend(table.rows.iter().flat_map(|row| &row.cells).flat_map(|cell| &cell.blocks).map(|block| &**block));
                continue;
            }
        };
        for object in &para.objects {
            if matches!(object, InlineObject::Field { instr, .. } | InlineObject::FieldStart { instr, .. }
                if instr.split_whitespace().next().is_some_and(|name| name.eq_ignore_ascii_case("PAGE")))
            {
                return true;
            }
            for id in object.text_boxes() {
                if let Some(part) = doc.parts.get(&id).filter(|part| part.kind == PartKind::TextBox)
                    && seen.insert(StoryRef::Part(id))
                {
                    pending.extend(part.blocks.iter().map(|block| &**block));
                }
            }
        }
    }
    false
}

fn page_number_paragraph(style: &str, align: Align, x_of_y: bool, numpages: &str) -> Result<Paragraph, CmdError> {
    let mut para = Paragraph::new().styled(style);
    para.props.align = Some(align);
    para.props.tabs = Some(vec![TabStop { pos: 0.0, align: TabAlign::Clear, leader: Default::default() }]);
    let field = InlineObject::Field { instr: "PAGE".into(), result: "1".into(), locked: false, dirty: false, code: false, form: None };
    if x_of_y {
        para.insert_text(0, "Page  of ", &CharProps::default())?;
        para.insert_object(5, field, &CharProps { bold: Some(true), ..Default::default() })?;
        para.insert_object(
            para.len(),
            InlineObject::Field { instr: numpages.into(), result: "1".into(), locked: false, dirty: false, code: false, form: None },
            &CharProps { bold: Some(true), ..Default::default() },
        )?;
    } else {
        para.insert_object(0, field, &CharProps::default())?;
    }
    Ok(para)
}

fn copy_page_number_results(to: &mut Paragraph, from: &Paragraph) {
    for object in &mut to.objects {
        let InlineObject::Field { instr, result, .. } = object else { continue };
        if let Some(cached) = from.objects.iter().find_map(|candidate| match candidate {
            InlineObject::Field { instr: source, result, .. } if source == instr => Some(result),
            _ => None,
        }) {
            result.clone_from(cached);
        }
    }
}

/// Compare a reopened page-number paragraph without treating derived complex-script properties
/// or edit revision counters as user formatting. DOCX writing makes inherited complex-script
/// properties explicit, and reading a field advances the paragraph's internal revision counter.
fn matches_generated_page_number(sample: &mut Paragraph, existing: &Paragraph) -> bool {
    if sample.objects.len() != existing.objects.len() {
        return false;
    }
    sample.mark = existing.mark.clone();
    sample.rev = existing.rev;
    copy_page_number_results(sample, existing);
    let normalize = |para: &mut Paragraph| {
        let canonicalize = |props: &mut CharProps| {
            if props.font_cs == props.font {
                props.set_font_cs(None);
            }
            if props.size_cs == props.size {
                props.size_cs = None;
            }
            if props.bold_cs == props.bold {
                props.bold_cs = None;
            }
            if props.italic_cs == props.italic {
                props.italic_cs = None;
            }
        };
        canonicalize(&mut para.mark);
        for run in &mut para.runs {
            canonicalize(&mut run.props);
        }
    };
    let mut existing = existing.clone();
    normalize(sample);
    normalize(&mut existing);
    existing == *sample
}

/// Width of a framed page number: enough for any ordinary page number.
const PAGE_NUMBER_FRAME_W: f32 = 72.0;

/// Whether `para` is the page-number frame placed by `layout.pageNumberPosition`.
fn is_placed_page_number(para: &Paragraph) -> bool {
    para.props.frame.is_some_and(|f| f.h_rel == Anchor::Page && f.v_rel == Anchor::Page)
        && para.text.chars().all(|c| c == doc4me_doc::para::OBJ)
        && para.objects.iter().any(|o| matches!(o, InlineObject::Field { instr, .. } if instr.trim().eq_ignore_ascii_case("PAGE")))
}

/// The selected section's last body block. In a header or footer, use the page being edited.
fn current_section_block(s: &mut Session) -> usize {
    let body_block = s.sel.focus.path.0.first().copied().unwrap_or(0) as usize;
    if let StoryRef::Part(id) = s.sel.focus.story
        && let Some(part) = s.doc.parts.get(&id)
        && matches!(part.kind, PartKind::Header | PartKind::Footer)
    {
        let header = part.kind == PartKind::Header;
        let hint = s.page_hint;
        let section = {
            let layout = s.layout();
            let shows = |page: &doc4me_layout::Page| if header { page.header_story == Some(id) } else { page.footer_story == Some(id) };
            layout.pages.get(hint).filter(|page| shows(page)).map(|page| page.section).or_else(|| layout.pages.iter().position(shows))
        };
        let sections = s.doc.sections();
        if let Some((end, _)) = section.and_then(|i| sections.get(i)) {
            return *end;
        }
    }
    body_block
}

/// The current section, including the section whose header or footer is being edited.
pub fn page_number_section(s: &mut Session) -> doc4me_doc::section::SectionProps {
    let block = current_section_block(s);
    s.doc.section_mut(block).clone()
}

/// Get or create the default header or footer of the specified section.
fn hf_part_at(s: &mut Session, block: usize, header: bool) -> u32 {
    let sections = s.doc.sections();
    let section = sections.iter().find(|(end, _)| block <= *end).or_else(|| sections.last()).map(|(_, section)| *section);
    let existing = section.and_then(|section| if header { section.headers.default } else { section.footers.default });
    if let Some(id) = existing.filter(|id| s.doc.parts.contains_key(id)) {
        return id;
    }
    let style = if header { "Header" } else { "Footer" };
    let id = s.doc.add_part(if header { PartKind::Header } else { PartKind::Footer }, vec![para_block(Paragraph::new().styled(style))]);
    let section = s.doc.section_mut(block);
    if header {
        section.headers.default = Some(id);
    } else {
        section.footers.default = Some(id);
    }
    id
}

/// Place the section's page number at distances from the paper edges, as a thesis may require.
fn page_number_position(s: &mut Session, v: &Value) -> CmdResult {
    let top = match p::str(v, "vertical").unwrap_or("top") {
        "top" => true,
        "bottom" => false,
        other => return Err(CmdError::Params(format!("unknown vertical `{other}`: use top or bottom"))),
    };
    let horizontal = p::str(v, "horizontal").unwrap_or("right");
    if !matches!(horizontal, "left" | "center" | "right") {
        return Err(CmdError::Params(format!("unknown horizontal `{horizontal}`: use left, center or right")));
    }
    let block = current_section_block(s);
    let section = s.doc.section_mut(block).clone();
    let (page_w, page_h) = (section.page_w.max(1.0), section.page_h.max(1.0));
    let from_edge = p::f32(v, "fromEdge").unwrap_or(72.0).clamp(0.0, page_h);
    let from_side = p::f32(v, "fromSide").unwrap_or(72.0).clamp(0.0, page_w);
    let first_page = p::bool(v, "firstPage").unwrap_or(true);

    // Remove a page-number frame made by this command from either story; preserve other content.
    for id in [section.headers.default, section.footers.default].into_iter().flatten() {
        let Some(blocks) = s.doc.story(StoryRef::Part(id)) else { continue };
        let kept: Vec<_> = blocks.iter().filter(|b| !b.as_para().is_some_and(is_placed_page_number)).cloned().collect();
        if kept.len() != blocks.len() {
            let kept = if kept.is_empty() { vec![para_block(Paragraph::new())] } else { kept };
            s.doc.set_story(StoryRef::Part(id), kept)?;
        }
    }

    let id = hf_part_at(s, block, top);
    let (x, h_align, align) = match horizontal {
        "left" => (from_side, None, Align::Left),
        "center" => (0.0, Some(FloatAlign::Center), Align::Center),
        _ => ((page_w - from_side - PAGE_NUMBER_FRAME_W).max(0.0), None, Align::Right),
    };
    let baseline = if top { from_edge } else { page_h - from_edge };
    let style = if top { "Header" } else { "Footer" };
    let numbered = |y: f32| -> Result<Paragraph, CmdError> {
        let mut para = Paragraph::new().styled(style);
        para.props.align = Some(align);
        para.props.indent_left = Some(0.0);
        para.props.indent_right = Some(0.0);
        para.props.indent_first = Some(0.0);
        para.props.space_before = Some(0.0);
        para.props.space_after = Some(0.0);
        para.props.frame = Some(FrameProps {
            w: Some(PAGE_NUMBER_FRAME_W),
            x,
            y,
            h_rel: Anchor::Page,
            v_rel: Anchor::Page,
            h_align,
            wrap: FrameWrap::Around,
            ..Default::default()
        });
        para.insert_object(
            0,
            InlineObject::Field { instr: "PAGE".into(), result: "1".into(), locked: false, dirty: false, code: false, form: None },
            &CharProps::default(),
        )?;
        Ok(para)
    };
    let mut story = s.doc.story(StoryRef::Part(id)).cloned().unwrap_or_default();
    // An empty header or footer is just the frame; a blank line beside it would push the text down.
    story.retain(|b| !b.as_para().is_some_and(|para| para.text.is_empty() && para.props.frame.is_none()));
    let at = story.len();
    s.doc.section_mut(block).title_page = false;
    let mut y = (baseline - 10.0).max(0.0);
    story.push(para_block(numbered(y)?));
    s.doc.set_story(StoryRef::Part(id), story.clone())?;
    // A footer's position depends on its height; measure the laid out baseline and adjust it.
    for _ in 0..4 {
        let Some(found) = placed_baseline(s, id, at, true) else { break };
        if (found - baseline).abs() < 0.05 {
            break;
        }
        y = (y + baseline - found).max(0.0);
        if let Some(slot) = story.get_mut(at) {
            *slot = para_block(numbered(y)?);
        }
        s.doc.set_story(StoryRef::Part(id), story.clone())?;
    }
    s.doc.section_mut(block).title_page = !first_page || (section.title_page && section_first_has_own(&section, top));
    Ok(json!({"story": id, "frameTop": y}))
}

/// The page number's baseline on the first page that shows its story.
fn placed_baseline(s: &mut Session, id: u32, at: usize, changed: bool) -> Option<f32> {
    if changed {
        s.touch();
    }
    let layout = s.layout();
    let path = Path::top(at);
    for page in &layout.pages {
        for placed in page.header.iter().chain(&page.footer) {
            if let doc4me_layout::Placed::Lines { story: StoryRef::Part(part), path: placed_path, para, l0, y, .. } = placed
                && *part == id
                && *placed_path == path
            {
                let line = para.lines.get(*l0)?;
                return Some(y + (line.baseline - line.top));
            }
        }
    }
    None
}

/// Parameters for the page number the current section already places, if any.
pub fn page_number_placement(s: &mut Session) -> Option<Value> {
    let block = current_section_block(s);
    let section = s.doc.section_mut(block).clone();
    for (top, id) in [(true, section.headers.default), (false, section.footers.default)] {
        let Some(id) = id else { continue };
        let Some(blocks) = s.doc.story(StoryRef::Part(id)) else { continue };
        let Some((at, para)) =
            blocks.iter().enumerate().find_map(|(i, b)| b.as_para().filter(|para| is_placed_page_number(para)).map(|para| (i, para.clone())))
        else {
            continue;
        };
        let frame = para.props.frame.unwrap_or_default();
        let (horizontal, from_side) = if frame.h_align == Some(FloatAlign::Center) {
            ("center", 72.0)
        } else if para.props.align == Some(Align::Left) {
            ("left", frame.x)
        } else {
            ("right", section.page_w - frame.x - frame.w.unwrap_or(PAGE_NUMBER_FRAME_W))
        };
        let baseline = match placed_baseline(s, id, at, false) {
            Some(baseline) => baseline,
            None => {
                // If Different First Page hides the frame on a one-page section, measure it with
                // that option temporarily off, then restore the document's state.
                let dirty = s.dirty;
                s.doc.section_mut(block).title_page = false;
                let found = placed_baseline(s, id, at, true);
                s.doc.section_mut(block).title_page = section.title_page;
                s.touch();
                s.dirty = dirty;
                found?
            }
        };
        let from_edge = if top { baseline } else { section.page_h - baseline };
        return Some(json!({
            "vertical": if top { "top" } else { "bottom" },
            "fromEdge": from_edge,
            "horizontal": horizontal,
            "fromSide": from_side,
            "firstPage": !section.title_page,
        }));
    }
    None
}

fn section_first_has_own(section: &doc4me_doc::section::SectionProps, header: bool) -> bool {
    if header { section.headers.first.is_some() } else { section.footers.first.is_some() }
}

/// Why Insert › Drop Cap is off at the caret, as in Word: in a table cell, in an empty paragraph
/// and in one that starts with a space. A selection must be fit throughout, unless a paragraph in
/// it has a drop cap for None to take away.
fn drop_cap_off(s: &Session) -> Option<&'static str> {
    let why = drop_cap_selection_off(s)?;
    let story = s.sel.focus.story;
    let has_cap =
        s.selected_paragraph_paths().iter().any(|path| s.doc.para(story, path).is_some_and(|p| s.doc.styles.resolve_para(&p.props).drop_cap > 0));
    (!has_cap).then_some(why)
}

/// The same check for every selected paragraph, as the command formats them all.
fn drop_cap_selection_off(s: &Session) -> Option<&'static str> {
    let story = s.sel.focus.story;
    for path in s.selected_paragraph_paths() {
        if path.cell().is_some() {
            return Some("drop caps can't go in a table");
        }
        match s.doc.para(story, &path).and_then(|p| p.text.chars().next()) {
            None => return Some("the paragraph is empty"),
            Some(c) if c.is_whitespace() => return Some("the paragraph starts with a space"),
            Some(_) => {}
        }
    }
    None
}

/// Insert › Drop Cap at the caret: the menu's highlight and the Drop Cap dialog's values.
#[derive(Clone, Debug, PartialEq)]
pub struct DropCapState {
    /// `none`, `dropped` or `margin`.
    pub position: &'static str,
    /// Lines to drop (3 when there is no drop cap).
    pub lines: u8,
    /// Distance from the text, points.
    pub distance: f32,
    /// The font of the paragraph's first letter.
    pub font: String,
}

pub fn drop_cap_state(s: &Session) -> DropCapState {
    let para = s.doc.para_at(&s.sel.focus);
    let props = para.map(|p| p.props.clone()).unwrap_or_default();
    let rp = s.doc.styles.resolve_para(&props);
    let first = para.map(|p| p.props_of_char(0).clone()).unwrap_or_default();
    let rc = s.doc.styles.resolve_char_in(props.style.as_deref(), None, &first);
    // A Thai or other complex-script letter shows its own font and size.
    let rc = if para.and_then(|p| p.text.chars().next()).is_some_and(|c| rc.uses_complex(c)) { rc.complex() } else { rc };
    let has = rp.drop_cap > 0;
    DropCapState {
        position: match (has, rp.drop_cap_margin) {
            (false, _) => "none",
            (_, true) => "margin",
            _ => "dropped",
        },
        lines: if has { rp.drop_cap.min(10) } else { 3 },
        // Unset, the layout keeps a little of the text's size between them.
        distance: rp.drop_cap_distance.filter(|_| has).unwrap_or(rc.size * doc4me_doc::resolve::DROP_CAP_GAP),
        font: rc.font,
    }
}

fn drop_cap(s: &mut Session, v: &Value) -> CmdResult {
    let position = p::str(v, "position").unwrap_or("dropped");
    if !["none", "dropped", "margin"].contains(&position) {
        return Err(CmdError::Params(format!("unknown position `{position}` (none|dropped|margin)")));
    }
    let lines = p::u64(v, "lines").map(|l| l.min(10) as u8);
    let distance = p::f32(v, "distance").map(|d| d.clamp(0.0, 1584.0));
    let font = p::str(v, "font").map(str::trim).filter(|f| !f.is_empty());
    if font.is_some_and(|f| f.chars().count() > 64) {
        return Err(CmdError::Params("`font` is a family name (up to 64 characters)".into()));
    }
    let none = position == "none" || lines == Some(0);
    let margin = (position == "margin").then_some(true);
    let keep = p::bool(v, "keep") == Some(true);
    if !none && let Some(why) = drop_cap_selection_off(s) {
        return Err(CmdError::Failed(why.into()));
    }
    if let (Some(font), false) = (font, none) {
        // The letter's own font: a run property of the first character, as Word stores it.
        let story = s.sel.focus.story;
        for path in s.selected_paragraph_paths() {
            let len = |p: &doc4me_doc::Paragraph| doc4me_doc::cluster::drop_cap_len(&p.text);
            let Some(end) = s.doc.para(story, &path).filter(|p| !p.text.starts_with(doc4me_doc::para::OBJ)).map(len).filter(|n| *n > 0) else {
                continue;
            };
            let (a, b) = (Pos { story, path: path.clone(), off: 0 }, Pos { story, path, off: end });
            s.doc.format_range(&a, &b, &|c| (c.font, c.font_cs) = (Some(font.to_string()), Some(font.to_string())))?;
        }
    }
    let styles = s.doc.styles.clone();
    super::para::fmt(s, &|p| {
        if none {
            (p.drop_cap, p.drop_cap_margin, p.drop_cap_distance) = (None, None, None);
            // Said outright only where the paragraph's style has a drop cap.
            p.drop_cap = (styles.resolve_para(p).drop_cap > 0).then_some(0);
            return;
        }
        // The drop cap the paragraph shows: its own or its style's.
        let cap = keep.then(|| styles.resolve_para(p)).filter(|r| r.drop_cap > 0);
        p.drop_cap = lines.or(cap.as_ref().map(|c| c.drop_cap)).or(Some(3));
        p.drop_cap_distance = distance.or(cap.and_then(|c| c.drop_cap_distance));
        // Dropped is said outright where the style hangs the letter in the margin.
        p.drop_cap_margin = None;
        let hung = styles.resolve_para(p).drop_cap_margin;
        p.drop_cap_margin = margin.or(hung.then_some(false));
    })
}

/// The month and day names of `lang`'s dates: full and short months, then full and short days
/// from Sunday. English for a language not listed.
type DateNames = ([&'static str; 12], [&'static str; 12], [&'static str; 7], [&'static str; 7]);

fn date_names(lang: Option<&str>) -> DateNames {
    let primary = primary_subtag(lang);
    // Austria writes January as Jänner.
    if primary == "de" && lang.is_some_and(|l| l.split(['-', '_']).skip(1).any(|r| r.eq_ignore_ascii_case("AT"))) {
        let (mut months, mut short, days, short_days) = date_names(Some("de"));
        if let (Some(m), Some(s)) = (months.first_mut(), short.first_mut()) {
            (*m, *s) = ("Jänner", "Jän");
        }
        return (months, short, days, short_days);
    }
    match primary.as_str() {
        "th" => (
            ["มกราคม", "กุมภาพันธ์", "มีนาคม", "เมษายน", "พฤษภาคม", "มิถุนายน", "กรกฎาคม", "สิงหาคม", "กันยายน", "ตุลาคม", "พฤศจิกายน", "ธันวาคม"],
            ["ม.ค.", "ก.พ.", "มี.ค.", "เม.ย.", "พ.ค.", "มิ.ย.", "ก.ค.", "ส.ค.", "ก.ย.", "ต.ค.", "พ.ย.", "ธ.ค."],
            ["อาทิตย์", "จันทร์", "อังคาร", "พุธ", "พฤหัสบดี", "ศุกร์", "เสาร์"],
            ["อา.", "จ.", "อ.", "พ.", "พฤ.", "ศ.", "ส."],
        ),
        "pt" => (
            ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"],
            ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"],
            ["domingo", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado"],
            ["dom", "seg", "ter", "qua", "qui", "sex", "sáb"],
        ),
        "es" => (
            ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"],
            ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"],
            ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"],
            ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"],
        ),
        "fr" => (
            ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
            ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
            ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"],
            ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."],
        ),
        "de" => (
            ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"],
            ["Jan", "Feb", "Mrz", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez"],
            ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"],
            ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"],
        ),
        _ => (
            ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
            ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
            ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
            ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
        ),
    }
}

/// Insert one field at the caret, tracking it as an insertion of its own.
/// A tab that goes to the margins' (or indents') edge or middle whatever the paragraph's tab stops,
/// so the text after it stays there when the paper or the margins change.
fn alignment_tab(s: &mut Session, v: &Value) -> CmdResult {
    use doc4me_doc::para::{PTabAlign, PTabBase};
    let align = match p::str(v, "align") {
        None => PTabAlign::Right,
        Some(a) => PTabAlign::from_ooxml(a).ok_or_else(|| CmdError::Params("`align` is left, center or right".into()))?,
    };
    let relative_to = match p::str(v, "relativeTo") {
        None | Some("margin") => PTabBase::Margin,
        Some("indent") => PTabBase::Indent,
        Some(_) => return Err(CmdError::Params("`relativeTo` is margin or indent".into())),
    };
    let leader = super::references::leader(p::str(v, "leader").unwrap_or("none"));
    insert_inline_field(s, InlineObject::PositionalTab { align, relative_to, leader }, s.typing_props())?;
    sel_result(s)
}

fn insert_inline_field(s: &mut Session, field: InlineObject, mut props: CharProps) -> Result<(), CmdError> {
    let at = delete_selection(s)?;
    crate::cmd::mark_inline_insertion(s, &mut props);
    s.sel = Selection::caret(s.doc.insert_object(&at, field, &props)?);
    Ok(())
}

/// Whether a date picture is one `insert.dateTime` takes.
pub fn valid_date_picture(fmt: &str) -> bool {
    !fmt.is_empty() && fmt.len() <= 120 && !fmt.contains('"') && !fmt.contains('\\')
}

fn date_time(s: &mut Session, v: &Value) -> CmdResult {
    let fmt = p::str(v, "format").unwrap_or("M/d/yyyy");
    if !valid_date_picture(fmt) {
        return Err(CmdError::Params("invalid date picture".into()));
    }
    let language = p::str(v, "language").map(str::trim).filter(|l| !l.is_empty());
    if language.is_some_and(|l| l.len() > 35 || !l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) {
        return Err(CmdError::Params("`language` is a language tag like th-TH".into()));
    }
    let mut props = s.typing_props();
    if let Some(l) = language {
        props.lang = Some(l.to_string());
    }
    let text = format_date_in(fmt, props.lang.as_deref().or(s.doc.styles.default_chr.lang.as_deref()));
    if p::bool(v, "update").unwrap_or(false) {
        insert_inline_field(
            s,
            InlineObject::Field { instr: format!("DATE \\@ \"{fmt}\""), result: text, locked: false, dirty: false, code: false, form: None },
            props,
        )?;
    } else if language.is_some() {
        // The date is marked in its language; typing goes on in the text's own.
        let base = s.typing_props();
        s.pending = Some(props);
        type_text(s, &text)?;
        s.pending = Some(base);
    } else {
        type_text(s, &text)?;
    }
    sel_result(s)
}

/// Format today's date with a Word picture (`M/d/yyyy`, `MMMM d, yyyy`, `yyyy-MM-dd`, `dddd`…).
pub fn format_date(fmt: &str) -> String {
    format_date_in(fmt, None)
}

/// [`format_date`] with the month and day names of `lang` (English for one not listed).
pub fn format_date_in(fmt: &str, lang: Option<&str>) -> String {
    // The computer's local date and time, not UTC.
    format_date_at_in(fmt, lang, super::now_unix(), super::local_offset_secs())
}

/// The instant `unix` (seconds since the epoch, UTC) in the zone `offset` seconds east of UTC,
/// with a Word picture and the month and day names of `lang`.
pub fn format_date_at_in(fmt: &str, lang: Option<&str>, unix: u64, offset: i64) -> String {
    let now = super::shift_secs(unix, offset);
    let iso = super::iso_from_unix_secs(now);
    let y: i64 = iso.get(0..4).and_then(|x| x.parse().ok()).unwrap_or(2026);
    let m: usize = iso.get(5..7).and_then(|x| x.parse().ok()).unwrap_or(1);
    let d: u32 = iso.get(8..10).and_then(|x| x.parse().ok()).unwrap_or(1);
    let hh: u32 = iso.get(11..13).and_then(|x| x.parse().ok()).unwrap_or(0);
    let mm: u32 = iso.get(14..16).and_then(|x| x.parse().ok()).unwrap_or(0);
    let ss: u32 = iso.get(17..19).and_then(|x| x.parse().ok()).unwrap_or(0);
    format_date_parts_in(fmt, lang, y, m, d, (hh, mm, ss), i64::try_from(now / 86_400).unwrap_or(0))
}

/// The picture of a `DATE` field with no `\@` switch, in the field's language.
pub fn default_date_picture(lang: Option<&str>) -> &'static str {
    match primary_subtag(lang).as_str() {
        "de" => "dd.MM.yyyy",
        "pt" | "es" | "fr" => "dd/MM/yyyy",
        "th" => "d/M/yyyy",
        _ => "M/d/yyyy",
    }
}

/// The picture of a `TIME` field with no `\@` switch, in the field's language.
pub fn default_time_picture(lang: Option<&str>) -> &'static str {
    if matches!(primary_subtag(lang).as_str(), "de" | "fr" | "es" | "th") { "HH:mm" } else { "h:mm am/pm" }
}

fn primary_subtag(lang: Option<&str>) -> String {
    lang.unwrap_or("en").trim().split(['-', '_']).next().unwrap_or("en").to_ascii_lowercase()
}

/// Format a date and time with a Word picture; `days_since` (days since 1970-01-01) gives the weekday.
pub fn format_date_parts(fmt: &str, y: i64, m: usize, d: u32, time: (u32, u32, u32), days_since: i64) -> String {
    format_date_parts_in(fmt, None, y, m, d, time, days_since)
}

/// [`format_date_parts`] with the month and day names of `lang`.
pub fn format_date_parts_in(fmt: &str, lang: Option<&str>, y: i64, m: usize, d: u32, (hh, mm, ss): (u32, u32, u32), days_since: i64) -> String {
    let (months, short_months, days, short_days) = date_names(lang);
    let at = m.saturating_sub(1);
    let (month, short_month) = (months.get(at).copied().unwrap_or(months[0]), short_months.get(at).copied().unwrap_or(short_months[0]));
    // 1970-01-01 was a Thursday; the names start on Sunday.
    let at = days_since.saturating_add(4).rem_euclid(7) as usize;
    let (day, short_day) = (days.get(at).copied().unwrap_or(days[0]), short_days.get(at).copied().unwrap_or(short_days[0]));
    let mut out = String::new();
    let chars: Vec<char> = fmt.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars.get(i).copied().unwrap_or(' ');
        // Text in single quotes is shown as it is; two quotes in a row are one, inside quoted
        // text or out of it.
        if c == '\'' && chars.get(i + 1) == Some(&'\'') {
            out.push('\'');
            i += 2;
            continue;
        }
        if c == '\'' {
            i += 1;
            while let Some(&q) = chars.get(i) {
                i += 1;
                if q != '\'' {
                    out.push(q);
                } else if chars.get(i) == Some(&'\'') {
                    out.push('\'');
                    i += 1;
                } else {
                    break;
                }
            }
            continue;
        }
        // `am/pm` (any case) is one token: AM or PM.
        if chars.get(i..i + 5).is_some_and(|w| w.iter().collect::<String>().eq_ignore_ascii_case("am/pm")) {
            out.push_str(if hh < 12 { "AM" } else { "PM" });
            i += 5;
            continue;
        }
        // `A/P` or `a/p` (any case) is the same day-period token as `am/pm`: Word displays the
        // Windows default, usually AM or PM, not a single letter.
        if chars.get(i..i + 3).is_some_and(|w| w.iter().collect::<String>().eq_ignore_ascii_case("a/p")) {
            out.push_str(if hh < 12 { "AM" } else { "PM" });
            i += 3;
            continue;
        }
        let mut n = 1;
        while chars.get(i + n) == Some(&c) {
            n += 1;
        }
        match (c, n) {
            ('y' | 'Y', 4..) => out.push_str(&format!("{y:04}")),
            ('y' | 'Y', _) => out.push_str(&format!("{:02}", y % 100)),
            ('M', 4..) => out.push_str(month),
            ('M', 3) => out.push_str(short_month),
            ('M', 2) => out.push_str(&format!("{m:02}")),
            ('M', 1) => out.push_str(&m.to_string()),
            ('d' | 'D', 4..) => out.push_str(day),
            ('d' | 'D', 3) => out.push_str(short_day),
            ('d' | 'D', 2) => out.push_str(&format!("{d:02}")),
            ('d' | 'D', 1) => out.push_str(&d.to_string()),
            ('H', 2..) => out.push_str(&format!("{hh:02}")),
            ('H', _) => out.push_str(&hh.to_string()),
            ('h', 2..) => out.push_str(&format!("{:02}", if hh.is_multiple_of(12) { 12 } else { hh % 12 })),
            ('h', _) => out.push_str(&(if hh.is_multiple_of(12) { 12 } else { hh % 12 }).to_string()),
            ('m', 2..) => out.push_str(&format!("{mm:02}")),
            ('m', _) => out.push_str(&mm.to_string()),
            ('s', 2..) => out.push_str(&format!("{ss:02}")),
            ('s', _) => out.push_str(&ss.to_string()),
            // A bare `a` is text; the day period is the `am/pm` or `A/P` token.
            _ => {
                for _ in 0..n {
                    out.push(c);
                }
            }
        }
        i += n;
    }
    out
}

/// Insert › Symbol: the character at the caret, in its own font when `font` names one (the rest of
/// the text keeps the caret's font).
fn symbol(s: &mut Session, v: &Value) -> CmdResult {
    let c = p::req_str(v, "char")?;
    if c.is_empty() || c.chars().count() > 64 {
        return Err(CmdError::Params("char: 1–64 characters".into()));
    }
    let font = p::str(v, "font").map(str::trim).filter(|f| !f.is_empty());
    // In an equation the symbol goes into it, in its math font. A symbol font's own characters have
    // no meaning there: they go after it.
    if s.math.is_some() {
        if !c.chars().any(|c| ('\u{E000}'..='\u{F8FF}').contains(&c)) && !font.is_some_and(doc4me_doc::symbol_fonts::is_symbol_font) {
            return super::equation::insert_symbol(s, v);
        }
        s.run("equation.exit", &json!({}))?;
    }
    let Some(font) = font else {
        type_text(s, c)?;
        return sel_result(s);
    };
    if font.len() > 256 {
        return Err(CmdError::Params("font: a family name".into()));
    }
    let base = s.typing_props();
    // A symbol font's character remembers it as its own font (`w:sym`), so changing the text's
    // font later keeps the symbol; other fonts are ordinary run formatting. `w:sym` holds a 16-bit
    // code, so a character beyond the Basic Multilingual Plane stays ordinary text in that font.
    // Each character decides for itself, so a mixed string keeps its symbols and its text apart.
    let font_is_symbol = doc4me_doc::symbol_fonts::is_symbol_font(font);
    let mut r = Ok(());
    let mut buf = [0u8; 4];
    for ch in c.chars() {
        let mut props = base.clone();
        let private_use = ('\u{F020}'..='\u{F0FF}').contains(&ch);
        if u32::from(ch) <= 0xFFFF && (font_is_symbol || private_use) {
            props.sym_font = Some(font.to_string());
        } else {
            props.font = Some(font.to_string());
        }
        s.pending = Some(props);
        r = type_text(s, ch.encode_utf8(&mut buf));
        if r.is_err() {
            break;
        }
    }
    // Typing on after the symbol goes on in the text's own font.
    s.pending = Some(base);
    r?;
    sel_result(s)
}

/// Insert Number's number types: the `\*` switch and how it writes a number.
pub const NUMBER_FORMATS: [(&str, doc4me_doc::section::NumFormat); 14] = {
    use doc4me_doc::section::NumFormat as F;
    [
        ("Arabic", F::Decimal),
        ("alphabetic", F::LowerLetter),
        ("ALPHABETIC", F::UpperLetter),
        ("roman", F::LowerRoman),
        ("ROMAN", F::UpperRoman),
        ("CardText", F::CardinalText),
        ("OrdText", F::OrdinalText),
        ("Ordinal", F::Ordinal),
        ("ThaiArabic", F::ThaiNumbers),
        ("ThaiCardText", F::ThaiCounting),
        ("ThaiLetter", F::ThaiLetters),
        ("ChineseNum1", F::ChineseCountingThousand),
        ("ChineseNum2", F::ChineseLegalSimplified),
        ("ChineseNum3", F::IdeographDigital),
    ]
};

/// `insert.number`: `= 42 \* roman` showing "xlii".
fn insert_number(s: &mut Session, v: &Value) -> CmdResult {
    let n = p::u64(v, "number").filter(|n| *n <= 999_999).ok_or_else(|| CmdError::Params("`number` is 0 to 999999".into()))? as u32;
    let name = p::str(v, "format").unwrap_or("Arabic");
    let (switch, fmt) =
        NUMBER_FORMATS.iter().find(|(k, _)| *k == name).copied().ok_or_else(|| CmdError::Params(format!("no number format `{name}`")))?;
    if n == 0 && matches!(switch, "alphabetic" | "ALPHABETIC" | "roman" | "ROMAN" | "ThaiLetter") {
        return Err(CmdError::Params("letters and Roman numerals start at 1".into()));
    }
    let instr = if switch == "Arabic" { format!("= {n}") } else { format!("= {n} \\* {switch}") };
    // A field's CardText and OrdText are lower case ("twenty-one"), unlike list numbers.
    let result = if matches!(switch, "CardText" | "OrdText") { fmt.format(n).to_lowercase() } else { fmt.format(n) };
    field(s, &json!({"instr": instr, "result": result}))
}

fn field(s: &mut Session, v: &Value) -> CmdResult {
    let instr = p::req_str(v, "instr")?.trim().to_string();
    if instr.is_empty() || instr.len() > 4096 {
        return Err(CmdError::Params("bad field code".into()));
    }
    let result = p::str(v, "result").unwrap_or("").to_string();
    // With AutoFormat on, the numbers a number field shows are Thai digits.
    let instr = super::format::auto_field_instr(s, &instr);
    if doc4me_layout::fields::field_name(&instr) == "PAGE" {
        super::format::auto_thai_page_numbers(s);
    }
    let props = s.typing_props();
    insert_inline_field(s, InlineObject::Field { instr, result, locked: false, dirty: false, code: false, form: None }, props)?;
    let _ = super::references::update_fields(s);
    sel_result(s)
}

fn cover_page(s: &mut Session, v: &Value) -> CmdResult {
    let title = p::str(v, "title").unwrap_or("Document Title").to_string();
    let subtitle = p::str(v, "subtitle").unwrap_or("Document subtitle").to_string();
    let author = p::str(v, "author").unwrap_or(&s.author).to_string();
    let accent = Rgb(0x15, 0x60, 0x82);
    let mut blocks = Vec::new();
    for _ in 0..8 {
        blocks.push(Block::Para(Paragraph::new()));
    }
    let mut t =
        Paragraph::with_text(&title, CharProps { size: Some(44.0), color: Some(TextColor::Rgb(accent)), ..Default::default() }).styled("Title");
    t.props.borders = Some(doc4me_doc::props::Borders {
        bottom: Some(doc4me_doc::props::Border { style: doc4me_doc::props::BorderStyle::Single, width: 2.0, color: Some(accent), space: 6.0 }),
        ..Default::default()
    });
    blocks.push(Block::Para(t));
    blocks.push(Block::Para(Paragraph::with_text(&subtitle, CharProps::default()).styled("Subtitle")));
    for _ in 0..14 {
        blocks.push(Block::Para(Paragraph::new()));
    }
    blocks
        .push(Block::Para(Paragraph::with_text(&author, CharProps { bold: Some(true), color: Some(TextColor::Rgb(accent)), ..Default::default() })));
    let mut date = Paragraph::with_text(&format_date("MMMM d, yyyy"), CharProps::default());
    date.insert_text(date.len(), "\u{000C}", &CharProps::default())?;
    blocks.push(Block::Para(date));
    let frag = doc4me_doc::edit::Fragment { blocks, ..Default::default() };
    let start = s.doc.start_of(StoryRef::Body);
    let at = s.doc.split_paragraph(&start)?;
    let _ = at;
    s.doc.insert_fragment(&start, &frag)?;
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    sel_result(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip() {
        let data = b"hello world!?";
        assert_eq!(base64_decode(&base64_encode(data)).unwrap(), data);
        assert!(base64_decode("!!!").is_none());
    }

    /// Insert › Symbol with a font: only the symbol takes it, the caret's font carries on after.
    #[test]
    fn symbol_takes_its_own_font() {
        let mut s = Session::new(doc4me_doc::Document::from_text("ab"));
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("insert.symbol", &json!({"char": "\u{2665}", "font": "DejaVu Sans"})).unwrap();
        s.run("text.insert", &json!({"text": "c"})).unwrap();
        let p = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
        assert_eq!(p.text, "ab\u{2665}c");
        assert_eq!(p.props_of_char(2).font.as_deref(), Some("DejaVu Sans"), "the symbol");
        assert_eq!(p.props_of_char(5).font, None, "typing after it (byte offsets)");
        assert!(s.run("insert.symbol", &json!({"char": ""})).is_err());
    }

    #[test]
    fn date_pictures() {
        // Word accepts either case for the day and year instructions.
        assert_eq!(format_date_parts("MM/DD/YYYY", 2026, 10, 21, (17, 27, 3), 0), "10/21/2026");
        assert_eq!(format_date_parts("D MMMM YYYY", 2026, 10, 21, (17, 27, 3), 0), "21 October 2026");
        let d = format_date("yyyy-MM-dd");
        assert_eq!(d.len(), 10);
        assert!(format_date("MMMM d, yyyy").contains(", "));
        let t = format_date("h:mm:ss am/pm");
        assert!(t.ends_with(" AM") || t.ends_with(" PM"), "{t}");
        assert_eq!(t.matches(':').count(), 2, "{t}");
        use super::super::references::date_picture;
        assert_eq!(date_picture(r#"DATE \@ "MMMM d, yyyy" \* MERGEFORMAT"#).as_deref(), Some("MMMM d, yyyy"));
        assert_eq!(date_picture(r#"TIME \@ HH:mm"#).as_deref(), Some("HH:mm"));
        assert_eq!(date_picture("DATE"), None);
    }
}

#[cfg(test)]
#[path = "../parity/insert.rs"]
mod parity;
