//! Names for the boxes of dialogs, panes and pages, for a screen reader.
//!
//! A text box, number box or list that wasn't given a name takes the one it shows on screen: the
//! text before it in its row, or the line above it.

use egui::accesskit::{Node, Role};
use egui::{Context, Id, Rect};

/// How far above a box the text that names it can be.
const ABOVE: f32 = 30.0;

/// At the end of a window's frame. Does nothing while no screen reader is there.
pub(crate) fn name_boxes(ctx: &Context) {
    for (id, name) in found(ctx) {
        ctx.accesskit_node_builder(id, |node| match name {
            Name::Label(label) => {
                node.clear_label();
                node.push_labelled_by(label.accesskit_id());
            }
            Name::Text(text) => node.set_label(text),
        });
    }
}

fn is_box(node: &Node) -> bool {
    matches!(
        node.role(),
        Role::TextInput
            | Role::PasswordInput
            | Role::MultilineTextInput
            | Role::SpinButton
            | Role::EditableComboBox
            | Role::ComboBox
            | Role::Slider
            | Role::ColorWell
    )
}

/// Nothing says what the box is. egui names a list after the choice it shows, which is its value.
fn unnamed(node: &Node) -> bool {
    node.labelled_by().is_empty() && node.label().is_none_or(|l| l.trim().is_empty() || (node.role() == Role::ComboBox && node.value() == Some(l)))
}

/// The text a node shows that can name the box beside it: a label, or the check box or choice the
/// box belongs to ("Exactly: 12 pt").
fn text(node: &Node) -> Option<&str> {
    let text = match node.role() {
        Role::Label => node.value(),
        Role::CheckBox | Role::RadioButton => node.label(),
        _ => None,
    };
    text.map(str::trim).filter(|t| t.chars().any(char::is_alphabetic))
}

/// What names a box: a label on screen, or the text of a check box or a choice.
enum Name {
    Label(Id),
    Text(String),
}

fn found(ctx: &Context) -> Vec<(Id, Name)> {
    ctx.viewport(|v| {
        let pass = &v.this_pass;
        let Some(state) = &pass.accesskit_state else { return Vec::new() };
        let mut out = Vec::new();
        for (_, widgets) in pass.widgets.layers() {
            let nodes = || widgets.iter().filter_map(|w| state.nodes.get(&w.id).map(|n| (w, n)));
            let mut boxes = nodes().filter(|(_, n)| is_box(n) && unnamed(n)).peekable();
            if boxes.peek().is_none() {
                continue;
            }
            let texts: Vec<Text> = nodes()
                .filter_map(|(w, n)| text(n).map(|t| Text { at: w.rect, text: t, label: (n.role() == Role::Label).then_some(w.id) }))
                .collect();
            out.extend(boxes.filter_map(|(w, _)| {
                let t = name(w.rect, &texts)?;
                Some((w.id, t.label.map_or_else(|| Name::Text(t.text.to_string()), Name::Label)))
            }));
        }
        out
    })
}

/// A text on screen that can name a box.
struct Text<'a> {
    at: Rect,
    text: &'a str,
    /// The label it is; nothing for a check box or a choice.
    label: Option<Id>,
}

/// The text that names a box at `at`: the nearest one before it in its row, else the nearest above
/// it, else the nearest after it in its row. A check box or a choice names only what follows it. A heading right over the box wins over a text further
/// away in its row, which belongs to another column.
fn name<'a, 'b>(at: Rect, texts: &'b [Text<'a>]) -> Option<&'b Text<'a>> {
    let row = |r: &Rect| r.y_range().contains(at.center().y) || at.y_range().contains(r.center().y);
    let nearest = |pick: &dyn Fn(&Text) -> Option<f32>| texts.iter().filter_map(|t| pick(t).map(|d| (d, t))).min_by(|a, b| a.0.total_cmp(&b.0));
    let above = |r: &Rect| {
        let gap = at.min.y - r.max.y;
        (r.x_range().intersects(at.x_range()) && (-1.0..ABOVE).contains(&gap)).then_some(gap)
    };
    // How far `r` lies to the left of the box, and to its right.
    let left = |r: &Rect| (row(r) && r.max.x <= at.min.x + 1.0).then_some(at.min.x - r.max.x);
    let right = |r: &Rect| (row(r) && r.min.x >= at.max.x - 1.0).then_some(r.min.x - at.max.x);
    let mirrored = crate::rtl::on();
    let before = nearest(&|t| if mirrored { right(&t.at) } else { left(&t.at) });
    let heading = nearest(&|t| {
        above(&t.at).filter(|gap| {
            t.label.is_some() && *gap < 12.0 && if mirrored { (t.at.max.x - at.max.x).abs() < 4.0 } else { (t.at.min.x - at.min.x).abs() < 4.0 }
        })
    });
    let found = match (before, heading) {
        (Some((gap, _)), Some(heading)) if gap > 16.0 => Some(heading),
        (before, _) => before,
    };
    let after = |r: &Rect| if mirrored { left(r) } else { right(r) };
    found.or_else(|| nearest(&|t| t.label.and_then(|_| above(&t.at)))).or_else(|| nearest(&|t| t.label.and_then(|_| after(&t.at)))).map(|(_, t)| t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn r(x: f32, y: f32, w: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(w, 20.0))
    }

    fn label(at: Rect, text: &str) -> Text<'_> {
        Text { at, text, label: Some(Id::NULL) }
    }

    fn named<'a>(at: Rect, texts: &[Text<'a>]) -> Option<&'a str> {
        name(at, texts).map(|t| t.text)
    }

    #[test]
    fn a_box_takes_the_text_beside_it_then_the_one_above() {
        let texts = [
            label(r(0.0, 0.0, 200.0), "Heading"),
            label(r(0.0, 30.0, 40.0), "Left:"),
            label(r(120.0, 30.0, 40.0), "Right:"),
            label(r(0.0, 60.0, 80.0), "Note"),
        ];
        assert_eq!(named(r(50.0, 30.0, 60.0), &texts), Some("Left:"));
        assert_eq!(named(r(170.0, 30.0, 60.0), &texts), Some("Right:"));
        assert_eq!(named(r(0.0, 85.0, 60.0), &texts), Some("Note"));
        assert_eq!(named(r(300.0, 200.0, 60.0), &texts), None);
        assert_eq!(named(Rect::NAN, &texts), None);
        assert_eq!(named(r(0.0, 200.0, 30.0), &[label(r(40.0, 200.0, 50.0), "columns")]), Some("columns"));
        // The next column's heading over the box, not the text at the other end of the row; but not
        // the check box over it.
        let far = || label(r(0.0, 30.0, 40.0), "None");
        assert_eq!(named(r(300.0, 30.0, 60.0), &[far(), label(r(300.0, 5.0, 40.0), "Style:")]), Some("Style:"));
        assert_eq!(named(r(300.0, 30.0, 60.0), &[far(), Text { label: None, ..label(r(300.0, 5.0, 40.0), "Lock") }]), Some("None"));
    }
}
