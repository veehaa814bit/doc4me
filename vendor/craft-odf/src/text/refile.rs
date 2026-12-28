//! Kept markup for an application with a document model of its own (added for Doc4Me).
//!
//! [`craft_wordmodel::kept`] files markup by what a paragraph is in the shared model. Read into
//! another model and brought back, a paragraph may come back a little different (what that model
//! has no place for is gone), so its markup would never be found again. [`refile_kept`] files it
//! by what the paragraph comes back as.

use std::collections::HashMap;
use std::hash::Hash;

use craft_wordmodel::kept::{Kept, comments_fingerprint, fingerprint, pages_fingerprint, run_fingerprint, story_fingerprint, table_fingerprint};
use craft_wordmodel::{Block, Blocks, Document, Paragraph, Table};

/// Deepest table nesting looked into (as [`Document::seal_kept`]).
const MAX_DEPTH: usize = 16;

/// The paragraphs of `a` beside those of `b`, and the tables, while they have the same shape.
fn pairs<'a>(a: &'a Blocks, b: &'a Blocks, depth: usize, paras: &mut Vec<(&'a Paragraph, &'a Paragraph)>, tables: &mut Vec<(&'a Table, &'a Table)>) {
    for (x, y) in a.iter().zip(b) {
        match (&**x, &**y) {
            (Block::Para(p), Block::Para(q)) => paras.push((p, q)),
            (Block::Table(t), Block::Table(u)) => {
                if depth == 0 {
                    tables.push((t, u));
                }
                if depth < MAX_DEPTH {
                    for (c, d) in t.rows.iter().zip(&u.rows).flat_map(|(r, s)| r.cells.iter().zip(&s.cells)) {
                        pairs(&c.blocks, &d.blocks, depth + 1, paras, tables);
                    }
                }
            }
            _ => {}
        }
    }
}

/// What each thing now is, by what it was; what two different things now both are is left out
/// (their markup can't be told apart).
fn moves(all: impl Iterator<Item = (u64, u64)>) -> HashMap<u64, u64> {
    let to: HashMap<u64, u64> = all.collect();
    let mut from: HashMap<u64, usize> = HashMap::new();
    for new in to.values() {
        *from.entry(*new).or_default() += 1;
    }
    to.into_iter().filter(|(_, new)| from.get(new) == Some(&1)).collect()
}

fn refile<K: Hash + Eq, V>(m: &mut HashMap<K, V>, to: impl Fn(&K) -> Option<K>) {
    *m = std::mem::take(m).into_iter().filter_map(|(k, v)| Some((to(&k)?, v))).collect();
}

/// Give `now`, which is `read` (as this crate's reader made it) after a trip through another
/// model, the markup kept for `read`, filed by what `now`'s paragraphs and tables are.
pub fn refile_kept(read: &Document, now: &mut Document) {
    let Some(kept) = read.kept.of("odt") else { return };
    let mut k = kept.clone();
    let (mut paras, mut tables) = (Vec::new(), Vec::new());
    pairs(&read.body, &now.body, 0, &mut paras, &mut tables);
    for (id, p) in &read.parts {
        if let Some(q) = now.parts.get(id) {
            // (Only the body's tables are kept whole.)
            pairs(&p.blocks, &q.blocks, 0, &mut paras, &mut Vec::new());
        }
    }
    let prints: Vec<(u64, u64)> = paras.iter().map(|(p, q)| (fingerprint(p), fingerprint(q))).collect();
    let to = moves(prints.iter().copied());
    let revs: HashMap<u64, u64> = paras.iter().map(|(p, q)| (p.rev, q.rev)).collect();
    let para = |fp: &u64| to.get(fp).copied();
    let table = moves(tables.iter().map(|(t, u)| (table_fingerprint(t), table_fingerprint(u))));
    let table = |fp: &u64| table.get(fp).copied();

    let mut indexes = HashMap::new();
    if !k.indexes.is_empty() {
        for (i, b) in read.body.iter().enumerate() {
            let Some((n, run, xml)) = b.as_para().and_then(|p| k.index(p)) else { continue };
            let paras_at = |d: &'_ Document| -> Option<(u64, u64)> {
                let run: Vec<&Paragraph> = d.body.get(i..i.checked_add(*n)?)?.iter().map(|b| b.as_para()).collect::<Option<_>>()?;
                Some((fingerprint(run.first()?), run_fingerprint(run.into_iter())))
            };
            if paras_at(read).is_some_and(|(_, r)| r == *run)
                && let Some((first, run)) = paras_at(now)
            {
                indexes.entry(first).or_insert((*n, run, xml.clone()));
            }
        }
    }
    k.indexes = indexes;
    refile(&mut k.paras, para);
    refile(&mut k.wraps, para);
    refile(&mut k.groups, para);
    refile(&mut k.twin_wraps, |(fp, rev)| Some((para(fp)?, *revs.get(rev)?)));
    refile(&mut k.tables, table);
    refile(&mut k.table_wraps, table);
    k.story_fps = k.story_fps.iter().filter(|(id, fp)| story_fingerprint(read, **id) == **fp).map(|(id, _)| (*id, story_fingerprint(now, *id))).collect();
    k.comment_fps =
        k.comment_fps.iter().filter(|(id, fp)| comments_fingerprint(read, **id).0 == **fp).map(|(id, _)| (*id, comments_fingerprint(now, *id).0)).collect();
    k.pages_fp = k.pages_fp.filter(|fp| *fp == pages_fingerprint(read)).map(|_| pages_fingerprint(now));
    k.style_prints = super::package::style_prints(now);
    now.kept = Kept::new(k);
}
