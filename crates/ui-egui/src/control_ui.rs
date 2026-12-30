//! The control channel's way to the interface by name rather than by pixel: the accessibility tree
//! (`ui.accessTree`), controls addressed by a node's `id`, `label` or `control`, and dialogs filled
//! in and answered (`ui.dialog.*`).
//!
//! egui builds the tree at the end of a frame, so a request that needs it waits in [`Pending`] for
//! one newer than itself; [`Bridge`] keeps each window's. Everything done to a control is input a
//! screen reader or a user could give (a node action, a click, typed text), so a dialog checks what
//! it is given exactly as it does for a person.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::Sender;

use egui::accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Role, Toggled, TreeId, TreeUpdate};
use egui::{Event, Pos2, Rect, ViewportId, pos2};
use serde_json::{Value, json};

use crate::WordApp;
use crate::control::ControlRequest;

/// Frames after a change before the tree is taken as settled: one takes the input, a list or dialog
/// it opens comes the frame after, and lays itself out unseen first.
const SETTLE: u32 = 4;
/// Frames a request waits for a tree before it is told there is none (the window went away).
const TREE_FRAMES: u32 = 240;
/// Most nodes read from one tree, and how deep.
const MAX_DEPTH: usize = 256;
/// Most fields one `ui.dialog.set` takes.
const MAX_FIELDS: usize = 200;

/// Keeps the windows' accessibility trees while a request needs one, and hands input to windows
/// the host's raw-input hook doesn't reach (every document window but the first).
#[derive(Default)]
pub(crate) struct Bridge {
    /// Keep the trees of the frames to come.
    want: bool,
    /// Each window's last tree and its number, counted up over all windows.
    trees: HashMap<ViewportId, (u64, Arc<TreeUpdate>)>,
    serial: u64,
    /// The windows whose pass is running, innermost last (they nest).
    passes: Vec<ViewportId>,
    /// Input for a window's next pass.
    inject: Option<(ViewportId, Vec<Event>)>,
}

impl egui::plugin::Plugin for Bridge {
    fn debug_name(&self) -> &'static str {
        "control channel bridge"
    }

    fn input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        self.passes.push(input.viewport_id);
        if self.inject.as_ref().is_some_and(|(v, _)| *v == input.viewport_id)
            && let Some((_, events)) = self.inject.take()
        {
            input.events.extend(events);
            // As for the first window (`WordApp::raw_input_hook`).
            input.focused = true;
        }
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        let Some(viewport) = self.passes.pop() else { return };
        if !self.want {
            return;
        }
        if let Some(update) = &output.platform_output.accesskit_update {
            self.serial = self.serial.saturating_add(1);
            self.trees.insert(viewport, (self.serial, Arc::new(update.clone())));
        }
    }
}

impl Bridge {
    /// Give `events` to `viewport` when it is drawn next. False while the last ones still wait.
    pub(crate) fn give(&mut self, viewport: ViewportId, events: Vec<Event>) -> bool {
        if self.inject.is_some() {
            return false;
        }
        self.inject = Some((viewport, events));
        true
    }

    pub(crate) fn waiting(&self) -> bool {
        self.inject.is_some()
    }

    /// The window is gone: nothing will take its input.
    pub(crate) fn drop_input(&mut self) {
        self.inject = None;
    }
}

/// What the control channel carries from one frame to the next.
#[derive(Default)]
pub(crate) struct Pending {
    /// A request waiting for a tree newer than this number, and the frames it has waited.
    held: Option<(ControlRequest, u64, u32)>,
    /// The tree the request being handled may read.
    pub(crate) tree: Option<Arc<TreeUpdate>>,
    /// Replies given once the input they queued has been drawn, with the frames drawn since.
    replies: Vec<(Sender<Value>, Value, u32)>,
    /// Replies held for a while (`ui.move`'s `rest`): when they are due.
    resting: Vec<(f64, Sender<Value>, Value)>,
    /// A dialog being filled in or answered.
    job: Option<(Job, Sender<Value>)>,
    /// Keys and buttons `hold` keeps down.
    pub(crate) held_keys: Vec<egui::Key>,
    pub(crate) held_buttons: Vec<egui::PointerButton>,
    /// Where the pointer was last sent.
    pub(crate) pointer: Option<Pos2>,
    /// Files to drop on the window next frame, and those held over it.
    pub(crate) drop: Vec<std::path::PathBuf>,
    pub(crate) hover: Vec<std::path::PathBuf>,
    /// Frames the input given to a window of its own has waited there.
    pub(crate) undelivered: u32,
}

