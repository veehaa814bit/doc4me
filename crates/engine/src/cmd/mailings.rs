//! Mailings tab: mail merge (recipients from CSV/JSON or an Excel/OpenDocument spreadsheet,
//! merge fields, preview, finish), envelopes and labels.

use super::references::{field_arg, field_words, quoted};
use doc4me_doc::para::InlineObject;
use doc4me_doc::props::{Align, CharProps};
use doc4me_doc::section::{SectionProps, SectionStart};
use doc4me_doc::{Block, Blocks, Document, Paragraph, Part, PartKind, Pos, StoryRef, Table, para_block};
use serde_json::{Value, json};

use super::{delete_selection, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// The mail-merge data source and preview state (lives in the session, not the document).
#[derive(Clone, Debug, Default)]
pub struct MergeState {
    pub kind: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub preview: bool,
    pub record: usize,
    pub highlight: bool,
    /// Filter and Sort: the whole list while `rows` holds the records the query keeps, in its
    /// order; `None` when no query is set.
    pub all_rows: Option<Vec<Vec<String>>>,
    /// The query in effect (`mailings.query`'s parameters), for the dialog to show.
    pub query: Value,
}

fn has_recipients(s: &Session) -> Option<&'static str> {
    if s.merge.rows.is_empty() { Some("select recipients first") } else { None }
}

/// Edit Recipient List needs a list to edit (fields, even with no entries yet).
fn has_list(s: &Session) -> Option<&'static str> {
    if s.merge.headers.is_empty() && s.merge.rows.is_empty() { Some("select recipients first") } else { None }
}

