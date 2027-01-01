//! Layout › Orientation › Rotate This Page: turns the page the caret is on, and only that page. The section
//! breaks at both of its ends are put in by the command, and taken out again when the page is
//! turned back. In the file it is an ordinary section, so the page is turned in Word too.
//! Ported from KhianKrub (Chanon Sarasuk, MIT OR Apache-2.0).
//!
//! A table that runs on over several pages is never cut: every page it covers turns together.

use doc4me_doc::para::{PAGE_BREAK, Paragraph};
use doc4me_doc::props::{LineSpacing, NumRef, ParaProps};
use doc4me_doc::section::{SectionProps, SectionStart, TurnBreak};
use doc4me_doc::{Block, Document, Path, Pos, StoryRef};
use doc4me_layout::{DocLayout, Placed};
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("layout.rotatePage", "Rotate This Page", "Layout › Page Setup › Orientation", run)
            .params(
                r#"{"value"?: "landscape|portrait" (default: the other way round)} — turns only the caret's page (Print Layout), putting in the section breaks around it; turning it back takes them out. A table running over several pages turns them all → {"pages": [first, last] (0-based), "landscape": bool}"#,
            )
            .when(can_turn),
    ]
}

fn can_turn(s: &Session) -> Option<&'static str> {
    if s.view.read_mode || s.view.mode != doc4me_layout::ViewMode::Print {
        Some("pages are turned in Print Layout")
    } else if s.doc.settings.book_fold {
        Some("a booklet's pages can't be turned one by one")
    } else {
        None
    }
}

#[cfg(test)]
/// What Rotate This Page would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Preview {
    /// The pages that would turn (0-based, inclusive).
    first: usize,
    last: usize,
    /// Whether they would lie landscape.
    landscape: bool,
    /// How many pages their text takes once turned.
    pages_after: usize,
}

/// Where a page's text starts in the body.
#[derive(Clone, Copy, Debug)]
struct Start {
    block: usize,
    off: usize,
    /// The left indent of the numbered paragraph the page starts inside.
    list_indent: Option<f32>,
    /// The page starts inside a table that began on this earlier page.
    table_from: Option<usize>,
}

struct Plan {
    first: usize,
    last: usize,
    landscape: bool,
    work: Work,
}

enum Work {
    /// Cut these pages out of their section(s): from `start` up to `end` (none: the last page).
    Cut { start: Start, end: Option<Start> },
    /// Turn back the sections (`from..=to`) that an earlier turn cut out.
    Back { from: usize, to: usize },
}

/// Where each page's body text starts. A caption or heading row repeated on the pages a table
/// runs on to is not a start: positions only go forward.
fn page_starts(l: &DocLayout) -> Vec<Option<Start>> {
    let mut high: Option<(usize, usize)> = None;
    let mut tables: std::collections::HashMap<usize, usize> = Default::default();
    let mut out = Vec::with_capacity(l.pages.len());
    for (pi, page) in l.pages.iter().enumerate() {
        let (mut best, mut top): (Option<Start>, _) = (None, high);
        for it in &page.items {
            let s = match it {
                Placed::Lines { story: StoryRef::Body, path, para, l0, l1, .. } if path.0.len() == 1 && l0 < l1 => {
                    let Some(line) = para.lines.get(*l0) else { continue };
                    let list_indent = (para.label.is_some() || para.rp.numbering.is_some()).then_some(para.rp.indent_left);
                    Start { block: path.last(), off: line.start, list_indent, table_from: None }
                }
                Placed::Cell { story: StoryRef::Body, table, .. } => {
                    let Some(block) = table.0.first().map(|b| *b as usize) else { continue };
                    let from = *tables.entry(block).or_insert(pi);
                    Start { block, off: 0, list_indent: None, table_from: (from < pi).then_some(from) }
                }
                _ => continue,
            };
            let at = (s.block, s.off);
            let behind = if s.table_from.is_some() { high.is_some_and(|h| at.0 < h.0) } else { high.is_some_and(|h| at <= h) };
            if behind {
                continue;
            }
            if best.is_none_or(|b| at < (b.block, b.off)) {
                best = Some(s);
            }
            top = top.max(Some(at));
        }
        high = top;
        out.push(best);
    }
    out
}