impl Pending {
    /// Whether later requests must wait: they expect the ones before to have taken effect.
    pub(crate) fn busy(&self) -> bool {
        self.held.is_some() || self.job.is_some() || !self.replies.is_empty()
    }

    pub(crate) fn hold_reply(&mut self, reply: Sender<Value>, value: Value) {
        self.replies.push((reply, value, 0));
    }

    pub(crate) fn rest(&mut self, until: f64, reply: Sender<Value>, value: Value) {
        self.resting.push((until, reply, value));
    }

    pub(crate) fn start_job(&mut self, job: Job, reply: Sender<Value>) {
        self.job = Some((job, reply));
    }
}

fn bridge<R>(ctx: &egui::Context, f: impl FnOnce(&mut Bridge) -> R) -> Option<R> {
    ctx.plugin_opt::<Bridge>().map(|b| f(&mut b.lock()))
}

/// Keep `req` until the active window has a tree drawn after it came.
pub(crate) fn hold(app: &mut WordApp, ctx: &egui::Context, req: ControlRequest) {
    app.control.held = Some((req, want_tree(ctx), 0));
}

/// Ask for trees; the number a new enough one is past.
fn want_tree(ctx: &egui::Context) -> u64 {
    ctx.enable_accesskit();
    ctx.request_repaint();
    bridge(ctx, |b| {
        b.want = true;
        b.serial
    })
    .unwrap_or(0)
}

/// The active window's tree when it is newer than `after`.
fn newer_tree(app: &WordApp, ctx: &egui::Context, after: u64) -> Option<Arc<TreeUpdate>> {
    let viewport = app.doc_windows.viewport();
    bridge(ctx, |b| b.trees.get(&viewport).filter(|(n, _)| *n > after).map(|(_, t)| t.clone())).flatten()
}

/// Whether queued input is still on its way.
pub(crate) fn input_waiting(app: &WordApp, ctx: &egui::Context) -> bool {
    !app.synthetic.is_empty() || !app.control.drop.is_empty() || bridge(ctx, |b| b.waiting()).unwrap_or(false)
}

/// Once a frame, before new requests are read: give the replies that are due, move a dialog job on,
/// and return the held request once its tree is there.
pub(crate) fn step(app: &mut WordApp, ctx: &egui::Context) -> Option<ControlRequest> {
    let now = crate::now_ms();
    let waiting = input_waiting(app, ctx);
    app.control.resting.retain(|(until, reply, value)| {
        let due = now >= *until;
        if due {
            let _ = reply.send(value.clone());
        }
        !due
    });
    if !waiting {
        // The frame that takes the last of the input runs `logic` before it draws, so the input has
        // been drawn one frame later.
        app.control.replies.retain_mut(|(reply, value, drawn)| {
            if *drawn == 0 {
                *drawn = 1;
                return true;
            }
            let _ = reply.send(std::mem::take(value));
            false
        });
        if let Some((job, reply)) = app.control.job.take() {
            step_job(app, ctx, job, reply);
        }
    }
    let mut ready = None;
    if let Some((req, after, frames)) = app.control.held.take() {
        let tree = if waiting || frames < SETTLE { None } else { newer_tree(app, ctx, after) };
        if tree.is_some() {
            app.control.tree = tree;
            ready = Some(req);
        } else if frames >= TREE_FRAMES {
            let _ = req.reply.send(json!({"ok": false, "error": "the window drew no accessibility tree (hidden or closed?)"}));
        } else {
            app.control.held = Some((req, after, frames.saturating_add(1)));
        }
    }
    if ready.is_none() && app.control.held.is_none() && app.control.job.is_none() {
        // A tree is large: keep none while nobody asks.
        bridge(ctx, |b| {
            b.want = false;
            b.trees.clear();
        });
    }
    if app.control.busy() || !app.control.resting.is_empty() {
        ctx.request_repaint();
    }
    ready
}

/// Quitting or giving up: nothing more is queued.
fn fail(reply: &Sender<Value>, error: impl std::fmt::Display) {
    let _ = reply.send(json!({"ok": false, "error": error.to_string()}));
}

// ----- reading the tree --------------------------------------------------------------------------

/// A tree with each node's parent and the reading order.
pub(crate) struct View<'a> {
    nodes: HashMap<NodeId, &'a Node>,
    parent: HashMap<NodeId, NodeId>,
    order: Vec<NodeId>,
    root: Option<NodeId>,
    focus: NodeId,
}

