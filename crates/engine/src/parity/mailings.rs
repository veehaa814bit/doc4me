use super::*;

#[test]
fn inline_csv_signature_is_not_a_field_character() {
    let mut s = Session::new(Document::new());
    s.run("mailings.recipients", &json!({"csv": "\u{feff}\r\nName,City\r\nAna,Bled"})).unwrap();
    s.run("mailings.insertField", &json!({"field": "Name"})).unwrap();
    s.run("mailings.preview", &json!({"value": true})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Ana");
    s.run("mailings.recipients", &json!({"csv": "\u{feff}Ana,Bl\u{feff}ed", "headers": false})).unwrap();
    assert_eq!(s.merge.rows[0], ["Ana", "Bl\u{feff}ed"]);
}

/// #4004: finishing a merge to a file saves the merged copy there and leaves the open
/// document alone: it changes nothing, so it is not an edit.
#[test]
fn finishing_a_merge_to_a_file_is_not_an_edit() {
    let dir = std::env::temp_dir().join(format!("doc4me-merge-to-file-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("merged.docx");
    let mut s = Session::new(Document::from_text("Hello"));
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    s.run("mailings.recipients", &json!({"rows": [{"Name": "Ada"}]})).unwrap();
    let (depth, dirty, text) = (s.undo_depth(), s.dirty, s.doc.plain_text(StoryRef::Body));
    s.run("mailings.finish", &json!({"path": out.to_string_lossy()})).unwrap();
    assert!(out.exists(), "the merged copy was written");
    assert_eq!(s.doc.plain_text(StoryRef::Body), text, "the open document is unchanged");
    assert_eq!(s.undo_depth(), depth, "no undo step");
    assert_eq!(s.dirty, dirty, "the unsaved-changes flag is unchanged");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Field types ignore case (ECMA-376 Part 1, 17.16.1), and `MERGEFIELDX` is another field.
#[test]
fn merge_field_types_ignore_case() {
    assert_eq!(mergefield_name(" mergefield City ").as_deref(), Some("City"));
    assert_eq!(mergefield_name(r#"MergeField "First Name""#).as_deref(), Some("First Name"));
    assert_eq!(mergefield_name(r#"MERGEFIELD"City""#).as_deref(), Some("City"));
    assert_eq!(mergefield_name("MERGEFIELDX City"), None);
    assert_eq!(placeholder("mergefield City").as_deref(), Some("«City»"));
    assert_eq!(placeholder(r#"if { mergefield City } = "x" "y" "z""#).as_deref(), Some(""));
    let mut s = Session::new(Document::new());
    s.run("mailings.recipients", &json!({"rows": [{"Name": "Alpha"}, {"Name": "Beta"}]})).unwrap();
    s.run("mailings.start", &json!({"kind": "directory"})).unwrap();
    s.run("insert.field", &json!({"instr": "mergefield Name", "result": ""})).unwrap();
    s.run("insert.field", &json!({"instr": r#"if { mergefield Name } = "Beta" " (b)" """#, "result": ""})).unwrap();
    s.run("mailings.finish", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Alpha\nBeta (b)");
}

#[test]
fn check_errors_includes_conditions_but_not_quoted_field_names() {
    let mut s = Session::new(Document::new());
    s.run("mailings.recipients", &json!({"csv": "First Name\nAna"})).unwrap();
    for (rule, field) in [("IF", "City"), ("SKIPIF", "Skip"), ("NEXTIF", "Batch"), ("IF", "City"), ("IF", "First_Name")] {
        s.run("mailings.rules", &json!({"rule": rule, "field": field, "value": "yes"})).unwrap();
    }
    s.run("insert.field", &json!({"instr": r#"IF { PAGE } = "1" "MERGEFIELD" "other""#})).unwrap();
    let report = s.run("mailings.checkErrors", &json!({})).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["unknownFields"], json!(["City", "Skip", "Batch"]));
}

/// A merge field's capitalization switch (`\* Upper`, `\* Lower`, `\* Caps`, `\* FirstCap`)
/// applies to the record's value in Preview Results and Finish & Merge.
#[test]
fn merge_fields_apply_their_capitalization_switch() {
    let mut s = Session::new(Document::new());
    s.run("mailings.recipients", &json!({"rows": [{"City": "new york", "Name": "ADA lovelace"}]})).unwrap();
    s.run("insert.field", &json!({"instr": r"MERGEFIELD City \* Upper \* MERGEFORMAT", "result": ""})).unwrap();
    s.run("text.insert", &json!({"text": " "})).unwrap();
    s.run("insert.field", &json!({"instr": r#"MERGEFIELD "Name" \* Lower"#, "result": ""})).unwrap();
    s.run("mailings.preview", &json!({"value": true})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "NEW YORK ada lovelace");
    s.run("mailings.finish", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "NEW YORK ada lovelace");
}

#[test]
fn preview_and_finish_apply_numeric_pictures_to_numeric_merge_fields() {
    let mut s = Session::new(Document::new());
    s.run("mailings.recipients", &json!({"csv": "Cost,Precise,Label,Empty,O'Néil\n12.346,12.3467,Item-7,,Mixed\n"})).unwrap();
    for instr in [
        "MERGEFIELD Cost",
        r#"MERGEFIELD Cost \# "0.00""#,
        r"MERGEFIELD Precise \#.###",
        r#"MERGEFIELD Cost \# "0.00 'net'" \* Upper"#,
        r"MERGEFIELD Cost \#0.00\*Upper",
        r"MERGEFIELD Cost \*Upper\#0.00",
        r"MERGEFIELD Cost \* MERGEFORMAT\#0.00",
        r"MERGEFIELD Cost \# 0.00'net'\*Upper",
        r"MERGEFIELD Cost \#0.00'net'\*Upper\*Lower",
        r"MERGEFIELD Cost \#0.00'\*tag'\*Upper",
        r"MERGEFIELD Cost \#0.00\\*tag\*Upper",
        r#"MERGEFIELD Cost \#"0.00'\\*Upper'""#,
        r"MERGEFIELD Cost \#0.00net\\*Upper",
        r"MERGEFIELD Cost \#0.00net\\*Upper \* Lower",
        r"MERGEFIELD Cost \#0.00net\\\*Upper",
        r"MERGEFIELD Cost \#0.00'net\*Upper\*tag'",
        r"MERGEFIELD Cost \# 0.00'Net\*Upper\*Tag'\*Lower",
        r"MERGEFIELD Cost \* Lower \#0.00'Net\*Upper\*Tag'",
        r"MERGEFIELD Cost \#0.00'Net\*Lower\*Tag' \*Upper",
        r"MERGEFIELD Label \#0.00'net\*Upper\*tag'",
        r"MERGEFIELD O'Néil \* Upper \#0.00'Net\*Lower\*Tag'",
        r"MERGEFIELD Cost \# \* MERGEFORMAT",
        r#"MERGEFIELD Cost \* "literal \# 0.00""#,
        r#"MERGEFIELD Label \# "0.00""#,
        r#"MERGEFIELD Empty \# "0.00""#,
    ] {
        s.run("insert.field", &json!({"instr": instr, "result": "stale"})).unwrap();
        s.run("text.insert", &json!({"text": "|"})).unwrap();
    }
    let expected = concat!(
        r"12.346|12.35|12.347|12.35 NET|12.35|12.35|12.35|12.35NET|12.35net|12.35\*TAG|12.35\\*TAG|12.35\*Upper|",
        r"12.35net\\*Upper|12.35net\\*upper|12.35NET\\|",
        r"12.35net\*Upper\*tag|12.35net\*upper\*tag|12.35net\*upper\*tag|12.35NET\*LOWER\*TAG|Item-7|MIXED|",
        r"12.346|12.346|Item-7||",
    );
    s.run("mailings.preview", &json!({"value": true})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), expected);
    s.run("mailings.finish", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), expected);
}

/// A picture reads an amount written with grouping or a currency sign; a `%` value stays as it is.
#[test]
fn numeric_pictures_read_formatted_amounts() {
    let mut s = Session::new(Document::new());
    s.run("mailings.recipients", &json!({"rows": [{"Grouped": "1,234.5", "Currency": "$1234.5", "Percent": "12%"}]})).unwrap();
    for instr in [r#"MERGEFIELD Grouped \# "$#,##0.00""#, r#"MERGEFIELD Currency \# "0.00""#, r#"MERGEFIELD Percent \# "0.00""#] {
        s.run("insert.field", &json!({"instr": instr, "result": ""})).unwrap();
        s.run("text.insert", &json!({"text": "|"})).unwrap();
    }
    s.run("mailings.preview", &json!({"value": true})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "$1,234.50|1234.50|12%|");
}

#[test]
fn merge_fields_match_spaces_and_underscores_in_recipient_headers() {
    let mut s = Session::new(Document::new());
    s.run("mailings.recipients", &json!({"csv": "First Name,last_name\nAda,Lovelace"})).unwrap();
    s.run("insert.field", &json!({"instr": "MERGEFIELD first_name", "result": ""})).unwrap();
    s.run("text.insert", &json!({"text": " "})).unwrap();
    s.run("mailings.insertField", &json!({"field": "Last Name"})).unwrap();
    s.run("mailings.rules", &json!({"rule": "IF", "field": "first_name", "value": "Ada", "then": " (selected)", "else": ""})).unwrap();

    s.run("mailings.preview", &json!({"value": true})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Ada Lovelace (selected)");
    let check = s.run("mailings.checkErrors", &json!({})).unwrap();
    assert_eq!(check["unknownFields"], json!([]));
    s.run("mailings.finish", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Ada Lovelace (selected)");
}

/// A rule compares what the tested field's numeric picture shows, still as a number when the
/// picture adds a currency sign and grouping.
#[test]
fn rule_conditions_apply_the_tested_fields_numeric_picture() {
    let mut s = Session::new(Document::new());
    s.run("mailings.recipients", &json!({"rows": [{"Cost": "12.346", "Total": "1234.5"}]})).unwrap();
    for instr in
        [r#"IF { MERGEFIELD Cost \# "0.00" } = "12.35" "rounded" "raw""#, r#"IF { MERGEFIELD Total \# "$#,##0.00" } > "999" " more" " less""#]
    {
        s.run("insert.field", &json!({"instr": instr, "result": ""})).unwrap();
    }
    s.run("mailings.preview", &json!({"value": true})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "rounded more");
}

#[test]
fn merge_rules_read_unquoted_numbers() {
    let mut s = Session::new(Document::new());
    s.run("mailings.recipients", &json!({"csv": "Age\n17\n18\n21"})).unwrap();
    s.run("mailings.start", &json!({"kind": "directory"})).unwrap();
    s.run("insert.field", &json!({"instr": r#"IF { MERGEFIELD Age } >=18 "Adult" "Minor""#})).unwrap();
    s.run("mailings.first", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Minor");
    s.run("mailings.next", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Adult");
    s.run("insert.field", &json!({"instr": "SKIPIF { MERGEFIELD Age } = 21"})).unwrap();
    s.run("mailings.finish", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Minor\nAdult");
}

/// An IF, NEXTIF or SKIPIF compares the tested merge field after its capitalization switch.
#[test]
fn rule_conditions_apply_the_tested_fields_capitalization_switch() {
    let mut s = Session::new(Document::new());
    s.run("mailings.recipients", &json!({"rows": [{"City": "new york"}, {"City": "paris"}]})).unwrap();
    s.run("insert.field", &json!({"instr": r#"IF { MERGEFIELD City \* Upper } = "NEW YORK" "match" "other""#, "result": ""})).unwrap();
    s.run("mailings.preview", &json!({"value": true})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "match");
    s.run("mailings.next", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "other");
}

/// An IF is a merge rule only when the field it tests is a MERGEFIELD: the word in a quoted
/// value doesn't make `IF { PAGE } = "mergefield" …` one.
#[test]
fn an_if_on_another_field_is_not_a_merge_rule() {
    let other = r#"IF { PAGE } = "mergefield" "yes" "no""#;
    assert_eq!(placeholder(other), None);
    assert_eq!(placeholder(r#"IF { PAGE } = { MERGEFIELD City } "yes" "no""#), None);
    assert_eq!(placeholder(r#"IF { MERGEFIELD City } = "mergefield" "yes" "no""#).as_deref(), Some(""));
    let mut s = Session::new(Document::new());
    s.run("mailings.recipients", &json!({"rows": [{"Name": "Alpha"}]})).unwrap();
    s.run("mailings.start", &json!({"kind": "directory"})).unwrap();
    s.run("insert.field", &json!({"instr": "mergefield Name", "result": ""})).unwrap();
    s.run("insert.field", &json!({"instr": other, "result": " kept"})).unwrap();
    s.run("mailings.finish", &json!({})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Alpha kept");
}

#[test]
fn empty_recipient_list_ends_preview() {
    let mut s = Session::new(Document::new());
    s.run("mailings.insertField", &json!({"field": "Name"})).unwrap();
    s.run("mailings.recipients", &json!({"csv": "Name\nAna"})).unwrap();
    s.run("mailings.first", &json!({})).unwrap();
    s.run("mailings.recipients", &json!({"csv": "Name\nBea"})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Bea");
    s.run("mailings.recipients", &json!({"csv": "Name\n"})).unwrap();
    assert!(!s.merge.preview);
    assert_eq!(s.doc.plain_text(StoryRef::Body), "«Name»");
    s.run("mailings.recipients", &json!({"csv": "Name\nCy"})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "«Name»");
}

#[test]
fn unknown_merge_rules_leave_the_selection_intact() {
    let mut s = Session::new(Document::from_text("Keep this"));
    s.run("select.text", &json!({"text": "this"})).unwrap();
    let selection = s.sel.clone();
    for rule in [json!("NXT"), json!(""), json!(5), Value::Null] {
        assert!(matches!(s.run("mailings.rules", &json!({"rule": rule})), Err(CmdError::Params(_))));
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Keep this");
        assert_eq!(s.sel, selection);
    }
    s.run("mailings.rules", &json!({})).unwrap();
    s.run("mailings.rules", &json!({"rule": "next"})).unwrap();
    assert_eq!(s.doc.para_at(&s.sel.focus).unwrap().objects.len(), 2);
}

/// #10877: a SKIPIF or NEXTIF with no merge field (its nested field flattened to the cached
/// result, `SKIPIF 21 = 21`) never fires; the intact rule still skips only the matching record.
#[test]
fn skipif_and_nextif_without_a_merge_field_do_not_fire() {
    let merge = |instr: &str| {
        let mut s = Session::new(Document::new());
        s.run("mailings.recipients", &json!({"rows": [{"Name": "Alpha", "Age": "21"}, {"Name": "Beta", "Age": "30"}]})).unwrap();
        s.run("mailings.start", &json!({"kind": "directory"})).unwrap();
        s.run("insert.field", &json!({"instr": instr})).unwrap();
        s.run("mailings.insertField", &json!({"field": "Name"})).unwrap();
        s.run("mailings.finish", &json!({})).unwrap();
        s.doc.plain_text(StoryRef::Body)
    };
    assert_eq!(merge("SKIPIF 21 = 21"), "Alpha\nBeta");
    assert_eq!(merge("NEXTIF 21 = 21"), "Alpha\nBeta");
    assert_eq!(merge("SKIPIF { MERGEFIELD Age } = 21"), "Beta");
}

/// #3028: First, Last and Go to Record move the preview; Finish & Merge and Print Documents
/// take all records, the current one, or a range by record number.
#[test]
fn record_navigation_and_merge_ranges() {
    let names = ["Alpha", "Beta", "Gamma", "Delta"];
    let fresh = || {
        let mut s = Session::new(Document::new());
        s.run("mailings.recipients", &json!({"rows": names.map(|n| json!({"Name": n}))})).unwrap();
        s.run("mailings.start", &json!({"kind": "directory"})).unwrap();
        s.run("mailings.insertField", &json!({"field": "Name"})).unwrap();
        s
    };
    let mut s = fresh();
    let body = |s: &Session| s.doc.plain_text(StoryRef::Body);
    assert_eq!(s.run("mailings.last", &json!({})).unwrap(), json!({"record": 4, "of": 4}));
    assert_eq!(body(&s), "Delta");
    assert_eq!(s.run("mailings.first", &json!({})).unwrap()["record"], 1);
    assert_eq!(body(&s), "Alpha");
    assert_eq!(s.run("mailings.goToRecord", &json!({"record": 3})).unwrap()["record"], 3);
    assert_eq!(body(&s), "Gamma");
    assert_eq!(s.run("mailings.goToRecord", &json!({"record": " 2 "})).unwrap()["record"], 2);
    // Past either end: the last or first record, as the step buttons do.
    assert_eq!(s.run("mailings.goToRecord", &json!({"record": 1141})).unwrap()["record"], 4);
    assert_eq!(s.run("mailings.goToRecord", &json!({"record": -5})).unwrap()["record"], 1);
    for bad in [json!({}), json!({"record": "two"}), json!({"record": 2.5})] {
        assert!(matches!(s.run("mailings.goToRecord", &bad), Err(CmdError::Params(_))), "{bad}");
    }

    s.run("mailings.goToRecord", &json!({"record": 3})).unwrap();
    assert_eq!(s.run("mailings.finish", &json!({"records": "current"})).unwrap()["records"], 1);
    assert_eq!(body(&s), "Gamma");
    let mut s = fresh();
    assert_eq!(s.run("mailings.finish", &json!({"from": 2, "to": 3})).unwrap()["records"], 2);
    assert_eq!(body(&s), "Beta\nGamma");
    let mut s = fresh();
    assert_eq!(s.run("mailings.finish", &json!({"records": "all", "from": 3, "to": 99})).unwrap()["records"], 2);
    assert_eq!(body(&s), "Gamma\nDelta");
    // An empty range is refused and the document is kept, not replaced by an empty one.
    let mut s = fresh();
    let before = body(&s);
    for bad in [json!({"from": 3, "to": 2}), json!({"from": 5}), json!({"records": "some"})] {
        assert!(s.run("mailings.finish", &bad).is_err(), "{bad}");
        assert_eq!(body(&s), before, "{bad}");
    }
    let e = s.run("mailings.finish", &json!({"from": 5})).unwrap_err().to_string();
    assert_eq!(e, "no records from 5 to 4 (the list has 4)", "a plain message for the dialog");

    // Print Documents merges the same way, then asks the interface for Print.
    let mut s = fresh();
    s.ui_requests.clear();
    assert_eq!(s.run("mailings.printDocuments", &json!({"from": 4, "path": "ignored.docx"})).unwrap()["records"], 1);
    assert_eq!(body(&s), "Delta");
    assert!(s.ui_requests.contains(&json!({"open": "print"})));
    let mut s = fresh();
    s.ui_requests.clear();
    assert!(s.run("mailings.printDocuments", &json!({"from": 9})).is_err());
    assert!(s.ui_requests.is_empty(), "nothing to print, no Print dialog");
}

#[test]
fn malformed_merge_bounds_do_not_expand_the_job() {
    let mut s = people();
    let id = s.document_id();
    for command in ["mailings.finish", "mailings.printDocuments"] {
        for bad in [
            json!({"from": "2"}),
            json!({"from": 0}),
            json!({"to": -1}),
            json!({"to": 1.5}),
            json!({"records": false}),
            json!({"from": 4_294_967_297_u64}),
        ] {
            assert!(s.run(command, &bad).is_err(), "{command} accepted {bad}");
            assert_eq!(s.document_id(), id);
            assert!(s.ui_requests.is_empty());
        }
    }
}

/// #4880: every selected recipient gets a label, including those beyond the first sheet.
#[test]
fn recipient_labels_continue_on_product_sheets() {
    for product in LABEL_PRODUCTS {
        let per_sheet = product.rows * product.cols;
        for count in [1, per_sheet, per_sheet + 1, per_sheet * 2, per_sheet * 2 + 5] {
            let mut s = Session::new(Document::from_text("Original letter"));
            let rows: Vec<Value> = (0..count).map(|i| json!({"FirstName": format!("Recipient{i:03}"), "Address": "Original Street"})).collect();
            s.run("mailings.recipients", &json!({"rows": rows})).unwrap();
            let r = s.run("mailings.labels", &json!({"product": product.id, "fromRecipients": true})).unwrap();
            let sheets = count.div_ceil(per_sheet);
            assert_eq!(r["filled"], count, "{}: {count} recipients", product.id);
            assert_eq!(r["labels"], sheets * per_sheet);
            assert_eq!(s.doc.sections().len(), sheets);
            let tables: Vec<_> = s
                .doc
                .body
                .iter()
                .filter_map(|b| match &**b {
                    Block::Table(t) => Some(t),
                    _ => None,
                })
                .collect();
            assert_eq!(tables.len(), sheets);
            let label_text: Vec<_> = tables
                .iter()
                .flat_map(|t| t.rows.iter())
                .flat_map(|r| &r.cells)
                .flat_map(|c| &c.blocks)
                .filter_map(|b| match &**b {
                    Block::Para(p) if !p.text.is_empty() => Some(p.text.clone()),
                    _ => None,
                })
                .collect();
            let expected: Vec<_> = (0..count).flat_map(|i| [format!("Recipient{i:03}"), "Original Street".to_string()]).collect();
            assert_eq!(label_text, expected);
            assert!(tables.windows(2).all(|t| t[0].grid == t[1].grid && t[0].props == t[1].props));
        }
    }
}

fn b64(b: &[u8]) -> String {
    super::super::insert::base64_encode(b)
}

#[test]
fn recipient_list_with_generic_utf32_uses_its_big_endian_bom() {
    let mut data = vec![0x00, 0x00, 0xFE, 0xFF];
    for c in "Name,City\nAda,A🌍\n".chars() {
        data.extend_from_slice(&(c as u32).to_be_bytes());
    }
    let mut s = Session::new(Document::new());
    s.run("mailings.recipients", &json!({"path": "list.csv", "data": b64(&data), "encoding": "utf-32"})).unwrap();
    assert_eq!(s.merge.headers, ["Name", "City"]);
    assert_eq!(s.merge.rows, [["Ada", "A🌍"]]);
}

fn people() -> Session {
    let mut s = Session::new(Document::new());
    s.run(
        "mailings.recipients",
        &json!({"csv": "Name,City,Age,Email\nAda,London,36,ada@x.org\nAlan,Wilmslow,41,\nGrace,New York,85,grace@navy.mil\nKatherine,Hampton,101,\nLinus,Helsinki,9,linus@kernel.org"}),
    )
    .unwrap();
    s
}

fn names(s: &Session) -> Vec<String> {
    s.merge.rows.iter().map(|r| r[0].clone()).collect()
}

fn filter(s: &mut Session, rules: Value) -> Vec<String> {
    s.run("mailings.filterRecipients", &json!({"rules": rules})).unwrap();
    names(s)
}

#[test]
fn recipient_filters_and_sort_treat_signed_zero_as_a_tie() {
    let mut s = Session::new(Document::new());
    s.run("mailings.recipients", &json!({"csv": "Name,Balance\nAna,0\nBo,-0.00\nCy,-1"})).unwrap();
    s.run("mailings.sortRecipients", &json!({"field": "Balance"})).unwrap();
    assert_eq!(names(&s), ["Cy", "Ana", "Bo"]);
    assert_eq!(filter(&mut s, json!([{"field": "Balance", "value": 0}])), ["Ana", "Bo"]);
    assert_eq!(filter(&mut s, json!([{"field": "Balance", "op": "<", "value": 0}])), ["Cy"]);
}