/// The page the caret is on.
fn caret_page(s: &mut Session, l: &DocLayout) -> usize {
    let page = match super::hf::context(s) {
        Some(c) => Some(c.page),
        None => l.caret_on(&s.sel.focus, s.page_hint).map(|c| c.page),
    };
    page.unwrap_or(s.page_hint).min(l.pages.len().saturating_sub(1))
}

fn plan(s: &mut Session, value: Option<bool>) -> Result<Plan, CmdError> {
    let Some(l) = super::page_number::print_layout(s) else {
        return Err(CmdError::Disabled("pages are turned in Print Layout".into()));
    };
    if s.doc.settings.book_fold {
        return Err(CmdError::Disabled("a booklet's pages can't be turned one by one".into()));
    }
    let page = caret_page(s, &l);
    let pg = l.pages.get(page).ok_or_else(|| CmdError::Failed("no page to turn".into()))?;
    let landscape = value.unwrap_or(pg.w - pg.markup <= pg.h);

    // A page turned before: its whole section goes back, however many pages it takes now.
    let sections = s.doc.sections();
    if sections.get(pg.section).is_some_and(|(_, x)| x.turned && x.landscape != landscape) {
        let turned = |i: usize| sections.get(i).is_some_and(|(_, x)| x.turned);
        let joined = |i: usize| sections.get(i).is_some_and(|(_, x)| x.turn_break.is_none());
        let (mut from, mut to) = (pg.section, pg.section);
        while from > 0 && joined(from) && turned(from - 1) {
            from -= 1;
        }
        while turned(to + 1) && joined(to + 1) {
            to += 1;
        }
        let on = |p: &doc4me_layout::Page| (from..=to).contains(&p.section);
        let first = l.pages.iter().position(on).unwrap_or(page);
        let last = l.pages.iter().rposition(on).unwrap_or(page);
        return Ok(Plan { first, last, landscape, work: Work::Back { from, to } });
    }

    let starts = page_starts(&l);
    let at = |p: usize| starts.get(p).copied().flatten();
    let mut first = page;
    let mut start = at(first).ok_or_else(|| CmdError::Disabled("there is no text on this page".into()))?;
    // The table's first page comes before this one, so this ends.
    while let Some(p) = start.table_from.filter(|p| *p < first) {
        first = p;
        start = at(p).ok_or_else(|| CmdError::Disabled("there is no text on this page".into()))?;
    }
    let mut last = page;
    let end = loop {
        match (last + 1..l.pages.len()).find_map(|p| at(p).map(|s| (p, s))) {
            Some((p, s)) if s.table_from.is_some() => last = p,
            Some((_, s)) => break Some(s),
            None => {
                last = l.pages.len().saturating_sub(1);
                break None;
            }
        }
    };
    Ok(Plan { first, last, landscape, work: Work::Cut { start, end } })
}

/// Body positions that move with the text around them.
struct Carets<'a>(&'a mut [Pos]);

impl Carets<'_> {
    fn each(&mut self, f: impl Fn(usize, usize) -> (usize, usize)) {
        for c in self.0.iter_mut().filter(|c| c.story == StoryRef::Body) {
            let top = c.path.0.len() == 1;
            let Some(b) = c.path.0.first_mut() else { continue };
            let (nb, no) = f(*b as usize, if top { c.off } else { 0 });
            *b = u32::try_from(nb).unwrap_or(*b);
            if top {
                c.off = no;
            }
        }
    }
    fn split(&mut self, k: usize, off: usize) {
        self.each(|b, o| match b {
            _ if b > k => (b + 1, o),
            _ if b == k && o >= off => (b + 1, o - off),
            _ => (b, o),
        });
    }
    fn join(&mut self, k: usize, len: usize) {
        self.each(|b, o| match b {
            _ if b == k + 1 => (k, o.saturating_add(len)),
            _ if b > k => (b - 1, o),
            _ => (b, o),
        });
    }
}