impl<'a> View<'a> {
    pub(crate) fn new(update: &'a TreeUpdate) -> Self {
        let nodes: HashMap<NodeId, &Node> = update.nodes.iter().map(|(id, n)| (*id, n)).collect();
        let root = update.tree.as_ref().map(|t| t.root);
        let (mut parent, mut order, mut seen) = (HashMap::new(), Vec::new(), HashSet::new());
        let mut stack: Vec<NodeId> = root.into_iter().collect();
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(n) = nodes.get(&id) else { continue };
            order.push(id);
            for c in n.children().iter().rev() {
                parent.entry(*c).or_insert(id);
                stack.push(*c);
            }
        }
        Self { nodes, parent, order, root, focus: update.focus }
    }

    fn node(&self, id: NodeId) -> Option<&'a Node> {
        self.nodes.get(&id).copied()
    }

    fn ancestors(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.parent.get(&id).copied(), |p| self.parent.get(p).copied()).take(MAX_DEPTH)
    }

    /// The name a screen reader gives a control: its own, or that of what labels it.
    fn name(&self, id: NodeId) -> Option<String> {
        let n = self.node(id)?;
        let own = n.label().map(str::to_string).filter(|s| !s.trim().is_empty());
        own.or_else(|| {
            let by = n.labelled_by().iter().filter_map(|l| self.node(*l)).filter_map(|l| l.label().or(l.value())).collect::<Vec<_>>().join(" ");
            (!by.trim().is_empty()).then_some(by)
        })
    }

    /// Every node for `ui.accessTree`.
    fn json(&self) -> Value {
        let nodes: Vec<Value> = self
            .order
            .iter()
            .filter_map(|id| self.node(*id).map(|n| (id, n)))
            .map(|(id, n)| {
                let mut o = json!({"id": id.0, "role": format!("{:?}", n.role()), "children": n.children().iter().map(|c| c.0).collect::<Vec<_>>()});
                let mut put = |k: &str, v: Value| {
                    if let Some(m) = o.as_object_mut() {
                        m.insert(k.into(), v);
                    }
                };
                if let Some(name) = self.name(*id) {
                    put("name", json!(name));
                }
                if let Some(v) = n.value() {
                    put("value", json!(v));
                }
                if let Some(v) = n.numeric_value() {
                    put("number", json!(v));
                }
                if let Some(t) = n.toggled() {
                    put("checked", checked(t));
                }
                if n.is_disabled() {
                    put("disabled", json!(true));
                }
                if let Some(r) = rect(n) {
                    put("rect", json!([r.left(), r.top(), r.width(), r.height()]));
                }
                if let Some(s) = n.text_selection() {
                    let end = |p: &egui::accesskit::TextPosition| json!({"node": p.node.0, "character": p.character_index});
                    put("textSelection", json!({"anchor": end(&s.anchor), "focus": end(&s.focus)}));
                }
                o
            })
            .collect();
        json!({"nodes": nodes, "focus": self.focus.0, "root": self.root.map(|r| r.0)})
    }

    /// The node `params` names by `id`, by `label` or by `control`; `None` when it names none.
    fn target(&self, params: &Value) -> Result<Option<NodeId>, String> {
        let given = |k: &str| params.get(k).filter(|v| !v.is_null());
        if let Some(v) = given("id") {
            let id = v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).ok_or("`id` must be the id of a ui.accessTree node")?;
            let id = NodeId(id);
            return if self.node(id).is_some() { Ok(Some(id)) } else { Err(format!("no control has the id {}", id.0)) };
        }
        if let Some(v) = given("label") {
            let name = v.as_str().ok_or("`label` must be a control's name")?;
            return self.find(name, None, None, None).map(Some);
        }
        let Some(c) = given("control") else { return Ok(None) };
        let c = match c {
            Value::String(name) => return self.find(name, None, None, None).map(Some),
            Value::Object(o) => o,
            _ => return Err("`control` must be {name, role?, within?, index?}".into()),
        };
        let text = |k: &str| match c.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.as_str())),
            Some(_) => Err(format!("`control.{k}` must be text")),
        };
        let index = match c.get("index") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_u64().and_then(|v| usize::try_from(v).ok()).ok_or("`control.index` must be a whole number from 0 up")?),
        };
        let name = text("name")?.ok_or("`control` needs a `name`")?;
        self.find(name, text("role")?, text("within")?, index).map(Some)
    }

    /// The one control called `name` (in English or the interface's language, ignoring case).
    fn find(&self, name: &str, role: Option<&str>, within: Option<&str>, index: Option<usize>) -> Result<NodeId, String> {
        let named = |id: NodeId, want: &str| self.name(id).is_some_and(|n| same_name(&n, want));
        let found: Vec<NodeId> = self
            .order
            .iter()
            .copied()
            .filter(|id| named(*id, name))
            .filter(|id| role.is_none_or(|r| self.node(*id).is_some_and(|n| format!("{:?}", n.role()).eq_ignore_ascii_case(r))))
            .filter(|id| within.is_none_or(|w| self.ancestors(*id).any(|a| named(a, w))))
            .collect();
        match (index, found.as_slice()) {
            (_, []) => Err(format!("no control is called `{name}`")),
            (Some(i), all) => all.get(i).copied().ok_or_else(|| format!("index {i} is past the {} controls called `{name}`", all.len())),
            (None, [one]) => Ok(*one),
            (None, all) => {
                let which = |id: &NodeId| {
                    let role = self.node(*id).map(|n| format!("{:?}", n.role())).unwrap_or_default();
                    match self.ancestors(*id).find_map(|a| self.name(a)) {
                        Some(within) => format!("{role} within `{within}`"),
                        None => role,
                    }
                };
                let list: Vec<String> = all.iter().take(8).map(which).collect();
                Err(format!("{} controls are called `{name}` ({}): use `control` with a `role`, `within` or `index`", all.len(), list.join(", ")))
            }
        }
    }

    /// The dialog's own nodes in reading order: those of the window titled as it is.
    fn dialog(&self, app: &WordApp) -> Result<Vec<NodeId>, String> {
        let top = app.dialog.as_ref().ok_or("no dialog is open")?;
        let id = crate::dialogs::window_id(top).accesskit_id();
        let root = [id].into_iter().find(|i| self.node(*i).is_some()).ok_or("the dialog isn't drawn yet")?;
        Ok(self.order.iter().copied().filter(|n| self.ancestors(*n).any(|a| a == root)).collect())
    }

    /// The choices of a list that has just opened: the controls there weren't `before`.
    fn new_choices(&self, before: &HashSet<NodeId>) -> Vec<(String, NodeId)> {
        self.order
            .iter()
            .copied()
            .filter(|c| !before.contains(c))
            .filter(|c| self.node(*c).is_some_and(|n| n.supports_action(Action::Click) && !n.is_disabled() && is_choice(n)))
            .filter_map(|c| Some((self.name(c)?, c)))
            .collect()
    }

    /// The dialog's fields and their names. egui leaves many boxes without a name of their own:
    /// those go by the text to their left on the same line, else by the text just above.
    fn fields(&self, nodes: &[NodeId]) -> Vec<(String, NodeId)> {
        let texts: Vec<(String, Rect)> = nodes
            .iter()
            .filter_map(|id| self.node(*id))
            .filter(|n| n.role() == Role::Label)
            .filter_map(|n| Some((n.value().or(n.label())?.trim().to_string(), rect(n)?)))
            .filter(|(t, _)| !t.is_empty())
            .collect();
        nodes
            .iter()
            .filter_map(|id| Some((*id, self.node(*id)?)))
            .filter(|(_, n)| is_field(n))
            .filter_map(|(id, n)| {
                if let Some(name) = self.name(id) {
                    return Some((name, id));
                }
                let r = rect(n)?;
                let beside = texts
                    .iter()
                    .filter(|(_, t)| t.center().y > r.top() && t.center().y < r.bottom())
                    .map(|n| (n, if crate::rtl::on() { n.1.left() - r.right() } else { r.left() - n.1.right() }))
                    .filter(|(_, gap)| *gap >= -1.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(n, _)| n);
                let above = || {
                    texts
                        .iter()
                        .filter(|(_, t)| t.bottom() <= r.top() + 1.0 && r.top() - t.bottom() < 24.0 && t.left() < r.right() && t.right() > r.left())
                        .max_by(|a, b| a.1.bottom().total_cmp(&b.1.bottom()))
                };
                beside.or_else(above).map(|(t, _)| (t.clone(), id))
            })
            .collect()
    }
}

