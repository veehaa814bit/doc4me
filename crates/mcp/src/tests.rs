//! An MCP client doing realistic tasks through the protocol only, checking results via MCP.

use serde_json::{Value, json};

use crate::{Headless, Server};

fn call(s: &mut Server, id: u64, method: &str, params: Value) -> Value {
    let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
    let r = s.handle_line(&line).expect("reply");
    serde_json::from_str(&r).expect("json")
}

fn tool(s: &mut Server, name: &str, args: Value) -> Value {
    let r = call(s, 9, "tools/call", json!({"name": name, "arguments": args}));
    let res = &r["result"];
    assert_eq!(res["isError"], false, "{name}: {res}");
    let text = res["content"][0]["text"].as_str().unwrap_or("null");
    serde_json::from_str(text).unwrap_or(Value::String(text.to_string()))
}

#[test]
fn lifecycle_and_tools() {
    let mut s = Server::new(Box::new(Headless::default()));
    let init = call(&mut s, 1, "initialize", json!({"protocolVersion": "2025-06-18"}));
    assert_eq!(init["result"]["serverInfo"]["name"], "doc4me");
    assert!(s.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
    let tools = call(&mut s, 2, "tools/list", json!({}));
    assert!(tools["result"]["tools"].as_array().unwrap().len() >= 12);
    let bad = call(&mut s, 3, "nope", json!({}));
    assert!(bad["error"].is_object());
    assert!(s.handle_line("{not json").unwrap().contains("parse error"));
}

#[test]
fn agent_writes_a_formatted_document() {
    let mut s = Server::new(Box::new(Headless::default()));
    tool(&mut s, "new_document", json!({}));
    tool(&mut s, "type_text", json!({"text": "Quarterly Report"}));
    tool(&mut s, "execute", json!({"command": "para.style", "params": {"style": "Heading 1"}}));
    tool(&mut s, "execute", json!({"command": "text.newParagraph"}));
    tool(&mut s, "type_text", json!({"text": "Sales grew strongly this quarter.\nCosts fell.", "paragraphs": true}));
    tool(&mut s, "select_text", json!({"text": "strongly"}));
    tool(&mut s, "execute", json!({"command": "format.bold"}));
    tool(&mut s, "batch", json!({"commands": [{"command": "caret.docEnd"}, {"command": "insert.table", "params": {"rows": 2, "cols": 2}}]}));
    let doc = tool(&mut s, "inspect_document", json!({}));
    let blocks = doc["blocks"].as_array().unwrap();
    assert_eq!(blocks[0]["style"], "Heading1");
    assert_eq!(blocks[0]["text"], "Quarterly Report");
    let runs = blocks[1]["runs"].as_array().unwrap();
    assert!(runs.iter().any(|r| r["props"]["bold"] == true));
    assert!(blocks.iter().any(|b| b["type"] == "table"));
    let text = tool(&mut s, "get_text", json!({}));
    assert!(text["text"].as_str().unwrap().contains("Costs fell."));
    let r = call(&mut s, 10, "tools/call", json!({"name": "render_page", "arguments": {"page": 1, "scale": 0.5}}));
    assert_eq!(r["result"]["content"][0]["type"], "image");
    let r = call(&mut s, 11, "tools/call", json!({"name": "screenshot", "arguments": {}}));
    assert_eq!(r["result"]["isError"], true);
    let p = tool(&mut s, "parity", json!({}));
    assert!(p["percent"].as_f64().unwrap() > 50.0);
}

#[test]
fn resources() {
    let mut s = Server::new(Box::new(Headless::default()));
    let l = call(&mut s, 1, "resources/list", json!({}));
    assert_eq!(l["result"]["resources"].as_array().unwrap().len(), 2);
    let r = call(&mut s, 2, "resources/read", json!({"uri": "doc4me://document"}));
    assert!(r["result"]["contents"][0]["text"].as_str().unwrap().contains("blocks"));
}

/// A backend standing in for a running app: it answers `ui.render` and `ui.screenshot` with a
/// PNG in the reply and records what it was asked.
struct FakeApp {
    calls: std::sync::Arc<std::sync::Mutex<Vec<(String, Value)>>>,
}

impl crate::backend::Backend for FakeApp {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.calls.lock().unwrap().push((method.to_string(), params.clone()));
        match method {
            "ui.render" | "ui.screenshot" => Ok(json!({"png": doc4me_engine::cmd::insert::base64_encode(b"\x89PNG"), "width": 1, "height": 1})),
            "ui.accessTree" => Ok(json!({"nodes": []})),
            m if m.starts_with("ui.dialog.") || m == "ui.click" => Ok(json!({})),
            other => Err(format!("unexpected {other}")),
        }
    }
    fn has_ui(&self) -> bool {
        true
    }
    fn describe(&self) -> String {
        "fake app".into()
    }
}