fn no_section() -> CmdError {
    CmdError::Failed("the page's section wasn't found".into())
}

/// The section that carries on from one with props `x`: a new page, its headers, footers and
/// page numbers going on.
fn carry_on(x: &SectionProps, kind: TurnBreak) -> SectionProps {
    SectionProps {
        start: SectionStart::NextPage,
        headers: Default::default(),
        footers: Default::default(),
        title_page: false,
        page_num_start: None,
        fmt_change: None,
        turned: false,
        turn_break: Some(kind),
        ..x.clone()
    }
}

/// Put a section break before the text at `at`. Returns the first block after it.
fn cut(doc: &mut Document, at: Start, carets: &mut Carets) -> Result<usize, CmdError> {
    let k = at.block;
    let mut off = at.off;
    let (end, next, kind) = if off == 0 {
        let Some(prev) = k.checked_sub(1) else { return Ok(k) };
        match doc.body.get(prev).map(|b| &**b) {
            Some(Block::Para(p)) if p.section.is_some() => {
                // A section starts here already; sheets of two shapes can't share a page.
                let x = doc.section_mut(k);
                if matches!(x.start, SectionStart::Continuous | SectionStart::NextColumn) {
                    x.start = SectionStart::NextPage;
                }
                return Ok(k);
            }
            Some(Block::Para(p)) => {
                let n = p.text.len();
                let broke = p.text.ends_with(PAGE_BREAK);
                if broke {
                    doc.para_mut(StoryRef::Body, &Path::top(prev))?.delete(n - PAGE_BREAK.len_utf8(), n)?;
                    carets.each(|b, o| if b == prev { (b, o.min(n - PAGE_BREAK.len_utf8())) } else { (b, o) });
                }
                (prev, k, if broke { TurnBreak::Page } else { TurnBreak::Plain })
            }
            _ => {
                // A section ends in a paragraph: a table needs one after it, as small as can be.
                let mut p = Paragraph::new();
                p.mark.size = Some(1.0);
                p.props = ParaProps {
                    space_before: Some(0.0),
                    space_after: Some(0.0),
                    line_spacing: Some(LineSpacing::Exactly(1.0)),
                    ..Default::default()
                };
                doc.insert_block(StoryRef::Body, &Path::top(k), Block::Para(p))?;
                carets.each(|b, o| if b >= k { (b + 1, o) } else { (b, o) });
                (k, k + 1, TurnBreak::Added)
            }
        }
    } else {
        let para = doc.para_mut(StoryRef::Body, &Path::top(k))?;
        let broke = para.text.get(..off).is_some_and(|t| t.ends_with(PAGE_BREAK));
        if broke {
            let from = off - PAGE_BREAK.len_utf8();
            para.delete(from, off)?;
            carets.each(|b, o| if b == k && o > from { (b, o.saturating_sub(PAGE_BREAK.len_utf8()).max(from)) } else { (b, o) });
            off = from;
        }
        doc.split_paragraph(&Pos::body(k, off))?;
        carets.split(k, off);
        // The rest goes on as the same paragraph: no first-line indent, gap or number again.
        let rest = doc.para_mut(StoryRef::Body, &Path::top(k + 1))?;
        rest.props.indent_first = Some(0.0);
        rest.props.indent_first_chars = None;
        rest.props.space_before = Some(0.0);
        rest.props.space_before_auto = None;
        rest.props.page_break_before = Some(false);
        if let Some(left) = at.list_indent {
            rest.props.numbering = Some(NumRef { num: 0, level: 0 });
            rest.props.indent_left = Some(left);
            rest.props.indent_left_chars = None;
        }
        rest.touch();
        (k, k + 1, if broke { TurnBreak::PageSplit } else { TurnBreak::Split })
    };
    let before = doc.section_mut(next).clone();
    *doc.section_mut(next) = carry_on(&before, kind);
    let para = doc.para_mut(StoryRef::Body, &Path::top(end))?;
    para.section = Some(Box::new(before));
    para.touch();
    Ok(next)
}