/// Names compare without case, `:` or `…` at the end, and match in English as well as translated.
fn same_name(name: &str, want: &str) -> bool {
    let plain = |s: &str| s.trim().trim_end_matches([':', '：', '…']).trim_end_matches("...").trim_end().to_lowercase();
    let name = plain(name);
    !name.is_empty()
        && (name == plain(want) || name == plain(crate::i18n::tr(crate::i18n::current(), want)) || {
            // The catalogs hold the names as drawn, punctuation included.
            [":", "…"].iter().any(|end| name == plain(crate::i18n::tr(crate::i18n::current(), &format!("{}{end}", want.trim()))))
        })
}

fn checked(t: Toggled) -> Value {
    match t {
        Toggled::True => json!(true),
        Toggled::False => json!(false),
        Toggled::Mixed => json!("mixed"),
    }
}

fn rect(n: &Node) -> Option<Rect> {
    let b = n.bounds()?;
    let r = Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32));
    (r.is_finite() && r.is_positive()).then_some(r)
}

fn is_field(n: &Node) -> bool {
    matches!(
        n.role(),
        Role::TextInput
            | Role::PasswordInput
            | Role::MultilineTextInput
            | Role::CheckBox
            | Role::RadioButton
            | Role::ComboBox
            | Role::SpinButton
            | Role::Slider
            | Role::ColorWell
    ) || n.toggled().is_some()
}

