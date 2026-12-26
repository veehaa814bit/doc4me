//! A mail merge main document made in Word keeps its settings (`w:mailMerge`) and the address of
//! its data source when it is saved here. The source is never opened and its query never run.

use std::collections::BTreeMap;

use doc4me_doc::Document;

use super::PartRels;
use crate::package::{MAIL_MERGE_RELS, MAX_EMBEDDED_RELS, MAX_EMBEDDED_XML, Rels, SETTINGS_ORIG, manifest_field_ok};
use crate::xml::{self, Node};

const TYPES: [&str; 2] = ["mailMergeSource", "mailMergeHeaderSource"];

/// The settings part's relationships to data sources, one `id<tab>type<tab>target` line each, to
/// keep with the original settings. `None` when there are none.
pub(crate) fn keep_rels(rels: &Rels) -> Option<Vec<u8>> {
    let mut out = String::new();
    for r in rels.list.iter().filter(|r| r.external).take(MAX_EMBEDDED_RELS) {
        let Some(kind) = TYPES.into_iter().find(|t| r.kind.rsplit('/').next() == Some(*t)) else { continue };
        if [&r.id, &r.target].into_iter().all(|f| manifest_field_ok(f)) && !r.target.trim().is_empty() {
            out.push_str(&format!("{}\t{kind}\t{}\n", r.id, r.target));
        }
    }
    (!out.is_empty() && out.len() <= MAX_EMBEDDED_XML).then(|| out.into_bytes())
}

/// The kept `w:mailMerge` element with its data sources related from `out`. `None` when there is
/// nothing to keep, or it can't be written back whole (it is then left out, with a warning).
pub(super) fn write(doc: &Document, out: &mut PartRels) -> Option<String> {
    let kept = doc.passthrough.get(MAIL_MERGE_RELS)?;
    let settings = doc.passthrough.get(SETTINGS_ORIG).and_then(|b| xml::parse(b).ok())?;
    let mut merge = settings.child("w:mailMerge")?.clone();
    let text = String::from_utf8_lossy(kept);
    let by_id: BTreeMap<&str, (&str, &str)> = text
        .lines()
        .filter_map(|l| match l.split('\t').collect::<Vec<_>>().as_slice() {
            [id, kind, target] => TYPES.into_iter().find(|t| t == kind).map(|kind| (*id, (kind, *target))),
            _ => None,
        })
        .collect();
    // Everything is checked before a relationship is added, so a refusal leaves none behind.
    let mut add: Vec<(&str, &str)> = Vec::new();
    let mut pending = vec![&mut merge];
    while let Some(e) = pending.pop() {
        if e.name.starts_with("?:") || e.attrs.iter().any(|(k, _)| k.starts_with("?:")) {
            log::warn!("docx: the mail merge settings use a namespace Doc4Me can't write; they are left out");
            return None;
        }
        for (_, id) in e.attrs.iter_mut().filter(|(k, _)| k == "r:id") {
            let Some(source) = by_id.get(id.as_str()) else {
                log::warn!("docx: the mail merge data source is missing; the mail merge settings are left out");
                return None;
            };
            let at = add.iter().position(|a| a == source).unwrap_or_else(|| {
                add.push(*source);
                add.len() - 1
            });
            *id = format!("{at}");
        }
        pending.extend(e.kids.iter_mut().filter_map(|n| match n {
            Node::El(e) => Some(e),
            Node::Text(_) => None,
        }));
    }
    let ids: Vec<String> = add
        .iter()
        .map(|(kind, target)| out.add(&format!("http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}"), target, true))
        .collect();
    let mut pending = vec![&mut merge];
    while let Some(e) = pending.pop() {
        for (_, id) in e.attrs.iter_mut().filter(|(k, _)| k == "r:id") {
            *id = id.parse::<usize>().ok().and_then(|i| ids.get(i).cloned()).unwrap_or_default();
        }
        pending.extend(e.kids.iter_mut().filter_map(|n| match n {
            Node::El(e) => Some(e),
            Node::Text(_) => None,
        }));
    }
    // Other producers may use other prefixes: the element declares the ones it uses here.
    merge.attrs.push(("xmlns:w".into(), "http://schemas.openxmlformats.org/wordprocessingml/2006/main".into()));
    merge.attrs.push(("xmlns:r".into(), "http://schemas.openxmlformats.org/officeDocument/2006/relationships".into()));
    Some(merge.to_xml())
}