/// The last block of section `i`.
fn end_of(doc: &Document, i: usize) -> Option<usize> {
    doc.sections().get(i).map(|(e, _)| *e)
}

/// Turn section `i`. A table as wide as the text stays as wide as the text.
fn turn(doc: &mut Document, i: usize, landscape: bool, turned: bool) -> Result<(), CmdError> {
    let end = end_of(doc, i).ok_or_else(no_section)?;
    let from = i.checked_sub(1).and_then(|k| end_of(doc, k)).map_or(0, |e| e + 1);
    let x = doc.section_mut(end);
    let old = x.text_width();
    x.set_landscape(landscape);
    x.turned = turned;
    let (new, one_column) = (x.text_width(), x.columns.count <= 1);
    if !one_column || old <= 0.0 {
        return Ok(());
    }
    for b in from..=end {
        let fits = matches!(doc.body.get(b).map(|b| &**b), Some(Block::Table(t))
            if t.props.float.is_none() && t.props.width_pct.is_none() && spans(t.grid.iter().sum(), old));
        if !fits {
            continue;
        }
        let Ok(t) = doc.table_mut(StoryRef::Body, &Path::top(b)) else { continue };
        let k = new / old;
        t.grid.iter_mut().for_each(|w| *w *= k);
        t.props.width = t.props.width.map(|w| w * k);
        for row in &mut t.rows {
            for c in &mut row.cells {
                c.props.width = c.props.width.map(|w| w * k);
            }
        }
    }
    Ok(())
}

/// Whether a table `w` wide fills a column `col` wide. Word's own tables stand out by their
/// cell margins on both sides (about 11 pt).
fn spans(w: f32, col: f32) -> bool {
    w.is_finite() && (w - col).abs() <= (col * 0.02).max(12.0)
}

/// Take out the break after section `i` if Rotate This Page put it in and both sides are set up
/// alike again.
fn rejoin(doc: &mut Document, i: usize, carets: &mut Carets) -> Result<(), CmdError> {
    let sections = doc.sections();
    let (Some((end, a)), Some((_, b))) = (sections.get(i), sections.get(i + 1)) else { return Ok(()) };
    let (end, a, b) = (*end, (*a).clone(), (*b).clone());
    let Some(kind) = b.turn_break else { return Ok(()) };
    if a.turned != b.turned || carry_on(&a, kind) != (SectionProps { turned: false, fmt_change: None, ..b }) {
        return Ok(());
    }
    let next = end + 1;
    *doc.section_mut(next) = a;
    let path = Path::top(end);
    let para = doc.para_mut(StoryRef::Body, &path)?;
    para.section = None;
    para.touch();
    let (n, empty) = (para.text.len(), para.is_empty());
    if matches!(kind, TurnBreak::Page | TurnBreak::PageSplit) {
        let props = para.props_of_char(n.saturating_sub(1)).clone();
        para.insert_text(n, &PAGE_BREAK.to_string(), &props)?;
    }
    match kind {
        TurnBreak::Added if empty => {
            doc.remove_block(StoryRef::Body, &path)?;
            carets.each(|b, o| if b >= next { (b - 1, o) } else { (b, o) });
        }
        TurnBreak::Split | TurnBreak::PageSplit if matches!(doc.body.get(next).map(|b| &**b), Some(Block::Para(_))) => {
            let len = doc.para(StoryRef::Body, &path).map_or(0, |p| p.len());
            let (section, mark) = match doc.para(StoryRef::Body, &Path::top(next)) {
                Some(p) => (p.section.clone(), p.mark.clone()),
                None => return Ok(()),
            };
            doc.delete_range(&Pos::body(end, len), &Pos::body(next, 0))?;
            let para = doc.para_mut(StoryRef::Body, &path)?;
            (para.section, para.mark) = (section, mark);
            para.touch();
            carets.join(end, len);
        }
        _ => {}
    }
    Ok(())
}