/// `ui.accessTree`.
pub(crate) fn access_tree(tree: &TreeUpdate) -> Value {
    View::new(tree).json()
}

/// The control `params` names, with its place on screen.
pub(crate) fn target(app: &WordApp, params: &Value) -> Result<Option<Target>, String> {
    let Some(tree) = app.control.tree.clone() else { return Ok(None) };
    if names_control(params) && params.get("coordinates").is_some_and(|v| !v.is_null()) {
        return Err("give a control or `coordinates`, not both".into());
    }
    let v = View::new(&tree);
    let Some(id) = v.target(params)? else { return Ok(None) };
    let Some(n) = v.node(id) else { return Ok(None) };
    Ok(Some(Target {
        id,
        rect: rect(n),
        disabled: n.is_disabled(),
        click: n.supports_action(Action::Click),
        focus: n.supports_action(Action::Focus),
    }))
}

/// Whether `params` name a control, so the request needs a tree.
pub(crate) fn names_control(params: &Value) -> bool {
    ["id", "label", "control"].iter().any(|k| params.get(k).is_some_and(|v| !v.is_null()))
}

pub(crate) struct Target {
    pub(crate) id: NodeId,
    pub(crate) rect: Option<Rect>,
    pub(crate) disabled: bool,
    pub(crate) click: bool,
    pub(crate) focus: bool,
}

pub(crate) fn action(id: NodeId, action: Action, data: Option<ActionData>) -> Event {
    Event::AccessKitActionRequest(ActionRequest { action, target_tree: TreeId::ROOT, target_node: id, data })
}

fn key(k: egui::Key, modifiers: egui::Modifiers) -> [Event; 2] {
    [true, false].map(|pressed| Event::Key { key: k, physical_key: None, pressed, repeat: false, modifiers })
}

// ----- dialogs -----------------------------------------------------------------------------------

/// `ui.dialog.set`, `.confirm` or `.cancel` on its way through the frames it takes.
pub struct Job {
    dialog: &'static str,
    /// The tree the next step reads is past this number.
    after: u64,
    frames: u32,
    step: Step,
}

enum Step {
    /// Check that the dialog has every field and that each takes its value, then set them.
    Check(Vec<(String, Value)>),
    /// Set the fields from `at` on. `before` holds what the ones done were.
    Set {
        fields: Vec<(String, Value)>,
        at: usize,
        opened: Option<HashSet<NodeId>>,
        /// The list just picked from: its box and the choice.
        list: Option<(NodeId, NodeId)>,
        before: Vec<(String, Value)>,
        failed: Option<String>,
    },
    /// OK, or the button called this.
    Confirm(Option<String>),
    Cancel,
    /// Report whether the dialog is gone; `true` tries its close button first.
    Answered(bool),
}

/// The dialog `params` address (`"top"`, or an id from `ui.inspect`), checked against the open one.
fn addressed(app: &WordApp, params: &Value) -> Result<&'static str, String> {
    let open = app.dialog.as_ref().ok_or("no dialog is open")?.name();
    match params.get("dialog") {
        None | Some(Value::Null) => Ok(open),
        Some(Value::String(s)) if s == "top" || s == open => Ok(open),
        Some(Value::String(s)) => Err(format!("the dialog `{s}` isn't open (`{open}` is)")),
        Some(_) => Err("`dialog` must be a dialog's id or \"top\"".into()),
    }
}

/// Start `ui.dialog.set`, `.confirm` or `.cancel`.
pub(crate) fn dialog_job(app: &WordApp, ctx: &egui::Context, method: &str, params: &Value) -> Result<Job, String> {
    let dialog = addressed(app, params)?;
    let step = match method {
        "ui.dialog.set" => {
            let fields = match (params.get("fields"), params.get("field")) {
                (Some(_), Some(_)) => return Err("give `field` and `value`, or `fields`, not both".into()),
                (Some(Value::Array(all)), None) => all
                    .iter()
                    .map(|f| {
                        let name = f.get("field").and_then(Value::as_str).ok_or("each of `fields` needs a `field` name")?;
                        Ok((name.to_string(), f.get("value").cloned().ok_or_else(|| format!("`{name}` has no `value`"))?))
                    })
                    .collect::<Result<Vec<_>, String>>()?,
                (Some(Value::Object(all)), None) => all.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
                (None, Some(Value::String(name))) => vec![(name.clone(), params.get("value").cloned().ok_or("missing `value`")?)],
                _ => return Err("missing `field` and `value` (or `fields`)".into()),
            };
            if fields.is_empty() || fields.len() > MAX_FIELDS {
                return Err(format!("give 1 to {MAX_FIELDS} fields"));
            }
            Step::Check(fields)
        }
        "ui.dialog.confirm" => Step::Confirm(match params.get("choice") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => return Err("`choice` must be a button's name".into()),
        }),
        _ => Step::Cancel,
    };
    Ok(Job { dialog, after: want_tree(ctx), frames: 0, step })
}