/// The kinds of document Start Mail Merge makes. `normal` is an ordinary document again; only
/// `directory` changes how Finish & Merge joins the records (no page break between them).
pub const MERGE_KINDS: [&str; 6] = ["letters", "emails", "envelopes", "labels", "directory", "normal"];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("mailings.start", "Start Mail Merge", "Mailings › Start Mail Merge", |s, v| {
            let kind = p::str(v, "kind").unwrap_or("letters").trim().to_ascii_lowercase();
            if !MERGE_KINDS.contains(&kind.as_str()) {
                return Err(CmdError::Params(format!("`kind` must be one of {}", MERGE_KINDS.join(", "))));
            }
            s.merge.kind = kind;
            Ok(json!({"kind": s.merge.kind}))
        })
        .params(r#"{"kind": "letters|emails|envelopes|labels|directory|normal"}"#)
        .pure(),
        CommandSpec::new("mailings.recipients", "Select Recipients", "Mailings › Start Mail Merge", recipients)
            .params(r#"{"csv"?: string, "path"?: string (.csv/.tsv/.txt, or a .xlsx/.xlsm/.xls/.ods workbook), "data"?: base64 (a file's bytes, as for path), "encoding"?: string (a text list's encoding, such as "windows-874", "gbk", "shift_jis" or "utf-16le"; default: detected), "sheet"?: name | number (1 = first; a workbook with several sheets and no sheet answers {"sheets": [...], "chooseSheet": true} and loads nothing), "headers"?: bool (default true: the first non-blank row names the fields; false: fields are Column 1…N), "rows"?: [{field: value}] | [[value]], "fields"?: [string] (column order; required with array rows), "headerSource"?: path | "headerFields"?: [string] (Header Options: the field names, from a header source's first row or listed; every data row is then a record)}"#)
            .pure(),
        CommandSpec::new("mailings.headerSource", "Header Options", "Mailings › Mail Merge Helper", header_source)
            .params(r#"{"path": string, "fields"?: [string]} — with fields: create a header source (one row of field names; .tsv/.txt tab-separated, else CSV); without: read its field names"#)
            .pure(),
        // Select Recipients › Type a New List…: Word's New Address List dialog, whose rows become
        // the recipients (`mailings.recipients` with `rows`).
        CommandSpec::new("mailings.newList", "Type a New List", "Mailings › Start Mail Merge", |s, _| {
            s.push_ui_request(json!({"open": "newRecipientList"}));
            sel_result(s)
        })
        .pure(),
        CommandSpec::new("mailings.editRecipients", "Edit Recipient List", "Mailings › Start Mail Merge", |s, v| {
            if v.get("rows").and_then(Value::as_array).is_some() {
                // Edited records keep the list's filter and sort; what names a removed field goes.
                let kept = s.merge.query.clone();
                let r = recipients(s, &json!({"rows": v.get("rows"), "fields": v.get("fields")}))?;
                let known = |x: &Value| p::str(x, "field").is_some_and(|f| s.merge.headers.iter().any(|h| h.eq_ignore_ascii_case(f)));
                let still = |k: &str| kept.get(k).and_then(Value::as_array).map(|a| a.iter().filter(|x| known(x)).cloned().collect::<Vec<_>>());
                let (filter, sort) = (still("filter").unwrap_or_default(), still("sort").unwrap_or_default());
                if filter.is_empty() && sort.is_empty() {
                    return Ok(r);
                }
                let shown = query(s, &json!({"filter": filter, "sort": sort}))?;
                return Ok(json!({"fields": r.get("fields"), "records": shown.get("records"), "of": shown.get("of")}));
            }
            // The whole list, also while Filter and Sort shows part of it.
            Ok(json!({
                "headers": s.merge.headers,
                "rows": s.merge.all_rows.as_ref().unwrap_or(&s.merge.rows),
                "records": s.merge.rows.len(),
                "query": s.merge.query,
                "rules": rules_of(&s.merge.query),
                "sort": sort_of(&s.merge.query),
            }))
        })
        .params(r#"{"rows"?: [{field: value}] | [[value]], "fields"?: [string]} (no params: the list as {headers, rows (every record), records (how many merge), query, rules, sort}; rules and sort as mailings.filterRecipients takes them)"#)
        .key(super::non_mac("Alt+Shift+E"))
        .when(has_list)
        .pure(),
        CommandSpec::new("mailings.insertField", "Insert Merge Field", "Mailings › Write & Insert Fields", |s, v| {
            let f = p::req_str(v, "field")?.to_string();
            insert_field(s, &format!("MERGEFIELD {}", field_arg(&f)), &format!("«{f}»"))
        })
        .params(r#"{"field": string}"#)
        .key(super::non_mac("Alt+Shift+F")),
        CommandSpec::new("mailings.addressBlock", "Address Block", "Mailings › Write & Insert Fields", |s, _| {
            insert_field(s, "ADDRESSBLOCK", "«AddressBlock»")
        }),
        CommandSpec::new("mailings.greetingLine", "Greeting Line", "Mailings › Write & Insert Fields", |s, _| {
            insert_field(s, "GREETINGLINE", "«GreetingLine»")
        }),
        CommandSpec::new("mailings.rules", "Rules", "Mailings › Write & Insert Fields", |s, v| {
            let rule = match v.get("rule") {
                None => "NEXT",
                Some(Value::String(name)) => name.trim(),
                Some(_) => return Err(CmdError::Params("`rule` must be a string".into())),
            }
            .to_ascii_uppercase();
            let instr = match rule.as_str() {
                "IF" => format!(
                    "IF {{ MERGEFIELD {} }} = {} {} {}",
                    field_arg(p::str(v, "field").unwrap_or("Field")),
                    quoted(p::str(v, "value").unwrap_or("")),
                    quoted(p::str(v, "then").unwrap_or("")),
                    quoted(p::str(v, "else").unwrap_or(""))
                ),
                "SKIPIF" | "NEXTIF" => {
                    format!("{rule} {{ MERGEFIELD {} }} = {}", field_arg(p::str(v, "field").unwrap_or("Field")), quoted(p::str(v, "value").unwrap_or("")))
                }
                "MERGEREC" | "NEXT" => rule,
                _ => return Err(CmdError::Params("`rule` must be IF, SKIPIF, NEXTIF, NEXT or MERGEREC".into())),
            };
            insert_field(s, &instr, "")
        })
        .params(r#"{"rule": "IF|SKIPIF|NEXTIF|NEXT|MERGEREC", "field"?, "value"?, "then"?, "else"?}"#),
        CommandSpec::new("mailings.matchFields", "Match Fields", "Mailings › Write & Insert Fields", |s, _| {
            Ok(json!({"fields": s.merge.headers, "address": address_map(&s.merge.headers)}))
        })
        .pure(),
        CommandSpec::new("mailings.highlightFields", "Highlight Merge Fields", "Mailings › Write & Insert Fields", |s, v| {
            s.merge.highlight = p::bool(v, "value").unwrap_or(!s.merge.highlight);
            Ok(json!({"value": s.merge.highlight}))
        })
        .pure(),
        CommandSpec::new("mailings.preview", "Preview Results", "Mailings › Preview Results", |s, v| {
            s.merge.preview = p::bool(v, "value").unwrap_or(!s.merge.preview);
            refresh(s);
            Ok(json!({"preview": s.merge.preview, "record": s.merge.record + 1}))
        })
        .key(super::non_mac("Alt+Shift+K"))
        .when(has_recipients),
        CommandSpec::new("mailings.next", "Next Record", "Mailings › Preview Results", |s, _| step(s, 1)).when(has_recipients),
        CommandSpec::new("mailings.previous", "Previous Record", "Mailings › Preview Results", |s, _| step(s, -1)).when(has_recipients),
        CommandSpec::new("mailings.first", "First Record", "Mailings › Preview Results", |s, _| go_to(s, 0)).when(has_recipients),
        CommandSpec::new("mailings.last", "Last Record", "Mailings › Preview Results", |s, _| go_to(s, i64::MAX)).when(has_recipients),
        CommandSpec::new("mailings.goToRecord", "Go to Record", "Mailings › Preview Results", |s, v| {
            let record = v.get("record").and_then(|r| r.as_i64().or_else(|| r.as_str().and_then(|t| t.trim().parse().ok())));
            let record = record.ok_or_else(|| CmdError::Params("`record` must be a record number (1 = the first)".into()))?;
            go_to(s, record.saturating_sub(1))
        })
        .params(r#"{"record": n (1 = the first; past either end goes to the first or last record)}"#)
        .when(has_recipients),
        CommandSpec::new("mailings.findRecipient", "Find Recipient", "Mailings › Preview Results", |s, v| {
            let q = p::req_str(v, "text")?.to_lowercase();
            let idx = s
                .merge
                .rows
                .iter()
                .position(|r| r.iter().any(|c| c.to_lowercase().contains(&q)))
                .ok_or_else(|| CmdError::Failed("no matching recipient".into()))?;
            s.merge.record = idx;
            s.merge.preview = true;
            refresh(s);
            Ok(json!({"record": idx + 1}))
        })
        .params(r#"{"text": string (any field, ignoring case)}"#)
        .when(has_recipients),
        CommandSpec::new("mailings.checkErrors", "Check for Errors", "Mailings › Finish", |s, _| {
            let mut missing = Vec::new();
            for f in merge_fields(&s.doc) {
                if field_column(&s.merge.headers, &f).is_none() {
                    missing.push(f);
                }
            }
            Ok(json!({"ok": missing.is_empty(), "unknownFields": missing, "records": s.merge.rows.len()}))
        })
        .pure(),
        CommandSpec::new("mailings.finish", "Finish & Merge", "Mailings › Finish", finish)
            .params(r#"{"path"?: string (save the merged document), "from"?: n, "to"?: n, "records"?: "all|current", "current"?: bool (only the record Preview Results shows), "blankLines"?: bool (default false: a paragraph whose merge fields came out empty, with nothing else in it, is left out — Word's "Don't print blank lines when data fields are empty")}"#)
            .key(super::non_mac("Alt+Shift+N"))
            .when(has_recipients),
        // Word's Merge to Printer (Alt+Shift+M): the merged letters, then the Print page. Doc4Me
        // prints through its Print page, so the merge replaces the document as Finish & Merge
        // does (the window asks to save it first).
        CommandSpec::new("mailings.print", "Print Documents", "Mailings › Finish › Finish & Merge", |s, v| {
            let r = finish(s, v)?;
            s.push_ui_request(json!({"open": "print"}));
            Ok(r)
        })
        .params(r#"{"from"?: n, "to"?: n, "current"?: bool, "blankLines"?: bool (as for mailings.finish)}"#)
        .key(super::non_mac("Alt+Shift+M"))
        .when(has_recipients),
        CommandSpec::new("mailings.printDocuments", "Print Documents", "Mailings › Finish › Finish & Merge", |s, v| {
            let mut params = v.clone();
            if let Some(object) = params.as_object_mut() {
                object.remove("path");
            }
            let r = finish(s, &params)?;
            s.push_ui_request(json!({"open": "print"}));
            Ok(r)
        })
        .params(r#"{"from"?: n, "to"?: n, "records"?: "all|current", "current"?: bool, "blankLines"?: bool} — merge and open Print"#)
        .when(has_recipients),
        CommandSpec::new("mailings.query", "Filter and Sort", "Mailings › Edit Recipient List", query)
            .params(r#"{"filter"?: [{"field": name, "op": "eq|ne|lt|gt|le|ge|blank|notBlank|contains|notContains", "value"?: string, "or"?: bool (joined to the rule before by Or; And binds first)}], "sort"?: [{"field": name, "descending"?: bool}], "clear"?: true} → {"records", "of", "query"}: the records the merge uses and their order (numbers compare as numbers, text without regard to case); no parameters returns the query in effect"#)
            .when(has_list)
            .pure(),
        CommandSpec::new("mailings.filterRecipients", "Filter Recipients", "Mailings › Edit Recipient List", filter_recipients_compat)
            .params(r#"{"rules"?: [{"field": string, "op": "equal|notEqual|less|greater|lessOrEqual|greaterOrEqual|blank|notBlank|contains|notContains", "value"?: string, "join"?: "and|or"}], "sort"?: [{"field": string, "descending"?: bool}]} (Doc4Me-compatible Filter and Sort command)"#)
            .when(has_list)
            .pure(),
        CommandSpec::new("mailings.sortRecipients", "Sort Recipients", "Mailings › Edit Recipient List", sort_recipients_compat)
            .params(r#"{"sort"?: [{"field": string, "descending"?: bool}]} | {"field": string, "descending"?: bool} (keeps the current filter)"#)
            .when(has_list)
            .pure(),
        CommandSpec::new("mailings.manageFields", "Manage Fields", "Mailings › Edit Recipient List", manage_fields)
            .params(r#"{"add"?: name, "remove"?: name, "rename"?: {"from": name, "to": name}} → {"fields"}: the recipient list's fields changed (a new field is blank in every record; a change ends Filter and Sort); none of them opens Edit Recipient List"#)
            .when(has_list)
            .pure(),
        CommandSpec::new("insert.database", "Insert Database", "Customize Ribbon › All Commands", database).params(
            r#"{"csv"?: string, "path"?: string (.csv/.tsv/.txt, or a .xlsx/.xlsm/.xls/.ods workbook), "data"?: base64, "sheet"?: name | number, "headers"?: bool (the first row names the fields; default true), "fields"?: [name] (the columns, in order; default all), "from"?: n, "to"?: n (the records; default all), "preview"?: true (only the source's {"fields", "records"})} → {"rows", "cols"}: the data as a table at the caret, field names in a header row; a workbook with several sheets and none chosen returns {"sheets", "chooseSheet": true}"#,
        ),
        CommandSpec::new("mailings.envelopes", "Envelopes", "Mailings › Create", envelopes).params(
            r#"{"delivery": string, "return"?: string, "size"?: "Envelope #10|#9|Monarch|DL|C4|C5|C6|B5", "width"?: pt, "height"?: pt, "add"?: bool (add to this document instead of a new one)}"#,
        ),
        CommandSpec::new("mailings.labels", "Labels", "Mailings › Create", labels).params(
            r#"{"text"?: string, "product"?: "letter-3x10|letter-2x10|letter-2x7|letter-2x5|letter-4x20|a4-3x7|a4-2x7|a4-3x8|a4-2x4", "rows"?: n, "cols"?: n, "fromRecipients"?: bool, "single"?: {"row": n, "col": n}}"#,
        ),
    ]
}

fn insert_field(s: &mut Session, instr: &str, placeholder: &str) -> CmdResult {
    let props = s.typing_props();
    let at = delete_selection(s)?;
    let end = s.doc.insert_object(
        &at,
        InlineObject::Field { instr: instr.to_string(), result: placeholder.to_string(), locked: false, dirty: false, code: false, form: None },
        &props,
    )?;
    s.sel = Selection::caret(end);
    refresh(s);
    sel_result(s)
}

/// Parse CSV (RFC 4180-ish: quotes, doubled quotes, commas/semicolons/tabs).
///
/// Every record is later padded to the widest one, so a list whose records times its widest record
/// pass [`MAX_CELLS`] is refused while it is read: a small hostile file (one very wide record, then
/// many short ones) never fills the memory. (Behaviour from KhianKrub.)
pub fn parse_csv(text: &str) -> Result<Vec<Vec<String>>, CmdError> {
    let mut widest = 0usize;
    // The separator is the one its first record that isn't blank uses most; a quoted name in it can
    // span lines.
    let mut quoted = false;
    let mut unquoted = String::new();
    for c in text.split_inclusive(['\n', '\r']).skip_while(|line| line.trim().is_empty()).flat_map(str::chars) {
        if c == '"' {
            quoted = !quoted;
        } else if !quoted {
            if matches!(c, '\n' | '\r') {
                break;
            }
            unquoted.push(c);
        }
    }
    let sep = [',', ';', '\t'].into_iter().max_by_key(|c| unquoted.matches(*c).count()).unwrap_or(',');
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut q = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if q {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cell.push('"');
                    chars.next();
                } else {
                    q = false;
                }
            } else {
                cell.push(c);
            }
        } else if c == '"' {
            q = true;
        } else if c == sep {
            // A record over [`MAX_FIELDS`] is cut there afterwards: one more cell shows it is over.
            let cell = std::mem::take(&mut cell);
            if row.len() < MAX_FIELDS {
                row.push(cell);
            }
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut cell));
            if row.iter().any(|x| !x.is_empty()) {
                widest = widest.max(row.len());
                rows.push(std::mem::take(&mut row));
                if rows.len().saturating_mul(widest) > MAX_CELLS {
                    return Err(too_many_cells());
                }
            } else {
                row.clear();
            }
        } else {
            cell.push(c);
        }
        if rows.len() > 100_000 {
            break;
        }
    }
    row.push(cell);
    if row.iter().any(|x| !x.is_empty()) {
        widest = widest.max(row.len());
        rows.push(row);
    }
    if rows.len().saturating_mul(widest) > MAX_CELLS { Err(too_many_cells()) } else { Ok(rows) }
}

fn too_many_cells() -> CmdError {
    CmdError::Failed(format!("the list can't have more than {MAX_CELLS} cells (its records times its widest record)"))
}

/// Most records and fields a recipient list keeps.
const MAX_RECORDS: usize = 100_000;
const MAX_FIELDS: usize = 1_000;
/// Most cells a list given as text has: its records times its widest record.
const MAX_CELLS: usize = 10_000_000;

fn cell(x: &Value) -> String {
    match x {
        Value::Null => String::new(),
        Value::String(t) => t.clone(),
        other => other.to_string(),
    }
}

/// A recipient table from `rows` (objects keyed by field, or arrays in `fields` order). Without
/// `fields`, the columns are the objects' keys.
fn table_from_rows(fields: Option<&Vec<Value>>, arr: &[Value]) -> Result<(Vec<String>, Vec<Vec<String>>), CmdError> {
    let headers: Vec<String> = match fields {
        Some(f) => f.iter().take(MAX_FIELDS).map(|h| cell(h).trim().to_string()).collect(),
        None => {
            if arr.iter().any(Value::is_array) {
                return Err(CmdError::Params("`fields` is required when `rows` are arrays".into()));
            }
            let mut headers: Vec<String> = Vec::new();
            for o in arr.iter().filter_map(Value::as_object) {
                for k in o.keys() {
                    if !headers.contains(k) && headers.len() < MAX_FIELDS {
                        headers.push(k.clone());
                    }
                }
            }
            headers
        }
    };
    let rows = arr
        .iter()
        .take(MAX_RECORDS)
        .filter_map(|r| match r {
            Value::Array(cells) => Some((0..headers.len()).map(|i| cells.get(i).map(cell).unwrap_or_default()).collect()),
            Value::Object(o) => Some(headers.iter().map(|h| o.get(h).map(cell).unwrap_or_default()).collect()),
            _ => None,
        })
        .collect();
    Ok((headers, rows))
}

/// A data source's rows, from `csv` text, a file's `path`, or its bytes as base64 `data`
/// (CSV/TSV/text, or a .xlsx/.xlsm/.xls/.ods workbook and its `sheet`): `Ok((rows, sheet chosen))`,
/// or the workbook's sheet names when it has several and none was chosen.
type SourceRows = Result<(Vec<Vec<String>>, Value), Vec<String>>;

/// The records of a list given as text. Blank lines before the header row aren't records; a list
/// without a header row keeps them.
fn source_csv(text: &str, v: &Value) -> Result<Vec<Vec<String>>, CmdError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let blank = if p::bool(v, "headers") == Some(false) {
        0
    } else {
        text.split_inclusive(['\n', '\r']).take_while(|line| line.trim().is_empty()).map(str::len).sum()
    };
    parse_csv(text.get(blank..).unwrap_or_default())
}

fn read_source(v: &Value) -> Result<SourceRows, CmdError> {
    if let Some(c) = p::str(v, "csv") {
        return Ok(Ok((source_csv(c, v)?, Value::Null)));
    }
    let (bytes, ext) = if let Some(d) = p::str(v, "data") {
        let b = super::insert::base64_decode(d.trim()).ok_or_else(|| CmdError::Params("`data` isn't valid base64".into()))?;
        (b, p::str(v, "path").and_then(extension))
    } else if let Some(path) = p::str(v, "path") {
        (read_file(path)?, extension(path))
    } else {
        return Err(CmdError::Params("`csv`, `path`, `data` or `rows` required".into()));
    };
    let spreadsheet = ext.as_deref().is_some_and(doc4me_formats::sheet::is_extension) || doc4me_formats::sheet::detect(&bytes).is_some();
    if !spreadsheet {
        let text = match p::str(v, "encoding").map(str::trim).filter(|e| !e.is_empty()) {
            Some(label) => doc4me_formats::txt::decode_as(&bytes, label).ok_or_else(|| CmdError::Params(format!("unknown `encoding` `{label}`")))?,
            None => crate::io::decode_text(&bytes),
        };
        return Ok(Ok((source_csv(&text, v)?, Value::Null)));
    }
    use doc4me_formats::sheet::{Pick, read_rows, sheet_names};
    let pick = match v.get("sheet") {
        Some(Value::String(n)) => Pick::Name(n.as_str()),
        Some(x) if x.as_u64().is_some_and(|n| n >= 1) => {
            Pick::Index(usize::try_from(x.as_u64().unwrap_or(1).saturating_sub(1)).unwrap_or(usize::MAX))
        }
        Some(Value::Null) | None => {
            let names = sheet_names(&bytes).map_err(CmdError::Failed)?;
            if names.len() > 1 {
                return Ok(Err(names));
            }
            Pick::Index(0)
        }
        Some(_) => return Err(CmdError::Params("`sheet` must be a sheet name or number".into())),
    };
    let (names, rows) = read_rows(&bytes, pick).map_err(CmdError::Failed)?;
    let chosen = match pick {
        Pick::Index(i) => names.get(i).cloned(),
        Pick::Name(n) => names.iter().find(|s| s.as_str() == n).or_else(|| names.iter().find(|s| s.eq_ignore_ascii_case(n.trim()))).cloned(),
    };
    Ok(Ok((rows, json!(chosen))))
}

fn recipients(s: &mut Session, v: &Value) -> CmdResult {
    let mut sheet = Value::Null;
    let (headers, rows) = if let Some(arr) = v.get("rows").and_then(Value::as_array) {
        table_from_rows(v.get("fields").and_then(Value::as_array), arr)?
    } else {
        let (mut all, chosen) = match read_source(v)? {
            Ok(x) => x,
            Err(names) => return Ok(json!({"sheets": names, "chooseSheet": true})),
        };
        sheet = chosen;
        // Header Options: the field names come from a header source, and every row of the data
        // source is a record.
        match header_fields(v)? {
            Some(mut names) => {
                // Columns past the names are kept, as Column N.
                let width = all.iter().map(Vec::len).max().unwrap_or(0);
                names.resize(width.max(names.len()), String::new());
                all.insert(0, names);
                header_split(all, true)?
            }
            None => header_split(all, p::bool(v, "headers").unwrap_or(true))?,
        }
    };
    s.merge.headers = headers;
    s.merge.rows = rows;
    s.merge.all_rows = None;
    s.merge.query = Value::Null;
    s.merge.record = 0;
    if s.merge.rows.is_empty() {
        s.merge.preview = false;
    }
    refresh_shown(s);
    let mut r = json!({"fields": s.merge.headers, "records": s.merge.rows.len()});
    if !sheet.is_null() {
        r["sheet"] = sheet;
    }
    Ok(r)
}

/// Word's fields for a new data or header source (Create Data Source, Create Header Source).
pub const DEFAULT_FIELDS: [&str; 13] = [
    "Title",
    "FirstName",
    "LastName",
    "JobTitle",
    "Company",
    "Address1",
    "Address2",
    "City",
    "State",
    "PostalCode",
    "Country",
    "HomePhone",
    "WorkPhone",
];

/// Word's Manage Fields (the data source's fields): add one, remove one, or rename one.
fn manage_fields(s: &mut Session, v: &Value) -> CmdResult {
    let name = |k: &str, x: Option<&Value>| -> Result<Option<String>, CmdError> {
        match x {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(t)) => {
                let t: String = t.trim().chars().filter(|c| !c.is_control()).collect();
                if t.is_empty() || t.chars().count() > MAX_FIELD_CHARS {
                    return Err(CmdError::Params(format!("`{k}` is a field name of 1 to {MAX_FIELD_CHARS} characters")));
                }
                Ok(Some(t))
            }
            Some(_) => Err(CmdError::Params(format!("`{k}` must be a field name"))),
        }
    };
    let add = name("add", v.get("add"))?;
    let remove = name("remove", v.get("remove"))?;
    let rename = match v.get("rename") {
        None | Some(Value::Null) => None,
        Some(r @ Value::Object(_)) => match (name("rename.from", r.get("from"))?, name("rename.to", r.get("to"))?) {
            (Some(f), Some(t)) => Some((f, t)),
            _ => return Err(CmdError::Params("`rename` needs `from` and `to`".into())),
        },
        Some(_) => return Err(CmdError::Params("`rename` must be {\"from\", \"to\"}".into())),
    };
    if add.is_none() && remove.is_none() && rename.is_none() {
        s.push_ui_request(json!({"open": "recipientList"}));
        return Ok(json!({"fields": s.merge.headers, "opened": true}));
    }
    // Check everything against the fields as they will be before changing anything.
    let mut headers = s.merge.headers.clone();
    let find = |h: &[String], n: &str| h.iter().position(|x| x == n).or_else(|| h.iter().position(|x| x.eq_ignore_ascii_case(n)));
    let taken = |h: &[String], n: &str, except: Option<usize>| h.iter().enumerate().any(|(i, x)| Some(i) != except && x.eq_ignore_ascii_case(n));
    let mut removed = None;
    if let Some((f, t)) = &rename {
        let i = find(&headers, f).ok_or_else(|| CmdError::Params(format!("no field `{f}`")))?;
        if taken(&headers, t, Some(i)) {
            return Err(CmdError::Params(format!("there is already a field `{t}`")));
        }
        headers[i] = t.clone();
    }
    if let Some(r) = &remove {
        let i = find(&headers, r).ok_or_else(|| CmdError::Params(format!("no field `{r}`")))?;
        if headers.len() == 1 {
            return Err(CmdError::Params("a recipient list keeps at least one field".into()));
        }
        headers.remove(i);
        removed = Some(i);
    }
    if let Some(a) = &add {
        if taken(&headers, a, None) {
            return Err(CmdError::Params(format!("there is already a field `{a}`")));
        }
        if headers.len() >= MAX_FIELDS {
            return Err(CmdError::Params(format!("a recipient list has at most {MAX_FIELDS} fields")));
        }
        headers.push(a.clone());
    }
    // Changing the fields ends Filter and Sort (its rules name fields), as editing the list does.
    if let Some(all) = s.merge.all_rows.take() {
        s.merge.rows = all;
        s.merge.query = Value::Null;
    }
    let width = s.merge.headers.len();
    for row in &mut s.merge.rows {
        row.resize(width, String::new());
        if let Some(i) = removed {
            row.remove(i);
        }
        if add.is_some() {
            row.push(String::new());
        }
    }
    s.merge.headers = headers;
    s.merge.record = s.merge.record.min(s.merge.rows.len().saturating_sub(1));
    Ok(json!({"fields": s.merge.headers}))
}

/// Longest field name a header source keeps, in characters.
const MAX_FIELD_CHARS: usize = 40;

/// `headerFields` (the names) or `headerSource` (a file whose first row has them), if given.
fn header_fields(v: &Value) -> Result<Option<Vec<String>>, CmdError> {
    if let Some(a) = v.get("headerFields").filter(|x| !x.is_null()) {
        return field_list(a).map(Some);
    }
    match p::str(v, "headerSource") {
        Some(path) => read_header_source(path).map(Some),
        None => Ok(None),
    }
}

/// A list of field names: 1–1000 different names of up to 40 characters, one line each.
fn field_list(a: &Value) -> Result<Vec<String>, CmdError> {
    let names: Vec<String> = a
        .as_array()
        .ok_or_else(|| CmdError::Params("the fields are a list of names".into()))?
        .iter()
        .map(|n| n.as_str().map(|t| t.trim().to_string()).ok_or_else(|| CmdError::Params("a field name is text".into())))
        .collect::<Result<_, _>>()?;
    if names.is_empty() || names.len() > MAX_FIELDS {
        return Err(CmdError::Params(format!("give 1–{MAX_FIELDS} field names")));
    }
    if let Some(bad) = names.iter().find(|n| n.is_empty() || n.chars().count() > MAX_FIELD_CHARS || n.contains(['\n', '\r', '\t'])) {
        return Err(CmdError::Params(format!("a field name has 1–{MAX_FIELD_CHARS} characters on one line: \"{bad}\"")));
    }
    let mut seen = std::collections::HashSet::new();
    if let Some(dup) = names.iter().find(|n| !seen.insert(n.to_lowercase())) {
        return Err(CmdError::Params(format!("the field \"{dup}\" is listed twice")));
    }
    Ok(names)
}

/// The field names in a header source: its first row with any text (a workbook's first sheet).
fn read_header_source(path: &str) -> Result<Vec<String>, CmdError> {
    let (rows, _) = match read_source(&json!({"path": path, "sheet": 1}))? {
        Ok(x) => x,
        Err(_) => return Err(CmdError::Failed("the header source has no sheet to read".into())),
    };
    let first =
        rows.into_iter().find(|r| r.iter().any(|c| !c.trim().is_empty())).ok_or_else(|| CmdError::Failed("the header source is empty".into()))?;
    Ok(first.into_iter().take(MAX_FIELDS).collect())
}

/// Header Options › Create: write a header source, the field names as one row (tab-separated
/// for .tsv and .txt, comma-separated otherwise). Header Options › Open: read its names.
fn header_source(_: &mut Session, v: &Value) -> CmdResult {
    let path = p::req_str(v, "path")?;
    let Some(a) = v.get("fields").filter(|x| !x.is_null()) else {
        return Ok(json!({"fields": read_header_source(path)?}));
    };
    let names = field_list(a)?;
    let tab = matches!(extension(path).as_deref(), Some("tsv" | "txt"));
    let cell = |n: &String| if !tab && n.contains([',', '"']) { format!("\"{}\"", n.replace('"', "\"\"")) } else { n.clone() };
    let line = names.iter().map(cell).collect::<Vec<_>>().join(if tab { "\t" } else { "," });
    // Through `io`, which keeps automation inside its write root.
    crate::io::write_file(path, format!("{line}\r\n").as_bytes()).map_err(|e| CmdError::Failed(format!("couldn't save the header source: {e}")))?;
    Ok(json!({"fields": names, "path": path}))
}

/// Most rules a Filter Records query keeps (Word offers six).
const MAX_RULES: usize = 6;
/// Most Sort Records keys (Word offers three).
const MAX_SORT_KEYS: usize = 3;

/// Orders two cells: numbers (compared numerically) before text (compared
/// case-insensitively). This is a total order, so `sort_by` stays consistent
/// (and can't panic) on columns that mix numbers and text, such as `9`, `10`, `1A`.
fn compare_values(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering::{Greater, Less};
    let number = |s: &str| s.parse::<f64>().ok().filter(|x| x.is_finite());
    let (a, b) = (a.trim(), b.trim());
    match (number(a), number(b)) {
        // A spreadsheet can export -0.00. It ties with 0 for both filtering and sorting.
        (Some(x), Some(y)) if x == y => std::cmp::Ordering::Equal,
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => Less,
        (None, Some(_)) => Greater,
        (None, None) => a.to_lowercase().cmp(&b.to_lowercase()),
    }
}

/// [`refresh`] for the non-mutating recipient-list commands: in a protected document the merge
/// fields' shown results stay as they are, since these commands skip the protection checks and
/// undo (Preview Results and the record buttons, which mutate, show the new list's values).
fn refresh_shown(s: &mut Session) {
    if !crate::cmd::protect::enforced(&s.doc) {
        refresh(s);
    }
}

/// A rule's value as text; a number or a yes/no compares as it is written.
fn rule_value(rule: &Value) -> String {
    match rule.get("value") {
        Some(Value::String(t)) => t.clone(),
        Some(x @ (Value::Number(_) | Value::Bool(_))) => x.to_string(),
        _ => String::new(),
    }
}

/// Filter and Sort (Edit Recipient List › Refine recipient list): which records the merge uses,
/// and in what order. The whole list stays; `clear` brings it back.
/// A filter rule: field, comparison, value, joined to the rule above by Or.
type FilterRule = (usize, String, String, bool);

/// A query's rules and sort keys (field, descending), checked against the list's `headers`.
fn read_query(headers: &[String], v: &Value) -> Result<(Vec<FilterRule>, Vec<(usize, bool)>), CmdError> {
    let field = |name: &str| {
        headers.iter().position(|h| h == name || h.eq_ignore_ascii_case(name)).ok_or_else(|| CmdError::Params(format!("no field `{name}`")))
    };
    let mut rules = Vec::new();
    for r in v.get("filter").and_then(Value::as_array).into_iter().flatten().take(MAX_RULES + 1) {
        if rules.len() == MAX_RULES {
            return Err(CmdError::Params(format!("at most {MAX_RULES} filter rules")));
        }
        let f = field(p::str(r, "field").unwrap_or(""))?;
        let op = match p::str(r, "op").unwrap_or("eq") {
            "=" | "==" => "eq",
            "<>" | "!=" => "ne",
            "<" => "lt",
            ">" => "gt",
            "<=" => "le",
            ">=" => "ge",
            op => op,
        };
        if !["eq", "ne", "lt", "gt", "le", "ge", "blank", "notBlank", "contains", "notContains"].contains(&op) {
            return Err(CmdError::Params(format!("unknown comparison `{op}`")));
        }
        rules.push((f, op.to_string(), rule_value(r), p::bool(r, "or").unwrap_or(false)));
    }
    let mut keys = Vec::new();
    for k in v.get("sort").and_then(Value::as_array).into_iter().flatten() {
        if keys.len() == MAX_SORT_KEYS {
            return Err(CmdError::Params(format!("at most {MAX_SORT_KEYS} sort fields")));
        }
        keys.push((field(p::str(k, "field").unwrap_or(""))?, p::bool(k, "descending").unwrap_or(false)));
    }
    Ok((rules, keys))
}

/// Whether the filter `rules` keep `row`. And binds before Or: the rules split into Or groups
/// whose rules must all hold.
fn rules_keep(rules: &[FilterRule], row: &[String]) -> bool {
    let test = |(f, op, value, _): &FilterRule| {
        let cell = row.get(*f).map_or("", String::as_str);
        let ord = compare_values(cell, value);
        match op.as_str() {
            "eq" => ord.is_eq(),
            "ne" => !ord.is_eq(),
            "lt" => ord.is_lt(),
            "gt" => ord.is_gt(),
            "le" => ord.is_le(),
            "ge" => ord.is_ge(),
            "blank" => cell.trim().is_empty(),
            "notBlank" => !cell.trim().is_empty(),
            "contains" => cell.to_lowercase().contains(&value.to_lowercase()),
            _ => !cell.to_lowercase().contains(&value.to_lowercase()),
        }
    };
    if rules.is_empty() {
        return true;
    }
    let mut groups: Vec<Vec<&FilterRule>> = Vec::new();
    for r in rules {
        match groups.last_mut() {
            Some(g) if !r.3 => g.push(r),
            _ => groups.push(vec![r]),
        }
    }
    groups.iter().any(|g| g.iter().all(|r| test(r)))
}

/// Which of `rows` the filter in effect keeps, by `headers` (the list as it is being edited);
/// `None` with no filter, or when a rule names a field the list no longer has.
pub fn merged_rows(s: &Session, headers: &[String], rows: &[Vec<String>]) -> Option<Vec<bool>> {
    let (rules, _) = read_query(headers, &s.merge.query).ok()?;
    (!rules.is_empty()).then(|| rows.iter().map(|r| rules_keep(&rules, r)).collect())
}

fn query(s: &mut Session, v: &Value) -> CmdResult {
    let has = |k: &str| v.get(k).is_some_and(|x| !x.is_null());
    if !has("filter") && !has("sort") && p::bool(v, "clear") != Some(true) {
        let of = s.merge.all_rows.as_ref().map_or(s.merge.rows.len(), Vec::len);
        return Ok(json!({"records": s.merge.rows.len(), "of": of, "query": s.merge.query}));
    }
    let (rules, keys) = read_query(&s.merge.headers, v)?;
    let all = s.merge.all_rows.take().unwrap_or_else(|| s.merge.rows.clone());
    if p::bool(v, "clear") == Some(true) || (rules.is_empty() && keys.is_empty()) {
        s.merge.rows = all;
        s.merge.query = Value::Null;
    } else {
        let mut rows: Vec<Vec<String>> = all.iter().filter(|r| rules_keep(&rules, r)).cloned().collect();
        rows.sort_by(|a, b| {
            keys.iter()
                .map(|(f, desc)| {
                    let o = compare_values(a.get(*f).map_or("", String::as_str), b.get(*f).map_or("", String::as_str));
                    if *desc { o.reverse() } else { o }
                })
                .find(|o| !o.is_eq())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        s.merge.rows = rows;
        s.merge.all_rows = Some(all);
        s.merge.query = json!({"filter": v.get("filter").cloned().unwrap_or(Value::Null), "sort": v.get("sort").cloned().unwrap_or(Value::Null)});
    }
    s.merge.record = 0;
    refresh_shown(s);
    let of = s.merge.all_rows.as_ref().map_or(s.merge.rows.len(), Vec::len);
    Ok(json!({"records": s.merge.rows.len(), "of": of, "query": s.merge.query}))
}

/// The filter in effect as `mailings.filterRecipients` takes it.
fn rules_of(query: &Value) -> Value {
    let rule = |r: &Value| {
        let op = match p::str(r, "op").unwrap_or("eq") {
            "eq" | "=" | "==" => "equal",
            "ne" | "<>" | "!=" => "notEqual",
            "lt" | "<" => "less",
            "gt" | ">" => "greater",
            "le" | "<=" => "lessOrEqual",
            "ge" | ">=" => "greaterOrEqual",
            op => op,
        };
        json!({
            "field": p::str(r, "field").unwrap_or(""),
            "op": op,
            "value": rule_value(r),
            "join": if p::bool(r, "or") == Some(true) { "or" } else { "and" },
        })
    };
    query.get("filter").and_then(Value::as_array).into_iter().flatten().map(rule).collect()
}

/// The sort in effect as `mailings.sortRecipients` takes it.
fn sort_of(query: &Value) -> Value {
    let key = |k: &Value| json!({"field": p::str(k, "field").unwrap_or(""), "descending": p::bool(k, "descending").unwrap_or(false)});
    query.get("sort").and_then(Value::as_array).into_iter().flatten().map(key).collect()
}

/// Accept Doc4Me's split filter API while sharing Doc4Me's combined query implementation.
fn filter_recipients_compat(s: &mut Session, v: &Value) -> CmdResult {
    let mut filters = Vec::new();
    if let Some(rules) = v.get("rules") {
        let rules = rules.as_array().ok_or_else(|| CmdError::Params("`rules` must be an array".into()))?;
        for (i, rule) in rules.iter().take(MAX_RULES + 1).enumerate() {
            let op = p::str(rule, "op").unwrap_or("equal");
            let op = match op {
                "equal" => "eq",
                "notEqual" => "ne",
                "less" => "lt",
                "greater" => "gt",
                "lessOrEqual" => "le",
                "greaterOrEqual" => "ge",
                "blank" | "notBlank" | "contains" | "notContains" => op,
                other => other,
            };
            let or = match p::str(rule, "join") {
                None | Some("and") => false,
                Some("or") if i > 0 => true,
                Some("or") => false,
                Some(other) => return Err(CmdError::Params(format!("unknown rule join `{other}`; use and or or"))),
            };
            filters.push(json!({
                "field": p::str(rule, "field").unwrap_or(""),
                "op": op,
                "value": rule_value(rule),
                "or": or,
            }));
        }
    }
    let params = if v.get("rules").is_none() && v.get("sort").is_none() {
        json!({"clear": true})
    } else {
        json!({"filter": filters, "sort": v.get("sort").cloned().unwrap_or(Value::Null)})
    };
    query(s, &params)
}

/// Accept the split sort command and preserve the query's current filter.
fn sort_recipients_compat(s: &mut Session, v: &Value) -> CmdResult {
    let sort = match v.get("sort") {
        Some(Value::Array(a)) => Value::Array(a.clone()),
        Some(_) => return Err(CmdError::Params("`sort` must be an array of {field, descending?}".into())),
        None if v.get("field").is_some() => json!([{
            "field": p::str(v, "field").unwrap_or(""),
            "descending": p::bool(v, "descending").unwrap_or(false),
        }]),
        None => json!([]),
    };
    query(s, &json!({"filter": s.merge.query.get("filter").cloned().unwrap_or(Value::Null), "sort": sort}))
}

/// Most rows Insert Database puts in a table (the header row included).
const MAX_DATABASE_ROWS: usize = 5000;
/// Word's widest table.
const MAX_DATABASE_COLS: usize = 63;

/// Insert Database (Word's Database toolbar): a data source as a table at the caret.
fn database(s: &mut Session, v: &Value) -> CmdResult {
    let (all, _) = match read_source(v)? {
        Ok(x) => x,
        Err(names) => {
            s.only_read();
            return Ok(json!({"sheets": names, "chooseSheet": true}));
        }
    };
    let headers = p::bool(v, "headers").unwrap_or(true);
    let (fields, records) = header_split(all, headers)?;
    // What the source holds, for the dialog to offer.
    if p::bool(v, "preview") == Some(true) {
        s.only_read();
        return Ok(json!({"fields": fields, "records": records.len()}));
    }
    let cols: Vec<usize> = match v.get("fields").and_then(Value::as_array) {
        Some(names) => names
            .iter()
            .map(|n| {
                let n = n.as_str().unwrap_or("");
                fields.iter().position(|f| f == n || f.eq_ignore_ascii_case(n)).ok_or_else(|| CmdError::Params(format!("no field `{n}`")))
            })
            .collect::<Result<_, _>>()?,
        None => (0..fields.len()).collect(),
    };
    if cols.is_empty() {
        return Err(CmdError::Params("choose at least one field".into()));
    }
    if cols.len() > MAX_DATABASE_COLS {
        return Err(CmdError::Params(format!("a table has at most {MAX_DATABASE_COLS} columns; choose fewer fields")));
    }
    let n = records.len();
    let from = (p::u64(v, "from").unwrap_or(1).max(1) as usize).saturating_sub(1).min(n);
    let to = (p::u64(v, "to").unwrap_or(n as u64) as usize).clamp(from, n);
    let mut data: Vec<Vec<String>> = Vec::new();
    if headers {
        data.push(cols.iter().map(|&c| fields[c].clone()).collect());
    }
    data.extend(records[from..to].iter().map(|r| cols.iter().map(|&c| r.get(c).cloned().unwrap_or_default()).collect()));
    data.truncate(MAX_DATABASE_ROWS);
    if data.is_empty() {
        return Err(CmdError::Params("no records in that range".into()));
    }
    let width = super::page::sect(s).text_width();
    let mut t = Table::new(data.len(), cols.len(), width);
    let props = s.typing_props();
    for (r, row) in data.iter().enumerate() {
        for (c, text) in row.iter().enumerate() {
            if let Some(cell) = t.rows.get_mut(r).and_then(|x| x.cells.get_mut(c)) {
                cell.blocks = vec![para_block(Paragraph::with_text(text, props.clone()))];
            }
        }
    }
    if headers && let Some(r) = t.rows.first_mut() {
        r.props.header = true;
    }
    let story = s.sel.focus.story;
    let path = super::insert::insert_block_at_caret(s, Block::Table(t))?;
    let mut first = path.0.clone();
    first.extend([0, 0, 0]);
    s.sel = Selection::caret(Pos { story, path: doc4me_doc::Path(first), off: 0 });
    Ok(json!({"rows": data.len(), "cols": cols.len()}))
}

/// A file's extension, lower case.
fn extension(path: &str) -> Option<String> {
    std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_ascii_lowercase())
}

fn read_file(path: &str) -> Result<Vec<u8>, CmdError> {
    crate::io::read_file(path).map_err(CmdError::Failed)
}

/// Field names and records from a table's rows: with `headers`, the first row names the fields
/// (blank names become `Column N`, repeats are numbered); otherwise every row is a record and
/// the fields are `Column 1`…`Column N`. Records are padded or cut to the fields, and capped.
fn header_split(mut all: Vec<Vec<String>>, headers: bool) -> Result<(Vec<String>, Vec<Vec<String>>), CmdError> {
    if all.is_empty() {
        return Err(CmdError::Failed("the recipient list is empty".into()));
    }
    let fields = if headers {
        let first = all.remove(0);
        doc4me_formats::sheet::field_names(&first[..first.len().min(MAX_FIELDS)])
    } else {
        let width = all.iter().map(Vec::len).max().unwrap_or(0).min(MAX_FIELDS);
        (1..=width).map(|i| format!("Column {i}")).collect()
    };
    all.truncate(MAX_RECORDS);
    for r in &mut all {
        r.resize(fields.len(), String::new());
    }
    Ok((fields, all))
}

fn step(s: &mut Session, d: i64) -> CmdResult {
    go_to(s, (s.merge.record as i64).saturating_add(d))
}

/// Preview record `idx` (0-based), clamped to the list.
fn go_to(s: &mut Session, idx: i64) -> CmdResult {
    let n = s.merge.rows.len().max(1) as i64;
    s.merge.record = idx.clamp(0, n - 1) as usize;
    s.merge.preview = true;
    refresh(s);
    Ok(json!({"record": s.merge.record + 1, "of": n}))
}

/// Field names used by MERGEFIELD fields in the document (body, headers and footers).
fn merge_fields(doc: &Document) -> Vec<String> {
    let mut v = Vec::new();
    for (story, path) in merge_stories(doc).into_iter().flat_map(|st| doc.para_paths(st).into_iter().map(move |p| (st, p))) {
        if let Some(p) = doc.para(story, &path) {
            for o in &p.objects {
                if let InlineObject::Field { instr, .. } = o
                    && let Some(name) = mergefield_name(instr).or_else(|| match keyword(instr).as_str() {
                        "IF" | "NEXTIF" | "SKIPIF" => rule_field(instr),
                        _ => None,
                    })
                    && !v.contains(&name)
                {
                    v.push(name);
                }
            }
        }
    }
    v
}

/// The merge field a `MERGEFIELD` code names; `None` for another field.
pub fn mergefield_name(instr: &str) -> Option<String> {
    // The field type ignores case and ends at a space or a quote, so `MERGEFIELDX` is another field.
    let t = instr.trim();
    let (kind, rest) = t.split_at_checked(t.find(|c: char| c.is_whitespace() || c == '"').unwrap_or(t.len()))?;
    if !kind.eq_ignore_ascii_case("MERGEFIELD") {
        return None;
    }
    Some(field_words(rest).into_iter().next().map(|(name, _)| name).unwrap_or_default())
}

/// Which columns hold address parts, by their English or Thai headings.
fn address_map(headers: &[String]) -> Value {
    let find = |names: &[&str]| headers.iter().find(|h| names.iter().any(|n| h.replace([' ', '_'], "").eq_ignore_ascii_case(n))).cloned();
    json!({
        "firstName": find(&["FirstName", "First", "GivenName", "ชื่อ"]),
        "lastName": find(&["LastName", "Last", "Surname", "FamilyName", "นามสกุล"]),
        "company": find(&["Company", "Organization", "CompanyName", "หน่วยงาน", "บริษัท", "โรงเรียน"]),
        "address": find(&["Address", "AddressLine1", "Address1", "Street", "ที่อยู่"]),
        "city": find(&["City", "Town", "อำเภอ", "เขต"]),
        "state": find(&["State", "Province", "Region", "จังหวัด"]),
        "postal": find(&["PostalCode", "ZIP", "ZipCode", "Postcode", "รหัสไปรษณีย์"]),
        "country": find(&["Country", "ประเทศ"]),
        "title": find(&["Title", "CourtesyTitle", "คำนำหน้า", "คำนำหน้าชื่อ"]),
    })
}

fn field_column(headers: &[String], field: &str) -> Option<usize> {
    headers.iter().position(|header| header.eq_ignore_ascii_case(field)).or_else(|| {
        // Word-authored fields can use underscores where the recipient header has spaces.
        let normalize = |byte: u8| if byte == b' ' { b'_' } else { byte.to_ascii_lowercase() };
        let mut matches = headers.iter().enumerate().filter(|(_, header)| header.bytes().map(normalize).eq(field.bytes().map(normalize)));
        let (index, _) = matches.next()?;
        matches.next().is_none().then_some(index)
    })
}

fn value(s: &Session, row: usize, field: &str) -> String {
    let Some(i) = field_column(&s.merge.headers, field) else { return String::new() };
    s.merge.rows.get(row).and_then(|r| r.get(i)).cloned().unwrap_or_default()
}

fn address_block(s: &Session, row: usize) -> String {
    let m = address_map(&s.merge.headers);
    let g = |k: &str| m.get(k).and_then(Value::as_str).map(|f| value(s, row, f)).unwrap_or_default();
    let name = if thai_headed(&m) {
        thai_name(&g("title"), &g("firstName"), &g("lastName"))
    } else {
        [g("title"), g("firstName"), g("lastName")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")
    };
    let city_line = [g("city"), [g("state"), g("postal")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    [name, g("company"), g("address"), city_line, g("country")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Whether the recipient list names its people under Thai headings: it is greeted in Thai.
fn thai_headed(map: &Value) -> bool {
    let column = |k: &str| map.get(k).and_then(Value::as_str);
    column("firstName").or_else(|| column("lastName")).is_some_and(is_thai)
}

fn is_thai(t: &str) -> bool {
    t.chars().any(|c| ('\u{0E00}'..='\u{0E7F}').contains(&c))
}

/// Title, first and last name: a Thai title is written against the first name (นายสมชาย ใจดี).
fn thai_name(title: &str, first: &str, last: &str) -> String {
    let gap = if title.is_empty() || first.is_empty() || is_thai(title) { "" } else { " " };
    [format!("{title}{gap}{first}").as_str(), last].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")
}

fn greeting(s: &Session, row: usize) -> String {
    let m = address_map(&s.merge.headers);
    let g = |k: &str| m.get(k).and_then(Value::as_str).map(|f| value(s, row, f)).unwrap_or_default();
    if thai_headed(&m) {
        let name = thai_name(&g("title"), &g("firstName"), &g("lastName"));
        return if name.is_empty() {
            "เรียน ท่านผู้เกี่ยวข้อง".into()
        } else {
            format!("เรียน {name}")
        };
    }
    let name = [g("firstName"), g("lastName")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    if name.is_empty() { "Dear Sir or Madam,".into() } else { format!("Dear {name},") }
}

/// What a merge-related field does for the current record.
enum Act {
    /// Show this text.
    Text(String),
    /// NEXT / a true NEXTIF: later fields in this merged document use the next record.
    Next,
    /// A true SKIPIF: drop this merged document and go on with the next record.
    Skip,
}

/// The merge field a rule tests: the name in its first nested field, if that is a MERGEFIELD.
fn rule_field(t: &str) -> Option<String> {
    mergefield_name(t.split_once('{').and_then(|(_, r)| r.split('}').next())?)
}

/// The text merge field `instr`, named `name`, shows for `row`: the record's value under the
/// field's numeric picture when the value is a number, then its capitalization switches. Also
/// says whether the picture was applied.
fn merge_field_text(s: &Session, instr: &str, name: &str, row: usize) -> (String, bool) {
    let raw = value(s, row, name);
    let picture = super::table_formula::merge_field_picture(instr);
    // Currency signs and digit grouping are read; a `%` value stays as it is, not losing its sign.
    let number = picture.as_ref().filter(|_| !raw.contains('%')).and_then(|_| super::table_formula::parse_number(&raw, None));
    let (text, formatted) = match (&picture, number) {
        (Some((picture, _)), Some(number)) => (super::table_formula::format_picture(number, picture), true),
        _ => (raw, false),
    };
    let apply_case_switch = doc4me_layout::fields::apply_case_switch;
    let text = if let Some((_, Some(span))) = picture {
        // The picture sits between complete switches. Apply both sides in field order.
        apply_case_switch(&instr[span.end..], apply_case_switch(&instr[..span.start], text))
    } else {
        apply_case_switch(instr, text)
    };
    (text, formatted)
}

/// Comparison of a rule condition `{ MERGEFIELD X } op "value" …` (IF, SKIPIF, NEXTIF) for
/// `row`: whether it holds, and the quoted texts after the value (IF's true / false text).
fn condition(s: &Session, t: &str, row: usize) -> (bool, Vec<String>) {
    let field = rule_field(t).unwrap_or_default();
    let rest = t.split_once('}').map(|(_, r)| r).unwrap_or("");
    let op: String = rest.trim_start().chars().take_while(|c| matches!(c, '<'..='>')).collect();
    // The value can be bare (e.g. >= 18). Consume it before looking for quoted branches.
    let operands = rest.trim_start().strip_prefix(&op).unwrap_or_default();
    let mut words = field_words(operands).into_iter();
    let cmp = words.next().map(|(w, _)| w).unwrap_or_default();
    let texts = words.filter(|(_, q)| *q).map(|(w, _)| w);
    let tested = t.split_once('{').and_then(|(_, r)| r.split('}').next()).unwrap_or("");
    let (v, formatted) = merge_field_text(s, tested, &field, row);
    // Numbers compare as numbers (Word: "7" = "7.0"), everything else as text. A numeric picture
    // may add currency signs, grouping or `%`, which don't make its result text.
    let number = |x: &str| if formatted { super::table_formula::parse_number(x, None) } else { x.trim().parse::<f64>().ok() };
    let ord = match (number(&v), number(&cmp)) {
        (Some(a), Some(b)) => a.partial_cmp(&b),
        _ => Some(v.as_str().cmp(cmp.as_str())),
    };
    use std::cmp::Ordering::{Equal, Greater, Less};
    let holds = match op.as_str() {
        "<>" => ord != Some(Equal),
        "<" => ord == Some(Less),
        ">" => ord == Some(Greater),
        "<=" => matches!(ord, Some(Less | Equal)),
        ">=" => matches!(ord, Some(Greater | Equal)),
        _ => ord == Some(Equal),
    };
    (holds, texts.collect())
}

/// The first word of a field instruction, upper-cased.
fn keyword(instr: &str) -> String {
    instr.split_whitespace().next().unwrap_or("").to_ascii_uppercase()
}

/// Evaluate a merge-related field for a record (None = not a merge field).
fn act(s: &Session, instr: &str, row: usize) -> Option<Act> {
    let t = instr.trim();
    if let Some(n) = mergefield_name(t) {
        return Some(Act::Text(merge_field_text(s, t, &n, row).0));
    }
    Some(match keyword(t).as_str() {
        "ADDRESSBLOCK" => Act::Text(address_block(s, row)),
        "GREETINGLINE" => Act::Text(greeting(s, row)),
        "MERGEREC" => Act::Text(row.saturating_add(1).to_string()),
        "NEXT" => Act::Next,
        // Without a merge field to test (e.g. a flattened nested field) a rule never fires.
        "NEXTIF" if rule_field(t).is_some() && condition(s, t, row).0 => Act::Next,
        "SKIPIF" if rule_field(t).is_some() && condition(s, t, row).0 => Act::Skip,
        "NEXTIF" | "SKIPIF" => Act::Text(String::new()),
        // IF { MERGEFIELD X } = "v" "then" "else" (an IF on other fields isn't ours to touch).
        "IF" if rule_field(t).is_some() => {
            let (holds, texts) = condition(s, t, row);
            Act::Text(texts.get(if holds { 0 } else { 1 }).cloned().unwrap_or_default())
        }
        _ => return None,
    })
}

/// What a merge field shows outside Preview Results (None = not a merge field).
fn placeholder(instr: &str) -> Option<String> {
    if let Some(n) = mergefield_name(instr) {
        return Some(format!("«{n}»"));
    }
    match keyword(instr).as_str() {
        "ADDRESSBLOCK" => Some("«AddressBlock»".into()),
        "GREETINGLINE" => Some("«GreetingLine»".into()),
        "NEXT" | "NEXTIF" | "SKIPIF" | "MERGEREC" => Some(String::new()),
        "IF" if rule_field(instr).is_some() => Some(String::new()),
        _ => None,
    }
}

/// The stories a merge resolves: the body, then every header and footer.
fn merge_stories(doc: &Document) -> Vec<StoryRef> {
    std::iter::once(StoryRef::Body).chain(header_footer_ids(doc).into_iter().map(StoryRef::Part)).collect()
}

fn header_footer_ids(doc: &Document) -> Vec<u32> {
    doc.parts.iter().filter(|(_, p)| matches!(p.kind, PartKind::Header | PartKind::Footer)).map(|(id, _)| *id).collect()
}

/// Update merge field results: record values when previewing, «Field» placeholders otherwise.
/// NEXT moves later fields of the previewed document to the next record, as Finish & Merge does.
pub fn refresh(s: &mut Session) {
    let preview = s.merge.preview && !s.merge.rows.is_empty();
    let last = s.merge.rows.len();
    for story in merge_stories(&s.doc) {
        let mut cur = s.merge.record;
        for path in s.doc.para_paths(story) {
            let updates: Vec<(usize, String)> = match s.doc.para(story, &path) {
                Some(p) => p
                    .objects
                    .iter()
                    .enumerate()
                    .filter_map(|(k, o)| {
                        let InlineObject::Field { instr, .. } = o else { return None };
                        let shown = placeholder(instr)?;
                        if !preview {
                            return Some((k, shown));
                        }
                        Some((
                            k,
                            match act(s, instr, cur) {
                                Some(Act::Text(t)) => t,
                                Some(Act::Next) => {
                                    cur = cur.saturating_add(1).min(last);
                                    String::new()
                                }
                                Some(Act::Skip) | None => String::new(),
                            },
                        ))
                    })
                    .collect(),
                None => continue,
            };
            if updates.is_empty() {
                continue;
            }
            if let Ok(p) = s.doc.para_mut(story, &path) {
                for (k, r) in updates {
                    if let Some(InlineObject::Field { result, dirty, .. }) = p.objects.get_mut(k) {
                        *result = r;
                        *dirty = false;
                    }
                }
                p.touch();
            }
        }
    }
    s.touch();
}

/// The records Finish & Merge and Print Documents take (0-based, end exclusive): `records`
/// all or current, or `from` and `to` by record number. A range with none is an error.
fn merge_range(s: &Session, v: &Value) -> Result<(usize, usize), CmdError> {
    let n = s.merge.rows.len();
    let given = |key: &str| v.get(key).filter(|x| !x.is_null());
    let bound = |key: &str, default: usize| -> Result<usize, CmdError> {
        let Some(value) = given(key) else { return Ok(default) };
        let number = value.as_u64().filter(|&x| x > 0).ok_or_else(|| CmdError::Params(format!("`{key}` must be a positive record number")))?;
        Ok(usize::try_from(number).unwrap_or(usize::MAX))
    };
    let (from, to) = match given("records").map(|x| x.as_str().unwrap_or_default().trim()) {
        None if p::bool(v, "current") == Some(true) => (s.merge.record.min(n.saturating_sub(1)), s.merge.record.saturating_add(1).min(n)),
        Some("current") => (s.merge.record.min(n.saturating_sub(1)), s.merge.record.saturating_add(1).min(n)),
        None | Some("all") => (bound("from", 1)?.saturating_sub(1), bound("to", n)?.min(n)),
        Some(_) => return Err(CmdError::Params("`records` must be all or current".into())),
    };
    if from >= to {
        return Err(CmdError::Failed(format!("no records from {} to {to} (the list has {n})", from.saturating_add(1))));
    }
    Ok((from, to))
}

/// Most merged documents' worth of body blocks Finish & Merge builds.
const MAX_MERGED_BLOCKS: usize = 200_000;

/// Build one merged copy per record: fields become plain text; records separated by page breaks
/// (letters) or new paragraphs (directory). A true SKIPIF drops the record's copy; NEXT moves the
/// rest of a copy to the next record, and the following copy starts after it. Headers and footers
/// are merged too: with merge fields in them, each letter becomes its own section with its own
/// header/footer copies.
fn finish(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(path) = p::str(v, "path") {
        let path = std::path::Path::new(path);
        let name = path.file_name().map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy());
        crate::cmd::file::check_keeps_password(s, &name).map_err(CmdError::Params)?;
    }
    let (from, to) = merge_range(s, v)?;
    let blank_lines = p::bool(v, "blankLines").unwrap_or(false);
    let directory = s.merge.kind == "directory";
    let hf: Vec<u32> =
        header_footer_ids(&s.doc).into_iter().filter(|id| s.doc.story(StoryRef::Part(*id)).is_some_and(|b| has_merge_fields(b, 0))).collect();
    let per_record = !directory && !hf.is_empty();
    let mut out = s.doc.clone();
    // The letters are ordinary documents: they have no data source to open.
    out.passthrough.remove(doc4me_docx::MAIL_MERGE_RELS);
    out.body.clear();
    let mut next_id = s.doc.parts.keys().next_back().map_or(1, |k| k.saturating_add(1));
    let mut start = from;
    let mut count = 0usize;
    let mut first_record = None;
    // The section that ends the previous letter (per-record sections only).
    let mut prev_section: Option<SectionProps> = None;
    while start < to {
        let mut body = s.doc.body.clone();
        let record = start;
        let mut cur = start;
        let keep = merge_blocks(s, &mut body, &mut cur, to, 0);
        start = cur.saturating_add(1);
        if !keep {
            continue;
        }
        if !blank_lines {
            drop_blank_lines(&s.doc.body, &mut body, 0);
        }
        first_record.get_or_insert(record);
        if per_record {
            // This letter's own header/footer copies, merged with its record.
            let mut map = Vec::new();
            for id in &hf {
                let Some(part) = s.doc.parts.get(id) else { continue };
                if next_id == u32::MAX {
                    return Err(CmdError::Failed("too many headers and footers to merge".into()));
                }
                let mut blocks = part.blocks.clone();
                let mut c = record;
                merge_blocks(s, &mut blocks, &mut c, to, 0);
                out.parts.insert(next_id, Part { kind: part.kind, blocks, body: part.body });
                map.push((*id, next_id));
                next_id += 1;
            }
            let mut first = true;
            for b in &mut body {
                if let Block::Para(p) = std::sync::Arc::make_mut(b)
                    && let Some(sp) = p.section.as_deref_mut()
                {
                    remap_headers(sp, &map, first);
                    first = false;
                }
            }
            let mut last = s.doc.last_section.clone();
            remap_headers(&mut last, &map, first);
            if let Some(prev) = prev_section.replace(last) {
                if !matches!(out.body.last().map(|b| &**b), Some(Block::Para(_))) {
                    out.body.push(para_block(Paragraph::new()));
                }
                if let Some(Block::Para(p)) = out.body.last_mut().map(std::sync::Arc::make_mut) {
                    p.section = Some(Box::new(prev));
                }
            }
        } else if count > 0
            && !directory
            && let Some(Block::Para(p)) = out.body.last_mut().map(std::sync::Arc::make_mut)
        {
            let end = p.len();
            let props = p.props_at(end).clone();
            let _ = p.insert_text(end, "\u{000C}", &props);
        }
        out.body.extend(body);
        count += 1;
        if out.body.len() > MAX_MERGED_BLOCKS {
            break;
        }
    }
    if let Some(last) = prev_section {
        // The template's own header/footer stories are replaced by the letters' copies.
        for id in &hf {
            out.parts.remove(id);
        }
        out.last_section = last;
    } else {
        // One shared header/footer (directory, or no letters): merged with the first record.
        let row = first_record.unwrap_or(from);
        for id in &hf {
            if let Some(part) = out.parts.get_mut(id) {
                let mut c = row;
                merge_blocks(s, &mut part.blocks, &mut c, to, 0);
            }
        }
    }
    out.ensure_nonempty();
    if let Some(path) = p::str(v, "path") {
        let password = s.password.as_ref().map(crate::io::Password::as_str);
        crate::io::save_path_with(std::path::Path::new(path), &out, password, &Default::default()).map_err(CmdError::Failed)?;
        return Ok(json!({"records": count, "path": path}));
    }
    // Another document: this one stays open with its fields, list and undo history.
    s.add_document(out)?;
    s.dirty = true;
    Ok(json!({"records": count}))
}

/// Point a letter's section at its own header/footer copies; the letter's first section starts
/// on a new page.
fn remap_headers(sp: &mut SectionProps, map: &[(u32, u32)], first: bool) {
    for slot in
        [&mut sp.headers.default, &mut sp.headers.first, &mut sp.headers.even, &mut sp.footers.default, &mut sp.footers.first, &mut sp.footers.even]
    {
        if let Some(id) = slot
            && let Some((_, new)) = map.iter().find(|(old, _)| old == id)
        {
            *id = *new;
        }
    }
    if first {
        sp.start = SectionStart::NextPage;
    }
}

/// Nesting depth of tables the merge descends into.
const MAX_DEPTH: usize = 32;

fn has_merge_fields(blocks: &Blocks, depth: usize) -> bool {
    depth <= MAX_DEPTH
        && blocks.iter().any(|b| match &**b {
            Block::Para(p) => p.objects.iter().any(|o| matches!(o, InlineObject::Field { instr, .. } if placeholder(instr).is_some())),
            Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).any(|c| has_merge_fields(&c.blocks, depth + 1)),
        })
}

/// "Don't print blank lines when data fields are empty": drop the paragraphs of a merged copy
/// that had merge fields and are now blank (`template` is the copy before merging: merging keeps
/// every block in its place). A table cell keeps its last paragraph, and a paragraph that ends a
/// section stays.
fn drop_blank_lines(template: &Blocks, merged: &mut Blocks, depth: usize) {
    if depth > MAX_DEPTH || template.len() != merged.len() {
        return;
    }
    let mut gone = Vec::new();
    for (i, (t, m)) in template.iter().zip(merged.iter_mut()).enumerate() {
        match (&**t, std::sync::Arc::make_mut(m)) {
            (Block::Para(tp), Block::Para(mp)) => {
                let had_fields = tp.objects.iter().any(|o| matches!(o, InlineObject::Field { instr, .. } if placeholder(instr).is_some()));
                let blank = mp.plain_text().trim().is_empty()
                    && mp.objects.iter().all(|o| matches!(o, InlineObject::BookmarkStart { .. } | InlineObject::BookmarkEnd { .. }))
                    && mp.section.is_none();
                if had_fields && blank {
                    gone.push(i);
                }
            }
            (Block::Table(tt), Block::Table(mt)) => {
                for (tc, mc) in tt.rows.iter().flat_map(|r| &r.cells).zip(mt.rows.iter_mut().flat_map(|r| &mut r.cells)) {
                    drop_blank_lines(&tc.blocks, &mut mc.blocks, depth + 1);
                }
            }
            _ => {}
        }
    }
    for i in gone.into_iter().rev() {
        // A cell ends with a paragraph: its last block stays.
        if depth == 0 || i + 1 < merged.len() {
            merged.remove(i);
        }
    }
}

/// Replace the merge fields in `blocks` by their text, in document order, starting with record
/// `*cur`. NEXT moves `*cur` on (records from `end` on are blank). Returns false when a SKIPIF
/// drops this merged document.
fn merge_blocks(s: &Session, blocks: &mut Blocks, cur: &mut usize, end: usize, depth: usize) -> bool {
    if depth > MAX_DEPTH {
        return true;
    }
    for b in blocks.iter_mut() {
        match std::sync::Arc::make_mut(b) {
            Block::Para(p) => {
                let mut repl = Vec::new();
                for off in p.object_offsets() {
                    let Some(InlineObject::Field { instr, .. }) = p.object_at(off) else { continue };
                    let row = if *cur < end { *cur } else { s.merge.rows.len() };
                    match act(s, instr, row) {
                        Some(Act::Text(t)) => repl.push((off, t)),
                        Some(Act::Next) => {
                            *cur = cur.saturating_add(1).min(end);
                            repl.push((off, String::new()));
                        }
                        Some(Act::Skip) => return false,
                        None => {}
                    }
                }
                for (off, val) in repl.into_iter().rev() {
                    let props = p.props_of_char(off).clone();
                    let _ = p.delete(off, off + doc4me_doc::para::OBJ.len_utf8());
                    let _ = p.insert_text(off, &val, &props);
                }
            }
            Block::Table(t) => {
                for c in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
                    if !merge_blocks(s, &mut c.blocks, cur, end, depth + 1) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

/// Common envelope sizes: name, width and height in points (long side first).
pub const ENVELOPE_SIZES: [(&str, f32, f32); 8] = [
    ("Envelope #10", 684.0, 297.0),
    ("Envelope #9", 639.0, 279.0),
    ("Envelope Monarch", 540.0, 279.0),
    ("Envelope DL", 623.6, 311.8),
    ("Envelope C4", 918.4, 649.1),
    ("Envelope C5", 649.1, 459.2),
    ("Envelope C6", 459.2, 323.1),
    ("Envelope B5", 708.7, 498.9),
];

/// Envelope size by name (`Envelope DL`, or just `DL`, any case), or `width`/`height` in points.
fn envelope_size(v: &Value) -> Result<(f32, f32), CmdError> {
    if let (Some(w), Some(h)) = (p::f32(v, "width"), p::f32(v, "height")) {
        let (w, h) = (w.clamp(144.0, 1584.0), h.clamp(144.0, 1584.0));
        return Ok((w.max(h), w.min(h)));
    }
    let name = p::str(v, "size").unwrap_or("Envelope #10").trim();
    ENVELOPE_SIZES
        .iter()
        .find(|(n, ..)| n.eq_ignore_ascii_case(name) || n.strip_prefix("Envelope ").is_some_and(|short| short.eq_ignore_ascii_case(name)))
        .map(|(_, w, h)| (*w, *h))
        .ok_or_else(|| CmdError::Params(format!("unknown envelope size `{name}`")))
}

/// Longest label or envelope address text accepted.
const MAX_LABEL_TEXT: usize = 2_000;

/// An optional label/envelope text parameter, rejected when longer than `MAX_LABEL_TEXT` characters.
fn label_text(v: &Value, key: &str) -> Result<Option<String>, CmdError> {
    match p::str(v, key) {
        Some(t) if t.chars().count() > MAX_LABEL_TEXT => Err(CmdError::Params(format!("`{key}` is longer than {MAX_LABEL_TEXT} characters"))),
        // A copied manual line break is a line of the address (#3383).
        t => Ok(t.map(p::line_feeds)),
    }
}

/// Envelopes: a landscape page with the return address at the top left and the delivery address
/// in the middle. As a new document, or (`add`) as a section of its own at the start of this one.
fn envelopes(s: &mut Session, v: &Value) -> CmdResult {
    let delivery = label_text(v, "delivery")?.unwrap_or_else(|| {
        if s.merge.rows.is_empty() { "Recipient Name\nStreet Address\nCity, ST 00000".into() } else { address_block(s, s.merge.record) }
    });
    let ret = label_text(v, "return")?.unwrap_or_default();
    let (w, h) = envelope_size(v)?;
    // Envelope Options › Font…: how each address looks.
    let font = |k: &str| -> Result<CharProps, CmdError> {
        let c = v.get(k).filter(|c| !c.is_null()).map(|c| serde_json::from_value::<CharProps>(c.clone())).transpose();
        c.map(Option::unwrap_or_default).map_err(|e| CmdError::Params(format!("`{k}`: {e}")))
    };
    let (delivery_font, return_font) = (font("deliveryFont")?, font("returnFont")?);
    let sect = SectionProps {
        page_w: w,
        page_h: h,
        landscape: true,
        margin_top: 22.0,
        margin_left: 22.0,
        margin_right: 22.0,
        margin_bottom: 22.0,
        ..Default::default()
    };
    // Addresses are capped: a pasted novel is not an address.
    let lines = |t: &str| t.split('\n').take(20).map(str::to_string).collect::<Vec<_>>();
    let mut blocks = Vec::new();
    let ret_lines = if ret.is_empty() { Vec::new() } else { lines(&ret) };
    for l in &ret_lines {
        blocks.push(para_block(Paragraph::with_text(l, CharProps::default()).styled(RETURN_STYLE)));
    }
    let spacer = (6 - ret_lines.len().min(6)).max(1);
    for _ in 0..spacer + 2 {
        blocks.push(para_block(Paragraph::new().styled("NoSpacing")));
    }
    let mut last = None;
    for l in lines(&delivery) {
        let mut p = Paragraph::with_text(&l, CharProps::default()).styled(ADDRESS_STYLE);
        p.props.indent_left = Some(w * 0.42);
        if let Some(prev) = last.replace(p) {
            blocks.push(para_block(prev));
        }
    }
    if p::bool(v, "add") == Some(true) {
        // The envelope's own section ends with its last address line.
        let mut end = last.unwrap_or_else(|| Paragraph::new().styled("NoSpacing"));
        end.section = Some(Box::new(sect));
        blocks.push(para_block(end));
        envelope_styles(&mut s.doc, &delivery_font, &return_font);
        let n = blocks.len();
        s.doc.body.splice(0..0, blocks);
        s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
        return Ok(json!({"width": w, "height": h, "added": n}));
    }
    blocks.extend(last.map(para_block));
    let mut d = Document::new();
    d.last_section = sect;
    d.body = blocks;
    envelope_styles(&mut d, &delivery_font, &return_font);
    s.add_document(d)?;
    Ok(json!({"width": w, "height": h}))
}

/// Word's styles for an envelope's delivery and return addresses.
pub const ADDRESS_STYLE: &str = "EnvelopeAddress";
pub const RETURN_STYLE: &str = "EnvelopeReturn";

/// Envelope Address (12 pt) and Envelope Return (10 pt), made in `doc` when it lacks them;
/// the fonts chosen with Envelope Options › Font… go into them.
fn envelope_styles(doc: &mut Document, delivery: &CharProps, ret: &CharProps) {
    for (id, name, size, chr) in [(ADDRESS_STYLE, "Envelope Address", 12.0, delivery), (RETURN_STYLE, "Envelope Return", 10.0, ret)] {
        if doc.styles.get(id).is_none() {
            std::sync::Arc::make_mut(&mut doc.styles).upsert(doc4me_doc::Style {
                id: id.into(),
                name: name.into(),
                kind: doc4me_doc::StyleKind::Paragraph,
                based_on: Some("NoSpacing".into()),
                chr: CharProps { size: Some(size), ..Default::default() },
                ..Default::default()
            });
        }
        if let Some(st) = std::sync::Arc::make_mut(&mut doc.styles).get_mut(id) {
            st.chr.overlay(chr);
        }
    }
}

/// A sheet of labels: the label size, how many across and down, and where the first one sits.
/// Lengths in points; the pitch is from one label's edge to the next one's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelProduct {
    pub id: &'static str,
    /// What the labels are for: `address`, `shipping` or `return`.
    pub kind: &'static str,
    /// Letter or A4.
    pub paper: &'static str,
    pub cols: usize,
    pub rows: usize,
    pub width: f32,
    pub height: f32,
    pub top: f32,
    pub side: f32,
    pub h_pitch: f32,
    pub v_pitch: f32,
}

const MM: f32 = 72.0 / 25.4;

/// Common label sheets (the sizes are the industry's; the names are ours).
pub const LABEL_PRODUCTS: [LabelProduct; 9] = [
    LabelProduct {
        id: "letter-3x10",
        kind: "address",
        paper: "Letter",
        cols: 3,
        rows: 10,
        width: 189.0,
        height: 72.0,
        top: 36.0,
        side: 13.5,
        h_pitch: 198.0,
        v_pitch: 72.0,
    },
    LabelProduct {
        id: "letter-2x10",
        kind: "address",
        paper: "Letter",
        cols: 2,
        rows: 10,
        width: 288.0,
        height: 72.0,
        top: 36.0,
        side: 11.25,
        h_pitch: 301.5,
        v_pitch: 72.0,
    },
    LabelProduct {
        id: "letter-2x7",
        kind: "address",
        paper: "Letter",
        cols: 2,
        rows: 7,
        width: 288.0,
        height: 96.0,
        top: 60.0,
        side: 11.25,
        h_pitch: 301.5,
        v_pitch: 96.0,
    },
    LabelProduct {
        id: "letter-2x5",
        kind: "shipping",
        paper: "Letter",
        cols: 2,
        rows: 5,
        width: 288.0,
        height: 144.0,
        top: 36.0,
        side: 11.25,
        h_pitch: 301.5,
        v_pitch: 144.0,
    },
    LabelProduct {
        id: "letter-4x20",
        kind: "return",
        paper: "Letter",
        cols: 4,
        rows: 20,
        width: 126.0,
        height: 36.0,
        top: 36.0,
        side: 21.6,
        h_pitch: 147.6,
        v_pitch: 36.0,
    },
    LabelProduct {
        id: "a4-3x7",
        kind: "address",
        paper: "A4",
        cols: 3,
        rows: 7,
        width: 63.5 * MM,
        height: 38.1 * MM,
        top: 15.15 * MM,
        side: 7.21 * MM,
        h_pitch: 66.04 * MM,
        v_pitch: 38.1 * MM,
    },
    LabelProduct {
        id: "a4-2x7",
        kind: "address",
        paper: "A4",
        cols: 2,
        rows: 7,
        width: 99.1 * MM,
        height: 38.1 * MM,
        top: 15.15 * MM,
        side: 4.65 * MM,
        h_pitch: 101.6 * MM,
        v_pitch: 38.1 * MM,
    },
    LabelProduct {
        id: "a4-3x8",
        kind: "address",
        paper: "A4",
        cols: 3,
        rows: 8,
        width: 63.5 * MM,
        height: 33.9 * MM,
        top: 12.9 * MM,
        side: 7.21 * MM,
        h_pitch: 66.04 * MM,
        v_pitch: 33.9 * MM,
    },
    LabelProduct {
        id: "a4-2x4",
        kind: "shipping",
        paper: "A4",
        cols: 2,
        rows: 4,
        width: 99.1 * MM,
        height: 67.7 * MM,
        top: 13.1 * MM,
        side: 4.65 * MM,
        h_pitch: 101.6 * MM,
        v_pitch: 67.7 * MM,
    },
];

impl LabelProduct {
    pub fn by_id(id: &str) -> Option<&'static LabelProduct> {
        LABEL_PRODUCTS.iter().find(|p| p.id == id)
    }
    /// Label size as people say it: inches on Letter, millimetres on A4.
    pub fn size_text(&self) -> String {
        if self.paper == "A4" {
            format!("{:.1} × {:.1} mm", self.width / MM, self.height / MM)
        } else {
            let i = |pt: f32| format!("{}", ((pt / 72.0) * 1000.0).round() / 1000.0);
            format!("{}\" × {}\"", i(self.width), i(self.height))
        }
    }
}

/// Labels: a new document with a table of labels laid out like the sheet (`product`; spacer
/// columns and rows stand for the gaps). A full page of the same `text` (or one recipient per
/// label), or (`single`: `{"row", "col"}`, from 1) one label at that place on the sheet.
fn labels(s: &mut Session, v: &Value) -> CmdResult {
    let prod = match p::str(v, "product") {
        Some(id) => *LabelProduct::by_id(id).ok_or_else(|| CmdError::Params(format!("unknown label product `{id}`")))?,
        None => LABEL_PRODUCTS[0],
    };
    let rows = p::u64(v, "rows").map_or(prod.rows, |n| n.clamp(1, 40) as usize);
    let cols = p::u64(v, "cols").map_or(prod.cols, |n| n.clamp(1, 10) as usize);
    let single = v.get("single").filter(|x| !x.is_null()).map(|x| {
        let at = |k: &str| x.get(k).and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
        (at("row").min(rows), at("col").min(cols))
    });
    let from_rec = single.is_none() && p::bool(v, "fromRecipients").unwrap_or(!s.merge.rows.is_empty() && p::str(v, "text").is_none());
    let text = label_text(v, "text")?.unwrap_or_else(|| "Name\nAddress\nCity, ST 00000".into());
    let (page_w, page_h) = if prod.paper == "A4" { (595.3, 841.9) } else { (612.0, 792.0) };
    let h_gap = (prod.h_pitch - prod.width).max(0.0);
    let v_gap = (prod.v_pitch - prod.height).max(0.0);
    let mut d = Document::new();
    d.last_section.page_w = page_w;
    d.last_section.page_h = page_h;
    d.last_section.margin_top = prod.top;
    d.last_section.margin_bottom = 0.0;
    d.last_section.margin_left = prod.side;
    d.last_section.margin_right = (page_w - prod.side - prod.h_pitch * (cols - 1) as f32 - prod.width).max(0.0);
    d.last_section.header = 0.0;
    d.last_section.footer = 0.0;
    // Grid columns: label, gap, label, …; rows likewise.
    let grid_cols: Vec<Option<usize>> = (0..cols).flat_map(|c| [Some(c)].into_iter().chain((c + 1 < cols && h_gap > 0.5).then_some(None))).collect();
    let grid_rows: Vec<Option<usize>> = (0..rows).flat_map(|r| [Some(r)].into_iter().chain((r + 1 < rows && v_gap > 0.5).then_some(None))).collect();
    let width: f32 = grid_cols.iter().map(|c| if c.is_some() { prod.width } else { h_gap }).sum();
    let per_sheet = rows * cols;
    let sheets = if from_rec { s.merge.rows.len().div_ceil(per_sheet).max(1) } else { 1 };
    let mut k = 0usize;
    let mut made = 0usize;
    d.body.clear();
    for sheet in 0..sheets {
        let mut t = Table::new(grid_rows.len(), grid_cols.len(), width);
        t.props.style = None;
        t.props.borders = Some(doc4me_doc::props::Borders::default());
        t.props.fixed = true;
        t.grid = grid_cols.iter().map(|c| if c.is_some() { prod.width } else { h_gap }).collect();
        for (row, r) in t.rows.iter_mut().zip(&grid_rows) {
            row.props.height = Some(if r.is_some() { prod.height } else { v_gap });
            row.props.height_rule = doc4me_doc::props::HeightRule::Exact;
            for (cell, c) in row.cells.iter_mut().zip(&grid_cols) {
                cell.props.width = Some(if c.is_some() { prod.width } else { h_gap });
                let (Some(r), Some(c)) = (r, c) else { continue };
                let content = match single {
                    Some((sr, sc)) if (sr, sc) != (r + 1, c + 1) => String::new(),
                    _ if from_rec => {
                        let rec = if k < s.merge.rows.len() { address_block(s, k) } else { String::new() };
                        k += 1;
                        rec
                    }
                    _ => text.clone(),
                };
                if !content.is_empty() {
                    made += 1;
                }
                cell.props.valign = Some(doc4me_doc::props::VAlign::Center);
                cell.blocks = content
                    .split('\n')
                    .take(20)
                    .map(|l| {
                        let mut p = Paragraph::with_text(l, CharProps::default()).styled("NoSpacing");
                        p.props.align = Some(Align::Left);
                        p.props.indent_left = Some(9.0);
                        para_block(p)
                    })
                    .collect();
            }
        }
        d.body.push(std::sync::Arc::new(Block::Table(t)));
        let mut end = Paragraph::new();
        if sheet + 1 < sheets {
            // End each sheet with the same next-page section, so the next table
            // starts at the product's top margin without a leading blank line.
            end.section = Some(Box::new(d.last_section.clone()));
        }
        d.body.push(para_block(end));
    }
    s.add_document(d)?;
    let _ = Pos::body(0, 0);
    Ok(json!({"labels": if single.is_some() { 1 } else { sheets * per_sheet }, "filled": made, "product": prod.id}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manage_fields_adds_removes_and_renames_fields() {
        let mut s = Session::new(Document::new());
        assert!(s.run("mailings.manageFields", &json!({"add": "Phone"})).is_err(), "needs a list");
        s.run("mailings.recipients", &json!({"csv": "Name,City\nAda,Paris\nBo,Rome"})).unwrap();
        let r = s.run("mailings.manageFields", &json!({})).unwrap();
        assert_eq!(r["opened"], json!(true));
        s.run("mailings.query", &json!({"filter": [{"field": "City", "op": "eq", "value": "Rome"}]})).unwrap();
        assert_eq!(s.merge.rows.len(), 1);
        let r = s.run("mailings.manageFields", &json!({"add": "Phone"})).unwrap();
        assert_eq!(r["fields"], json!(["Name", "City", "Phone"]));
        assert_eq!(s.merge.rows, vec![vec!["Ada", "Paris", ""], vec!["Bo", "Rome", ""]], "the query ended; every record has the field");
        assert!(s.merge.all_rows.is_none());
        assert!(s.run("mailings.manageFields", &json!({"add": "phone"})).is_err(), "names differ by more than case");
        assert!(s.run("mailings.manageFields", &json!({"remove": "Nope"})).is_err());
        assert!(s.run("mailings.manageFields", &json!({"rename": {"from": "City", "to": "name"}})).is_err());
        assert!(s.run("mailings.manageFields", &json!({"add": "  "})).is_err());
        s.run("mailings.manageFields", &json!({"rename": {"from": "city", "to": "Town"}, "remove": "Phone"})).unwrap();
        assert_eq!(s.merge.headers, vec!["Name", "Town"]);
        assert_eq!(s.merge.rows, vec![vec!["Ada", "Paris"], vec!["Bo", "Rome"]]);
        s.run("mailings.manageFields", &json!({"remove": "Name"})).unwrap();
        assert!(s.run("mailings.manageFields", &json!({"remove": "Town"})).is_err(), "the last field stays");
        assert_eq!(s.merge.rows, vec![vec!["Paris"], vec!["Rome"]]);
    }

    #[test]
    fn a_list_that_would_fill_the_memory_is_refused_while_it_is_read() {
        // A record of 1,000 fields, then 10,001 of one: ten million cells once padded.
        let mut text = vec!["x"; MAX_FIELDS].join(",");
        text.push_str(&"\n1".repeat(MAX_CELLS / MAX_FIELDS));
        assert!(parse_csv(&text).is_err());
        let mut s = Session::new(Document::new());
        assert!(s.run("mailings.recipients", &json!({"csv": text})).is_err());
        assert!(s.merge.rows.is_empty(), "the list in use stays as it was");
        // An ordinary long list, and a record over the field limit, are read as before.
        let long = format!("Name,City{}", "\nAnn,Paris".repeat(50_000));
        assert_eq!(parse_csv(&long).unwrap().len(), 50_001);
        let wide = vec!["x"; 5 * MAX_FIELDS].join(",");
        assert_eq!(parse_csv(&wide).unwrap()[0].len(), MAX_FIELDS + 1);
        assert!(s.run("mailings.recipients", &json!({"csv": format!("{wide}\n1")})).is_ok());
        assert_eq!(s.merge.headers.len(), MAX_FIELDS);
    }

    #[test]
    fn csv_parsing() {
        let r = parse_csv("Name,City\n\"Smith, Ann\",Paris\r\nBo,\"Oslo \"\"N\"\"\"\n\n").unwrap();
        assert_eq!(r, vec![vec!["Name", "City"], vec!["Smith, Ann", "Paris"], vec!["Bo", "Oslo \"N\""]]);
        assert_eq!(parse_csv("a;b\n1;2").unwrap()[1], vec!["1", "2"]);
    }

    #[test]
    fn csv_delimiter_comes_from_the_first_record_with_text() {
        assert_eq!(parse_csv(" \nName,Email\nAda,ada@example.com").unwrap()[1], ["Name", "Email"]);
        assert_eq!(parse_csv("\"First, last,\nname\";City\nAnn;Paris\n").unwrap()[1], ["Ann", "Paris"]);
        assert_eq!(parse_csv("\r\n\t\r\na;b").unwrap()[1..], [["a", "b"]]);
        assert!(parse_csv(" \n \r").unwrap().iter().all(|r| r.len() == 1));
    }

    #[test]
    fn blank_lines_before_the_header_row_are_left_out_of_a_file_too() {
        let csv = "\n\r\nName;City\nAnn;Paris\n";
        for v in [json!({"csv": csv}), json!({"data": super::super::insert::base64_encode(csv.as_bytes()), "path": "list.csv"})] {
            let Ok(Ok((rows, _))) = read_source(&v) else { panic!("{v}") };
            assert_eq!(rows[0], ["Name", "City"], "{v}");
        }
        let Ok(Ok((rows, _))) = read_source(&json!({"csv": " \nAnn\n", "headers": false})) else { panic!() };
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn csv_delimiter_ignores_quoted_text() {
        let r = parse_csv("\"Name, first, last\";City\nAnn;Paris\n").unwrap();
        assert_eq!(r, vec![vec!["Name, first, last", "City"], vec!["Ann", "Paris"]]);
    }

    #[test]
    fn merge_end_to_end() {
        let mut s = Session::new(Document::new());
        s.run("mailings.recipients", &json!({"csv": "First Name,Last Name,City\nAda,Lovelace,London\nAlan,Turing,Wilmslow"})).unwrap();
        s.run("mailings.greetingLine", &json!({})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "See you in "})).unwrap();
        s.run("mailings.insertField", &json!({"field": "City"})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).contains("«City»"));
        s.run("mailings.preview", &json!({"value": true})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).contains("Dear Ada Lovelace,"));
        s.run("mailings.next", &json!({})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).contains("Wilmslow"));
        let chk = s.run("mailings.checkErrors", &json!({})).unwrap();
        assert_eq!(chk["ok"], true);
        let r = s.run("mailings.finish", &json!({})).unwrap();
        assert_eq!(r["records"], 2);
        let t = s.doc.plain_text(StoryRef::Body);
        assert!(t.contains("See you in London") && t.contains("Dear Alan Turing,"), "{t}");
        assert_eq!(s.layout().pages.len(), 2);
    }

    /// dlg-136: Filter and Sort keeps the records the rules allow, in the sort order, and the
    /// merge follows; Clear All brings the whole list back.
    #[test]
    fn filter_and_sort_recipients() {
        let mut s = Session::new(Document::new());
        let csv = "Name,City,Age\nAda,London,36\nAlan,Wilmslow,41\nGrace,New York,85\nKath,london,9\nBo,,100";
        s.run("mailings.recipients", &json!({"csv": csv})).unwrap();
        s.run("mailings.insertField", &json!({"field": "Name"})).unwrap();
        // City is london (any case) and Age is 10 or more, or City is blank; oldest first.
        let r = s
            .run(
                "mailings.query",
                &json!({"filter": [
                    {"field": "City", "op": "eq", "value": "LONDON"},
                    {"field": "Age", "op": "ge", "value": "10"},
                    {"field": "City", "op": "blank", "or": true},
                ], "sort": [{"field": "Age", "descending": true}]}),
            )
            .unwrap();
        assert_eq!((r["records"].as_u64(), r["of"].as_u64()), (Some(2), Some(5)));
        assert_eq!(s.merge.rows.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), ["Bo", "Ada"], "100 sorts above 36 as a number");
        let main = s.document_id();
        let merged = s.run("mailings.finish", &json!({})).unwrap();
        assert_eq!(merged["records"], 2);
        s.activate(main).unwrap();
        // Contains, and a sort on text.
        s.run("mailings.query", &json!({"filter": [{"field": "Name", "op": "contains", "value": "a"}], "sort": [{"field": "Name"}]})).unwrap();
        assert_eq!(s.merge.rows.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), ["Ada", "Alan", "Grace", "Kath"]);
        // The query in effect, then Clear All.
        assert_eq!(s.run("mailings.query", &json!({})).unwrap()["records"], 4);
        let r = s.run("mailings.query", &json!({"clear": true})).unwrap();
        assert_eq!((r["records"].as_u64(), r["of"].as_u64()), (Some(5), Some(5)));
        assert_eq!(s.merge.rows[0][0], "Ada", "the list's own order again");
        assert!(s.run("mailings.query", &json!({"filter": [{"field": "Email", "op": "eq"}]})).is_err());
        assert!(s.run("mailings.query", &json!({"filter": [{"field": "Name", "op": "like"}]})).is_err());
        // Editing the list ends the query and keeps every record.
        s.run("mailings.query", &json!({"filter": [{"field": "Name", "op": "eq", "value": "Ada"}]})).unwrap();
        let listed = s.run("mailings.editRecipients", &json!({})).unwrap();
        assert_eq!(listed["rows"].as_array().map(Vec::len), Some(5));
    }

    /// dlg-092: Insert Database puts a data source in a table: the chosen fields and records, the
    /// field names in a header row; the mail merge recipients stay as they were.
    #[test]
    fn insert_database_makes_a_table_of_the_data() {
        let mut s = Session::new(Document::from_text("Guests:"));
        s.run("caret.docEnd", &json!({})).unwrap();
        let csv = "Name,City,Phone\nAda,London,1\nAlan,Wilmslow,2\nGrace,New York,3";
        let r = s.run("insert.database", &json!({"csv": csv, "fields": ["City", "name"], "from": 2, "to": 3})).unwrap();
        assert_eq!(r, json!({"rows": 3, "cols": 2}));
        let t = s.doc.body.iter().find_map(|b| match &**b {
            Block::Table(t) => Some(t.clone()),
            _ => None,
        });
        let t = t.expect("a table");
        let text = |r: usize, c: usize| {
            t.rows[r].cells[c]
                .blocks
                .iter()
                .map(|b| match &**b {
                    Block::Para(p) => p.text.clone(),
                    _ => String::new(),
                })
                .collect::<String>()
        };
        assert_eq!((text(0, 0), text(0, 1)), ("City".to_string(), "Name".to_string()));
        assert_eq!((text(1, 0), text(1, 1), text(2, 0)), ("Wilmslow".to_string(), "Alan".to_string(), "New York".to_string()));
        assert!(t.rows[0].props.header);
        assert!(s.merge.rows.is_empty(), "not a recipient list");
        assert!(s.run("insert.database", &json!({"csv": csv, "fields": ["Email"]})).is_err());
        let before = s.doc.clone();
        assert_eq!(
            s.run("insert.database", &json!({"csv": csv, "preview": true})).unwrap(),
            json!({"fields": ["Name", "City", "Phone"], "records": 3})
        );
        assert_eq!(s.doc, before, "a preview inserts nothing");
        assert!(s.run("insert.database", &json!({"csv": ""})).is_err());
        // No header row: every row is a record.
        let r = s.run("insert.database", &json!({"csv": "1,2\n3,4", "headers": false})).unwrap();
        assert_eq!(r, json!({"rows": 2, "cols": 2}));
        s.run("edit.undo", &json!({})).unwrap();
    }

    /// ks-211: Alt+Shift+M merges to the printer: the merged letters, then the Print page.
    #[test]
    fn alt_shift_m_merges_and_opens_the_print_page() {
        let mut s = Session::new(Document::new());
        assert!(s.run("mailings.print", &json!({})).is_err(), "no recipients yet");
        s.run("mailings.recipients", &json!({"csv": "Name\nAda\nAlan\nGrace"})).unwrap();
        s.run("text.insert", &json!({"text": "Hello "})).unwrap();
        s.run("mailings.insertField", &json!({"field": "Name"})).unwrap();
        if !cfg!(target_os = "macos") {
            assert_eq!(s.registry.get("mailings.print").map(|c| c.shortcut), Some("Alt+Shift+M"));
        }
        let r = s.run("mailings.print", &json!({"from": 2, "to": 3})).unwrap();
        assert_eq!(r["records"], 2);
        let t = s.doc.plain_text(StoryRef::Body);
        assert!(t.contains("Hello Alan") && t.contains("Hello Grace") && !t.contains("Ada"), "{t}");
        assert_eq!(s.ui_requests.last(), Some(&json!({"open": "print"})));
    }

    /// dlg-120 and dlg-135: Header Options › Create writes a header source, Open reads it, and a
    /// data source without a header row takes its field names. dlg-117: the Merge dialog's
    /// options: the current record, and blank lines left out unless asked for.
    #[test]
    fn header_sources_current_record_and_blank_lines() {
        let dir = std::env::temp_dir().join(format!("doc4me-header-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let csv = dir.join("header.csv");
        let path = csv.to_string_lossy().to_string();
        let mut s = Session::new(Document::new());
        let r = s.run("mailings.headerSource", &json!({"path": path, "fields": ["Name", "City", "Note, quoted \"x\""]})).unwrap();
        assert_eq!(r["fields"], json!(["Name", "City", "Note, quoted \"x\""]));
        assert_eq!(std::fs::read_to_string(&csv).unwrap(), "Name,City,\"Note, quoted \"\"x\"\"\"\r\n");
        assert_eq!(s.run("mailings.headerSource", &json!({"path": path})).unwrap()["fields"], json!(["Name", "City", "Note, quoted \"x\""]));
        let tsv = dir.join("header.tsv").to_string_lossy().to_string();
        s.run("mailings.headerSource", &json!({"path": tsv, "fields": ["Name", "City"]})).unwrap();
        assert_eq!(std::fs::read_to_string(&tsv).unwrap(), "Name\tCity\r\n");
        for bad in [json!([]), json!(["Name", "name"]), json!(["  "]), json!(["a\nb"]), json!([7])] {
            assert!(s.run("mailings.headerSource", &json!({"path": tsv, "fields": bad})).is_err(), "{bad}");
        }
        // Every row of the data is a record; the names come from the header source.
        let r = s.run("mailings.recipients", &json!({"csv": "Ada,London\nAlan,", "headerSource": tsv})).unwrap();
        assert_eq!(r, json!({"fields": ["Name", "City"], "records": 2}));
        let r = s.run("mailings.recipients", &json!({"csv": "Ada,London,x\nAlan,", "headerFields": ["Name", "City"]})).unwrap();
        assert_eq!(r["fields"], json!(["Name", "City", "Column 3"]));
        // «Name» / «City» / End: Alan has no city, so his letter has no blank line.
        s.run("mailings.insertField", &json!({"field": "Name"})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("mailings.insertField", &json!({"field": "City"})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "End"})).unwrap();
        let main = s.document_id();
        let paras = |s: &Session| s.doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect::<Vec<_>>();
        s.run("mailings.finish", &json!({})).unwrap();
        assert_eq!(paras(&s), ["Ada", "London", "End\u{000C}", "Alan", "End"]);
        s.activate(main).unwrap();
        s.run("mailings.finish", &json!({"blankLines": true})).unwrap();
        assert_eq!(paras(&s), ["Ada", "London", "End\u{000C}", "Alan", "", "End"], "Print blank lines");
        // The current record only.
        s.activate(main).unwrap();
        s.merge.record = 1;
        let r = s.run("mailings.finish", &json!({"current": true})).unwrap();
        assert_eq!(r["records"], 1);
        assert_eq!(paras(&s), ["Alan", "End"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A typed list (#240) keeps its column order, and rows may be arrays in that order.
    #[test]
    fn recipients_from_a_workbook_ask_for_the_sheet_when_there_are_several() {
        use std::io::Write;
        let cell = |t: &str| format!(r#"<table:table-cell office:value-type="string"><text:p>{t}</text:p></table:table-cell>"#);
        let row = |cells: &[&str]| format!("<table:table-row>{}</table:table-row>", cells.iter().map(|c| cell(c)).collect::<String>());
        let content = format!(
            r#"<office:document-content xmlns:office="o" xmlns:table="t" xmlns:text="x"><office:body><office:spreadsheet><table:table table:name="Notes">{}</table:table><table:table table:name="Guests">{}{}{}</table:table></office:spreadsheet></office:body></office:document-content>"#,
            row(&["n"]),
            row(&["Name", "", "Name"]),
            row(&["Ada", "London", "A"]),
            row(&["Alan", "Wilmslow", "B"]),
        );
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, body) in [("mimetype", "application/vnd.oasis.opendocument.spreadsheet"), ("content.xml", content.as_str())] {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(body.as_bytes()).unwrap();
        }
        let data = super::super::insert::base64_encode(&z.finish().unwrap().into_inner());
        let mut s = Session::new(Document::new());
        // Two sheets and none chosen: the names come back and nothing loads.
        let r = s.run("mailings.recipients", &json!({"data": data})).unwrap();
        assert_eq!(r, json!({"sheets": ["Notes", "Guests"], "chooseSheet": true}));
        assert!(s.merge.headers.is_empty());
        let r = s.run("mailings.recipients", &json!({"data": data, "sheet": "guests"})).unwrap();
        assert_eq!(r, json!({"fields": ["Name", "Column 2", "Name 2"], "records": 2, "sheet": "Guests"}));
        assert_eq!(s.merge.rows[1], ["Alan", "Wilmslow", "B"]);
        // Without a header row every row is a record.
        let r = s.run("mailings.recipients", &json!({"data": data, "sheet": 2, "headers": false})).unwrap();
        assert_eq!(r["fields"], json!(["Column 1", "Column 2", "Column 3"]));
        assert_eq!(r["records"], 3);
        assert!(s.run("mailings.recipients", &json!({"data": data, "sheet": 3})).is_err());
        assert!(s.run("mailings.recipients", &json!({"data": data, "sheet": 0})).is_err());
        assert!(s.run("mailings.recipients", &json!({"data": "%%%"})).is_err());
    }

    #[test]
    fn recipients_from_fields_and_array_rows() {
        let mut s = Session::new(Document::new());
        let r = s
            .run("mailings.recipients", &json!({"fields": ["Last Name", " City ", "Age"], "rows": [["Lovelace", "London", 36], ["Turing"], 7]}))
            .unwrap();
        assert_eq!(r, json!({"fields": ["Last Name", "City", "Age"], "records": 2}));
        assert_eq!(
            s.merge.rows,
            vec![vec!["Lovelace".to_string(), "London".into(), "36".into()], vec!["Turing".into(), String::new(), String::new()]]
        );
        // Objects follow `fields` too; missing and null cells are blank.
        s.run("mailings.editRecipients", &json!({"fields": ["Name", "City"], "rows": [{"City": "Paris", "Name": null}]})).unwrap();
        assert_eq!(s.merge.headers, vec!["Name", "City"]);
        assert_eq!(s.merge.rows, vec![vec![String::new(), "Paris".to_string()]]);
        // Array rows need the field names.
        let err = s.run("mailings.recipients", &json!({"rows": [["Ada"]]})).unwrap_err();
        assert!(matches!(err, CmdError::Params(_)), "{err}");
        assert!(s.ui_requests.is_empty(), "programmatic calls never open dialogs");
    }

    /// Start Mail Merge takes only the kinds it knows; Edit Recipient List needs a list.
    #[test]
    fn merge_kinds_and_edit_list_needs_recipients() {
        let mut s = Session::new(Document::new());
        for k in MERGE_KINDS {
            assert_eq!(s.run("mailings.start", &json!({"kind": k})).unwrap(), json!({"kind": k}));
        }
        assert_eq!(s.run("mailings.start", &json!({"kind": " Directory "})).unwrap(), json!({"kind": "directory"}));
        assert!(matches!(s.run("mailings.start", &json!({"kind": "fax"})), Err(CmdError::Params(_))));
        assert_eq!(s.merge.kind, "directory", "a rejected kind leaves the current one");
        assert!(matches!(s.run("mailings.editRecipients", &json!({})), Err(CmdError::Disabled(_))));
        s.run("mailings.recipients", &json!({"csv": "Name\nAda"})).unwrap();
        assert_eq!(
            s.run("mailings.editRecipients", &json!({})).unwrap(),
            json!({"headers": ["Name"], "rows": [["Ada"]], "records": 1, "query": null, "rules": [], "sort": []})
        );
    }

    fn merged_text(rule: Option<Value>, rows: Value) -> String {
        let mut s = Session::new(Document::new());
        s.run("mailings.recipients", &json!({ "rows": rows })).unwrap();
        s.run("mailings.start", &json!({"kind": "directory"})).unwrap();
        if let Some(r) = rule {
            s.run("mailings.rules", &r).unwrap();
        }
        s.run("mailings.insertField", &json!({"field": "Name"})).unwrap();
        s.run("mailings.finish", &json!({})).unwrap();
        s.doc.plain_text(StoryRef::Body)
    }

    /// #427: SKIPIF leaves out the recipients that match its condition.
    #[test]
    fn skipif_drops_matching_records() {
        let rows = json!([{"Name": "Alpha", "Skip": "yes"}, {"Name": "Beta", "Skip": "no"}]);
        let skip = |v: &str| Some(json!({"rule": "SKIPIF", "field": "Skip", "value": v}));
        assert_eq!(merged_text(skip("yes"), rows.clone()), "Beta");
        assert_eq!(merged_text(skip("no"), rows.clone()), "Alpha");
        assert_eq!(merged_text(skip("absent"), rows.clone()), "Alpha\nBeta");
        assert_eq!(merged_text(None, rows), "Alpha\nBeta");
        let all = json!([{"Name": "Alpha", "Skip": "yes"}, {"Name": "Beta", "Skip": "yes"}]);
        assert_eq!(merged_text(skip("yes"), all), "");
    }

    /// #428: NEXT moves the following merge fields to the next recipient, and the next merged
    /// copy starts after it.
    #[test]
    fn next_record_advances_following_fields() {
        let mut s = Session::new(Document::new());
        s.run("mailings.recipients", &json!({"rows": [{"Name": "Alpha"}, {"Name": "Beta"}, {"Name": "Gamma"}]})).unwrap();
        s.run("mailings.start", &json!({"kind": "directory"})).unwrap();
        s.run("mailings.insertField", &json!({"field": "Name"})).unwrap();
        s.run("text.insert", &json!({"text": " / "})).unwrap();
        s.run("mailings.rules", &json!({"rule": "NEXT"})).unwrap();
        s.run("mailings.insertField", &json!({"field": "Name"})).unwrap();
        s.run("mailings.preview", &json!({"value": true})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Alpha / Beta");
        s.run("mailings.finish", &json!({})).unwrap();
        // Gamma has no record after it: NEXT past the end leaves the field blank, never panics.
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Alpha / Beta\nGamma / ");
    }

    /// #429: an IF rule shows its true / false text in Preview Results, as Finish & Merge does.
    #[test]
    fn if_rule_previews_its_result() {
        let mut s = Session::new(Document::new());
        s.run("mailings.recipients", &json!({"rows": [{"Name": "Alpha", "Flag": "yes"}, {"Name": "Beta", "Flag": "no"}]})).unwrap();
        s.run("mailings.start", &json!({"kind": "directory"})).unwrap();
        s.run("mailings.rules", &json!({"rule": "IF", "field": "Flag", "value": "yes", "then": "Selected", "else": "Other"})).unwrap();
        s.run("mailings.preview", &json!({"value": true})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Selected");
        s.run("mailings.next", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Other");
        s.run("mailings.previous", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Selected");
        s.run("mailings.finish", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Selected\nOther");
    }

    /// #430: merge fields in headers and footers are previewed and merged; each letter gets its
    /// own header.
    #[test]
    fn header_and_footer_fields_merge() {
        let mut s = Session::new(Document::new());
        s.run("mailings.recipients", &json!({"rows": [{"Name": "Alpha"}, {"Name": "Beta"}]})).unwrap();
        let hdr = s.run("insert.header", &json!({"text": "Recipient: "})).unwrap()["story"].as_u64().unwrap() as u32;
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("mailings.insertField", &json!({"field": "Name"})).unwrap();
        s.run("insert.closeHeader", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "Body: "})).unwrap();
        s.run("mailings.insertField", &json!({"field": "Name"})).unwrap();
        let header = |s: &Session, id: u32| s.doc.plain_text(StoryRef::Part(id));
        s.run("mailings.preview", &json!({"value": true})).unwrap();
        assert_eq!(header(&s, hdr), "Recipient: Alpha");
        s.run("mailings.preview", &json!({"value": false})).unwrap();
        assert_eq!(header(&s, hdr), "Recipient: «Name»");
        s.run("mailings.finish", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Body: Alpha\nBody: Beta");
        let secs = s.doc.sections();
        assert_eq!(secs.len(), 2, "one section per letter");
        let texts: Vec<String> = secs.iter().map(|(_, sp)| header(&s, sp.headers.default.unwrap())).collect();
        assert_eq!(texts, ["Recipient: Alpha", "Recipient: Beta"]);
        assert!(!s.doc.parts.contains_key(&hdr), "the template header is replaced by the letters' copies");
    }

    #[test]
    fn label_and_envelope_text_is_capped() {
        let mut s = Session::new(Document::new());
        let long = "x".repeat(2001);
        assert!(matches!(s.run("mailings.labels", &json!({"text": long})), Err(CmdError::Params(_))));
        assert!(matches!(s.run("mailings.envelopes", &json!({"delivery": long})), Err(CmdError::Params(_))));
        assert!(matches!(s.run("mailings.envelopes", &json!({"return": long})), Err(CmdError::Params(_))));
        s.run("mailings.labels", &json!({"text": "x".repeat(2000), "rows": 40, "cols": 10})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).chars().count() <= 400 * 2000 + 400 * 20);
    }

    #[test]
    fn envelopes_and_labels() {
        let mut s = Session::new(Document::new());
        s.run("mailings.envelopes", &json!({"delivery": "Jo Doe\n1 Main St"})).unwrap();
        assert!(s.doc.last_section.page_w > s.doc.last_section.page_h);
        s.run("mailings.labels", &json!({"text": "Hello"})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).matches("Hello").count() == 30);
    }

    /// #407: Envelopes adds an envelope section of the chosen size before the letter; Labels
    /// lays out a sheet of the chosen product, or a single label at a row and column.
    #[test]
    fn envelope_sizes_add_to_document_and_label_products() {
        let mut s = Session::new(Document::from_text("Dear Jo,"));
        let r = s.run("mailings.envelopes", &json!({"delivery": "Jo Doe\n1 Main St", "return": "Me", "size": "C5", "add": true})).unwrap();
        assert_eq!((r["width"].as_f64().map(|w| w.round()), r["height"].as_f64().map(|h| h.round())), (Some(649.0), Some(459.0)));
        let secs = s.doc.sections();
        assert_eq!(secs.len(), 2, "an envelope section of its own");
        assert!(secs[0].1.landscape && (secs[0].1.page_w - 649.1).abs() < 0.1);
        let text = s.doc.plain_text(StoryRef::Body);
        assert!(text.starts_with("Me") && text.contains("1 Main St") && text.trim_end().ends_with("Dear Jo,"), "{text}");
        assert!(s.run("mailings.envelopes", &json!({"size": "Envelope X"})).is_err());
        let style_of = |s: &Session, i: usize| s.doc.body.get(i).and_then(|b| b.as_para()).and_then(|p| p.props.style.clone());
        assert_eq!(style_of(&s, 0).as_deref(), Some(RETURN_STYLE));
        // Envelope Options › Font…: Word's Envelope Address and Envelope Return styles carry the
        // fonts, in a new document too.
        let fonts = json!({"delivery": "Jo Doe", "return": "Me", "deliveryFont": {"font": "Courier New", "bold": true}, "returnFont": {"size": 8.0}});
        s.run("mailings.envelopes", &fonts).unwrap();
        let st = |id: &str| s.doc.styles.get(id).map(|st| st.chr.clone()).unwrap_or_default();
        assert_eq!(
            (st(ADDRESS_STYLE).font.as_deref(), st(ADDRESS_STYLE).bold, st(ADDRESS_STYLE).size),
            (Some("Courier New"), Some(true), Some(12.0))
        );
        assert_eq!(st(RETURN_STYLE).size, Some(8.0));
        let last = s.doc.body.len() - 1;
        assert_eq!(style_of(&s, last).as_deref(), Some(ADDRESS_STYLE));
        let back = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
        assert_eq!(back.styles.get(ADDRESS_STYLE).map(|st| st.name.as_str()), Some("Envelope Address"));
        assert!(s.run("mailings.envelopes", &json!({"delivery": "Jo", "deliveryFont": {"size": "big"}})).is_err());

        let r = s.run("mailings.labels", &json!({"text": "Ada", "product": "a4-2x7"})).unwrap();
        assert_eq!(r["labels"], 14);
        assert!((s.doc.last_section.page_w - 595.3).abs() < 0.1, "A4 sheet");
        let Some(Block::Table(t)) = s.doc.body.first().map(|b| &**b) else { panic!("no table") };
        assert_eq!((t.rows.len(), t.grid.len()), (7, 3), "two label columns and the gap between");
        assert_eq!(s.doc.plain_text(StoryRef::Body).matches("Ada").count(), 14);
        let r = s.run("mailings.labels", &json!({"text": "Bo", "product": "letter-3x10", "single": {"row": 2, "col": 3}})).unwrap();
        assert_eq!(r["filled"], 1);
        let Some(Block::Table(t)) = s.doc.body.first().map(|b| &**b) else { panic!("no table") };
        // Row 2, column 3 (grid column 5: label, gap, label, gap, label).
        let cell = t.rows.get(1).and_then(|r| r.cells.get(4)).and_then(|c| c.blocks.first());
        assert!(matches!(cell.map(|b| &**b), Some(Block::Para(p)) if p.text == "Bo"));
        assert!(s.run("mailings.labels", &json!({"product": "nope"})).is_err());
    }

    /// Quotes and backslashes in a rule's texts and field name stay in them (WordCraft #3681).
    #[test]
    fn rule_texts_keep_their_quotes() {
        let mut s = Session::new(Document::new());
        let rows = json!([{"Say \"hi\"": "a\\b", "Name": "O\"Neil"}, {"Say \"hi\"": "no", "Name": "Plain"}]);
        s.run("mailings.recipients", &json!({"rows": rows})).unwrap();
        s.run("mailings.start", &json!({"kind": "directory"})).unwrap();
        let rule = json!({"rule": "IF", "field": "Say \"hi\"", "value": "a\\b", "then": "Dear \"friend\"", "else": "C:\\dir\\"});
        s.run("mailings.rules", &rule).unwrap();
        s.run("mailings.preview", &json!({"value": true})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Dear \"friend\"");
        s.run("mailings.next", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "C:\\dir\\");
        // SKIPIF compares with the value as typed.
        let mut s = Session::new(Document::new());
        s.run("mailings.recipients", &json!({"rows": rows})).unwrap();
        s.run("mailings.start", &json!({"kind": "directory"})).unwrap();
        s.run("mailings.rules", &json!({"rule": "SKIPIF", "field": "Name", "value": "O\"Neil"})).unwrap();
        s.run("mailings.insertField", &json!({"field": "Name"})).unwrap();
        s.run("mailings.finish", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Plain");
    }
}

#[cfg(test)]
#[path = "../parity/mailings.rs"]
mod parity;