/// Do `plan` on `doc`. Returns the sections (first, last) that hold the turned text.
fn apply(doc: &mut Document, plan: &Plan, carets: &mut [Pos]) -> Result<(usize, usize), CmdError> {
    let mut carets = Carets(carets);
    match plan.work {
        Work::Cut { start, end } => {
            // The far end first: the blocks before it keep their numbers.
            let end = end.map(|e| cut(doc, e, &mut carets)).transpose()?;
            let len = doc.body.len();
            let first = cut(doc, start, &mut carets)?;
            let last = match end {
                Some(e) => e.saturating_add(doc.body.len().saturating_sub(len)).saturating_sub(1),
                None => doc.body.len().saturating_sub(1),
            };
            let (a, b) = (doc.section_index_of(first), doc.section_index_of(last));
            for i in a..=b {
                turn(doc, i, plan.landscape, true)?;
            }
            Ok((a, b))
        }
        Work::Back { from, to } => {
            for i in from..=to {
                turn(doc, i, plan.landscape, false)?;
            }
            rejoin(doc, to, &mut carets)?;
            if let Some(i) = from.checked_sub(1) {
                rejoin(doc, i, &mut carets)?;
            }
            Ok((from, to))
        }
    }
}

/// What the command would do now, without doing it.
#[cfg(test)]
fn preview(s: &mut Session) -> Result<Preview, CmdError> {
    let plan = plan(s, None)?;
    let same = plan.last.saturating_sub(plan.first) + 1;
    let mut pages_after = same;
    if let Work::Cut { .. } = plan.work {
        let mut doc = s.doc.clone();
        let (a, b) = apply(&mut doc, &plan, &mut [])?;
        pages_after = Session::new(doc).layout().pages.iter().filter(|p| (a..=b).contains(&p.section)).count().max(1);
    }
    Ok(Preview { first: plan.first, last: plan.last, landscape: plan.landscape, pages_after })
}