/// `ui.dialog.inspect`: the open dialog's fields with their values and choices, and its buttons.
pub(crate) fn inspect_dialog(app: &WordApp, params: &Value) -> Result<Value, String> {
    let dialog = addressed(app, params)?;
    let tree = app.control.tree.clone().ok_or("the window drew no accessibility tree")?;
    let v = View::new(&tree);
    let nodes = v.dialog(app)?;
    let fields: Vec<Value> = v
        .fields(&nodes)
        .into_iter()
        .filter_map(|(name, id)| {
            let n = v.node(id)?;
            Some(json!({"field": name, "id": id.0, "role": format!("{:?}", n.role()), "value": value_of(n), "enabled": !n.is_disabled()}))
        })
        .collect();
    let buttons: Vec<Value> = nodes
        .iter()
        .filter_map(|id| Some((id, v.node(*id)?)))
        .filter(|(_, n)| matches!(n.role(), Role::Button | Role::DisclosureTriangle) && n.toggled().is_none())
        .filter_map(|(id, n)| Some(json!({"name": v.name(*id)?, "id": id.0, "enabled": !n.is_disabled()})))
        .collect();
    Ok(json!({"dialog": dialog, "fields": fields, "buttons": buttons}))
}

/// What a field holds, in the form [`give_value`] takes it back.
fn value_of(n: &Node) -> Value {
    if let Some(t) = n.toggled() {
        return checked(t);
    }
    match n.role() {
        Role::SpinButton | Role::Slider => n.numeric_value().map_or(Value::Null, |v| json!(v)),
        _ => json!(n.value().unwrap_or_default()),
    }
}

/// Whether a field can take `value`.
fn accepts(name: &str, n: &Node, value: &Value) -> Result<(), String> {
    if n.is_disabled() {
        return Err(format!("`{name}` is disabled"));
    }
    if n.is_read_only() {
        return Err(format!("`{name}` is read-only"));
    }
    let ok = if n.role() == Role::RadioButton {
        // A choice is left by taking another one.
        value.as_bool() == Some(true)
    } else if n.toggled().is_some() {
        value.is_boolean()
    } else {
        match n.role() {
            Role::SpinButton | Role::Slider => value.as_f64().is_some_and(f64::is_finite),
            Role::ComboBox => value.is_string(),
            Role::TextInput | Role::PasswordInput | Role::MultilineTextInput => value.is_string() || value.is_number(),
            _ => false,
        }
    };
    let wanted = match n.role() {
        Role::RadioButton => "true (choose another option to clear it)",
        _ if n.toggled().is_some() => "true or false",
        Role::SpinButton | Role::Slider => "a number",
        Role::ComboBox => "the name of one of its choices",
        Role::TextInput | Role::PasswordInput | Role::MultilineTextInput => "text or a number",
        _ => return Err(format!("`{name}` can't be set: click it (ui.click with its id)")),
    };
    if ok { Ok(()) } else { Err(format!("`{name}` takes {wanted}")) }
}

fn text_of(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

/// The field called `name` (`name#2` the second of that name).
fn field<'n>(fields: &'n [(String, NodeId)], name: &str) -> Result<&'n (String, NodeId), String> {
    let all: Vec<_> = fields.iter().filter(|(n, _)| same_name(n, name)).collect();
    if let [one] = all.as_slice() {
        return Ok(one);
    }
    if !all.is_empty() {
        return Err(format!("{} fields are called `{name}`: add #1 to #{} to the name", all.len(), all.len()));
    }
    if let Some((base, nth)) = name.rsplit_once('#')
        && let Some(i) = nth.trim().parse::<usize>().ok().and_then(|i| i.checked_sub(1))
        && let Some(one) = fields.iter().filter(|(n, _)| same_name(n, base)).nth(i)
    {
        return Ok(one);
    }
    let known: Vec<&str> = fields.iter().map(|(n, _)| n.as_str()).collect();
    Err(format!("the dialog has no field `{name}` (it has: {})", known.join(", ")))
}