/// With an app attached, pictures travel inside the reply: the bridge never writes a file with a
/// predictable name into the shared temporary folder (another user could plant a link there).
#[test]
fn render_and_screenshot_through_the_app_use_no_temp_file() {
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut s = Server::new(Box::new(FakeApp { calls: calls.clone() }));
    for (tool, method) in [("render_page", "ui.render"), ("screenshot", "ui.screenshot")] {
        let r = call(&mut s, 10, "tools/call", json!({"name": tool, "arguments": {"page": 1}}));
        let content = &r["result"]["content"];
        assert_eq!(r["result"]["isError"], false, "{tool}: {r}");
        assert_eq!(content[0]["type"], "image", "{tool}");
        assert_eq!(content[0]["data"], doc4me_engine::cmd::insert::base64_encode(b"\x89PNG"), "{tool}");
        let (m, params) = calls.lock().unwrap().pop().expect("one call");
        assert_eq!(m, method);
        assert!(params.get("path").is_none(), "{tool} asked for a file: {params}");
    }
}

/// WordCraft #3692: `type_text` with `paragraphs` types each line as a command and an undo
/// snapshot, so a text of more than `MAX_TYPED_PARAGRAPHS` lines is refused before anything is
/// typed.
#[test]
fn type_text_refuses_too_many_paragraphs_before_typing() {
    let mut s = Server::new(Box::new(Headless::default()));
    tool(&mut s, "new_document", json!({}));
    let before = tool(&mut s, "get_text", json!({}));
    let many = "x\n".repeat(crate::tools::MAX_TYPED_PARAGRAPHS);
    let r = call(&mut s, 9, "tools/call", json!({"name": "type_text", "arguments": {"text": many, "paragraphs": true}}));
    assert_eq!(r["result"]["isError"], true, "{r}");
    assert_eq!(tool(&mut s, "get_text", json!({})), before, "nothing was typed");
    tool(&mut s, "type_text", json!({"text": "a\nb", "paragraphs": true}));
}

/// A backend whose paragraph break is refused while text insertion would succeed.
struct RefusesParagraph {
    calls: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl crate::backend::Backend for RefusesParagraph {
    fn call(&mut self, _method: &str, params: Value) -> Result<Value, String> {
        let command = params["command"].as_str().unwrap_or("").to_string();
        self.calls.lock().unwrap().push(command.clone());
        match command.as_str() {
            "text.newParagraph" => Err("paragraph break refused".into()),
            _ => Ok(json!({"ok": true})),
        }
    }
    fn has_ui(&self) -> bool {
        false
    }
    fn describe(&self) -> String {
        "refuses paragraphs".into()
    }
}

/// #1356: a refused paragraph break is reported and the next line is not typed after it.
#[test]
fn type_text_stops_at_a_refused_paragraph_break() {
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut s = Server::new(Box::new(RefusesParagraph { calls: calls.clone() }));
    let r = call(&mut s, 11, "tools/call", json!({"name": "type_text", "arguments": {"text": "one\ntwo", "paragraphs": true}}));
    assert_eq!(r["result"]["isError"], true, "{r}");
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("paragraph break refused"), "{r}");
    assert_eq!(*calls.lock().unwrap(), vec!["text.insert", "text.newParagraph"]);
}

/// #3676: a page number that cannot fit an index is rejected, not silently rendered as
/// page 1 (the old cast truncated 2^32 to 0 on 32-bit and wasm).
#[test]
fn render_page_rejects_a_page_number_that_does_not_fit() {
    let mut s = Server::new(Box::new(Headless::default()));
    tool(&mut s, "new_document", json!({}));
    let r = call(&mut s, 30, "tools/call", json!({"name": "render_page", "arguments": {"page": 1u64 << 32, "scale": 0.5}}));
    assert_eq!(r["result"]["isError"], true, "page 2^32: {r}");
    let r = call(&mut s, 31, "tools/call", json!({"name": "render_page", "arguments": {"page": 1, "scale": 0.5}}));
    assert_eq!(r["result"]["isError"], false, "page 1 still renders: {r}");
}

