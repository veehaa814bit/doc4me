//! Blocks, paragraphs, runs, objects and tables → WordprocessingML.

use doc4me_doc::effects::ShapeEffects;
use doc4me_doc::form::{FormField, FormKind};
use doc4me_doc::para::{Anchor, Float, NoteKind, ShapeKind, Wrap};
use std::sync::Arc;

use doc4me_doc::props::{CharProps, LinkHistory, LinkInfo, PropChange, Rgb};
use doc4me_doc::section::{LineNumberRestart, NoteProps, SectionProps, SectionStart};
use doc4me_doc::table::Table;
use doc4me_doc::{Block, Blocks, Document, InlineObject, Paragraph, RevisionKind, StoryRef};

use super::props::{ChangeAttrs, MarkAttrs, borders, open_change, ppr_inner, rpr, rpr_inner, tblpr, tblpr_ex, tcpr, trpr};
use super::{PartRels, Writer};
use crate::package::rt;
use crate::units::{emu, n, twips};
use crate::xml::W;

const MAX_DEPTH: usize = 24;

fn is_thai(c: char) -> bool {
    ('\u{0E00}'..='\u{0E7F}').contains(&c)
}

/// Marks `flags` for the characters `of` picks and for the white space between two of them.
fn script_runs(chars: &[(usize, char)], of: impl Fn(char) -> bool) -> Vec<bool> {
    let mut flags: Vec<bool> = chars.iter().map(|&(_, c)| of(c)).collect();
    let mut last: Option<usize> = None;
    let mut blank_only = true;
    for i in 0..chars.len() {
        if flags.get(i) == Some(&true) {
            if let Some(gap) = last.filter(|_| blank_only).and_then(|l| flags.get_mut(l + 1..i)) {
                gap.fill(true);
            }
            last = Some(i);
            blank_only = true;
        } else if !chars.get(i).is_some_and(|(_, c)| c.is_whitespace()) {
            blank_only = false;
        }
    }
    flags
}

/// Give `doc`'s runs the complex-script and right-to-left marks saving gives them (Thai, Arabic
/// and Hebrew text in a document made here has none), so it can be compared with a saved one.
pub fn spell_out_scripts(doc: &mut Document) {
    doc.make_complex_script_explicit();
    if doc.complex_script_from_file {
        return;
    }
    if super::infers_thai(doc) {
        Arc::make_mut(&mut doc.styles).default_chr.lang_bidi = Some("th-TH".into());
    }
    let styles = doc.styles.clone();
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(doc.parts.keys().copied().map(StoryRef::Part)).collect();
    for story in stories {
        for path in doc.para_paths(story) {
            let Some(p) = doc.para(story, &path) else { continue };
            if !p.text.chars().any(is_thai) && !doc4me_doc::bidi::has_rtl(&p.text) {
                continue;
            }
            let rtl_para = styles.resolve_para(&p.props).bidi;
            let para_lang = super::bidi::para_inherits_lang_bidi(&styles, p.props.style.as_deref());
            let inherits = |c: &CharProps| para_lang || super::bidi::char_style_has_lang_bidi(&styles, c);
            let mut runs: Vec<doc4me_doc::Run> = Vec::new();
            for (range, props) in super::bidi::direction_spans(&p.text, rtl_para, p.run_ranges(), inherits) {
                let chars: Vec<(usize, char)> = p.text.get(range).unwrap_or_default().char_indices().collect();
                let may = props.cs.is_none() && props.rtl.is_none();
                let mut last = None;
                for ((_, c), thai) in chars.iter().zip(script_runs(&chars, is_thai)) {
                    let mark = thai && may;
                    match runs.last_mut().filter(|_| last == Some(mark)) {
                        Some(run) => run.len = run.len.saturating_add(c.len_utf8()),
                        None => {
                            let mut props = props.clone().into_owned();
                            if mark {
                                props.cs = Some(true);
                            }
                            runs.push(doc4me_doc::Run { len: c.len_utf8(), props });
                        }
                    }
                    last = Some(mark);
                }
            }
            if let Ok(p) = doc.para_mut(story, &path) {
                p.runs = runs;
                p.normalize();
                p.touch();
            }
        }
    }
}