/// Do what the job's step says; it goes on once the window has drawn the result.
fn step_job(app: &mut WordApp, ctx: &egui::Context, mut job: Job, reply: Sender<Value>) {
    job.frames = job.frames.saturating_add(1);
    let tree = if job.frames < SETTLE { None } else { newer_tree(app, ctx, job.after) };
    let Some(tree) = tree else {
        if job.frames >= TREE_FRAMES {
            return fail(&reply, "the window drew no accessibility tree (hidden or closed?)");
        }
        app.control.job = Some((job, reply));
        return;
    };
    let v = View::new(&tree);
    let open = app.dialog.as_ref().map(crate::dialogs::Dialog::name);
    if let Step::Answered(retry) = job.step {
        // A dialog without an Escape or Enter of its own still has the X of its window.
        if retry
            && open == Some(job.dialog)
            && let Ok(nodes) = v.dialog(app)
            && let Some(x) = nodes.iter().find(|n| v.name(**n).is_some_and(|name| name == "Close window"))
        {
            app.synthetic.push(action(*x, Action::Click, None));
            return again(app, ctx, job, reply, Step::Answered(false));
        }
        let status = app.status_msg.as_ref().map(|(m, _)| m.clone());
        let _ = reply.send(json!({"ok": true, "result": {"closed": open != Some(job.dialog), "dialog": open, "status": status}}));
        return;
    }
    if open != Some(job.dialog) {
        return fail(&reply, format!("the dialog `{}` closed", job.dialog));
    }
    let nodes = match v.dialog(app) {
        Ok(n) => n,
        Err(e) => return fail(&reply, e),
    };
    let next = match std::mem::replace(&mut job.step, Step::Cancel) {
        Step::Answered(_) => return,
        Step::Cancel => {
            leave_focus(ctx);
            app.synthetic.extend(key(egui::Key::Escape, egui::Modifiers::NONE));
            Step::Answered(true)
        }
        Step::Confirm(None) => {
            // Enter in a box or on a focused button would be that control's.
            leave_focus(ctx);
            app.synthetic.extend(key(egui::Key::Enter, egui::Modifiers::NONE));
            Step::Answered(false)
        }
        Step::Confirm(Some(choice)) => {
            let buttons: Vec<NodeId> = nodes
                .iter()
                .copied()
                .filter(|n| v.node(*n).is_some_and(|n| n.role() == Role::Button) && v.name(*n).is_some_and(|name| same_name(&name, &choice)))
                .collect();
            let Some(button) = buttons.first() else { return fail(&reply, format!("the dialog has no button `{choice}`")) };
            if v.node(*button).is_some_and(Node::is_disabled) {
                return fail(&reply, format!("`{choice}` is disabled"));
            }
            app.synthetic.push(action(*button, Action::Click, None));
            Step::Answered(false)
        }
        Step::Check(fields) => {
            let known = v.fields(&nodes);
            for (name, value) in &fields {
                let ok = field(&known, name).and_then(|(label, id)| accepts(label, v.node(*id).ok_or("the field is gone")?, value));
                if let Err(e) = ok {
                    return fail(&reply, e);
                }
            }
            Step::Set { fields, at: 0, opened: None, list: None, before: Vec::new(), failed: None }
        }
        // A list picked from by its name stays open (egui shuts it on the pointer's click only).
        Step::Set { fields, at, opened, list: Some((shown, choice)), before, failed } if v.node(choice).is_some() => {
            app.synthetic.push(action(shown, Action::Click, None));
            Step::Set { fields, at, opened, list: None, before, failed }
        }
        Step::Set { fields, at, opened, list: _, mut before, failed } => {
            let Some((name, value)) = fields.get(at) else {
                // Read back what the dialog made of the values: a box may round or refuse one.
                let known = v.fields(&nodes);
                let now: Vec<Value> = fields
                    .iter()
                    .map(|(name, _)| {
                        let held = field(&known, name).ok().and_then(|(_, id)| v.node(*id)).map(value_of);
                        json!({"field": name, "value": held})
                    })
                    .collect();
                let _ = match failed {
                    Some(e) => reply.send(json!({"ok": false, "error": e})),
                    None => reply.send(json!({"ok": true, "result": {"dialog": job.dialog, "fields": now}})),
                };
                return;
            };
            match set_field(app, &v, &nodes, name, value, opened.as_ref()) {
                Ok(Some(Given { held, list })) => {
                    before.push((name.clone(), held));
                    Step::Set { fields, at: at.saturating_add(1), opened: None, list, before, failed }
                }
                // The list is opening: its choices are there next time.
                Ok(None) => Step::Set { fields, at, opened: Some(v.order.iter().copied().collect()), list: None, before, failed },
                // All or none: put back what the fields before this one held.
                Err(e) if failed.is_none() => {
                    before.reverse();
                    Step::Set { fields: before, at: 0, opened: None, list: None, before: Vec::new(), failed: Some(e) }
                }
                Err(e) => return fail(&reply, format!("{}; and couldn't put `{name}` back: {e}", failed.unwrap_or_default())),
            }
        }
    };
    again(app, ctx, job, reply, next);
}