fn run(s: &mut Session, v: &Value) -> CmdResult {
    let value = match p::str(v, "value") {
        None => None,
        Some("landscape") => Some(true),
        Some("portrait") => Some(false),
        Some(x) => return Err(CmdError::Params(format!("unknown value `{x}`: use landscape or portrait"))),
    };
    let plan = plan(s, value)?;
    let mut carets = [s.sel.anchor.clone(), s.sel.focus.clone()];
    let mut doc = s.doc.clone();
    apply(&mut doc, &plan, &mut carets)?;
    s.doc = doc;
    let [anchor, focus] = carets;
    s.sel = Selection { anchor, focus };
    Ok(json!({"pages": [plan.first, plan.last], "landscape": plan.landscape}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &mut Session, id: &str, v: Value) -> Value {
        s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
    }
    fn caret(s: &mut Session, block: usize, off: usize) {
        s.sel = Selection::caret(Pos::body(block, off));
    }
    /// Which pages lie landscape.
    fn shape(s: &mut Session) -> String {
        s.layout().pages.iter().map(|p| if p.w > p.h { 'L' } else { 'P' }).collect()
    }
    fn reopened(s: &Session) -> Session {
        let bytes = doc4me_docx::write(&s.doc).unwrap();
        Session::new(doc4me_docx::read(&bytes).unwrap())
    }
    /// `n` numbered lines, one paragraph each: 612 × 792 pages hold a few dozen.
    fn lines(n: usize) -> Session {
        Session::new(Document::from_text(&(0..n).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n")))
    }
    fn first_on(s: &mut Session, page: usize) -> (usize, usize) {
        let l = s.layout();
        page_starts(&l)[page].map(|s| (s.block, s.off)).unwrap()
    }

    /// The middle page of three turns, alone; back again leaves the document as it was, also
    /// after saving and opening; one undo takes the turn back.
    #[test]
    fn a_middle_page_turns_alone_and_back() {
        let mut s = lines(50);
        let before = s.doc.clone();
        assert_eq!(shape(&mut s), "PPP");
        let (k, _) = first_on(&mut s, 1);
        caret(&mut s, k + 2, 3);
        let v = preview(&mut s).unwrap();
        assert_eq!((v.first, v.last, v.landscape), (1, 1, true));
        assert!(v.pages_after >= 2, "a full page is too tall for one landscape page");
        assert_eq!(s.doc, before, "a preview changes nothing");
        run(&mut s, "layout.rotatePage", json!({}));
        let got = shape(&mut s);
        assert!(got.starts_with(&format!("P{}P", "L".repeat(v.pages_after))), "{got}");
        assert_eq!(s.sel.focus, Pos::body(k + 2, 3));
        assert_eq!(first_on(&mut s, 1), (k, 0), "the page starts with the same line");
        let mut again = reopened(&s);
        assert_eq!(shape(&mut again), got);
        // From any of the pages its text now takes.
        for d in [&mut s, &mut again] {
            let (b, _) = first_on(d, v.pages_after);
            caret(d, b, 0);
            let back = preview(d).unwrap();
            assert_eq!((back.first, back.last, back.landscape), (1, v.pages_after, false));
            run(d, "layout.rotatePage", json!({}));
            assert_eq!(shape(d), "PPP");
            assert_eq!(d.doc.sections().len(), 1);
            assert_eq!(d.doc.plain_text(StoryRef::Body), before.plain_text(StoryRef::Body));
        }
        assert!(s.undo());
        assert_eq!(shape(&mut s), got);
        assert!(s.undo());
        assert_eq!(s.doc, before);
    }

    #[test]
    fn the_first_the_last_and_the_only_page_turn() {
        let mut s = lines(50);
        caret(&mut s, 0, 0);
        run(&mut s, "layout.rotatePage", json!({}));
        assert!(shape(&mut s).starts_with('L') && shape(&mut s).ends_with("PP"), "{}", shape(&mut s));
        assert_eq!(s.doc.sections().len(), 2);
        run(&mut s, "layout.rotatePage", json!({}));
        assert_eq!((shape(&mut s).as_str(), s.doc.sections().len()), ("PPP", 1));
        caret(&mut s, 49, 0);
        run(&mut s, "layout.rotatePage", json!({}));
        assert!(shape(&mut s).starts_with("PPL"), "{}", shape(&mut s));
        run(&mut s, "layout.rotatePage", json!({"value": "portrait"}));
        assert_eq!((shape(&mut s).as_str(), s.doc.sections().len()), ("PPP", 1));
        let mut one = lines(3);
        run(&mut one, "layout.rotatePage", json!({}));
        assert_eq!((shape(&mut one).as_str(), one.doc.sections().len()), ("L", 1));
        run(&mut one, "layout.rotatePage", json!({}));
        assert_eq!(shape(&mut one), "P");
    }

    /// Pages split by page breaks: the section break takes the page break's place, so no empty
    /// page appears, and it comes back.
    #[test]
    fn page_breaks_leave_no_empty_page() {
        for word_like in [false, true] {
            let mut s = Session::new(if word_like {
                // As Word writes Ctrl+Enter: the break in the middle of a paragraph.
                Document::from_text("one\u{c}two\u{c}three")
            } else {
                Document::from_text("one\u{c}\ntwo\u{c}\nthree")
            });
            assert_eq!(shape(&mut s), "PPP");
            let before = s.doc.clone();
            let (k, off) = first_on(&mut s, 1);
            caret(&mut s, k, off + 1);
            assert_eq!(preview(&mut s).unwrap(), Preview { first: 1, last: 1, landscape: true, pages_after: 1 });
            run(&mut s, "layout.rotatePage", json!({}));
            assert_eq!(shape(&mut s), "PLP", "word_like {word_like}");
            assert_eq!(shape(&mut reopened(&s)), "PLP");
            let c = s.sel.focus.clone();
            assert_eq!(s.doc.para_at(&c).unwrap().text[c.off..].chars().next(), Some('w'), "the caret stays in the word");
            run(&mut s, "layout.rotatePage", json!({}));
            assert_eq!(shape(&mut s), "PPP");
            assert_eq!(s.doc.plain_text(StoryRef::Body), before.plain_text(StoryRef::Body));
            assert_eq!(s.doc.body.len(), before.body.len());
            assert_eq!(s.sel.focus, Pos::body(k, off + 1));
        }
    }

    /// A paragraph over two pages is split where the page ends: the rest has no first-line
    /// indent and no number of its own, and turning back joins it with its formatting.
    #[test]
    fn a_paragraph_over_the_page_end_is_split_and_joined() {
        let long = "words that go on ".repeat(900);
        let mut s = Session::new(Document::from_text(&format!("{long}\nend")));
        run(&mut s, "select.all", json!({}));
        run(&mut s, "para.indents", json!({"first": 36.0}));
        run(&mut s, "para.numbering", json!({}));
        let before = s.doc.clone();
        let (k, off) = first_on(&mut s, 1);
        assert!(k == 0 && off > 0);
        caret(&mut s, 0, off + 5);
        run(&mut s, "layout.rotatePage", json!({}));
        assert!(shape(&mut s).starts_with("PL"), "{}", shape(&mut s));
        assert_eq!(s.sel.focus, Pos::body(1, 5));
        let rest = s.doc.body[1].as_para().unwrap();
        assert_eq!((rest.props.indent_first, rest.props.numbering.map(|n| n.num)), (Some(0.0), Some(0)));
        run(&mut s, "layout.rotatePage", json!({}));
        assert_eq!(s.doc.plain_text(StoryRef::Body), before.plain_text(StoryRef::Body));
        assert_eq!(s.doc.body[0].as_para().unwrap().props, before.body[0].as_para().unwrap().props);
        assert_eq!((s.doc.body.len(), s.doc.sections().len()), (2, 1));
        assert_eq!(s.sel.focus, Pos::body(0, off + 5));
    }

    /// A table as wide as the text grows with the page and shrinks back; a table over several
    /// pages turns them all and is never cut; a table right before the page gets a tiny
    /// paragraph after it for the break.
    #[test]
    fn tables_fit_the_turned_page_and_stay_whole() {
        let mut s = Session::new(Document::from_text("one\u{c}\ntwo\u{c}\nthree"));
        caret(&mut s, 1, 0);
        run(&mut s, "insert.table", json!({"rows": 2, "cols": 4}));
        let width = |s: &Session| s.doc.body.iter().find_map(|b| b.as_table()).unwrap().grid.iter().sum::<f32>();
        let was = width(&s);
        assert_eq!(shape(&mut s), "PPP");
        run(&mut s, "layout.rotatePage", json!({}));
        assert_eq!(shape(&mut s), "PLP");
        assert!((width(&s) - (792.0 - 144.0)).abs() < 12.0, "{}", width(&s));
        run(&mut s, "layout.rotatePage", json!({}));
        assert!((width(&s) - was).abs() < 0.1);

        let mut s = Session::new(Document::from_text("intro\nafter"));
        caret(&mut s, 1, 0);
        run(&mut s, "insert.table", json!({"rows": 120, "cols": 3}));
        let tables = s.doc.body.iter().filter(|b| b.as_table().is_some()).count();
        let pages = s.layout().pages.len();
        assert!(pages >= 3);
        let last = s.doc.body.len() - 1;
        caret(&mut s, last, 0);
        let v = preview(&mut s).unwrap();
        assert_eq!((v.first, v.last), (0, pages - 1), "the whole table");
        run(&mut s, "layout.rotatePage", json!({}));
        assert_eq!(s.doc.body.iter().filter(|b| b.as_table().is_some()).count(), tables);
        assert!(!shape(&mut s).contains('P'));

        // The table ends exactly where the next page starts.
        let mut s = Session::new(Document::from_text("two\u{c}\nthree"));
        caret(&mut s, 0, 0);
        run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
        let t = s.doc.body.iter().position(|b| b.as_table().is_some()).unwrap();
        while s.doc.body.len() > t + 2 {
            s.doc.remove_block(StoryRef::Body, &Path::top(t + 1)).unwrap();
        }
        s.doc.para_mut(StoryRef::Body, &Path::top(t + 1)).unwrap().props.page_break_before = Some(true);
        s.touch();
        assert_eq!(shape(&mut s), "PP");
        let blocks = s.doc.body.len();
        caret(&mut s, t + 1, 0);
        run(&mut s, "layout.rotatePage", json!({}));
        assert_eq!((shape(&mut s).as_str(), s.doc.body.len()), ("PL", blocks + 1));
        assert_eq!(s.sel.focus, Pos::body(t + 2, 0));
        run(&mut s, "layout.rotatePage", json!({}));
        assert_eq!((shape(&mut s).as_str(), s.doc.body.len()), ("PP", blocks));
    }

    /// Headers, footers and page numbers go on over the turned page, and Different First Page
    /// stays with the section's own first page.
    #[test]
    fn headers_and_page_numbers_go_on() {
        let mut s = lines(50);
        run(&mut s, "insert.header", json!({}));
        run(&mut s, "text.insert", json!({"text": "Head"}));
        run(&mut s, "insert.closeHeader", json!({}));
        run(&mut s, "layout.differentFirstPage", json!({"value": true}));
        run(&mut s, "layout.pageNumberFormat", json!({"start": 5}));
        let (k, _) = first_on(&mut s, 1);
        caret(&mut s, k, 0);
        let story = s.layout().pages[1].header_story;
        run(&mut s, "layout.rotatePage", json!({}));
        let l = s.layout();
        let numbers: Vec<u32> = l.pages.iter().map(|p| p.number).collect();
        assert_eq!(numbers, (5..5 + l.pages.len() as u32).collect::<Vec<_>>());
        assert!(l.pages.iter().skip(1).all(|p| p.header_story == story));
        run(&mut s, "layout.rotatePage", json!({}));
        let x = s.doc.sections()[0].1.clone();
        assert_eq!((s.doc.sections().len(), x.title_page, x.page_num_start), (1, true, Some(5)));
    }

    /// Two neighbours turned one after the other, and turned back one by one.
    #[test]
    fn neighbours_turn_one_by_one() {
        let mut s = Session::new(Document::from_text("one\u{c}\ntwo\u{c}\nthree\u{c}\nfour"));
        for k in [1, 2] {
            caret(&mut s, k, 0);
            run(&mut s, "layout.rotatePage", json!({}));
        }
        assert_eq!(shape(&mut s), "PLLP");
        caret(&mut s, 1, 0);
        assert_eq!(preview(&mut s).unwrap().last, 1);
        run(&mut s, "layout.rotatePage", json!({}));
        assert_eq!(shape(&mut s), "PPLP");
        caret(&mut s, 2, 0);
        run(&mut s, "layout.rotatePage", json!({}));
        assert_eq!((shape(&mut s).as_str(), s.doc.sections().len()), ("PPPP", 1));
        assert_eq!(s.doc.plain_text(StoryRef::Body), Document::from_text("one\u{c}\ntwo\u{c}\nthree\u{c}\nfour").plain_text(StoryRef::Body));
    }

    #[test]
    fn refused_outside_print_layout_and_with_unknown_values() {
        let mut s = lines(3);
        assert!(s.run("layout.rotatePage", &json!({"value": "sideways"})).is_err());
        s.view.mode = doc4me_layout::ViewMode::Web;
        s.relayout();
        assert!(s.run("layout.rotatePage", &json!({})).is_err());
    }
}