enum Piece<'a> {
    Text(String),
    Tab,
    Br(Option<&'static str>),
    NbHyphen,
    SoftHyphen,
    /// An object and its byte offset in the paragraph.
    Obj(&'a InlineObject, usize),
}

impl Writer<'_> {
    /// Write a block list. `top` = body level (sections allowed).
    pub fn blocks(&mut self, w: &mut W, bl: &Blocks, rels: &mut PartRels, top: bool, depth: usize) {
        if depth > MAX_DEPTH {
            w.raw("<w:p/>");
            return;
        }
        let plan = super::sdt::plan(bl);
        // A TOC inside a content control already has one (read from a file).
        let toc = if top { toc_span(bl).filter(|(start, _)| !plan.covers(*start)) } else { None };
        // Whether the heading's TOC field was written and still needs its end.
        let mut toc_field_open = false;
        for (i, b) in bl.iter().enumerate() {
            for c in plan.opens.get(i).into_iter().flatten() {
                super::sdt::open(w, c);
            }
            if let Some((start, end)) = toc {
                if i == start {
                    w.raw(TOC_SDT_OPEN);
                    self.toc_hold_end = true;
                }
                self.toc_begin_here = toc_field_open && i == start + 1;
                self.toc_end_here = toc_field_open && i == end;
            }
            match &**b {
                Block::Para(p) => {
                    self.inline_controls = plan.inline_in(i);
                    self.para(w, p, rels, top, depth);
                }
                Block::Table(t) => self.table(w, t, rels, depth),
            }
            if let Some((start, end)) = toc {
                if i == start {
                    // `field` holds the heading's TOC field back for the first entry.
                    self.toc_hold_end = false;
                    toc_field_open = self.toc_field.is_some();
                }
                if i == end {
                    w.raw("</w:sdtContent></w:sdt>");
                }
            }
            for _ in 0..plan.closes.get(i).copied().unwrap_or(0) {
                super::sdt::close(w);
            }
        }
        if depth == 0 {
            self.move_ranges(w, &[]);
        }
        if bl.last().is_none_or(|b| matches!(**b, Block::Table(_))) {
            w.raw("<w:p/>");
        }
    }

    /// The moves (revision, destination?) in `props`.
    fn moves_of(&self, props: &CharProps) -> Vec<(u32, bool)> {
        [(props.del, false), (props.ins, true)]
            .into_iter()
            .filter_map(|(r, to)| r.filter(|r| self.doc.move_name(Some(*r)).is_some()).map(|r| (r, to)))
            .collect()
    }

    /// Bring the open move ranges to `want` (ECMA-376 §17.13.5.22–27): end the ranges of moves
    /// that stop here, start those that begin. A range is written around each stretch of a
    /// move's text (and paragraph marks), with the move's name, author and date.
    fn move_ranges(&mut self, w: &mut W, want: &[(u32, bool)]) {
        let mut k = 0;
        while k < self.open_moves.len() {
            match self.open_moves.get(k) {
                Some((rev, id, to)) if !want.contains(&(*rev, *to)) => {
                    w.empty(if *to { "w:moveToRangeEnd" } else { "w:moveFromRangeEnd" }, &[("w:id", id)]);
                    self.open_moves.remove(k);
                }
                _ => k += 1,
            }
        }
        for &(rev, to) in want {
            if self.open_moves.iter().any(|(r, _, t)| *r == rev && *t == to) {
                continue;
            }
            let name = self.doc.move_name(Some(rev)).unwrap_or("").to_string();
            let (id, author, date) = self.rev_attrs(rev);
            let tag = if to { "w:moveToRangeStart" } else { "w:moveFromRangeStart" };
            if date.is_empty() {
                w.empty(tag, &[("w:id", &id), ("w:name", &name), ("w:author", &author)]);
            } else {
                w.empty(tag, &[("w:id", &id), ("w:name", &name), ("w:author", &author), ("w:date", &date)]);
            }
            self.open_moves.push((rev, id, to));
        }
    }

    fn para(&mut self, w: &mut W, p: &Paragraph, rels: &mut PartRels, top: bool, depth: usize) {
        // Which content control markers are written inline (set by `blocks`).
        let inline = std::mem::take(&mut self.inline_controls);
        // A drop cap is a separate framed paragraph holding the first letter with its marks.
        if let Some(lines) = p.props.drop_cap.filter(|l| *l > 0)
            && !p.text.starts_with([doc4me_doc::para::OBJ, '\t', '\n', '\u{c}', '\u{e}'])
            && let first = doc4me_doc::cluster::drop_cap_len(&p.text)
            && (1..p.text.len()).contains(&first)
        {
            let mut head = p.clone();
            let tail = head.split_off(first).ok();
            if let Some(mut tail) = tail {
                head.props.drop_cap = Some(lines);
                head.section = None;
                self.para_inner(w, &head, rels, false, depth, true);
                (tail.props.drop_cap, tail.props.drop_cap_margin, tail.props.drop_cap_distance) = (None, None, None);
                tail.section = p.section.clone();
                self.inline_controls = inline.iter().filter_map(|o| o.checked_sub(first)).collect();
                self.para_inner(w, &tail, rels, top, depth, false);
                return;
            }
        }
        self.inline_controls = inline;
        self.para_inner(w, p, rels, top, depth, false);
    }

    fn para_inner(&mut self, w: &mut W, p: &Paragraph, rels: &mut PartRels, top: bool, depth: usize, framed: bool) {
        let para_id = self.take_para_id(p);
        match &para_id {
            Some(id) => w.open("w:p", &[("w14:paraId", id), ("w14:textId", "77777777")]),
            None => w.open("w:p", &[]),
        }
        let mut pp = p.props.clone();
        if !framed {
            pp.drop_cap = None;
        }
        let section = if top { p.section.as_deref() } else { None };
        // A tracked paragraph mark: `w:ins` / `w:del` first in the mark's `w:rPr` (CT_ParaRPr).
        let mark_revs: Vec<(u32, &str)> = [(p.mark.ins, "w:ins"), (p.mark.del, "w:del")]
            .into_iter()
            .filter_map(|(idx, tag)| idx.filter(|i| self.rev_kind(Some(*i)).is_some_and(|k| k != RevisionKind::Format)).map(|i| (i, tag)))
            .map(|(i, tag)| (i, self.rev_tag(i, tag)))
            .collect();
        let has_mark = super::props::has_rpr(&p.mark) || !mark_revs.is_empty() || p.mark.fmt_change.is_some();
        if !pp.is_empty() || has_mark || section.is_some() {
            w.open("w:pPr", &[]);
            let num_change = pp.num_change.as_ref().map(|c| {
                let mut a = self.change_attrs(c.rev);
                a.push(("w:original", c.original.clone()));
                a
            });
            ppr_inner(w, &pp, framed, num_change.as_ref());
            if has_mark {
                w.open("w:rPr", &[]);
                for (idx, tag) in mark_revs {
                    let a = self.change_attrs(idx);
                    let a: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
                    w.empty(tag, &a);
                }
                rpr_inner(w, &p.mark);
                if let Some(ch) = p.mark.fmt_change.as_deref() {
                    self.rpr_change(w, ch);
                }
                w.close("w:rPr");
            }
            if let Some(s) = section {
                self.sectpr(w, s, rels);
            }
            // The paragraph properties before a tracked change come last (§17.13.5.29).
            if let Some(ch) = &pp.fmt_change {
                let a = self.change_attrs(ch.rev);
                open_change(w, "w:pPrChange", &a);
                w.open("w:pPr", &[]);
                ppr_inner(w, &ch.old, false, None);
                w.close("w:pPr");
                w.close("w:pPrChange");
            }
            w.close("w:pPr");
        }
        // A note's first paragraph starts with its reference mark. When the paragraph holds the
        // note's reference to itself (notes read from a file, or made by references.footnote),
        // the mark is written there instead, with that reference's formatting.
        if !self.holds_own_ref(p)
            && let Some(mark) = self.pending_mark.take()
        {
            w.raw("<w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr>");
            w.empty(mark, &[]);
            w.raw("</w:r>");
        }
        if let Some(run) = self.pending_watermark.take() {
            w.raw(&run);
        }
        // Taken before the content so a nested story (a text box in an entry) can't claim them.
        if std::mem::take(&mut self.toc_begin_here)
            && let Some((instr, marks, props)) = self.toc_field.take()
        {
            self.rev_open(w, &props);
            self.field_start(w, &instr, marks, None, &props);
            self.rev_close(w, &props);
        }
        let toc_end = std::mem::take(&mut self.toc_end_here);
        self.para_content(w, p, rels, depth);
        if toc_end {
            w.raw(r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#);
        }
        // Move ranges stay open across a moved paragraph mark; others end with the paragraph.
        let mark_moves = self.moves_of(&p.mark);
        self.move_ranges(w, &mark_moves);
        w.close("w:p");
    }

    fn para_content(&mut self, w: &mut W, p: &Paragraph, rels: &mut PartRels, depth: usize) {
        // Taken first: a text box in this paragraph writes paragraphs of its own.
        let inline = std::mem::take(&mut self.inline_controls);
        // Split into pieces with their props.
        let mut pieces: Vec<(Piece, &CharProps, bool)> = Vec::new();
        let mut k = 0usize;
        // Runs of mixed direction are split so Word orders them as Doc4Me does. A file read with
        // right-to-left text it doesn't mark keeps its own choice.
        let styles = &self.doc.styles;
        let spans = if self.doc.unmarked_rtl_from_file {
            p.run_ranges().map(|(r, c)| (r, std::borrow::Cow::Borrowed(c))).collect()
        } else {
            let rtl_para = styles.resolve_para(&p.props).bidi;
            let para_lang = super::bidi::para_inherits_lang_bidi(styles, p.props.style.as_deref());
            super::bidi::direction_spans(&p.text, rtl_para, p.run_ranges(), |c| para_lang || super::bidi::char_style_has_lang_bidi(styles, c))
        };
        for (range, props) in &spans {
            let (range, props): (_, &CharProps) = (range.clone(), props);
            let base = range.start;
            let Some(text) = p.text.get(range) else { continue };
            let mut buf = String::new();
            let mut buf_cs = false;
            let chars: Vec<(usize, char)> = text.char_indices().collect();
            let thai = script_runs(&chars, is_thai);
            for (char_i, &(ci, c)) in chars.iter().enumerate() {
                let special = match c {
                    '\t' => Some(Piece::Tab),
                    '\n' => Some(Piece::Br(None)),
                    '\u{000C}' => Some(Piece::Br(Some("page"))),
                    '\u{000E}' => Some(Piece::Br(Some("column"))),
                    '\u{2011}' => Some(Piece::NbHyphen),
                    '\u{00AD}' => Some(Piece::SoftHyphen),
                    doc4me_doc::para::OBJ => {
                        let o = p.objects.get(k);
                        k += 1;
                        Some(match o {
                            Some(o) => Piece::Obj(o, base + ci),
                            None => Piece::Text(String::new()),
                        })
                    }
                    _ => None,
                };
                match special {
                    Some(sp) => {
                        if !buf.is_empty() {
                            pieces.push((Piece::Text(std::mem::take(&mut buf)), props, buf_cs));
                        }
                        buf_cs = false;
                        pieces.push((sp, props, false));
                    }
                    None => {
                        // Word needs Thai runs marked with its complex-script properties to
                        // break lines within words. In new documents mark Thai explicitly; files
                        // we read keep their own choice of run properties. Attach a space to the
                        // complex run only when it sits between Thai characters.
                        let complex =
                            !self.doc.complex_script_from_file && props.cs.is_none() && props.rtl.is_none() && thai.get(char_i) == Some(&true);
                        if !buf.is_empty() && complex != buf_cs {
                            pieces.push((Piece::Text(std::mem::take(&mut buf)), props, buf_cs));
                        }
                        buf_cs = complex;
                        buf.push(c);
                    }
                }
            }
            if !buf.is_empty() {
                pieces.push((Piece::Text(buf), props, buf_cs));
            }
        }

        let mut open_link: Option<(String, Option<Arc<LinkInfo>>)> = None;
        let mut i = 0;
        while i < pieces.len() {
            let Some((piece, original_props, complex_script)) = pieces.get(i) else { break };
            let mut props = (*original_props).clone();
            if *complex_script {
                props.cs.get_or_insert(true);
            }
            // Content control boundaries: written inline when the plan says so (else they are
            // written around the paragraph, or were left without a partner). A hyperlink never
            // crosses one.
            if let Piece::Obj(o @ (InlineObject::ControlStart { .. } | InlineObject::ControlEnd), off) = piece {
                if inline.binary_search(off).is_ok() {
                    if open_link.take().is_some() {
                        w.close("w:hyperlink");
                    }
                    match o {
                        InlineObject::ControlStart { control } => super::sdt::open(w, control),
                        _ => super::sdt::close(w),
                    }
                }
                i += 1;
                continue;
            }
            // Hyperlink grouping.
            let link = props.link.as_ref().filter(|l| !l.is_empty()).map(|l| (l.clone(), props.link_info.clone()));
            if link != open_link {
                if open_link.is_some() {
                    w.close("w:hyperlink");
                }
                if let Some((target, info)) = &link {
                    let id;
                    let mut attrs = vec![match target.strip_prefix('#') {
                        Some(anchor) => ("w:anchor", anchor),
                        None => {
                            id = rels.add(rt::HYPERLINK, target, true);
                            ("r:id", id.as_str())
                        }
                    }];
                    match info.as_ref().and_then(|i| i.history) {
                        None => attrs.push(("w:history", "1")),
                        Some(LinkHistory::Off) => attrs.push(("w:history", "0")),
                        Some(LinkHistory::Omitted) => {}
                    }
                    if let Some(tip) = info.as_ref().and_then(|i| i.tooltip.as_deref()).and_then(crate::bounded_link_text) {
                        attrs.push(("w:tooltip", tip));
                    }
                    if let Some(location) = info.as_ref().and_then(|i| i.location.as_deref()).and_then(crate::bounded_link_text) {
                        attrs.push(("w:docLocation", location));
                    }
                    w.open("w:hyperlink", &attrs);
                }
                open_link = link;
            }
            match piece {
                Piece::Obj(o, _) => {
                    self.object(w, o, &props, rels, depth);
                    i += 1;
                }
                _ => {
                    // Gather simple pieces sharing these props into one run.
                    let mut j = i;
                    while let Some((pc, pr, cs)) = pieces.get(j) {
                        if matches!(pc, Piece::Obj(..)) || *cs != *complex_script || !(std::ptr::eq(*pr, *original_props) || *pr == *original_props) {
                            break;
                        }
                        j += 1;
                    }
                    let del = self.is_del(&props);
                    let moves = self.moves_of(&props);
                    self.move_ranges(w, &moves);
                    self.rev_open(w, &props);
                    w.open("w:r", &[]);
                    self.rpr(w, &props);
                    for (pc, _, _) in pieces.get(i..j).unwrap_or(&[]) {
                        match pc {
                            // A symbol keeps its own font; a character `w:sym`'s four digits can't hold is text.
                            Piece::Text(t) if props.sym_font.is_some() => {
                                let font = props.sym_font.as_deref().unwrap_or_default();
                                for ch in t.chars() {
                                    if (0x20..=0xFFFF).contains(&u32::from(ch)) {
                                        w.empty("w:sym", &[("w:font", font), ("w:char", &format!("{:04X}", u32::from(ch)))]);
                                    } else {
                                        w.leaf(if del { "w:delText" } else { "w:t" }, &[("xml:space", "preserve")], ch.encode_utf8(&mut [0; 4]));
                                    }
                                }
                            }
                            Piece::Text(t) if !t.is_empty() => w.leaf(if del { "w:delText" } else { "w:t" }, &[("xml:space", "preserve")], t),
                            Piece::Tab => w.empty("w:tab", &[]),
                            Piece::Br(None) => match props.break_clear {
                                Some(c) => w.empty("w:br", &[("w:clear", c.ooxml())]),
                                None => w.empty("w:br", &[]),
                            },
                            Piece::Br(Some(t)) => w.empty("w:br", &[("w:type", t)]),
                            Piece::NbHyphen => w.empty("w:noBreakHyphen", &[]),
                            Piece::SoftHyphen => w.empty("w:softHyphen", &[]),
                            _ => {}
                        }
                    }
                    w.close("w:r");
                    self.rev_close(w, &props);
                    i = j.max(i + 1);
                }
            }
        }
        if open_link.is_some() {
            w.close("w:hyperlink");
        }
    }

    fn rev_kind(&self, idx: Option<u32>) -> Option<RevisionKind> {
        idx.and_then(|i| self.doc.revisions.get(i as usize)).map(|r| r.kind)
    }

    /// Deleted text goes in `w:delText`; text moved away stays in `w:t` (§17.13.5.22).
    fn is_del(&self, props: &CharProps) -> bool {
        props.del.is_some() && self.rev_kind(props.del) != Some(RevisionKind::Format) && self.doc.move_name(props.del).is_none()
    }

    /// `w:ins` / `w:del`, or `w:moveTo` / `w:moveFrom` when revision `idx` is one end of a move.
    fn rev_tag(&self, idx: u32, tag: &'static str) -> &'static str {
        match (self.doc.move_name(Some(idx)).is_some(), tag) {
            (true, "w:ins") => "w:moveTo",
            (true, "w:del") => "w:moveFrom",
            _ => tag,
        }
    }

    fn rev_attrs(&mut self, idx: u32) -> (String, String, String) {
        self.next_rev_id += 1;
        let r = self.doc.revisions.get(idx as usize);
        let author = super::annotation_author(self.doc, r.map_or("", |r| r.author.as_str())).to_string();
        let date = if self.doc.settings.remove_date_time { String::new() } else { r.map(|r| r.date.clone()).unwrap_or_default() };
        (self.next_rev_id.to_string(), author, date)
    }

    /// The attributes of a row's or cell's tracked insertion and deletion.
    fn mark_attrs(&mut self, ins: Option<u32>, del: Option<u32>) -> MarkAttrs {
        MarkAttrs { ins: ins.map(|r| self.change_attrs(r)), del: del.map(|r| self.change_attrs(r)) }
    }

    /// `w:id`, `w:author`, `w:date` and `w16du:dateUtc` of a tracked change by revision `idx`.
    pub(super) fn change_attrs(&mut self, idx: u32) -> ChangeAttrs {
        let (id, author, date) = self.rev_attrs(idx);
        let mut a = vec![("w:id", id), ("w:author", author)];
        if !date.is_empty() {
            a.push(("w:date", date));
        }
        // The UTC time, which Word 365 keeps beside `w:date` (the author's local time).
        if !self.doc.settings.remove_date_time
            && let Some(utc) = self.doc.revisions.get(idx as usize).map(|r| r.date_utc.clone()).filter(|u| !u.is_empty())
        {
            a.push(("w16du:dateUtc", utc));
        }
        a
    }

    /// A run's `w:rPr`, with its tracked formatting change last (§17.13.5.31).
    fn rpr(&mut self, w: &mut W, c: &CharProps) {
        let Some(ch) = c.fmt_change.as_deref() else { return rpr(w, c) };
        w.open("w:rPr", &[]);
        rpr_inner(w, c);
        self.rpr_change(w, ch);
        w.close("w:rPr");
    }

    fn rpr_change(&mut self, w: &mut W, ch: &PropChange<CharProps>) {
        let a = self.change_attrs(ch.rev);
        open_change(w, "w:rPrChange", &a);
        w.open("w:rPr", &[]);
        rpr_inner(w, &ch.old);
        w.close("w:rPr");
        w.close("w:rPrChange");
    }

    fn rev_open(&mut self, w: &mut W, props: &CharProps) {
        for (idx, tag) in [(props.ins, "w:ins"), (props.del, "w:del")] {
            let Some(idx) = idx else { continue };
            if self.rev_kind(Some(idx)) == Some(RevisionKind::Format) {
                continue;
            }
            let tag = self.rev_tag(idx, tag);
            let a = self.change_attrs(idx);
            let a: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
            w.open(tag, &a);
        }
    }

    fn rev_close(&mut self, w: &mut W, props: &CharProps) {
        for (idx, tag) in [(props.del, "w:del"), (props.ins, "w:ins")] {
            if let Some(i) = idx
                && self.rev_kind(idx) != Some(RevisionKind::Format)
            {
                w.close(self.rev_tag(i, tag));
            }
        }
    }

    fn object(&mut self, w: &mut W, o: &InlineObject, props: &CharProps, rels: &mut PartRels, depth: usize) {
        // Word keeps a picture's or shape's web or file address on the drawing itself; a link to a
        // place in the document is only the `w:hyperlink` around the run.
        self.drawing_link = match o {
            InlineObject::Image { ole: None, .. } | InlineObject::Shape { .. } | InlineObject::Group { .. } | InlineObject::Graphic { .. } => {
                props.link.as_deref().filter(|l| !l.is_empty() && !l.starts_with('#')).map(|l| rels.add(rt::HYPERLINK, l, true))
            }
            _ => None,
        };
        match o {
            // Written by `para_content` (inline) or `blocks` (around paragraphs).
            InlineObject::ControlStart { .. } | InlineObject::ControlEnd => {}
            InlineObject::BookmarkStart { name } => {
                let id = self.bookmark_id(name);
                w.empty("w:bookmarkStart", &[("w:id", &id), ("w:name", name)]);
            }
            InlineObject::BookmarkEnd { name } => {
                let id = self.bookmark_id(name);
                w.empty("w:bookmarkEnd", &[("w:id", &id)]);
            }
            InlineObject::PermStart { id, group, editor } => {
                let id = id.to_string();
                let mut a = vec![("w:id", id.as_str())];
                if !group.is_empty() {
                    a.push(("w:edGrp", group.as_str()));
                }
                if !editor.is_empty() {
                    a.push(("w:ed", editor.as_str()));
                }
                w.empty("w:permStart", &a);
            }
            InlineObject::PermEnd { id } => w.empty("w:permEnd", &[("w:id", &id.to_string())]),
            InlineObject::CommentStart { id } => {
                if self.doc.comments.contains_key(id) {
                    w.empty("w:commentRangeStart", &[("w:id", &id.to_string())]);
                }
            }
            InlineObject::CommentEnd { id } => {
                if self.doc.comments.contains_key(id) {
                    let s = id.to_string();
                    w.empty("w:commentRangeEnd", &[("w:id", &s)]);
                    w.open("w:r", &[]);
                    w.open("w:rPr", &[]);
                    let style = self
                        .doc
                        .styles
                        .styles
                        .iter()
                        .find(|style| {
                            style.kind == doc4me_doc::styles::StyleKind::Character && style.name.eq_ignore_ascii_case("annotation reference")
                        })
                        .map(|style| style.id.as_str());
                    match style {
                        Some(style) => w.val("w:rStyle", style),
                        // No such style in the file: its size (8 pt) is written on the mark itself.
                        None => w.val("w:sz", "16"),
                    }
                    w.close("w:rPr");
                    w.empty("w:commentReference", &[("w:id", &s)]);
                    w.close("w:r");
                }
            }
            InlineObject::Equation { linear, display, math } => {
                // Automatic equation numbers become text: Word numbers nothing by itself.
                self.rev_open(w, props);
                let color = props.color.and_then(|c| if let doc4me_doc::props::TextColor::Rgb(c) = c { Some(c) } else { None });
                match super::math::resolve_numbers(math, *display, &mut self.eq_number) {
                    Some(m) => super::math::write_equation(w, linear, *display, &m, color),
                    None => super::math::write_equation(w, linear, *display, math, color),
                }
                self.rev_close(w, props);
            }
            InlineObject::Field { instr, result, locked, dirty, form, .. } => self.field(w, instr, result, (*locked, *dirty), form.as_deref(), props),
            InlineObject::FieldStart { instr, locked, dirty } => {
                self.rev_open(w, props);
                self.field_start(w, instr, (*locked, *dirty), None, props);
                self.rev_close(w, props);
            }
            InlineObject::FieldEnd => {
                self.rev_open(w, props);
                field_run(w, props, &|w| w.empty("w:fldChar", &[("w:fldCharType", "end")]));
                self.rev_close(w, props);
            }
            InlineObject::NoteRef { kind, id, custom } => {
                let foot = *kind == NoteKind::Footnote;
                if self.current_note == Some((foot, *id)) {
                    // The note's own number is the w:footnoteRef / w:endnoteRef mark, written once
                    // per note: here for its first reference to itself, never as a reference.
                    if let Some(mark) = self.pending_mark.take() {
                        let mut p = props.clone();
                        if p.style.is_none() && p.vert_align.is_none() {
                            p.vert_align = Some(doc4me_doc::props::VertAlign::Superscript);
                        }
                        self.rev_open(w, props);
                        w.open("w:r", &[]);
                        self.rpr(w, &p);
                        // A custom mark is plain text; the placeholder would turn it into a number.
                        if custom.is_empty() {
                            w.empty(mark, &[]);
                        } else {
                            w.leaf("w:t", &[("xml:space", "preserve")], custom);
                        }
                        w.close("w:r");
                        self.rev_close(w, props);
                    }
                    return;
                }
                let nid = self.note_id(*id, foot);
                let mut p = props.clone();
                if p.style.is_none() && p.vert_align.is_none() {
                    p.vert_align = Some(doc4me_doc::props::VertAlign::Superscript);
                }
                self.rev_open(w, props);
                w.open("w:r", &[]);
                self.rpr(w, &p);
                let tag = if foot { "w:footnoteReference" } else { "w:endnoteReference" };
                if custom.is_empty() {
                    w.empty(tag, &[("w:id", &nid)]);
                } else {
                    w.empty(tag, &[("w:customMarkFollows", "1"), ("w:id", &nid)]);
                    w.leaf("w:t", &[("xml:space", "preserve")], custom);
                }
                w.close("w:r");
                self.rev_close(w, props);
            }
            // A chart or diagram read from a file: its frame from the object's size and position,
            // the graphic inside as read. Ones made some other way have nothing to write, except
            // charts and SmartArt with a model (made or edited in Doc4Me): their parts are
            // written from it.
            InlineObject::Graphic { w: gw, h: gh, alt, float, graphic } => {
                self.write_graphic(w, graphic, (*gw, *gh), alt, float, props, rels);
            }
            InlineObject::Image { media, w: iw, h: ih, alt, float, ole, .. } => {
                // An OLE object read from a file: the object itself, at its current size.
                if let Some(src) = ole.as_deref().filter(|o| !o.is_odf_object())
                    && let Some(obj) = self.embedded_xml(src, rels, Some((*iw, *ih, float, alt.as_str())))
                {
                    self.rev_open(w, props);
                    w.open("w:r", &[]);
                    self.rpr(w, props);
                    w.raw(&obj);
                    w.close("w:r");
                    self.rev_close(w, props);
                    return;
                }
                let Some(file) = self.media_files.get(media).cloned() else { return };
                self.rev_open(w, props);
                w.open("w:r", &[]);
                self.rpr(w, props);
                w.open("w:drawing", &[]);
                let docpr = self.next_docpr();
                let name = format!("Picture {docpr}");
                self.drawing_open(w, float, *iw, *ih, &docpr, &name, alt);
                frame_locks(w, float.locked);
                w.open("a:graphic", &[]);
                w.open("a:graphicData", &[("uri", "http://schemas.openxmlformats.org/drawingml/2006/picture")]);
                self.pic(w, o, &file, (0.0, 0.0), rels);
                w.close("a:graphicData");
                w.close("a:graphic");
                drawing_close(w, float);
                w.close("w:drawing");
                w.close("w:r");
                self.rev_close(w, props);
            }
            InlineObject::Shape { extra, float, .. } if extra.hr.is_some() && float.wrap == Wrap::Inline && !float.hidden => {
                self.write_hr(w, o, props)
            }
            InlineObject::Shape { kind, w: sw, h: sh, float, effects, freeform, extra, story, .. } => {
                self.rev_open(w, props);
                w.open("w:r", &[]);
                self.rpr(w, props);
                // A Word 2010 shape (`wps`) with a VML form goes in `mc:AlternateContent`: a reader
                // that doesn't know `wps` takes the VML fallback instead of refusing the file. A
                // shape without one stays bare, and so does every box of a linked chain: VML has
                // no chain here, so an unlinked fallback would lose the text that overflows.
                let linked = story.is_some_and(|id| self.txbx_links.contains_key(&id));
                let fallback = freeform.is_none() && vml_tag(*kind).is_some() && !linked;
                if fallback {
                    w.open("mc:AlternateContent", &[]);
                    w.open("mc:Choice", &[("Requires", "wps")]);
                }
                w.open("w:drawing", &[]);
                let docpr = self.shape_docpr(extra.id);
                // Ink is told apart by its name (and its pen), which reading looks for.
                let name = shape_name(*kind, freeform.as_deref(), &docpr);
                // The effect extent leaves room for the shadow and glow.
                let mut float = float.clone();
                for (e, fx) in float.effect.iter_mut().zip(effects.extent()) {
                    *e = doc4me_geom::finite(*e).max(fx);
                }
                // Tight and Through wrapping need a polygon: the shape's outline unless it has one.
                if matches!(float.wrap, Wrap::Tight | Wrap::Through) && float.wrap_polygon.is_none() {
                    float.wrap_polygon = doc4me_doc::wrap::shape_outline(*kind, *sw, *sh)
                        .and_then(|pts| doc4me_doc::wrap::WrapPolygon::from_unit(false, &pts))
                        .map(std::sync::Arc::new);
                }
                let float = &float;
                self.drawing_open(w, float, *sw, *sh, &docpr, &name, o.alt_text());
                frame_locks(w, float.locked);
                w.open("a:graphic", &[]);
                w.open("a:graphicData", &[("uri", "http://schemas.microsoft.com/office/word/2010/wordprocessingShape")]);
                let content = self.wsp(w, o, None, (0.0, 0.0), rels, depth);
                w.close("a:graphicData");
                w.close("a:graphic");
                drawing_close(w, float);
                w.close("w:drawing");
                if fallback {
                    w.close("mc:Choice");
                    // The same text again: the fallback is a copy of the choice, not more of the story.
                    let content = content.and_then(|r| w.s.get(r)).map(str::to_owned);
                    w.open("mc:Fallback", &[]);
                    self.vml_shape(w, o, float, float.z_order, content.as_deref());
                    w.close("mc:Fallback");
                    w.close("mc:AlternateContent");
                }
                w.close("w:r");
                self.rev_close(w, props);
            }
            InlineObject::Group { w: gw, h: gh, float, ch_w, ch_h, children, canvas } => {
                self.rev_open(w, props);
                w.open("w:r", &[]);
                self.rpr(w, props);
                w.open("w:drawing", &[]);
                let docpr = self.next_docpr();
                let name = format!("{} {docpr}", if canvas.is_some() { "Canvas" } else { "Group" });
                self.drawing_open(w, float, *gw, *gh, &docpr, &name, o.alt_text());
                frame_locks(w, float.locked);
                w.open("a:graphic", &[]);
                let outer = match canvas {
                    Some(c) => {
                        // A Drawing Canvas: its background (`wpc:bg`) and outline (`wpc:whole`), then
                        // its members, at offsets in the canvas's own (unscaled) space.
                        w.open("a:graphicData", &[("uri", "http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas")]);
                        w.open("wpc:wpc", &[]);
                        w.open("wpc:bg", &[]);
                        solid_fill(w, c.fill);
                        w.close("wpc:bg");
                        w.open("wpc:whole", &[]);
                        match c.stroke {
                            Some(_) => w.open("a:ln", &[("w", &emu(c.stroke_width.clamp(0.0, 100.0)))]),
                            None => w.open("a:ln", &[]),
                        }
                        solid_fill(w, c.stroke);
                        w.close("a:ln");
                        w.close("wpc:whole");
                        "wpc:wpc"
                    }
                    None => {
                        w.open("a:graphicData", &[("uri", "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup")]);
                        // ECMA-376 §20.1.7.6 (`a:xfrm` of a group): the members' space `a:chOff`/`a:chExt`
                        // maps onto the group's `a:off`/`a:ext`.
                        w.open("wpg:wgp", &[]);
                        w.empty("wpg:cNvGrpSpPr", &[]);
                        w.open("wpg:grpSpPr", &[]);
                        w.open("a:xfrm", &spin_attrs(float.spin()).iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>());
                        w.empty("a:off", &[("x", "0"), ("y", "0")]);
                        w.empty("a:ext", &[("cx", &emu(gw.max(0.0))), ("cy", &emu(gh.max(0.0)))]);
                        w.empty("a:chOff", &[("x", "0"), ("y", "0")]);
                        w.empty("a:chExt", &[("cx", &emu(ch_w.max(0.0))), ("cy", &emu(ch_h.max(0.0)))]);
                        w.close("a:xfrm");
                        w.close("wpg:grpSpPr");
                        "wpg:wgp"
                    }
                };
                for c in children.iter().take(doc4me_doc::para::MAX_GROUP_CHILDREN) {
                    let at = (c.x, c.y);
                    match &c.obj {
                        InlineObject::Image { media, .. } => {
                            if let Some(file) = self.media_files.get(media).cloned() {
                                self.pic(w, &c.obj, &file, at, rels);
                            }
                        }
                        InlineObject::Shape { extra, .. } => {
                            let id = self.shape_docpr(extra.id);
                            let _ = self.wsp(w, &c.obj, Some(&id), at, rels, depth);
                        }
                        // Native ink kept from the file, with its fallback, at the member's place.
                        InlineObject::Graphic { w: iw, h: ih, float, graphic, .. } if graphic.kind == doc4me_doc::graphic::GraphicKind::Ink => {
                            if let Some(src) = graphic.source.as_deref()
                                && let Some(mut root) = self.embedded_tree(src, rels, None)
                            {
                                Self::place_member(&mut root, [c.x, c.y, *iw, *ih], float, 0);
                                w.raw(&root.to_xml());
                            }
                        }
                        _ => {}
                    }
                }
                if canvas.is_some() && float.spin() != doc4me_geom::Spin::default() {
                    // The canvas schema has no transform of its own: keep its turn in our
                    // extension (Word draws it unturned, as it can't turn a canvas).
                    w.open("wpc:extLst", &[]);
                    w.open("a:ext", &[("uri", crate::CANVAS_SPIN_EXT)]);
                    xfrm_spin_only(w, float.spin());
                    w.close("a:ext");
                    w.close("wpc:extLst");
                }
                w.close(outer);
                w.close("a:graphicData");
                w.close("a:graphic");
                drawing_close(w, float);
                w.close("w:drawing");
                w.close("w:r");
                self.rev_close(w, props);
            }
            InlineObject::Ruby { base, ruby, align, size, raise, base_size, lang, props: ruby_props } => {
                // ECMA-376 §17.3.3.25: a run holding w:ruby (properties, ruby text, base text).
                let t = if self.is_del(props) { "w:delText" } else { "w:t" };
                let fin = |v: f32, d: f32| if v.is_finite() { v } else { d };
                let hps = |v: f32, min: f32| n(doc4me_geom::to_half_points(v.clamp(min, 1584.0)));
                let size = fin(*size, 5.0).clamp(1.0, 1584.0);
                let base_size = if base_size.is_finite() && *base_size > 0.0 { *base_size } else { props.size.unwrap_or(10.5) };
                self.rev_open(w, props);
                w.open("w:r", &[]);
                rpr(w, props);
                w.open("w:ruby", &[]);
                w.open("w:rubyPr", &[]);
                w.val("w:rubyAlign", align.ooxml());
                w.val("w:hps", &hps(size, 1.0));
                w.val("w:hpsRaise", &hps(fin(*raise, 0.0), 0.0));
                w.val("w:hpsBaseText", &hps(fin(base_size, 10.5), 1.0));
                w.val("w:lid", if lang.is_empty() { "ja-JP" } else { lang });
                w.close("w:rubyPr");
                let mut rt_props = props.clone().overlaid(ruby_props);
                rt_props.size = Some(size);
                for (tag, p, text) in [("w:rt", &rt_props, ruby), ("w:rubyBase", props, base)] {
                    w.open(tag, &[]);
                    w.open("w:r", &[]);
                    rpr(w, p);
                    w.leaf(t, &[("xml:space", "preserve")], text);
                    w.close("w:r");
                    w.close(tag);
                }
                w.close("w:ruby");
                w.close("w:r");
                self.rev_close(w, props);
            }
            InlineObject::PositionalTab { align, relative_to, leader } => {
                self.rev_open(w, props);
                w.open("w:r", &[]);
                self.rpr(w, props);
                w.empty(
                    "w:ptab",
                    &[("w:relativeTo", relative_to.ooxml()), ("w:alignment", align.ooxml()), ("w:leader", super::props::tab_leader(*leader))],
                );
                w.close("w:r");
                self.rev_close(w, props);
            }
            InlineObject::Opaque { format, xml, text } => {
                if format == "docx" && crate::xml::parse(xml.as_bytes()).is_ok() {
                    w.raw(xml);
                } else if !text.is_empty() {
                    self.rev_open(w, props);
                    w.open("w:r", &[]);
                    self.rpr(w, props);
                    w.leaf("w:t", &[("xml:space", "preserve")], text);
                    w.close("w:r");
                    self.rev_close(w, props);
                }
            }
        }
    }

    fn field(&mut self, w: &mut W, instr: &str, result: &str, marks: (bool, bool), form: Option<&FormField>, props: &CharProps) {
        if self.toc_hold_end && is_toc(instr) {
            // A TOC heading's field opens in the first entry and closes after the last (see `toc_span`).
            self.toc_hold_end = false;
            self.toc_field = Some((instr.to_string(), marks, props.clone()));
            return;
        }
        if let Some(e) = doc4me_doc::eq::Enclosure::parse(instr) {
            self.rev_open(w, props);
            self.enclosure(w, &e, marks, props);
            self.rev_close(w, props);
            return;
        }
        let del = self.is_del(props);
        let run = |w: &mut W, f: &dyn Fn(&mut W)| {
            w.open("w:r", &[]);
            rpr(w, props);
            f(w);
            w.close("w:r");
        };
        self.rev_open(w, props);
        self.field_start(w, instr, marks, form, props);
        // A form check box or drop-down has no result in the file (Word draws them from the data).
        let result = if form.is_some_and(|f| !matches!(f.kind, FormKind::Text { .. })) { "" } else { result };
        if !result.is_empty() {
            run(w, &|w| {
                let mut buf = String::new();
                let flush = |w: &mut W, buf: &mut String| {
                    if !buf.is_empty() {
                        w.leaf(if del { "w:delText" } else { "w:t" }, &[("xml:space", "preserve")], buf);
                        buf.clear();
                    }
                };
                for c in result.chars() {
                    match c {
                        '\t' => {
                            flush(w, &mut buf);
                            w.empty("w:tab", &[]);
                        }
                        '\n' | '\r' => {
                            flush(w, &mut buf);
                            w.empty("w:br", &[]);
                        }
                        c if (c as u32) < 0x20 || c == doc4me_doc::para::OBJ => {}
                        c => buf.push(c),
                    }
                }
                flush(w, &mut buf);
            });
        }
        run(w, &|w| w.empty("w:fldChar", &[("w:fldCharType", "end")]));
        self.rev_close(w, props);
    }

    /// Enclosed characters as Word stores them: an `eq \o\ac(○,字)` field with no result, whose
    /// code is split so the symbol and the text get their own sizes: "shrink text" makes the text
    /// smaller (raised to sit in the middle), "enlarge symbol" makes the symbol bigger (lowered).
    fn enclosure(&self, w: &mut W, e: &doc4me_doc::eq::Enclosure, marks: (bool, bool), props: &CharProps) {
        use doc4me_doc::eq::EncloseStyle;
        let del = self.is_del(props);
        let tag = if del { "w:delInstrText" } else { "w:instrText" };
        let base = props.size.unwrap_or_else(|| self.doc.styles.resolve_char(None, props).size).clamp(1.0, 1638.0);
        let half = |pt: f32| (pt * 2.0).round() / 2.0;
        let (mut sym, mut txt) = (props.clone(), props.clone());
        match e.style {
            EncloseStyle::Shrink => {
                txt.size = Some(half(base * 0.7).max(1.0));
                txt.position = Some(half(base * 0.1));
            }
            EncloseStyle::Enlarge => {
                sym.size = Some(half(base * 1.5));
                sym.position = Some(-half(base * 0.2));
            }
        }
        let run = |w: &mut W, p: &CharProps, f: &dyn Fn(&mut W)| {
            w.open("w:r", &[]);
            rpr(w, p);
            f(w);
            w.close("w:r");
        };
        run(w, props, &|w| w.empty("w:fldChar", &begin_attrs(marks)));
        let code = e.word_instr();
        // `eq \o\ac(` + symbol, `,`, the text, `)`.
        let open = code.find('(').map(|i| i + 1).unwrap_or(0);
        let comma = open + e.shape.symbol().len_utf8();
        let (head, rest) = code.split_at(comma.min(code.len()));
        let text = rest.get(1..rest.len().saturating_sub(1)).unwrap_or("");
        run(w, &sym, &|w| w.leaf(tag, &[("xml:space", "preserve")], &format!(" {head}")));
        run(w, props, &|w| w.leaf(tag, &[("xml:space", "preserve")], ","));
        run(w, &txt, &|w| w.leaf(tag, &[("xml:space", "preserve")], text));
        run(w, props, &|w| w.leaf(tag, &[("xml:space", "preserve")], ")"));
        run(w, props, &|w| w.empty("w:fldChar", &[("w:fldCharType", "end")]));
    }

    /// A field's begin (with a form field's data), instruction and separate runs.
    fn field_start(&self, w: &mut W, instr: &str, marks: (bool, bool), form: Option<&FormField>, props: &CharProps) {
        let del = self.is_del(props);
        let run = |w: &mut W, f: &dyn Fn(&mut W)| {
            w.open("w:r", &[]);
            rpr(w, props);
            f(w);
            w.close("w:r");
        };
        run(w, &|w| {
            let attrs = &begin_attrs(marks);
            match form {
                Some(f) => {
                    w.open("w:fldChar", attrs);
                    crate::form::write(w, f);
                    w.close("w:fldChar");
                }
                None => w.empty("w:fldChar", attrs),
            }
        });
        let instr_text = format!(" {} ", instr.trim());
        run(w, &|w| w.leaf(if del { "w:delInstrText" } else { "w:instrText" }, &[("xml:space", "preserve")], &instr_text));
        run(w, &|w| w.empty("w:fldChar", &[("w:fldCharType", "separate")]));
    }

    /// A picture's `pic:pic` (the image in `media/{file}`), at `off` in its group (or 0, 0).
    fn pic(&mut self, w: &mut W, o: &InlineObject, file: &str, off: (f32, f32), rels: &mut PartRels) {
        let InlineObject::Image { media, w: iw, h: ih, alt, crop, float, video, .. } = o else { return };
        let rid = rels.add(rt::IMAGE, &format!("media/{file}"), false);
        self.used_media.insert(media.clone());
        w.open("pic:pic", &[]);
        w.open("pic:nvPicPr", &[]);
        nv_props(w, "pic:cNvPr", "0", file, alt, float, None);
        w.open("pic:cNvPicPr", &[]);
        if float.locked {
            w.empty("a:picLocks", &[("noChangeAspect", "1"), ("noChangeArrowheads", "1"), ("noMove", "1"), ("noResize", "1"), ("noCrop", "1")]);
        } else {
            w.empty("a:picLocks", &[("noChangeAspect", "1"), ("noChangeArrowheads", "1")]);
        }
        w.close("pic:cNvPicPr");
        w.close("pic:nvPicPr");
        w.open("pic:blipFill", &[]);
        let fx = float.pic_fx.clamped();
        if video.is_none() && fx.is_identity() {
            w.empty("a:blip", &[("r:embed", &rid)]);
        } else {
            w.open("a:blip", &[("r:embed", &rid)]);
            if fx.transparency != 0 {
                w.empty("a:alphaModFix", &[("amt", &n(i64::from(100_000 - fx.transparency)))]);
            }
            if fx.changes_pixels() {
                w.empty("a:lum", &[("bright", &n(i64::from(fx.bright))), ("contrast", &n(i64::from(fx.contrast)))]);
            }
            if let Some(v) = video {
                w.open("a:extLst", &[]);
                w.open("a:ext", &[("uri", crate::xml::WEB_VIDEO_EXT)]);
                let (vw, vh) = (v.w.to_string(), v.h.to_string());
                w.empty("wp15:webVideoPr", &[("xmlns:wp15", crate::xml::WEB_VIDEO_NS), ("embeddedHtml", &v.html), ("h", &vh), ("w", &vw)]);
                w.close("a:ext");
                w.close("a:extLst");
            }
            w.close("a:blip");
        }
        if crop.iter().any(|c| *c > 0.0) {
            let c = |v: f32| n((doc4me_geom::finite(v).clamp(0.0, 1.0) * 100_000.0).round() as i64);
            w.empty("a:srcRect", &[("l", &c(crop[0])), ("t", &c(crop[1])), ("r", &c(crop[2])), ("b", &c(crop[3]))]);
        }
        w.open("a:stretch", &[]);
        w.empty("a:fillRect", &[]);
        w.close("a:stretch");
        w.close("pic:blipFill");
        w.open("pic:spPr", &[("bwMode", "auto")]);
        xfrm(w, off, *iw, *ih, float.spin());
        w.open("a:prstGeom", &[("prst", "rect")]);
        w.empty("a:avLst", &[]);
        w.close("a:prstGeom");
        w.close("pic:spPr");
        w.close("pic:pic");
    }

    /// A chart, diagram or ink: its frame from the object's size and position, the graphic inside
    /// as read or written from its model.
    #[allow(clippy::too_many_arguments)]
    fn write_graphic(
        &mut self,
        w: &mut W,
        graphic: &doc4me_doc::graphic::Graphic,
        (gw, gh): (f32, f32),
        alt: &str,
        float: &Float,
        props: &CharProps,
        rels: &mut PartRels,
    ) {
        use doc4me_doc::graphic::GraphicKind;
        let ink = graphic.kind == GraphicKind::Ink;
        let root = match (graphic.chart.as_deref(), graphic.smart_art.as_deref(), graphic.source.as_deref()) {
            // A chart Doc4Me can edit: a chart part written from its model.
            (Some(spec), _, _) => crate::xml::parse(self.chart_graphic(spec, rels).as_bytes()).ok(),
            (None, Some(spec), _) => crate::xml::parse(self.smart_art_graphic(spec, gw, gh, rels).as_bytes()).ok(),
            // Ink in a group member's form (no drawing of its own) can't stand alone: left out
            // before its parts are queued, so no orphan part or relationship is written.
            (None, None, Some(src)) if ink && !standalone_ink(src) => {
                log::warn!("docx: group-member ink outside its group can't be written; it is left out");
                None
            }
            (None, None, Some(src)) => self.embedded_tree(src, rels, ink.then_some((gw, gh, float, alt))),
            (None, None, None) => None,
        };
        let Some(mut root) = root else { return };
        let direct_ink = ink && root.name == "w:contentPart";
        if ink && !direct_ink {
            Self::ink_transform(&mut root, (graphic.w, graphic.h), (gw, gh), float, 0);
        }
        // Native ink, or an Office 2016 chart (`cx:chart`) with its fallback picture.
        let alternate = (root.name == "mc:AlternateContent").then_some(&root);
        let fallback = alternate.and_then(|e| e.child("mc:Fallback"));
        let choice = alternate.and_then(|e| e.child("mc:Choice"));
        let native = choice.and_then(|e| e.find("a:graphic"));
        if alternate.is_some() && native.is_none() {
            return;
        }
        // A chart's picture gets the chart's current frame too; ink's VML preview is resized in place.
        let picture = if ink { None } else { fallback.and_then(|e| e.find("a:graphic")) };
        self.rev_open(w, props);
        w.open("w:r", &[]);
        self.rpr(w, props);
        if direct_ink {
            w.raw(&root.to_xml());
        } else {
            if fallback.is_some() {
                let requires = if ink { "wpi" } else { choice.and_then(|c| c.attr("Requires")).unwrap_or_default() };
                w.open("mc:AlternateContent", &[]);
                w.open("mc:Choice", &[("Requires", requires)]);
            }
            // Both branches are one object: the same id.
            let docpr = self.next_docpr();
            let name = match graphic.kind {
                GraphicKind::Chart => format!("Chart {docpr}"),
                GraphicKind::Diagram => format!("Diagram {docpr}"),
                GraphicKind::Ink => format!("Ink {docpr}"),
            };
            // The object's own link stands on both branches.
            let link = self.drawing_link.clone();
            self.frame_graphic(w, (float, gw, gh), (&docpr, &name, alt), native.unwrap_or(&root));
            if let Some(fallback) = fallback {
                w.close("mc:Choice");
                match picture {
                    Some(picture) => {
                        w.open("mc:Fallback", &[]);
                        self.drawing_link = link;
                        self.frame_graphic(w, (float, gw, gh), (&docpr, &name, alt), picture);
                        w.close("mc:Fallback");
                    }
                    None => w.raw(&fallback.to_xml()),
                }
                w.close("mc:AlternateContent");
            }
        }
        w.close("w:r");
        self.rev_close(w, props);
    }

    /// A `w:drawing` around `graphic` (an `a:graphic`), placed as `float` says.
    fn frame_graphic(&mut self, w: &mut W, (float, gw, gh): (&Float, f32, f32), (docpr, name, alt): (&str, &str, &str), graphic: &crate::xml::El) {
        w.open("w:drawing", &[]);
        self.drawing_open(w, float, gw, gh, docpr, name, alt);
        frame_locks(w, float.locked);
        w.raw(&graphic.to_xml());
        drawing_close(w, float);
        w.close("w:drawing");
    }

    /// A shape as VML (`w:pict`), for readers older than Word 2010 shapes: its frame, place,
    /// wrapping, fill, outline and text box. Only for a kind [`vml_tag`] names.
    fn vml_shape(&self, w: &mut W, o: &InlineObject, float: &Float, z: u32, content: Option<&str>) {
        let InlineObject::Shape { kind, w: sw, h: sh, fill, stroke, stroke_width, story, extra, .. } = o else { return };
        let Some(tag) = vml_tag(*kind) else { return };
        let pt = |v: f32| format!("{:.2}pt", doc4me_geom::finite(v));
        let mut style = Vec::new();
        if float.wrap != Wrap::Inline {
            style.push("position:absolute".to_string());
            style.push(format!("margin-left:{}", pt(float.x)));
            style.push(format!("margin-top:{}", pt(float.y)));
        }
        style.push(format!("width:{}", pt(sw.max(0.0))));
        style.push(format!("height:{}", pt(sh.max(0.0))));
        let spin = float.spin();
        if spin.deg != 0.0 {
            style.push(format!("rotation:{}", spin.deg));
        }
        match (spin.flip_h, spin.flip_v) {
            (true, true) => style.push("flip:x y".into()),
            (true, false) => style.push("flip:x".into()),
            (false, true) => style.push("flip:y".into()),
            (false, false) => {}
        }
        if float.wrap != Wrap::Inline {
            // The stacking order the choice was given, as a signed 32-bit `z-index`. Behind the text
            // is negative, shifted down rather than negated, so a higher `z` still stacks higher.
            let z = i64::from(z.min(i32::MAX as u32));
            let z = if float.wrap == Wrap::BehindText { z - (i64::from(i32::MAX) + 1) } else { z };
            style.push(format!("z-index:{z}"));
            // The same clearances from the text as the choice's `distL`/`distR`/`distT`/`distB`.
            let d = pt(float.dist.clamp(0.0, 1584.0));
            style.push(format!("mso-wrap-distance-left:{d}"));
            style.push(format!("mso-wrap-distance-right:{d}"));
            style.push(format!("mso-wrap-distance-top:{}", pt(float.dist_top.clamp(0.0, 1584.0))));
            style.push(format!("mso-wrap-distance-bottom:{}", pt(float.dist_bottom.clamp(0.0, 1584.0))));
            if let Some(a) = float.h_align {
                style.push(format!("mso-position-horizontal:{}", a.ooxml(true)));
            }
            style.push(format!("mso-position-horizontal-relative:{}", vml_rel(float.h_rel, true)));
            if let Some(a) = float.v_align {
                style.push(format!("mso-position-vertical:{}", a.ooxml(false)));
            }
            style.push(format!("mso-position-vertical-relative:{}", vml_rel(float.v_rel, false)));
        }
        let body = (*story).and_then(|id| self.doc.parts.get(&id)).map(|p| p.body).unwrap_or_default();
        style.push(
            match body.anchor {
                doc4me_doc::props::VAlign::Top | doc4me_doc::props::VAlign::Justify => "v-text-anchor:top",
                doc4me_doc::props::VAlign::Center => "v-text-anchor:middle",
                doc4me_doc::props::VAlign::Bottom => "v-text-anchor:bottom",
            }
            .into(),
        );
        if float.hidden {
            style.push("visibility:hidden".into());
        }
        let style = style.join(";");
        let mut attrs: Vec<(&str, String)> = vec![("style", style)];
        if *kind == ShapeKind::RoundedRectangle {
            // The same fraction of the shorter side: VML's in 1/65536ths, DrawingML's in 1/100000ths.
            let c = match extra.corner {
                Some(c) => c.min(doc4me_doc::connector::MAX_CORNER) as f32 / 100_000.0,
                None => doc4me_doc::connector::DEFAULT_CORNER,
            };
            attrs.push(("arcsize", format!("{}f", (c * 65_536.0).round() as u32)));
        }
        if float.wrap != Wrap::Inline {
            attrs.push(("o:allowincell", if float.outside_cell { "f" } else { "t" }.into()));
        }
        match fill {
            Some(c) => attrs.push(("fillcolor", format!("#{}", c.hex()))),
            None => attrs.push(("filled", "f".into())),
        }
        let opacity = (fill.is_some() && extra.fill_transparency > 0.0)
            .then(|| format!("{:.4}", (1.0 - doc4me_geom::finite(extra.fill_transparency) / 100.0).clamp(0.0, 1.0)));
        match stroke {
            Some(c) => {
                attrs.push(("strokecolor", format!("#{}", c.hex())));
                attrs.push(("strokeweight", pt(stroke_width.clamp(0.0, 100.0))));
            }
            None => attrs.push(("stroked", "f".into())),
        }
        let attrs: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
        w.open("w:pict", &[]);
        w.open(tag, &attrs);
        if let Some(opacity) = &opacity {
            w.empty("v:fill", &[("opacity", opacity)]);
        }
        if let Some(content) = content {
            let inset = body.insets.map(|i| i.map(|v| pt(v.min(doc4me_doc::MAX_BOX_INSET) as f32 / 12_700.0)).join(","));
            let mut tb: Vec<(&str, &str)> = Vec::new();
            if let Some(inset) = &inset {
                tb.push(("inset", inset));
            }
            // Text direction as the VML reader takes it.
            let mut tb_style = match body.vert {
                doc4me_doc::props::TextVert::Vert => vec!["layout-flow:vertical"],
                doc4me_doc::props::TextVert::Vert270 => vec!["layout-flow:vertical", "mso-layout-flow-alt:bottom-to-top"],
                doc4me_doc::props::TextVert::Horz | doc4me_doc::props::TextVert::Stacked => Vec::new(),
            };
            if body.auto_fit {
                tb_style.push("mso-fit-shape-to-text:t");
            }
            let tb_style = tb_style.join(";");
            if !tb_style.is_empty() {
                tb.push(("style", &tb_style));
            }
            w.open("v:textbox", &tb);
            w.raw(content);
            w.close("v:textbox");
        }
        let wrap = match float.wrap {
            Wrap::Square => Some("square"),
            Wrap::Tight => Some("tight"),
            Wrap::Through => Some("through"),
            Wrap::TopAndBottom => Some("topAndBottom"),
            Wrap::Inline | Wrap::BehindText | Wrap::InFrontOfText => None,
        };
        if let Some(wrap) = wrap {
            let side = float.wrap_text.ooxml();
            let attrs: &[(&str, &str)] = if float.wrap_text.is_both() { &[("type", wrap)] } else { &[("type", wrap), ("side", side)] };
            w.empty("w10:wrap", attrs);
        }
        w.close(tag);
        w.close("w:pict");
    }

    /// A horizontal rule goes back as the VML rule it was read from: DrawingML has none, and a
    /// fixed-size shape would lose its line-wide width.
    fn write_hr(&mut self, w: &mut W, o: &InlineObject, props: &CharProps) {
        let InlineObject::Shape { w: sw, h: sh, fill, stroke, stroke_width, extra, float, .. } = o else { return };
        let Some(hr) = extra.hr else { return };
        let align = match hr.align {
            doc4me_doc::props::Align::Center => "center",
            doc4me_doc::props::Align::Right => "right",
            _ => "left",
        };
        let width = if hr.pct > 0.0 { "0".to_string() } else { format!("{:.2}pt", sw.max(0.0)) };
        let mut style = format!("width:{width};height:{:.2}pt", sh.max(0.0));
        let spin = float.spin();
        if spin.deg != 0.0 {
            style.push_str(&format!(";rotation:{}", spin.deg));
        }
        match (spin.flip_h, spin.flip_v) {
            (true, true) => style.push_str(";flip:x y"),
            (true, false) => style.push_str(";flip:x"),
            (false, true) => style.push_str(";flip:y"),
            (false, false) => {}
        }
        let pct = format!("{}", (hr.pct * 10.0).round().max(0.0) as u32);
        let fill_hex = fill.as_ref().map(|f| format!("#{}", f.hex()));
        let stroke_hex = stroke.map(|c| format!("#{}", c.hex()));
        let weight = format!("{stroke_width:.2}pt");
        let mut attrs: Vec<(&str, &str)> = vec![
            ("xmlns:v", "urn:schemas-microsoft-com:vml"),
            ("xmlns:o", "urn:schemas-microsoft-com:office:office"),
            ("style", &style),
            ("o:hrpct", &pct),
            ("o:hralign", align),
            ("o:hr", "t"),
        ];
        if hr.standard {
            attrs.push(("o:hrstd", "t"));
        }
        if let Some(f) = &fill_hex {
            attrs.push(("fillcolor", f));
        } else {
            attrs.push(("filled", "f"));
        }
        match &stroke_hex {
            Some(s) => {
                attrs.push(("strokecolor", s));
                attrs.push(("strokeweight", &weight));
            }
            None => attrs.push(("stroked", "f")),
        }
        self.rev_open(w, props);
        w.open("w:r", &[]);
        rpr(w, props);
        w.open("w:pict", &[]);
        // A see-through fill keeps its opacity, which `fillcolor` can't say.
        if fill.is_some() && extra.fill_transparency > 0.0 {
            let opacity = format!("{:.4}", (1.0 - extra.fill_transparency / 100.0).clamp(0.0, 1.0));
            w.open("v:rect", &attrs);
            w.empty("v:fill", &[("opacity", &opacity)]);
            w.close("v:rect");
        } else {
            w.empty("v:rect", &attrs);
        }
        w.close("w:pict");
        w.close("w:r");
        self.rev_close(w, props);
    }

    /// A shape's or text box's `wps:wsp`, at `off` in its group (or 0, 0). In a group it carries
    /// its own `wps:cNvPr` with drawing id `id`. Returns where in `w` its `w:txbxContent` was
    /// written, for a VML fallback to repeat.
    fn wsp(
        &mut self,
        w: &mut W,
        o: &InlineObject,
        id: Option<&str>,
        off: (f32, f32),
        rels: &mut PartRels,
        depth: usize,
    ) -> Option<std::ops::Range<usize>> {
        let InlineObject::Shape { kind, w: sw, h: sh, fill, stroke, stroke_width, story, effects, float, freeform, extra } = o else { return None };
        let geom = freeform.as_deref().filter(|_| *kind == ShapeKind::Freeform);
        w.open("wps:wsp", &[]);
        if let Some(id) = id {
            let name = shape_name(*kind, freeform.as_deref(), id);
            nv_props(w, "wps:cNvPr", id, &name, &float.alt.text, float, None);
        }
        if kind.is_connector() {
            // A connector's glued ends (ECMA-376 §20.1.2.2.8 `cNvCxnSpPr`).
            let ends = [("a:stCxn", extra.start), ("a:endCxn", extra.end)];
            if ends.iter().any(|(_, e)| e.is_some()) {
                w.open("wps:cNvCnPr", &[]);
                for (tag, e) in ends {
                    if let Some(e) = e {
                        w.empty(tag, &[("id", &e.id.to_string()), ("idx", &e.site.to_string())]);
                    }
                }
                w.close("wps:cNvCnPr");
            } else {
                w.empty("wps:cNvCnPr", &[]);
            }
        } else if *kind == ShapeKind::TextBox {
            if float.locked {
                w.open("wps:cNvSpPr", &[("txBox", "1")]);
                w.empty("a:spLocks", SHAPE_LOCKS);
                w.close("wps:cNvSpPr");
            } else {
                w.empty("wps:cNvSpPr", &[("txBox", "1")]);
            }
        } else {
            if float.locked {
                w.open("wps:cNvSpPr", &[]);
                w.empty("a:spLocks", SHAPE_LOCKS);
                w.close("wps:cNvSpPr");
            } else {
                w.empty("wps:cNvSpPr", &[]);
            }
        }
        w.open("wps:spPr", &[]);
        xfrm(w, off, *sw, *sh, float.spin());
        let prst = match kind {
            ShapeKind::Rectangle | ShapeKind::TextBox | ShapeKind::Freeform => "rect",
            ShapeKind::RoundedRectangle => "roundRect",
            ShapeKind::Ellipse => "ellipse",
            ShapeKind::FlowchartOr => "flowChartOr",
            ShapeKind::Triangle => "triangle",
            ShapeKind::RightTriangle => "rtTriangle",
            ShapeKind::Diamond => "diamond",
            ShapeKind::Line => "line",
            ShapeKind::StraightConnector => "straightConnector1",
            ShapeKind::ElbowConnector => "bentConnector3",
            ShapeKind::CurvedConnector => "curvedConnector3",
            ShapeKind::Arrow => "rightArrow",
            ShapeKind::ArrowLeft => "leftArrow",
            ShapeKind::ArrowUp => "upArrow",
            ShapeKind::ArrowDown => "downArrow",
            ShapeKind::Star => "star5",
            ShapeKind::Heart => "heart",
            ShapeKind::Frame => "frame",
            ShapeKind::Preset(id) => id.name(),
        };
        match geom {
            Some(f) => cust_geom(w, f, *sw, *sh),
            None => {
                w.open("a:prstGeom", &[("prst", prst)]);
                let adjust = match kind {
                    ShapeKind::RoundedRectangle => Some("adj"),
                    ShapeKind::Frame => Some("adj1"),
                    _ => None,
                };
                if let Some((adjust, corner)) = adjust.zip(extra.corner) {
                    let formula = format!("val {}", corner.min(doc4me_doc::connector::MAX_CORNER));
                    w.open("a:avLst", &[]);
                    w.empty("a:gd", &[("name", adjust), ("fmla", &formula)]);
                    w.close("a:avLst");
                } else if matches!(kind, ShapeKind::Preset(_)) && !extra.adjust.is_empty() {
                    w.open("a:avLst", &[]);
                    for a in extra.adjust.iter().take(doc4me_doc::preset::MAX_ADJUST) {
                        w.empty("a:gd", &[("name", &a.name), ("fmla", &format!("val {}", a.value))]);
                    }
                    w.close("a:avLst");
                } else {
                    w.empty("a:avLst", &[]);
                }
                w.close("a:prstGeom");
            }
        }
        let alpha = geom.map_or(1.0, |f| f.alpha);
        let ink = geom.is_some_and(|f| f.is_ink());
        let opaque = |transparency: f32| if transparency.is_finite() { 1.0 - transparency.clamp(0.0, 100.0) / 100.0 } else { 1.0 };
        let fill_alpha = opaque(extra.fill_transparency);
        let alpha = alpha * opaque(extra.line_transparency);
        let gradient = extra.gradient.as_ref().and_then(|g| g.sanitized());
        match (fill.filter(|_| !ink && !kind.is_open()), gradient) {
            (Some(_), Some(g)) => gradient_fill(w, &g),
            (Some(c), None) => {
                w.open("a:solidFill", &[]);
                if fill_alpha < 1.0 {
                    w.open("a:srgbClr", &[("val", &c.hex())]);
                    w.empty("a:alpha", &[("val", &n((fill_alpha * 100_000.0).round() as i64))]);
                    w.close("a:srgbClr");
                } else {
                    w.empty("a:srgbClr", &[("val", &c.hex())]);
                }
                w.close("a:solidFill");
            }
            (None, _) => w.empty("a:noFill", &[]),
        }
        match stroke {
            Some(c) => {
                let width = emu(stroke_width.clamp(0.0, 100.0));
                let ln: &[(&str, &str)] = if ink {
                    &[("w", width.as_str()), ("cap", "rnd")]
                } else if extra.cap.is_flat() {
                    &[("w", width.as_str())]
                } else {
                    &[("w", width.as_str()), ("cap", extra.cap.ooxml())]
                };
                w.open("a:ln", ln);
                // An outline gradient read from a file, while the outline keeps its colour.
                let gradient = extra.line_gradient.as_ref().filter(|_| !ink).and_then(|g| g.sanitized()).filter(|g| g.main_color() == *c);
                if let Some(g) = gradient {
                    gradient_fill(w, &g);
                } else {
                    w.open("a:solidFill", &[]);
                    if alpha < 1.0 {
                        w.open("a:srgbClr", &[("val", &c.hex())]);
                        w.empty("a:alpha", &[("val", &n((alpha.clamp(0.0, 1.0) * 100_000.0).round() as i64))]);
                        w.close("a:srgbClr");
                    } else {
                        w.empty("a:srgbClr", &[("val", &c.hex())]);
                    }
                    w.close("a:solidFill");
                }
                line_dash(w, &extra.dash);
                if ink {
                    w.empty("a:round", &[]);
                }
                arrow_ends(w, extra);
                w.close("a:ln");
            }
            None => {
                let ln: &[(&str, &str)] = if extra.cap.is_flat() { &[] } else { &[("cap", extra.cap.ooxml())] };
                w.open("a:ln", ln);
                w.empty("a:noFill", &[]);
                w.close("a:ln");
            }
        }
        effect_list(w, effects);
        w.close("wps:spPr");
        let auto_color = (*story).and_then(|id| self.doc.parts.get(&id)).and_then(|p| p.body.auto_color);
        if let Some(c) = auto_color {
            // Only the text colour: the fill, outline and effects are the shape's own, above.
            w.open("wps:style", &[]);
            for tag in ["a:lnRef", "a:fillRef", "a:effectRef"] {
                w.open(tag, &[("idx", "0")]);
                w.empty("a:srgbClr", &[("val", "000000")]);
                w.close(tag);
            }
            w.open("a:fontRef", &[("idx", "minor")]);
            w.empty("a:srgbClr", &[("val", &c.hex())]);
            w.close("a:fontRef");
            w.close("wps:style");
        }
        // Its text, within the same bounds layout shows boxes inside boxes with. A box linked
        // from another (Create Link) shows the rest of that box's text: it names the chain and
        // its place in it instead.
        let part = (*story).and_then(|id| self.doc.parts.get(&id).filter(|p| p.kind == doc4me_doc::PartKind::TextBox).map(|p| (id, p)));
        let link = part.and_then(|(id, _)| self.txbx_links.get(&id).copied());
        let mut content = None;
        if let Some((n, seq)) = link.filter(|(_, seq)| *seq > 0) {
            w.empty("wps:linkedTxbx", &[("id", &n.to_string()), ("seq", &seq.to_string())]);
        } else if let Some((id, part)) = part
            && self.boxes.enter(id)
        {
            match link {
                Some((n, _)) => w.open("wps:txbx", &[("id", &n.to_string())]),
                None => w.open("wps:txbx", &[]),
            }
            let start = w.s.len();
            w.open("w:txbxContent", &[]);
            if self.written_boxes.insert(id) {
                let blocks = part.blocks.clone();
                self.blocks(w, &blocks, rels, false, depth + 1);
            } else {
                w.empty("w:p", &[]);
            }
            w.close("w:txbxContent");
            content = Some(start..w.s.len());
            w.close("wps:txbx");
            self.boxes.leave();
        }
        // Text direction and alignment, when not the defaults.
        let body = part.map(|(_, p)| p.body).unwrap_or_default();
        let mut attrs: Vec<(&str, &str)> = Vec::new();
        if body.vert != doc4me_doc::props::TextVert::Horz {
            attrs.push(("vert", body.vert.ooxml()));
        }
        if body.anchor != doc4me_doc::props::VAlign::Top {
            attrs.push(("anchor", doc4me_doc::props::anchor_ooxml(body.anchor)));
        }
        if body.no_wrap {
            attrs.push(("wrap", "none"));
        }
        let insets = body.insets.filter(|i| *i != doc4me_doc::DEFAULT_BOX_INSETS).map(|i| i.map(|v| v.min(doc4me_doc::MAX_BOX_INSET).to_string()));
        if let Some([l, t, r, b]) = &insets {
            attrs.extend([("lIns", l.as_str()), ("tIns", t.as_str()), ("rIns", r.as_str()), ("bIns", b.as_str())]);
        }
        let warp = extra.warp.as_ref().and_then(|t| t.sanitized());
        if warp.is_some() || body.auto_fit {
            w.open("wps:bodyPr", &attrs);
            if let Some(warp) = warp {
                text_warp(w, &warp);
            }
            if body.auto_fit {
                w.empty("a:spAutoFit", &[]);
            }
            w.close("wps:bodyPr");
        } else {
            w.empty("wps:bodyPr", &attrs);
        }
        w.close("wps:wsp");
        content
    }

    #[allow(clippy::too_many_arguments)]
    fn drawing_open(&mut self, w: &mut W, float: &Float, iw: f32, ih: f32, docpr: &str, name: &str, alt: &str) {
        let (cx, cy) = (emu(iw.max(0.0)), emu(ih.max(0.0)));
        if float.wrap == Wrap::Inline {
            w.open("wp:inline", &[("distT", "0"), ("distB", "0"), ("distL", "0"), ("distR", "0")]);
        } else {
            let d = emu(float.dist.clamp(0.0, 1584.0));
            let (dt, db) = (emu(float.dist_top.clamp(0.0, 1584.0)), emu(float.dist_bottom.clamp(0.0, 1584.0)));
            let behind = if float.wrap == Wrap::BehindText { "1" } else { "0" };
            w.open(
                "wp:anchor",
                &[
                    ("distT", &dt),
                    ("distB", &db),
                    ("distL", &d),
                    ("distR", &d),
                    ("simplePos", "0"),
                    ("relativeHeight", &float.z_order.to_string()),
                    ("behindDoc", behind),
                    ("locked", "0"),
                    ("layoutInCell", if float.outside_cell { "0" } else { "1" }),
                    ("allowOverlap", "1"),
                ],
            );
            w.empty("wp:simplePos", &[("x", "0"), ("y", "0")]);
            let rel = |a: Anchor, horiz: bool| match (a, horiz) {
                (Anchor::Margin, _) => "margin",
                (Anchor::Page, _) => "page",
                (Anchor::InsideMargin, _) => "insideMargin",
                (Anchor::OutsideMargin, _) => "outsideMargin",
                (Anchor::LeftMargin, true) => "leftMargin",
                (Anchor::RightMargin, true) => "rightMargin",
                (Anchor::Character, true) => "character",
                (Anchor::TopMargin, false) => "topMargin",
                (Anchor::BottomMargin, false) => "bottomMargin",
                (Anchor::Line, false) => "line",
                (_, true) => "column",
                (_, false) => "paragraph",
            };
            for (tag, horiz, a, rf, off) in
                [("wp:positionH", true, float.h_align, float.h_rel, float.x), ("wp:positionV", false, float.v_align, float.v_rel, float.y)]
            {
                w.open(tag, &[("relativeFrom", rel(rf, horiz))]);
                match a {
                    Some(a) => w.leaf("wp:align", &[], a.ooxml(horiz)),
                    None => w.leaf("wp:posOffset", &[], &emu(off)),
                }
                w.close(tag);
            }
        }
        w.empty("wp:extent", &[("cx", &cx), ("cy", &cy)]);
        // The effect extent as the model holds it (Word's: a rotated object's overhang included).
        let [el, et, er, eb] = float.effect_extent().map(emu);
        w.empty("wp:effectExtent", &[("l", &el), ("t", &et), ("r", &er), ("b", &eb)]);
        match float.wrap {
            Wrap::Inline => {}
            Wrap::Square => w.empty("wp:wrapSquare", &[("wrapText", float.wrap_text.ooxml())]),
            Wrap::Tight | Wrap::Through => {
                let tag = if float.wrap == Wrap::Tight { "wp:wrapTight" } else { "wp:wrapThrough" };
                w.open(tag, &[("wrapText", float.wrap_text.ooxml())]);
                // The object's own polygon, or its rectangle (the schema requires one).
                let s = doc4me_doc::wrap::WRAP_SPACE;
                let (edited, pts) = match float.wrap_polygon.as_deref() {
                    Some(p) if p.points.len() >= 3 => (p.edited, p.points.clone()),
                    _ => (false, vec![[0, 0], [0, s], [s, s], [s, 0]]),
                };
                w.open("wp:wrapPolygon", &[("edited", if edited { "1" } else { "0" })]);
                // Closed: back to the start.
                for (i, [x, y]) in pts.iter().chain(pts.first()).enumerate() {
                    w.empty(if i == 0 { "wp:start" } else { "wp:lineTo" }, &[("x", &x.to_string()), ("y", &y.to_string())]);
                }
                w.close("wp:wrapPolygon");
                w.close(tag);
            }
            Wrap::TopAndBottom => w.empty("wp:wrapTopAndBottom", &[]),
            Wrap::BehindText | Wrap::InFrontOfText => w.empty("wp:wrapNone", &[]),
        }
        let link = self.drawing_link.take();
        nv_props(w, "wp:docPr", docpr, name, alt, float, link.as_deref());
    }

    fn table(&mut self, w: &mut W, t: &Table, rels: &mut PartRels, depth: usize) {
        let rows: Vec<_> = t.rows.iter().filter(|r| !r.cells.is_empty()).collect();
        if rows.is_empty() {
            return;
        }
        w.open("w:tbl", &[]);
        let chg = t.props.fmt_change.as_ref().map(|c| self.change_attrs(c.rev));
        tblpr(w, &t.props, chg.as_ref());
        w.open("w:tblGrid", &[]);
        let cols = t.cols().clamp(1, 63);
        for g in 0..cols {
            let gw = t.grid.get(g).copied().unwrap_or(72.0);
            w.empty("w:gridCol", &[("w:w", &twips(gw.max(0.0)))]);
        }
        w.close("w:tblGrid");
        // Controls around rows and cells (repeating sections): opens and closes balanced
        // whatever editing left, the ones still open closed at the end.
        let mut open_rows = 0u32;
        for r in rows {
            for c in &r.controls.open {
                super::sdt::open(w, c);
                open_rows += 1;
            }
            w.open("w:tr", &[]);
            if let Some(exceptions) = &r.props.exceptions {
                let chg = exceptions.fmt_change.as_ref().map(|c| self.change_attrs(c.rev));
                tblpr_ex(w, exceptions, chg.as_ref());
            }
            let chg = r.props.fmt_change.as_ref().map(|c| self.change_attrs(c.rev));
            let marks = self.mark_attrs(r.props.ins, r.props.del);
            trpr(w, &r.props, &marks, chg.as_ref());
            let mut open_cells = 0u32;
            for c in &r.cells {
                for ctl in &c.controls.open {
                    super::sdt::open(w, ctl);
                    open_cells += 1;
                }
                w.open("w:tc", &[]);
                let chg = c.props.fmt_change.as_ref().map(|c| self.change_attrs(c.rev));
                let merge = c.props.merge_change.as_ref().map(|m| self.change_attrs(m.rev));
                let marks = self.mark_attrs(c.props.ins, c.props.del);
                tcpr(w, &c.props, &marks, merge, chg.as_ref());
                self.blocks(w, &c.blocks, rels, false, depth + 1);
                w.close("w:tc");
                let n = c.controls.close.min(open_cells);
                for _ in 0..n {
                    super::sdt::close(w);
                }
                open_cells -= n;
            }
            for _ in 0..open_cells {
                super::sdt::close(w);
            }
            w.close("w:tr");
            let n = r.controls.close.min(open_rows);
            for _ in 0..n {
                super::sdt::close(w);
            }
            open_rows -= n;
        }
        for _ in 0..open_rows {
            super::sdt::close(w);
        }
        w.close("w:tbl");
    }

    pub fn sectpr(&mut self, w: &mut W, s: &SectionProps, rels: &mut PartRels) {
        w.open("w:sectPr", &[]);
        for (set, footer) in [(&s.headers, false), (&s.footers, true)] {
            for (kind, id) in [("default", set.default), ("first", set.first), ("even", set.even)] {
                let Some(id) = id else { continue };
                if let Some(rid) = self.hf_rel(id, footer, rels) {
                    w.empty(if footer { "w:footerReference" } else { "w:headerReference" }, &[("w:type", kind), ("r:id", &rid)]);
                }
            }
        }
        sectpr_body(w, s, self.doc.settings.book_fold);
        // The properties before a tracked change come last (§17.13.5.32).
        if let Some(ch) = &s.fmt_change {
            let a = self.change_attrs(ch.rev);
            open_change(w, "w:sectPrChange", &a);
            w.open("w:sectPr", &[]);
            sectpr_body(w, &ch.old, self.doc.settings.book_fold);
            w.close("w:sectPr");
            w.close("w:sectPrChange");
        }
        w.close("w:sectPr");
    }
}

/// `w:sectPr` content after the header and footer references.
fn sectpr_body(w: &mut W, s: &SectionProps, fold: bool) {
    {
        // The section's own note options come before `w:type` (ECMA-376 §17.6.17).
        for (tag, pr) in [("w:footnotePr", &s.footnote_pr), ("w:endnotePr", &s.endnote_pr)] {
            if !pr.is_empty() {
                w.open(tag, &[]);
                note_pr_inner(w, pr);
                w.close(tag);
            }
        }
        let start = match s.start {
            SectionStart::NextPage => "nextPage",
            SectionStart::Continuous => "continuous",
            SectionStart::EvenPage => "evenPage",
            SectionStart::OddPage => "oddPage",
            SectionStart::NextColumn => "nextColumn",
        };
        w.val("w:type", start);
        let page_w = if fold { s.page_w * 2.0 } else { s.page_w };
        let (pw, ph) = (page_w.clamp(36.0, crate::units::MAX_LEN_PT), s.page_h.clamp(36.0, crate::units::MAX_LEN_PT));
        if s.landscape || fold {
            w.empty("w:pgSz", &[("w:w", &twips(pw)), ("w:h", &twips(ph)), ("w:orient", "landscape")]);
        } else {
            w.empty("w:pgSz", &[("w:w", &twips(pw)), ("w:h", &twips(ph))]);
        }
        w.empty(
            "w:pgMar",
            &[
                ("w:top", &twips(s.margin_top)),
                ("w:right", &twips(s.margin_right.max(0.0))),
                ("w:bottom", &twips(s.margin_bottom)),
                ("w:left", &twips(s.margin_left.max(0.0))),
                ("w:header", &twips(s.header.max(0.0))),
                ("w:footer", &twips(s.footer.max(0.0))),
                ("w:gutter", &twips(s.gutter.max(0.0))),
            ],
        );
        let mut paper_source = Vec::new();
        if let Some(first) = s.paper_src_first {
            paper_source.push(("w:first", first.to_string()));
        }
        if let Some(other) = s.paper_src_other {
            paper_source.push(("w:other", other.to_string()));
        }
        if !paper_source.is_empty() {
            let refs: Vec<(&str, &str)> = paper_source.iter().map(|(k, v)| (*k, v.as_str())).collect();
            w.empty("w:paperSrc", &refs);
        }
        if let Some(b) = &s.page_borders {
            borders(w, "w:pgBorders", b, None, &[("w:offsetFrom", "text")]);
        }
        if let Some(l) = &s.line_numbers {
            let restart = match l.restart {
                LineNumberRestart::Page => "newPage",
                LineNumberRestart::Section => "newSection",
                LineNumberRestart::Continuous => "continuous",
            };
            let mut a = vec![
                ("w:countBy", n(l.count_by.clamp(1, 100) as i64)),
                ("w:start", n(l.start.saturating_sub(1).min(32_767) as i64)),
                ("w:restart", restart.to_string()),
            ];
            if l.distance > 0.0 {
                a.push(("w:distance", twips(l.distance)));
            }
            let refs: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
            w.empty("w:lnNumType", &refs);
        }
        if s.page_num_type_present
            || s.page_num_start.is_some()
            || s.page_num_format != doc4me_doc::section::NumFormat::Decimal
            || s.chapter_style.is_some()
            || s.chapter_sep.is_some()
        {
            let mut a = vec![("w:fmt", s.page_num_format.ooxml().to_string())];
            if let Some(st) = s.page_num_start {
                a.push(("w:start", st.to_string()));
            }
            if let Some(style) = s.chapter_style {
                a.push(("w:chapStyle", style.to_string()));
            }
            if let Some(separator) = s.chapter_sep {
                a.push(("w:chapSep", separator.ooxml().to_string()));
            }
            let refs: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
            w.empty("w:pgNumType", &refs);
        }
        let c = &s.columns;
        let count = c.count.clamp(1, 45);
        let mut ca = vec![("w:space", twips(c.space.max(0.0))), ("w:num", n(count as i64))];
        if c.separator {
            ca.push(("w:sep", "1".into()));
        }
        let unequal = !c.widths.is_empty() && c.widths.len() == count as usize;
        if unequal {
            ca.push(("w:equalWidth", "0".into()));
            let refs: Vec<(&str, &str)> = ca.iter().map(|(k, v)| (*k, v.as_str())).collect();
            w.open("w:cols", &refs);
            for (cw, sp) in &c.widths {
                w.empty("w:col", &[("w:w", &twips(cw.max(0.0))), ("w:space", &twips(sp.max(0.0)))]);
            }
            w.close("w:cols");
        } else {
            let refs: Vec<(&str, &str)> = ca.iter().map(|(k, v)| (*k, v.as_str())).collect();
            w.empty("w:cols", &refs);
        }
        if let Some(count) = s.footnote_columns.filter(|count| *count > 0) {
            w.empty("w15:footnoteColumns", &[("w:val", &count.clamp(1, 45).to_string())]);
        }
        // After w:cols, before w:vAlign (CT_SectPr's order).
        match s.form_prot {
            Some(true) => w.empty("w:formProt", &[]),
            Some(false) => w.val("w:formProt", "0"),
            None if s.form_unprotected => w.val("w:formProt", "0"),
            None => {}
        }
        match s.valign {
            doc4me_doc::props::VAlign::Top => {}
            doc4me_doc::props::VAlign::Center => w.val("w:vAlign", "center"),
            doc4me_doc::props::VAlign::Justify => w.val("w:vAlign", "both"),
            doc4me_doc::props::VAlign::Bottom => w.val("w:vAlign", "bottom"),
        }
        if let Some(on) = s.no_endnote {
            w.empty("w:noEndnote", if on { &[] } else { &[("w:val", "0")] });
        }
        if s.title_page {
            w.empty("w:titlePg", &[]);
        }
        if s.text_direction.is_turned() || s.text_direction_set {
            w.val("w:textDirection", s.text_direction.ooxml());
        }
        if s.rtl {
            w.empty("w:bidi", &[]);
        }
        if let Some(g) = &s.doc_grid {
            let mut a = vec![("w:linePitch", twips(g.line_pitch()))];
            if g.kind != doc4me_doc::section::DocGridType::Default {
                a.insert(0, ("w:type", g.kind.ooxml().to_string()));
            }
            if g.char_space != 0 {
                let cs = g.char_space.clamp(-doc4me_doc::section::MAX_CHAR_SPACE, doc4me_doc::section::MAX_CHAR_SPACE);
                a.push(("w:charSpace", n(cs as i64)));
            }
            let refs: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
            w.empty("w:docGrid", &refs);
        }
    }
}

/// A shape's `cNvPr`/`docPr` name: ink is "Ink <pen> <id>" (and "#<order>" when its drawing
/// order is known), which reading looks for.
fn shape_name(kind: ShapeKind, freeform: Option<&doc4me_doc::freeform::Freeform>, id: &str) -> String {
    let f = freeform.filter(|_| kind == ShapeKind::Freeform);
    match (f.and_then(|f| f.ink), f.and_then(|f| f.order)) {
        // The drawing order rides along for Ink Replay: `Ink Pen 3 #12`.
        (Some(tool), Some(n)) => format!("Ink {} {id} #{n}", ink_name(tool)),
        (Some(tool), None) => format!("Ink {} {id}", ink_name(tool)),
        (None, _) => format!("Shape {id}"),
    }
}

fn ink_name(tool: doc4me_doc::freeform::InkTool) -> &'static str {
    match tool {
        doc4me_doc::freeform::InkTool::Pen => "Pen",
        doc4me_doc::freeform::InkTool::Pencil => "Pencil",
        doc4me_doc::freeform::InkTool::Highlighter => "Highlighter",
    }
}

/// A freeform's geometry as DrawingML custom geometry (`a:custGeom`): each path in EMUs of its
/// own coordinate space (the shape's size when it has none), from `a:moveTo` along `a:lnTo`.
fn cust_geom(w: &mut W, f: &doc4me_doc::freeform::Freeform, sw: f32, sh: f32) {
    let (pw, ph) = (if f.w > 0.0 { f.w } else { sw.max(0.0) }, if f.h > 0.0 { f.h } else { sh.max(0.0) });
    w.open("a:custGeom", &[]);
    w.empty("a:avLst", &[]);
    w.empty("a:gdLst", &[]);
    w.empty("a:ahLst", &[]);
    w.empty("a:cxnLst", &[]);
    w.empty("a:rect", &[("l", "0"), ("t", "0"), ("r", "r"), ("b", "b")]);
    w.open("a:pathLst", &[]);
    let pt = |w: &mut W, tag: &str, [x, y]: [f32; 2]| {
        w.open(tag, &[]);
        w.empty("a:pt", &[("x", &emu(x)), ("y", &emu(y))]);
        w.close(tag);
    };
    for p in f.paths.iter().take(doc4me_doc::freeform::MAX_PATHS) {
        let mut attrs = vec![("w", emu(pw)), ("h", emu(ph))];
        if !p.closed || f.is_ink() {
            attrs.push(("fill", "none".to_string()));
        }
        let attrs: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
        w.open("a:path", &attrs);
        for (i, xy) in p.pts.iter().take(doc4me_doc::freeform::MAX_POINTS).enumerate() {
            pt(w, if i == 0 { "a:moveTo" } else { "a:lnTo" }, *xy);
        }
        // A tap: a zero-length line, so it shows as a dot.
        if let (1, Some(xy)) = (p.pts.len(), p.pts.first()) {
            pt(w, "a:lnTo", *xy);
        }
        if p.closed {
            w.empty("a:close", &[]);
        }
        w.close("a:path");
    }
    w.close("a:pathLst");
    w.close("a:custGeom");
}

/// A shape's `a:effectLst` (ECMA-376 Part 1 §20.1.8.26), children in schema order.
/// A line's arrowheads (`a:headEnd`, `a:tailEnd`, ECMA-376 §20.1.8.38 / §20.1.8.57).
fn arrow_ends(w: &mut W, extra: &doc4me_doc::connector::ShapeExtra) {
    for (on, tag, style) in [(extra.arrow_start, "a:headEnd", extra.start_style), (extra.arrow_end, "a:tailEnd", extra.end_style)] {
        if !on {
            continue;
        }
        // Medium is the default size.
        let mut attrs = vec![("type", style.kind.ooxml())];
        attrs.extend([("w", style.width), ("len", style.length)].into_iter().filter(|(_, v)| *v != Default::default()).map(|(k, v)| (k, v.ooxml())));
        w.empty(tag, &attrs);
    }
}

/// A preset text warp (`a:prstTxWarp`, ECMA-376 §20.1.9.19) with its adjust values.
fn text_warp(w: &mut W, warp: &doc4me_doc::wordart::TextWarp) {
    w.open("a:prstTxWarp", &[("prst", &warp.preset)]);
    if warp.adj.is_empty() {
        w.empty("a:avLst", &[]);
    } else {
        w.open("a:avLst", &[]);
        for (name, v) in &warp.adj {
            w.empty("a:gd", &[("name", name), ("fmla", &format!("val {v}"))]);
        }
        w.close("a:avLst");
    }
    w.close("a:prstTxWarp");
}

fn effect_list(w: &mut W, effects: &ShapeEffects) {
    let fx = effects.sanitized();
    if fx.is_empty() {
        return;
    }
    let color = |w: &mut W, c: Rgb, transparency: f32| {
        let alpha = n(((100.0 - transparency.clamp(0.0, 100.0)) * 1000.0).round() as i64);
        w.open("a:srgbClr", &[("val", &c.hex())]);
        w.empty("a:alpha", &[("val", &alpha)]);
        w.close("a:srgbClr");
    };
    w.open("a:effectLst", &[]);
    if let Some(g) = fx.glow {
        w.open("a:glow", &[("rad", &emu(g.size))]);
        color(w, g.color, g.transparency);
        w.close("a:glow");
    }
    if let Some(s) = fx.shadow {
        let dir = n((s.angle * 60_000.0).round() as i64);
        // Anchor scaling at the corner the shadow falls away from (no scaling is written, so
        // this only matters to editors that resize it).
        let (dx, dy) = s.offset();
        let algn = match (dy > 0.01, dy < -0.01, dx > 0.01, dx < -0.01) {
            (true, _, true, _) => "tl",
            (true, _, _, true) => "tr",
            (true, _, _, _) => "t",
            (_, true, true, _) => "bl",
            (_, true, _, true) => "br",
            (_, true, _, _) => "b",
            (_, _, true, _) => "l",
            (_, _, _, true) => "r",
            _ => "ctr",
        };
        w.open(
            "a:outerShdw",
            &[
                ("blurRad", &emu(s.blur)),
                ("dist", &emu(s.distance)),
                ("dir", &dir),
                ("algn", algn),
                ("rotWithShape", if s.rot_with_shape { "1" } else { "0" }),
            ],
        );
        color(w, s.color, s.transparency);
        w.close("a:outerShdw");
    }
    if let Some(r) = fx.soft_edge {
        w.empty("a:softEdge", &[("rad", &emu(r))]);
    }
    w.close("a:effectLst");
}

fn xfrm(w: &mut W, (x, y): (f32, f32), cw: f32, ch: f32, spin: doc4me_geom::Spin) {
    w.open("a:xfrm", &spin_attrs(spin).iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>());
    w.empty("a:off", &[("x", &emu(x)), ("y", &emu(y))]);
    w.empty("a:ext", &[("cx", &emu(cw.max(0.0))), ("cy", &emu(ch.max(0.0)))]);
    w.close("a:xfrm");
}

/// An `a:xfrm` holding only a rotation and flips.
fn xfrm_spin_only(w: &mut W, spin: doc4me_geom::Spin) {
    w.empty("a:xfrm", &spin_attrs(spin).iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>());
}

/// The `a:xfrm` attributes of a rotation and flips (ECMA-376 §20.1.7.6: `rot` in 60000ths of a
/// degree, clockwise), none for an unturned object.
pub(super) fn spin_attrs(spin: doc4me_geom::Spin) -> Vec<(&'static str, String)> {
    let mut a = Vec::new();
    let rot = (doc4me_geom::normalize_degrees(spin.deg) as f64 * 60_000.0).round() as i64 % 21_600_000;
    if rot != 0 {
        a.push(("rot", rot.to_string()));
    }
    if spin.flip_h {
        a.push(("flipH", "1".to_string()));
    }
    if spin.flip_v {
        a.push(("flipV", "1".to_string()));
    }
    a
}

/// One `w:r` with `props`, holding what `f` writes (a field character or code).
fn field_run(w: &mut W, props: &CharProps, f: &dyn Fn(&mut W)) {
    w.open("w:r", &[]);
    rpr(w, props);
    f(w);
    w.close("w:r");
}

/// Word's Table of Contents content control, which gives the TOC its frame and Update Table.
const TOC_SDT_OPEN: &str =
    r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent>"#;

fn is_toc(instr: &str) -> bool {
    instr.split_whitespace().next().is_some_and(|k| k.eq_ignore_ascii_case("TOC"))
}

/// The body blocks the writer would put in a table of contents' content control.
pub(crate) fn written_toc_span(bl: &Blocks) -> Option<(usize, usize)> {
    toc_span(bl).filter(|(start, _)| !super::sdt::plan(bl).covers(*start))
}

/// The engine's TOC: a paragraph holding an empty `TOC` field, then its TOC-styled entries.
/// Returns (heading, last entry) so the field can be written spanning the entries, as Word does.
/// The heading may end a section: entries in columns follow a continuous break.
fn toc_span(bl: &Blocks) -> Option<(usize, usize)> {
    let start = bl.iter().position(|b| {
        b.as_para()
            .is_some_and(|p| p.objects.iter().any(|o| matches!(o, InlineObject::Field { instr, result, .. } if is_toc(instr) && result.is_empty())))
    })?;
    let entries = bl[start + 1..]
        .iter()
        .take_while(|b| {
            b.as_para().is_some_and(|p| p.section.is_none() && p.props.style.as_deref().is_some_and(|st| st.starts_with("TOC") && st != "TOCHeading"))
        })
        .count();
    (entries > 0).then_some((start, start + entries))
}

/// The attributes of a field's begin marker, for one `locked` (`w:fldLock`) and marked stale
/// (`w:dirty`).
fn begin_attrs((locked, dirty): (bool, bool)) -> Vec<(&'static str, &'static str)> {
    let mut attrs = vec![("w:fldCharType", "begin")];
    if locked {
        attrs.push(("w:fldLock", "1"));
    }
    if dirty {
        attrs.push(("w:dirty", "1"));
    }
    attrs
}

/// The end of a drawing: an anchored one's width and height as shares of the page or a margin
/// (`wp14:sizeRelH`, `wp14:sizeRelV`, [MS-ODRAWXML]) come last in it.
fn drawing_close(w: &mut W, float: &Float) {
    use doc4me_doc::para::SizeFrom;
    if float.wrap == Wrap::Inline {
        w.close("wp:inline");
        return;
    }
    for (rel, across) in [(float.rel_w, true), (float.rel_h, false)] {
        let Some(rel) = rel else { continue };
        let (tag, share) = if across { ("wp14:sizeRelH", "wp14:pctWidth") } else { ("wp14:sizeRelV", "wp14:pctHeight") };
        // Each direction has its own margins; the other direction's have no name there.
        let from = match (rel.from, across) {
            (SizeFrom::Margin, _) => "margin",
            (SizeFrom::Page, _) => "page",
            (SizeFrom::LeftMargin, true) => "leftMargin",
            (SizeFrom::RightMargin, true) => "rightMargin",
            (SizeFrom::TopMargin, false) => "topMargin",
            (SizeFrom::BottomMargin, false) => "bottomMargin",
            (SizeFrom::InsideMargin, _) => "insideMargin",
            (SizeFrom::OutsideMargin, _) => "outsideMargin",
            _ => "page",
        };
        w.open(tag, &[("relativeFrom", from)]);
        w.leaf(share, &[], &rel.pct.min(1_000_000).to_string());
        w.close(tag);
    }
    w.close("wp:anchor");
}

/// A drawing's `wp:docPr` (or a group member's `pic:cNvPr`/`wps:cNvPr`, ECMA-376
/// `CT_NonVisualDrawingProps`) with its alt text `descr`, its title, and the decorative mark as
/// the `adec:decorative` extension ([MS-ODRAWXML]). A description that is only the title (read
/// from a file with no description) is not written twice.
const SHAPE_LOCKS: &[(&str, &str)] = &[
    ("noRot", "1"),
    ("noMove", "1"),
    ("noResize", "1"),
    ("noEditPoints", "1"),
    ("noAdjustHandles", "1"),
    ("noChangeArrowheads", "1"),
    ("noChangeShapeType", "1"),
    ("noTextEdit", "1"),
];

fn frame_locks(w: &mut W, locked: bool) {
    if locked {
        w.open("wp:cNvGraphicFramePr", &[]);
        w.empty("a:graphicFrameLocks", &[("noMove", "1"), ("noResize", "1"), ("noDrilldown", "1")]);
        w.close("wp:cNvGraphicFramePr");
    } else {
        w.empty("wp:cNvGraphicFramePr", &[]);
    }
}

pub(super) fn nv_props(w: &mut W, tag: &str, id: &str, name: &str, descr: &str, float: &Float, link: Option<&str>) {
    let alt = &float.alt;
    let mut attrs = vec![("id", id), ("name", name)];
    if descr != alt.title || descr.is_empty() {
        attrs.push(("descr", descr));
    }
    if !alt.title.is_empty() {
        attrs.push(("title", alt.title.as_str()));
    }
    if float.hidden {
        attrs.push(("hidden", "1"));
    }
    if !alt.decorative && link.is_none() {
        w.empty(tag, &attrs);
        return;
    }
    w.open(tag, &attrs);
    if let Some(rid) = link {
        w.empty("a:hlinkClick", &[("xmlns:a", "http://schemas.openxmlformats.org/drawingml/2006/main"), ("r:id", rid)]);
    }
    if alt.decorative {
        w.open("a:extLst", &[]);
        w.open("a:ext", &[("uri", crate::xml::DECORATIVE_EXT)]);
        w.empty("adec:decorative", &[("xmlns:adec", crate::xml::DECORATIVE_NS), ("val", "1")]);
        w.close("a:ext");
        w.close("a:extLst");
    }
    w.close(tag);
}

/// A DrawingML `a:solidFill` in `c`, or `a:noFill`.
fn solid_fill(w: &mut W, c: Option<doc4me_doc::props::Rgb>) {
    match c {
        Some(c) => {
            w.open("a:solidFill", &[]);
            w.empty("a:srgbClr", &[("val", &c.hex())]);
            w.close("a:solidFill");
        }
        None => w.empty("a:noFill", &[]),
    }
}

/// The children of a `w:footnotePr` / `w:endnotePr` in schema order (`w:pos`, `w:numFmt`,
/// `w:numStart`, `w:numRestart`; ECMA-376 §17.11.11), for the fields that are set.
pub(super) fn note_pr_inner(w: &mut W, pr: &NoteProps) {
    if let Some(p) = pr.pos {
        w.val("w:pos", p.ooxml());
    }
    if let Some(f) = pr.num_fmt {
        w.val("w:numFmt", f.ooxml());
    }
    if let Some(n) = pr.num_start {
        w.val("w:numStart", &n.clamp(1, doc4me_doc::section::MAX_NOTE_START).to_string());
    }
    if let Some(r) = pr.num_restart {
        w.val("w:numRestart", r.ooxml());
    }
}

/// An outline's dashes: a preset, or the file's own dashes and gaps.
fn line_dash(w: &mut W, dash: &doc4me_doc::connector::LineDash) {
    use doc4me_doc::connector::{LineDash, MAX_DASH_STOPS};
    match dash {
        LineDash::Solid => {}
        LineDash::Custom(stops) if stops.is_empty() => {}
        LineDash::Custom(stops) => {
            w.open("a:custDash", &[]);
            for (d, sp) in stops.iter().take(MAX_DASH_STOPS) {
                w.empty("a:ds", &[("d", &d.to_string()), ("sp", &sp.to_string())]);
            }
            w.close("a:custDash");
        }
        preset => w.empty("a:prstDash", &[("val", preset.ooxml())]),
    }
}

/// A shape's gradient (`a:gradFill`, ECMA-376 §20.1.8.33).
fn gradient_fill(w: &mut W, g: &doc4me_doc::fill::Gradient) {
    use doc4me_doc::fill::{GradientFlip, GradientKind, PathShape};
    let pct = |v: f32| n((f64::from(v) * 1000.0).round() as i64);
    let rect = |w: &mut W, name: &str, [l, t, r, b]: [f32; 4]| {
        w.empty(name, &[("l", &pct(l)), ("t", &pct(t)), ("r", &pct(r)), ("b", &pct(b))]);
    };
    let turns = if g.rot_with_shape { "1" } else { "0" };
    let flip = match g.flip {
        GradientFlip::None => None,
        GradientFlip::X => Some("x"),
        GradientFlip::Y => Some("y"),
        GradientFlip::Xy => Some("xy"),
    };
    match flip {
        Some(f) => w.open("a:gradFill", &[("flip", f), ("rotWithShape", turns)]),
        None => w.open("a:gradFill", &[("rotWithShape", turns)]),
    }
    w.open("a:gsLst", &[]);
    for s in &g.stops {
        w.open("a:gs", &[("pos", &pct(s.pos))]);
        if s.transparency > 0.0 {
            w.open("a:srgbClr", &[("val", &s.color.hex())]);
            w.empty("a:alpha", &[("val", &pct(100.0 - s.transparency))]);
            w.close("a:srgbClr");
        } else {
            w.empty("a:srgbClr", &[("val", &s.color.hex())]);
        }
        w.close("a:gs");
    }
    w.close("a:gsLst");
    match g.kind {
        GradientKind::Linear { angle, scaled } => {
            let ang = n((f64::from(angle) * 60_000.0).round().clamp(0.0, 21_599_999.0) as i64);
            w.empty("a:lin", &[("ang", &ang), ("scaled", if scaled { "1" } else { "0" })]);
        }
        GradientKind::Path { shape, focus } => {
            let path = match shape {
                PathShape::Circle => "circle",
                PathShape::Rect => "rect",
                PathShape::Shape => "shape",
            };
            w.open("a:path", &[("path", path)]);
            rect(w, "a:fillToRect", focus);
            w.close("a:path");
        }
    }
    if let Some(t) = g.tile {
        rect(w, "a:tileRect", t);
    }
    w.close("a:gradFill");
}

/// Is kept ink `src` in a form the drawing-level writer writes: its `a:graphic`, a direct run-level
/// `w:contentPart`, or an `mc:AlternateContent` whose choice holds a drawing (not a group member's
/// bare `w14:contentPart`, nor one in `mc:AlternateContent` with a `pic:pic` fallback)?
fn standalone_ink(src: &doc4me_doc::graphic::Embedded) -> bool {
    match crate::xml::parse(src.xml.as_bytes()) {
        Ok(root) => match root.name.as_str() {
            "a:graphic" | "w:contentPart" => true,
            "mc:AlternateContent" => root.child("mc:Choice").and_then(|c| c.child("w:drawing")).is_some_and(|d| d.find("a:graphic").is_some()),
            _ => false,
        },
        Err(_) => false,
    }
}

/// The VML element that draws a shape kind, for the kinds VML has one for.
fn vml_tag(kind: ShapeKind) -> Option<&'static str> {
    match kind {
        ShapeKind::Rectangle | ShapeKind::TextBox => Some("v:rect"),
        ShapeKind::RoundedRectangle => Some("v:roundrect"),
        ShapeKind::Ellipse => Some("v:oval"),
        _ => None,
    }
}

/// A floating object's anchor as VML names it (`mso-position-horizontal-relative`, `-vertical-`).
fn vml_rel(a: Anchor, horiz: bool) -> &'static str {
    match (a, horiz) {
        (Anchor::Margin, _) => "margin",
        (Anchor::Page, _) => "page",
        (Anchor::InsideMargin, _) => "inner-margin-area",
        (Anchor::OutsideMargin, _) => "outer-margin-area",
        (Anchor::LeftMargin, true) => "left-margin-area",
        (Anchor::RightMargin, true) => "right-margin-area",
        (Anchor::Character, true) => "char",
        (Anchor::TopMargin, false) => "top-margin-area",
        (Anchor::BottomMargin, false) => "bottom-margin-area",
        (Anchor::Line, false) => "line",
        _ => "text",
    }
}