fn again(app: &mut WordApp, ctx: &egui::Context, mut job: Job, reply: Sender<Value>, step: Step) {
    job.step = step;
    job.frames = 0;
    job.after = want_tree(ctx);
    // The tree of the frame that takes the input is newer than any there is now, and the job isn't
    // stepped while input is still queued.
    app.control.job = Some((job, reply));
}

/// Take the keyboard from whatever has it.
fn leave_focus(ctx: &egui::Context) {
    ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
}

/// A field was given its value: what it held, and a list's box and the choice picked from it.
struct Given {
    held: Value,
    list: Option<(NodeId, NodeId)>,
}

/// Give one field its value; what it held, or `None` while a list is opening.
fn set_field(
    app: &mut WordApp,
    v: &View<'_>,
    nodes: &[NodeId],
    name: &str,
    value: &Value,
    opened: Option<&HashSet<NodeId>>,
) -> Result<Option<Given>, String> {
    let known = v.fields(nodes);
    let (label, id) = field(&known, name)?;
    let n = v.node(*id).ok_or_else(|| format!("`{name}` is gone"))?;
    let held = value_of(n);
    if n.role() == Role::ComboBox
        && let Some(before) = opened
    {
        let want = text_of(value);
        let choices = v.new_choices(before);
        let choice = choices.iter().find(|(name, _)| same_name(name, &want)).map(|(_, id)| *id);
        return match choice {
            Some(c) => {
                app.synthetic.push(action(c, Action::Click, None));
                Ok(Some(Given { held, list: Some((*id, c)) }))
            }
            None => {
                // Shut the list again.
                app.synthetic.push(action(*id, Action::Click, None));
                let known: Vec<&str> = choices.iter().take(40).map(|(n, _)| n.as_str()).collect();
                Err(format!("`{label}` has no choice `{want}` (it has: {})", known.join(", ")))
            }
        };
    }
    accepts(label, n, value)?;
    if n.toggled().is_some() {
        // A box in between becomes checked by a click, and unchecked by a second one.
        let clicks = match (n.toggled(), value.as_bool().unwrap_or(false)) {
            (Some(Toggled::True), true) | (Some(Toggled::False), false) => 0,
            (Some(Toggled::Mixed), false) => 2,
            _ => 1,
        };
        for _ in 0..clicks {
            app.synthetic.push(action(*id, Action::Click, None));
        }
        return Ok(Some(Given { held, list: None }));
    }
    match n.role() {
        Role::ComboBox => {
            if held == *value {
                return Ok(Some(Given { held, list: None }));
            }
            app.synthetic.push(action(*id, Action::Click, None));
            Ok(None)
        }
        Role::SpinButton | Role::Slider if n.supports_action(Action::SetValue) => {
            let number = value.as_f64().ok_or_else(|| format!("`{label}` takes a number"))?;
            app.synthetic.push(action(*id, Action::SetValue, Some(ActionData::NumericValue(number))));
            Ok(Some(Given { held, list: None }))
        }
        _ => {
            app.synthetic.push(action(*id, Action::Focus, None));
            let command =
                egui::Modifiers { command: true, ctrl: !cfg!(target_os = "macos"), mac_cmd: cfg!(target_os = "macos"), ..Default::default() };
            app.synthetic.extend(key(egui::Key::A, command));
            let text = text_of(value);
            if text.is_empty() {
                app.synthetic.extend(key(egui::Key::Backspace, egui::Modifiers::NONE));
            } else {
                app.synthetic.push(Event::Text(text));
            }
            Ok(Some(Given { held, list: None }))
        }
    }
}

fn is_choice(n: &Node) -> bool {
    matches!(
        n.role(),
        Role::Button
            | Role::DisclosureTriangle
            | Role::MenuItem
            | Role::MenuItemRadio
            | Role::ListBoxOption
            | Role::RadioButton
            | Role::CheckBox
            | Role::Unknown
            | Role::Label
    )
}

/// A file dropped by path.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
struct Dropped(std::path::PathBuf);

#[cfg(not(target_arch = "wasm32"))]
impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn dropped(path: std::path::PathBuf) -> egui::DroppedFileHandle {
    Arc::new(Dropped(path))
}