/// The document tools work on the open document `doc` names, which stays in the background.
#[test]
fn tools_address_an_open_document() {
    let mut s = Server::new(Box::new(Headless::default()));
    tool(&mut s, "new_document", json!({}));
    tool(&mut s, "type_text", json!({"text": "First"}));
    let ids = |s: &mut Server| -> Vec<(u64, bool)> {
        let l = tool(s, "list_documents", json!({}));
        l["documents"].as_array().unwrap().iter().map(|d| (d["id"].as_u64().unwrap(), d["active"] == true)).collect()
    };
    let first = ids(&mut s).into_iter().find(|(_, active)| *active).unwrap().0;
    tool(&mut s, "new_document", json!({}));
    tool(&mut s, "type_text", json!({"text": "Second"}));
    tool(&mut s, "type_text", json!({"text": " more", "doc": first}));
    tool(&mut s, "batch", json!({"commands": [{"command": "text.insert", "params": {"text": " again"}}], "doc": first}));
    assert_eq!(tool(&mut s, "get_text", json!({"doc": first}))["text"].as_str().unwrap().trim(), "First more again");
    assert_eq!(tool(&mut s, "get_text", json!({}))["text"].as_str().unwrap().trim(), "Second");
    assert_eq!(tool(&mut s, "inspect_document", json!({"doc": first}))["blocks"][0]["text"], "First more again");
    let r = call(&mut s, 12, "tools/call", json!({"name": "render_page", "arguments": {"doc": first, "scale": 0.2}}));
    assert_eq!(r["result"]["content"][0]["type"], "image", "{r}");
    assert!(ids(&mut s).iter().any(|(id, active)| *id != first && *active), "the second stays active");
    for bad in [json!(u64::MAX), json!(-1), json!("1"), json!(1.5), json!(1e300), json!({}), json!([first])] {
        for name in ["get_text", "inspect_document", "render_page"] {
            let r = call(&mut s, 13, "tools/call", json!({"name": name, "arguments": {"doc": bad}}));
            assert_eq!(r["result"]["isError"], true, "{name} with doc {bad}: {r}");
        }
    }
}

/// `insert_table` fills a table in one call; bad values are errors and change nothing.
#[test]
fn insert_table_fills_a_table() {
    let mut s = Server::new(Box::new(Headless::default()));
    let wide: Vec<Value> = (0..64).map(|i| json!(i)).collect();
    for args in [
        json!({}),
        json!({"values": null}),
        json!({"values": "x"}),
        json!({"values": [["a", "b"], ["c"]]}),
        json!({"values": [wide]}),
        json!({"values": []}),
    ] {
        let r = call(&mut s, 12, "tools/call", json!({"name": "insert_table", "arguments": args}));
        assert_eq!(r["result"]["isError"], true, "{args}: {r}");
    }
    assert!(!tool(&mut s, "inspect_document", json!({}))["blocks"].to_string().contains("table"));
    tool(&mut s, "insert_table", json!({"values": [["Month", "Cases"], ["January", 12]], "header": true}));
    let blocks = tool(&mut s, "inspect_document", json!({}))["blocks"].to_string();
    assert!(["Month", "Cases", "January", "12"].iter().all(|c| blocks.contains(c)), "{blocks}");
}

#[test]
fn agent_folders_are_the_confinement() {
    let mut s = Server::new(Box::new(Headless::default()));
    assert_eq!(tool(&mut s, "agent_folders", json!({})), json!({"read_folder": null, "write_folder": null}));
    let dir = std::env::temp_dir().canonicalize().unwrap();
    let roots = doc4me_engine::file_access::AutomationRoots::new(Some(&dir), None).unwrap();
    let mut s = Server::new(Box::new(Headless::default().with_automation_roots(roots)));
    let f = tool(&mut s, "agent_folders", json!({}));
    assert!(f["read_folder"].is_string() && f["write_folder"].is_null(), "{f}");
}

/// The tools for the app's window go to the control channel's methods.
#[test]
fn dialogs_and_controls_go_through_the_app() {
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut s = Server::new(Box::new(FakeApp { calls: calls.clone() }));
    let fields = json!([{"field": "Before", "value": 6}]);
    for (name, args, method, params) in [
        ("access_tree", json!({}), "ui.accessTree", json!({})),
        ("click", json!({"label": "Bold"}), "ui.click", json!({"label": "Bold"})),
        ("dialog", json!({"action": "inspect"}), "ui.dialog.inspect", json!({"dialog": "top"})),
        ("dialog", json!({"action": "set", "fields": fields}), "ui.dialog.set", json!({"dialog": "top", "fields": fields})),
        ("dialog", json!({"action": "confirm", "choice": "OK"}), "ui.dialog.confirm", json!({"dialog": "top", "choice": "OK"})),
    ] {
        let r = call(&mut s, 10, "tools/call", json!({"name": name, "arguments": args}));
        assert_eq!(r["result"]["isError"], false, "{name}: {r}");
        assert_eq!(calls.lock().unwrap().pop().unwrap(), (method.to_string(), params));
    }
    let r = call(&mut s, 10, "tools/call", json!({"name": "dialog", "arguments": {"action": "burn"}}));
    assert_eq!(r["result"]["isError"], true);
}
