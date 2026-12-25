//! Typing and deleting.

use doc4me_doc::para::{COLUMN_BREAK, NB_HYPHEN, NBSP, OBJ, PAGE_BREAK, SOFT_HYPHEN};
use doc4me_doc::props::{Border, BorderStyle, NumRef};
use doc4me_doc::{Block, ListKind, Path, Pos, StoryRef, Table};
use serde_json::Value;

use super::{delete_selection, non_mac, sel_result, split_para, type_text};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("text.insert", "Type Text", "Editing", insert)
            .params(r#"{"text": string, "raw"?: bool (no AutoCorrect or AutoFormat), "paragraphs"?: bool} (paragraphs: each line a paragraph, one undo step, at most 10000 lines)"#),
        CommandSpec::new("text.newParagraph", "New Paragraph", "Editing", new_paragraph).key("Enter"),
        CommandSpec::new("text.lineBreak", "Line Break", "Editing", |s, _| ins_char(s, '\n')).key("Shift+Enter"),
        CommandSpec::new("text.pageBreak", "Page Break", "Insert › Pages", page_break).key("Mod+Enter"),
        CommandSpec::new("text.columnBreak", "Column Break", "Layout › Breaks", |s, _| ins_char(s, COLUMN_BREAK)).key("Mod+Shift+Enter"),
        CommandSpec::new("text.tab", "Tab", "Editing", tab).key("Tab"),
        CommandSpec::new("text.backTab", "Shift+Tab", "Editing", back_tab).key("Shift+Tab"),
        // In a table Tab moves to the next cell; Ctrl+Tab types a tab character there.
        CommandSpec::new("text.tabCharacter", "Tab Character", "Editing", |s, _| ins_char(s, '\t')).key(non_mac("Mod+Tab")),
        // With Shift (`extend`) they select to there: Shift+Alt+End a row, Shift+Alt+Page Down a
        // column (Word).
        CommandSpec::new("table.firstCellInRow", "First Cell in Row", "Table › Navigation", |s, v| cell_jump(s, v, true, true))
            .key("Alt+Home")
            .params(CELL_JUMP)
            .pure(),
        CommandSpec::new("table.lastCellInRow", "Last Cell in Row", "Table › Navigation", |s, v| cell_jump(s, v, true, false))
            .key("Alt+End")
            .params(CELL_JUMP)
            .pure(),
        CommandSpec::new("table.firstCellInColumn", "First Cell in Column", "Table › Navigation", |s, v| cell_jump(s, v, false, true))
            .key("Alt+PageUp")
            .params(CELL_JUMP)
            .pure(),
        CommandSpec::new("table.lastCellInColumn", "Last Cell in Column", "Table › Navigation", |s, v| cell_jump(s, v, false, false))
            .key("Alt+PageDown")
            .params(CELL_JUMP)
            .pure(),
        CommandSpec::new("text.backspace", "Backspace", "Editing", backspace).key("Backspace"),
        CommandSpec::new("text.delete", "Delete", "Editing", delete).key("Delete"),
        CommandSpec::new("text.insertTab", "Insert Tab Character", "Editing", |s, _| ins_char(s, '\t')),
        CommandSpec::new("text.deleteWordBack", "Delete Previous Word", "Editing", delete_word_back).key("Mod+Backspace / Alt+Backspace"),
        CommandSpec::new("text.deleteSentenceBack", "Delete Previous Sentence", "Editing", delete_sentence_back).key("Mod+Shift+Backspace"),
        CommandSpec::new("text.deleteWordForward", "Delete Next Word", "Editing", delete_word_fwd).key("Mod+Delete / Alt+Delete"),
        CommandSpec::new("text.nbsp", "Nonbreaking Space", "Insert › Symbols", |s, _| ins_char(s, NBSP)).key("Mod+Shift+Space"),
        // Microsoft's list: Alt+Shift+Minus (Ctrl+Shift+Minus is Subscript, Ctrl+Minus Zoom Out).
        CommandSpec::new("text.nbHyphen", "Nonbreaking Hyphen", "Insert › Symbols", |s, _| ins_char(s, NB_HYPHEN)).key("Alt+Shift+-"),
        // The main-row Ctrl+Alt+Minus inserts this; the UI routes keypad subtract to Em Dash.
        CommandSpec::new("text.optionalHyphen", "Optional Hyphen", "Insert › Symbols", |s, _| ins_char(s, SOFT_HYPHEN)).key("Mod+Alt+-"),
        // Alt+X on Windows and Linux; macOS has no default (Option+X types a character there).
        CommandSpec::new("text.toggleUnicode", "Toggle Unicode Character", "Editing", toggle_unicode).key(if cfg!(target_os = "macos") {
            ""
        } else {
            "Alt+X"
        }),
        CommandSpec::new("text.typeCode", "Type Character Code", "Editing", insert_code)
            .params(r#"{"code": string (decimal digits), "ansi"?: 874 | 1250–1258, "oem"?: 437 | 737 | 850 | 852 | 857 | 866}"#),
        CommandSpec::new("text.emDash", "Em Dash", "Insert › Symbols", |s, _| ins_char(s, '—')),
        CommandSpec::new("text.enDash", "En Dash", "Insert › Symbols", |s, _| ins_char(s, '–')),
        // On macOS Option+G / R / 2 / ; type these directly, so Word for Mac has no Cmd shortcut.
        // Ctrl+Alt+C copies formatting in Word for Windows now; (c) still AutoCorrects to ©.
        CommandSpec::new("text.copyright", "Copyright Sign", "Insert › Symbols", |s, _| ins_char(s, '©')),
        CommandSpec::new("text.registered", "Registered Sign", "Insert › Symbols", |s, _| ins_char(s, '®')).key(non_mac("Mod+Alt+R")),
        CommandSpec::new("text.trademark", "Trademark Sign", "Insert › Symbols", |s, _| ins_char(s, '™')).key(non_mac("Mod+Alt+T")),
        CommandSpec::new("text.ellipsis", "Ellipsis", "Insert › Symbols", |s, _| ins_char(s, '…')).key(non_mac("Mod+Alt+.")),
    ]
}

/// Smart quotes and AutoFormat-as-you-type (lists from "* " / "1. ", dashes).
fn autoformat(s: &mut Session, text: &str) -> Option<String> {
    if text.chars().count() != 1 {
        return None;
    }
    let c = text.chars().next()?;
    if !s.prefs.autocorrect.enabled || !s.prefs.autocorrect.smart_quotes {
        return None;
    }
    let f = &s.sel.focus;
    let para = s.doc.para_at(f)?;
    let before = para.text.get(..f.off)?;
    smart_quote(before.chars().next_back(), c).map(str::to_string)
}

/// The curly quote a straight `quote` becomes after `prev` (`None` at a paragraph's start);
/// `None` for any other character.
pub(crate) fn smart_quote(prev: Option<char>, quote: char) -> Option<&'static str> {
    let opening = prev.is_none_or(|p| p.is_whitespace() || "([{<\u{2014}\u{2013}".contains(p));
    match quote {
        '"' => Some(if opening { "\u{201C}" } else { "\u{201D}" }),
        '\'' => Some(if opening { "\u{2018}" } else { "\u{2019}" }),
        _ => None,
    }
}

/// File › Options › Advanced before typed text goes in: with "Typing replaces selected text"
/// off the text goes in front of the selection and leaves it; in overtype the text replaces as
/// many characters after the caret as it has, up to the paragraph's end or an object (picture,
/// field), which stay.
fn typing_options(s: &mut Session, text: &str) {
    if !s.sel.is_collapsed() {
        if !s.prefs.typing_replaces_selection {
            let (start, _) = s.sel.ordered();
            s.sel = Selection::caret(start);
        }
        return;
    }
    if !s.prefs.overtype || text.contains(['\r', '\n', '\u{2029}', '\u{000B}']) {
        return;
    }
    let f = s.sel.focus.clone();
    let Some(rest) = s.doc.para_at(&f).and_then(|p| p.text.get(f.off..)) else { return };
    let n = text.chars().count();
    let len: usize = rest.chars().take(n).take_while(|c| *c != OBJ).map(char::len_utf8).sum();
    if len > 0 {
        // The caret (focus) stays where typing happens; the characters after it are selected.
        s.sel = Selection { anchor: Pos { off: f.off + len, ..f.clone() }, focus: f };
    }
}

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::req_str(v, "text")?;
    // AutoFormat on: typed Arabic digits are Thai digits, raw or not.
    let digits = super::format::typed_digits(s, text);
    let text = digits.as_ref();
    let raw = p::bool(v, "raw").unwrap_or(false);
    if p::bool(v, "paragraphs") == Some(true) {
        return insert_paragraphs(s, text);
    }
    let was_collapsed = s.sel.is_collapsed();
    typing_options(s, text);
    let t = if raw { None } else { autoformat(s, text) };
    type_text(s, t.as_deref().unwrap_or(text))?;
    let trigger = text.chars().count() == 1 && text.chars().all(|c| c == ' ' || ",.;:!?".contains(c));
    if raw || !trigger {
        return sel_result(s);
    }
    // The paragraph as typed, so an automatic change can be undone on its own.
    let f = s.sel.focus.clone();
    let typed = s.doc.para_at(&f).cloned().map(|p| (p, s.sel.clone()));
    // A list label ("a. ") becomes a list before AutoCorrect could capitalise it.
    let listed = text == " " && s.prefs.autocorrect.enabled && list_autoformat(s)?;
    if !listed {
        super::tools::autocorrect(s)?;
    }
    if text == " " && !listed && s.prefs.autocorrect.enabled && s.prefs.autocorrect.dashes {
        dash_autoformat(s)?;
    }
    if text == " " && !listed && was_collapsed && s.prefs.autocorrect.enabled && s.prefs.autocorrect.double_space_period {
        double_space_period(s)?;
    }
    if let Some((para, sel)) = typed
        && s.doc.para_at(&f) != Some(&para)
    {
        let mut doc = s.doc.clone();
        if let Ok(p) = doc.para_mut(f.story, &f.path) {
            *p = para;
            p.touch();
            s.push_undo("AutoFormat", doc, sel);
            // Undo right after it makes the capitalised word an exception.
            let depth = s.undo_steps_so_far();
            if let Some(c) = s.autocap.as_mut().filter(|c| c.depth == u64::MAX) {
                c.depth = depth;
            }
        }
    }
    s.autocap.take_if(|c| c.depth == u64::MAX);
    sel_result(s)
}

/// `text.insert` with `paragraphs`: each line of `text` becomes a paragraph, as pasting it does,
/// in one undo step of its own.
fn insert_paragraphs(s: &mut Session, text: &str) -> CmdResult {
    const MAX_LINES: usize = 10_000;
    let text = text.replace("\r\n", "\n").replace(['\r', '\u{2029}'], "\n");
    if text.split('\n').take(MAX_LINES + 1).count() > MAX_LINES {
        return Err(CmdError::Params(format!("at most {MAX_LINES} lines")));
    }
    super::paste_text(s, &text.replace('\n', "\r"))?;
    // Typing after it starts a new undo step.
    s.close_typing();
    sel_result(s)
}

/// "* " / "- " / "> " → bullets, "1. " / "a) " → numbering, typed at the start of a paragraph.
fn list_autoformat(s: &mut Session) -> Result<bool, CmdError> {
    let f = s.sel.focus.clone();
    let Some(para) = s.doc.para_at(&f) else { return Ok(false) };
    if para.props.numbering.is_some_and(|n| n.num != 0) || f.off != para.len() {
        return Ok(false);
    }
    let kind = match para.text.as_str() {
        "* " => ListKind::Bullet,
        "- " => ListKind::BulletChar('-'),
        // Arrow bullets (Word draws these from a symbol font; we use the Unicode arrows).
        "> " => ListKind::BulletChar('\u{27A2}'),
        "-> " => ListKind::BulletChar('\u{2794}'),
        "=> " => ListKind::BulletChar('\u{21E8}'),
        "1. " => ListKind::Numbered,
        "1) " => ListKind::NumberedParen,
        // With AutoFormat on, "1. " is typed as "๑. " (`file.autoFormat`): Thai-digit numbering.
        "\u{0E51}. " if s.prefs.auto_thai_digits => ListKind::ThaiNumbers,
        "a. " => ListKind::LowerLetterDot,
        "a) " => ListKind::LowerLetter,
        "A. " => ListKind::UpperLetter,
        "i. " => ListKind::LowerRoman,
        "I. " => ListKind::Outline,
        _ => return Ok(false),
    };
    let ac = &s.prefs.autocorrect;
    if !(if kind.is_bullet() { ac.bullets } else { ac.numbering }) {
        return Ok(false);
    }
    // Bullets join an existing bullet list; typing "1. " always starts numbering again at 1,
    // as in Word.
    let found = if kind.is_bullet() { s.doc.numbering.find_kind(kind) } else { None };
    let num = match found {
        Some(n) => n,
        None => super::format::new_list(s, kind),
    };
    let para = s.doc.para_mut(f.story, &f.path)?;
    let len = para.len();
    para.delete(0, len)?;
    para.props.numbering = Some(NumRef { num, level: 0 });
    para.props.style = Some("ListParagraph".into());
    s.sel = Selection::caret(Pos { off: 0, ..f });
    Ok(true)
}

/// "word" + two spaces → "word. ": the second Space turns the first into a period, after a
/// letter, a digit or a closing bracket or quote; not after other punctuation, at the start of a
/// paragraph, after a tab, or for a third space (the text before them ends in a period by then).
fn double_space_period(s: &mut Session) -> Result<(), CmdError> {
    let f = s.sel.focus.clone();
    let Some(para) = s.doc.para_at(&f) else { return Ok(()) };
    let Some(before) = para.text.get(..f.off) else { return Ok(()) };
    let Some(word) = before.strip_suffix("  ") else { return Ok(()) };
    if !word.chars().next_back().is_some_and(|c| c.is_alphanumeric() || ")]}\"'\u{201D}\u{2019}\u{00BB}\u{203A}".contains(c)) {
        return Ok(());
    }
    // The period takes the formatting of the space it replaces.
    let at = word.len();
    let p = s.doc.para_mut(f.story, &f.path)?;
    let props = p.props_at(at + 1).clone();
    p.delete(at, at + 1)?;
    p.insert_text(at, ".", &props)?;
    s.sel = Selection::caret(f);
    Ok(())
}

/// "word -- word" → en dash, "word--word" → em dash (on the space after).
fn dash_autoformat(s: &mut Session) -> Result<(), CmdError> {
    let f = s.sel.focus.clone();
    let Some(para) = s.doc.para_at(&f) else { return Ok(()) };
    let Some(before) = para.text.get(..f.off) else { return Ok(()) };
    if before.ends_with(' ')
        && let Some(i) = before.trim_end().rfind(" -- ")
        && before.trim_end().get(i + 4..).is_some_and(|w| !w.is_empty() && !w.contains(' '))
    {
        // "word -- word" → "word – word" once the next word is typed.
        let p = s.doc.para_mut(f.story, &f.path)?;
        let props = p.props_at(i + 1).clone();
        p.delete(i + 1, i + 3)?;
        p.insert_text(i + 1, "\u{2013}", &props)?;
        s.sel = Selection::caret(Pos { off: f.off + 1, ..f });
    } else if before.ends_with(' ')
        && let Some(i) = before.trim_end().rfind(" - ")
        && !before.trim_end()[i + 3..].contains(' ')
    {
        let p = s.doc.para_mut(f.story, &f.path)?;
        let props = p.props_at(i + 1).clone();
        p.delete(i + 1, i + 2)?;
        p.insert_text(i + 1, "\u{2013}", &props)?;
        s.sel = Selection::caret(Pos { off: f.off + 2, ..f });
    } else if before.ends_with(' ')
        && let Some(i) = before.trim_end().rfind("--")
        && i > 0
        && before.trim_end()[..i].chars().next_back().is_some_and(|c| c != ' ')
    {
        let p = s.doc.para_mut(f.story, &f.path)?;
        let props = p.props_at(i).clone();
        p.delete(i, i + 2)?;
        p.insert_text(i, "\u{2014}", &props)?;
        s.sel = Selection::caret(Pos { off: f.off + 1, ..f });
    }
    Ok(())
}

/// An AutoFormat that Enter applies to the paragraph just finished.
enum EnterAutoFormat {
    /// "---" and friends: a bottom border.
    Border(Border),
    /// "+---+-----+": a one-row table; the dash count of each column.
    Table(Vec<usize>),
    /// A short line and two Enters: a heading of this level.
    Heading(u8),
}

/// AutoFormat Built-in Heading styles: Enter in an empty body paragraph whose previous paragraph
/// is a line of Normal text with one to five words that ends in a letter or digit and holds no
/// tracked deletion. The line becomes Heading 1, or Heading 2 or 3 when it starts with one or
/// two tabs.
fn heading_line(s: &Session, at: &Pos) -> Option<u8> {
    let ac = &s.prefs.autocorrect;
    let cur = s.doc.para_at(at)?;
    let i = at.path.last();
    if !ac.enabled || !ac.heading_styles || at.story != StoryRef::Body || at.path.0.len() != 1 || i == 0 || !cur.is_empty() {
        return None;
    }
    let Some(Block::Para(prev)) = s.doc.block(at.story, &at.path.with_last(i - 1)) else { return None };
    // Normal and outside a list, also one the style sheet gives (a numbered Normal style), with
    // no outline level: resolving drops the body-text level 9 and above.
    let plain = |p: &doc4me_doc::Paragraph| {
        let r = s.doc.styles.resolve_para(&p.props);
        p.props.style.as_deref().is_none_or(|st| st == "Normal") && r.numbering.is_none_or(|n| n.num == 0) && r.outline_level.is_none()
    };
    let text = prev.text.trim_start_matches('\t');
    let tabs = prev.text.len() - text.len();
    if !plain(cur)
        || !plain(prev)
        || !prev.objects.is_empty()
        || prev.section.is_some()
        || prev.run_ranges().any(|(_, c)| c.del.is_some())
        || tabs > 2
        || !(1..=5).contains(&text.split_whitespace().count())
        || text.starts_with(char::is_whitespace)
        || text.contains(char::is_control)
        || !text.ends_with(char::is_alphanumeric)
    {
        return None;
    }
    let level = tabs as u8 + 1;
    // Formatting limited to the document's styles: a locked heading style isn't applied.
    let id = format!("Heading{level}");
    if super::protect::enforced(&s.doc) && s.doc.settings.protect_formatting && s.doc.styles.get(&id).is_some_and(|st| st.locked) {
        return None;
    }
    Some(level)
}

/// Give the paragraph before the empty one at `at` Heading `level` without its leading tabs;
/// the caret stays in the empty paragraph. With Track Changes on, the tabs are marked deleted
/// (or removed, when this author typed them) and the style change is a formatting revision.
fn apply_heading_line(s: &mut Session, at: &Pos, level: u8) -> Result<(), CmdError> {
    let prev = at.path.with_last(at.path.last().saturating_sub(1));
    let Some(before) = s.doc.para(at.story, &prev).cloned() else { return Ok(()) };
    let tabs = before.text.len() - before.text.trim_start_matches('\t').len();
    let start = Pos { story: at.story, path: prev.clone(), off: 0 };
    s.sel = Selection { anchor: start.clone(), focus: Pos { off: tabs, ..start } };
    delete_selection(s)?;
    super::para::set_heading(s, at.story, &prev, Some(level))?;
    // Removed tabs change the text, and the formatting comparison after the command only looks
    // at paragraphs that keep theirs, so the style change is recorded here.
    if s.doc.para(at.story, &prev).is_some_and(|p| p.text != before.text) {
        super::fmt_revisions::record_para_props(s, at.story, &prev, &before.props)?;
    }
    s.sel = Selection::caret(at.clone());
    Ok(())
}

/// AutoFormat border lines: Enter after "---", "___", "===", "***", "~~~" or "###".
fn border_line(s: &Session, at: &Pos) -> Option<Border> {
    let para = s.doc.para_at(at)?;
    let text = para.text.as_str();
    let c = text.chars().next()?;
    if !s.prefs.autocorrect.enabled
        || !s.prefs.autocorrect.border_lines
        || at.off != text.len()
        || text.len() < 3
        || !text.chars().all(|x| x == c)
        || para.props.numbering.is_some_and(|n| n.num != 0)
    {
        return None;
    }
    let (style, width) = match c {
        '-' => (BorderStyle::Single, 0.75),
        '_' => (BorderStyle::Thick, 1.5),
        '=' => (BorderStyle::Double, 0.75),
        '*' => (BorderStyle::Dotted, 2.25),
        '~' => (BorderStyle::Wave, 0.75),
        '#' => (BorderStyle::Triple, 0.75),
        _ => return None,
    };
    Some(Border { style, width, color: None, space: 1.0 })
}

/// AutoFormat tables: a body paragraph that is exactly "+---+-----+" (plus signs around runs
/// of hyphens). Returns the hyphen count of each column; more columns than a table can hold
/// leave the text alone.
fn table_line(s: &Session, at: &Pos) -> Option<Vec<usize>> {
    let para = s.doc.para_at(at)?;
    let text = para.text.as_str();
    if !s.prefs.autocorrect.enabled
        || at.story != StoryRef::Body
        || at.path.0.len() != 1
        || at.off != text.len()
        || para.props.numbering.is_some_and(|n| n.num != 0)
    {
        return None;
    }
    let inner = text.strip_prefix('+')?.strip_suffix('+')?;
    let mut cols = Vec::new();
    for run in inner.split('+') {
        if run.is_empty() || !run.bytes().all(|b| b == b'-') || cols.len() >= doc4me_doc::table::MAX_COLS {
            return None;
        }
        cols.push(run.len());
    }
    Some(cols)
}

/// Turn the border-line characters into a bottom border on the paragraph above (or this one
/// at the top of a story).
fn apply_border_line(s: &mut Session, at: &Pos, line: Border) -> Result<(), CmdError> {
    let set_bottom = |p: &mut doc4me_doc::Paragraph| {
        let mut b = p.props.borders.unwrap_or_default();
        b.bottom = Some(line);
        p.props.borders = Some(b);
        p.touch();
    };
    let i = at.path.last();
    let prev = if i > 0 { Some(at.path.with_last(i - 1)) } else { None };
    let cur = s.doc.para_mut(at.story, &at.path)?;
    let len = cur.len();
    cur.delete(0, len)?;
    let start = Pos { off: 0, ..at.clone() };
    match prev.filter(|q| matches!(s.doc.block(at.story, q), Some(Block::Para(_)))) {
        Some(q) => {
            // The characters' paragraph becomes the one typing continues in.
            set_bottom(s.doc.para_mut(at.story, &q)?);
            s.sel = Selection::caret(start);
        }
        None => {
            set_bottom(s.doc.para_mut(at.story, &at.path)?);
            let new = split_para(s, &start)?;
            let p = s.doc.para_mut(new.story, &new.path)?;
            p.props.borders = None;
            p.touch();
            s.sel = Selection::caret(new);
        }
    }
    Ok(())
}

/// Replace the "+---+" characters with a one-row table across the text width, each column as
/// wide as its share of the hyphens; the emptied paragraph stays after the table and the caret
/// goes into the first cell.
fn apply_table_line(s: &mut Session, at: &Pos, cols: &[usize]) -> Result<(), CmdError> {
    let total = cols.iter().sum::<usize>().max(1) as f32;
    let block = at.path.0.first().copied().unwrap_or(0) as usize;
    let width = s.doc.sections().get(s.doc.section_index_of(block)).map(|(_, sp)| sp.text_width()).unwrap_or(468.0).max(36.0);
    let mut t = Table::new(1, cols.len(), width);
    for (i, d) in cols.iter().enumerate() {
        let w = (width * *d as f32 / total).max(6.0);
        if let Some(g) = t.grid.get_mut(i) {
            *g = w;
        }
        if let Some(c) = t.rows.get_mut(0).and_then(|r| r.cells.get_mut(i)) {
            c.props.width = Some(w);
        }
    }
    let p = s.doc.para_mut(at.story, &at.path)?;
    let len = p.len();
    p.delete(0, len)?;
    s.doc.insert_block(at.story, &at.path, Block::Table(t))?;
    let mut first = at.path.0.clone();
    first.extend([0, 0, 0]);
    s.sel = Selection::caret(Pos { story: at.story, path: Path(first), off: 0 });
    Ok(())
}

/// Toggle Unicode Character (Alt+X): the hex code before the caret (up to six digits, `U+`
/// optional) or the selected code becomes its character; otherwise the character before the
/// caret (or the one selected) becomes its code (`é` ↔ `00E9`). Formatting is kept; one undo step.
fn toggle_unicode(s: &mut Session, _: &Value) -> CmdResult {
    let (a, b) = s.sel.ordered();
    if a.story != b.story || a.path != b.path {
        return Err(CmdError::Failed("select a character code in one paragraph".into()));
    }
    let Some(para) = s.doc.para_at(&b) else { return Err(CmdError::Failed("no paragraph at the caret".into())) };
    let bad = || CmdError::Failed("the caret isn't on a character boundary".into());
    let (start, replacement) = if a != b {
        let sel = para.text.get(a.off..b.off).ok_or_else(bad)?;
        let code = sel.strip_prefix("U+").or_else(|| sel.strip_prefix("u+")).unwrap_or(sel);
        if let Some(c) = hex_char(code) {
            (a.off, c.to_string())
        } else {
            let mut it = sel.chars();
            match (it.next(), it.next()) {
                (Some(c), None) if codeable(c) => (a.off, code_of(c)),
                _ => return Err(CmdError::Failed("select a character code (like 00E9) or one character".into())),
            }
        }
    } else {
        let before = para.text.get(..b.off).ok_or_else(bad)?;
        // The hex digits right before the caret (at most six, nearest first); the longest that
        // names a character wins.
        let digits: Vec<usize> = before.char_indices().rev().take_while(|(_, c)| c.is_ascii_hexdigit()).take(6).map(|(i, _)| i).collect();
        let found = digits.iter().rev().find_map(|at| {
            let c = hex_char(before.get(*at..)?)?;
            let prefixed = before.get(..*at).is_some_and(|x| x.ends_with("U+") || x.ends_with("u+"));
            Some((if prefixed { at - 2 } else { *at }, c.to_string()))
        });
        match (found, before.chars().next_back()) {
            (Some(f), _) => f,
            (None, Some(c)) if codeable(c) => (b.off - c.len_utf8(), code_of(c)),
            _ => return Err(CmdError::Failed("no character or code before the caret".into())),
        }
    };
    s.sel = Selection { anchor: Pos { off: start, ..b.clone() }, focus: b };
    // The replacement keeps the replaced text's formatting.
    s.pending = None;
    type_text(s, &replacement)?;
    sel_result(s)
}

/// Type a Windows Alt+numpad decimal code using the selected ANSI/OEM pages.
fn insert_code(s: &mut Session, v: &Value) -> CmdResult {
    use doc4me_doc::encoding::{OEM_CODE_PAGES, SINGLE_BYTE_CODE_PAGES};
    let code = p::req_str(v, "code")?;
    let page = |key: &str, known: &[u16], default: u16| match p::u64(v, key) {
        Some(cp) => u16::try_from(cp).ok().filter(|cp| known.contains(cp)).ok_or_else(|| CmdError::Params(format!("{key} must be one of {known:?}"))),
        None => Ok(default),
    };
    let ansi = page("ansi", &SINGLE_BYTE_CODE_PAGES, 1252)?;
    let oem = page("oem", &OEM_CODE_PAGES, system_oem_code_page())?;
    let c = alt_code_char(code, ansi, oem).ok_or_else(|| CmdError::Failed(format!("{code:?} isn't a character code")))?;
    let mut result = insert(s, &serde_json::json!({"text": c.to_string()}))?;
    if let Value::Object(object) = &mut result {
        object.insert("char".into(), Value::String(c.to_string()));
    }
    Ok(result)
}

pub fn alt_code_char(code: &str, ansi: u16, oem: u16) -> Option<char> {
    if code.is_empty() || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let digits = code.trim_start_matches('0');
    if digits.len() > 7 {
        return None;
    }
    let value: u32 = if digits.is_empty() { 0 } else { digits.parse().ok()? };
    let c = match u8::try_from(value) {
        Ok(0) => return None,
        Ok(b) if code.starts_with('0') => doc4me_doc::encoding::windows_byte(ansi, b),
        Ok(b) => doc4me_doc::encoding::oem_byte(oem, b),
        Err(_) => char::from_u32(value)?,
    };
    Some(c).filter(|c| codeable(*c) && *c != '\u{FFFD}')
}

pub fn system_oem_code_page() -> u16 {
    oem_code_page(crate::session::system_locale())
}

pub fn system_code_pages() -> (u16, u16) {
    windows_code_pages(crate::session::system_locale())
}

pub fn oem_code_page(locale: Option<&str>) -> u16 {
    match windows_code_pages(locale) {
        (_, 850) => 850,
        _ => 437,
    }
}

pub fn windows_code_pages(locale: Option<&str>) -> (u16, u16) {
    let Some(tag) = locale else { return (1252, 437) };
    let parts: Vec<&str> = tag.split(['-', '_', '.', '@']).collect();
    let lang = parts.first().copied().unwrap_or_default().to_ascii_lowercase();
    let rest = parts.get(1..).unwrap_or_default();
    let region = rest.iter().find(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_alphabetic())).map(|r| r.to_ascii_uppercase());
    let script = rest.iter().find(|p| p.len() == 4 && p.chars().all(|c| c.is_ascii_alphabetic())).map(|r| r.to_ascii_lowercase());
    const WESTERN: [&str; 18] = ["ca", "da", "de", "es", "eu", "fi", "fo", "fr", "ga", "gl", "is", "it", "nb", "nl", "nn", "no", "pt", "sv"];
    match lang.as_str() {
        "en" => match region.as_deref() {
            None | Some("US") => (1252, 437),
            Some(_) => (1252, 850),
        },
        l if WESTERN.contains(&l) => (1252, 850),
        "pl" | "cs" | "sk" | "hu" | "sl" | "hr" | "ro" | "sq" | "bs" => (1250, 852),
        "sr" if script.as_deref() == Some("latn") => (1250, 852),
        "ru" | "uk" | "be" | "bg" => (1251, 866),
        "sr" | "mk" => (1251, 437),
        "el" => (1253, 737),
        "az" if script.as_deref() == Some("cyrl") => (1251, 866),
        "tr" | "az" => (1254, 857),
        "he" => (1255, 437),
        "ar" | "fa" | "ur" => (1256, 437),
        "et" | "lv" | "lt" => (1257, 437),
        "vi" => (1258, 437),
        "th" => (874, 437),
        _ => (1252, 437),
    }
}

/// The character a hex code (1–6 digits) names, if it is one Alt+X makes.
fn hex_char(code: &str) -> Option<char> {
    if code.is_empty() || code.len() > 6 || !code.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(code, 16).ok().and_then(char::from_u32).filter(|c| codeable(*c))
}

/// Characters Alt+X converts (not control characters, breaks or object placeholders).
fn codeable(c: char) -> bool {
    !c.is_control() && c != doc4me_doc::para::OBJ
}

/// A character's code as Word writes it: at least four upper-case hex digits.
fn code_of(c: char) -> String {
    format!("{:04X}", u32::from(c))
}

fn ins_char(s: &mut Session, c: char) -> CmdResult {
    let mut b = [0u8; 4];
    type_text(s, c.encode_utf8(&mut b))?;
    sel_result(s)
}

/// A page break ends its paragraph, and what follows starts a new one at the top of the next page,
/// as Word 2013 and later insert it (the paragraph mark stays on the break's page).
pub(crate) fn page_break(s: &mut Session, v: &Value) -> CmdResult {
    ins_char(s, PAGE_BREAK)?;
    new_paragraph(s, v)
}

fn new_paragraph(s: &mut Session, _: &Value) -> CmdResult {
    // Enter after Move Text / Copy Text (F2 / Shift+F2) puts the text here.
    if let Some(m) = s.move_text.take()
        && let Some(r) = super::edit::finish_move(s, m)
    {
        return r;
    }
    // Enter in a one-line plain text control (or a check box or list) does nothing, as in Word.
    if super::controls::refuses_paragraph(s) {
        return sel_result(s);
    }
    super::controls::prepare_edit(s)?;
    let mut at = delete_selection(s)?;
    let auto = border_line(s, &at)
        .map(EnterAutoFormat::Border)
        .or_else(|| table_line(s, &at).map(EnterAutoFormat::Table))
        .or_else(|| heading_line(s, &at).map(EnterAutoFormat::Heading));
    if let Some(auto) = auto {
        // Word: Undo right after reverts only the AutoFormat, so the typed characters come back
        // and the Enter stays. Record that plain Enter as its own undo step.
        let (doc, sel) = (s.doc.clone(), s.sel.clone());
        let new = split_para(s, &at)?;
        s.sel = Selection::caret(new);
        let plain_doc = std::mem::replace(&mut s.doc, doc);
        let plain_sel = std::mem::replace(&mut s.sel, sel);
        match auto {
            EnterAutoFormat::Border(line) => apply_border_line(s, &at, line)?,
            EnterAutoFormat::Table(cols) => apply_table_line(s, &at, &cols)?,
            EnterAutoFormat::Heading(level) => apply_heading_line(s, &at, level)?,
        }
        s.goal_x = None;
        s.push_undo("AutoFormat", plain_doc, plain_sel);
        return sel_result(s);
    }
    // Enter finishes a word like a space does ("teh" → "the", sentence capitals, links).
    if s.sel.is_collapsed() && at.off > 0 {
        super::tools::autocorrect_word(s, true)?;
        // Undo takes the Enter back with the correction, so it says nothing about the capital.
        s.autocap = None;
        at = s.sel.focus.clone();
    }
    let new = split_para(s, &at)?;
    s.sel = Selection::caret(new);
    s.goal_x = None;
    sel_result(s)
}

/// In a table: next cell (adds a row at the end). At the start of a list item: demote. Else a tab.
/// In a document protected for filling in forms, Tab and Shift+Tab go from field to field
/// (inside a content control they type as usual).
fn form_tab(s: &mut Session, back: bool) -> Option<CmdResult> {
    (s.doc.settings.protection.as_deref() == Some("forms") && s.doc.control_at(&s.sel.focus).is_none())
        .then(|| super::forms::next(s, &serde_json::json!({"back": back})))
}

fn tab(s: &mut Session, _: &Value) -> CmdResult {
    if let Some(r) = form_tab(s, false) {
        return r;
    }
    if let Some((tpath, r, c)) = s.sel.focus.path.cell() {
        let story = s.sel.focus.story;
        let Some(t) = s.doc.table(story, &tpath) else { return ins_char(s, '\t') };
        let row_len = t.rows.get(r).map(|x| x.cells.len()).unwrap_or(0);
        let (nr, nc) = if c + 1 < row_len { (r, c + 1) } else { (r + 1, 0) };
        if nr >= t.rows.len() {
            let t = s.doc.table_mut(story, &tpath)?;
            t.insert_row(nr, r);
        }
        select_cell(s, story, &tpath, nr, nc);
        return sel_result(s);
    }
    let f = s.sel.focus.clone();
    if s.sel.is_collapsed()
        && f.off == 0
        && let Some(n) = s.doc.para_at(&f).and_then(|x| x.props.numbering)
        && n.num != 0
    {
        let para = s.doc.para_mut(f.story, &f.path)?;
        para.props.numbering = Some(NumRef { num: n.num, level: (n.level + 1).min(8) });
        para.touch();
        return sel_result(s);
    }
    if s.sel.is_collapsed() && tab_indent_on(s) && tab_indents(s, &f) {
        return indent_by_tab(s, &f);
    }
    if !s.sel.is_collapsed() && s.sel.anchor.path != s.sel.focus.path {
        // Multiple paragraphs selected: increase indent.
        return super::para::indent(s, &Value::Null);
    }
    ins_char(s, '\t')
}

/// Is AutoFormat As You Type's "Set left- and first-indent with tabs and backspaces" on? Not
/// while the document limits formatting to its styles: the indents are direct formatting.
fn tab_indent_on(s: &Session) -> bool {
    let ac = &s.prefs.autocorrect;
    ac.enabled && ac.tab_indent && !(super::protect::enforced(&s.doc) && s.doc.settings.protect_formatting)
}

/// Does Tab at `f` indent instead of typing a tab? Only at the start of a line of a paragraph
/// with text. Not before the first line of a list item numbered by its style, where Tab types a
/// tab character as with the option off.
fn tab_indents(s: &mut Session, f: &Pos) -> bool {
    let Some(para) = s.doc.para_at(f).filter(|p| !p.is_empty()) else { return false };
    if f.off == 0 {
        return s.doc.styles.resolve_para(&para.props).numbering.is_none_or(|n| n.num == 0);
    }
    let l = s.layout();
    l.line_bounds(f, s.page_hint).is_some_and(|(a, _)| a == *f)
}

/// Tab before the first line indents the first line by one default tab stop; before any other
/// line, or when the first line is indented or hanging already, it indents the whole paragraph.
/// Before a later line of a list item, numbered directly or by its style, it takes the item down
/// a level.
fn indent_by_tab(s: &mut Session, f: &Pos) -> CmdResult {
    let Some(para) = s.doc.para_at(f) else { return sel_result(s) };
    let r = s.doc.styles.resolve_para(&para.props);
    if f.off > 0
        && para.props.numbering.is_none()
        && let Some(n) = r.numbering.filter(|n| n.num != 0)
    {
        let p = s.doc.para_mut(f.story, &f.path)?;
        let level = n.level.saturating_add(1).min(8);
        p.props.numbering = Some(NumRef { num: n.num, level });
        p.touch();
        return sel_result(s);
    }
    if f.off == 0 && r.indent_first == 0.0 && r.indent_chars[2] == 0.0 {
        let tab = s.doc.settings.default_tab.max(1.0);
        let p = s.doc.para_mut(f.story, &f.path)?;
        p.props.indent_first = Some(tab);
        p.props.cancel_char_indents(false, false, true);
        p.touch();
        return sel_result(s);
    }
    super::para::indent(s, &Value::Null)
}

/// Select a cell's content, as Tab and Shift+Tab do in Word.
fn select_cell(s: &mut Session, story: StoryRef, tpath: &Path, r: usize, c: usize) {
    let mut path = tpath.0.clone();
    path.extend([r as u32, c as u32, 0]);
    let start = Pos { story, path: Path(path), off: 0 };
    let end_path = s.doc.para_paths(story).into_iter().rfind(|q| q.0.starts_with(&start.path.0[..start.path.0.len() - 1]));
    let end = end_path.map(|q| {
        let off = s.doc.para(story, &q).map(|x| x.len()).unwrap_or(0);
        Pos { story, path: q, off }
    });
    s.sel = Selection { anchor: start.clone(), focus: end.unwrap_or(start) };
}

/// Alt+Home / End / Page Up / Page Down in a table: the first or last cell of the caret's row or
/// column.
const CELL_JUMP: &str = r#"{"extend"?: bool (select from the selection's start to that cell)}"#;

fn cell_jump(s: &mut Session, v: &Value, in_row: bool, first: bool) -> CmdResult {
    s.table_selection = None;
    let Some((tpath, r, c)) = s.sel.focus.path.cell() else { return sel_result(s) };
    let story = s.sel.focus.story;
    let Some(t) = s.doc.table(story, &tpath) else { return sel_result(s) };
    let (nr, nc) = if in_row {
        let n = t.rows.get(r).map(|x| x.cells.len()).unwrap_or(1);
        (r, if first { 0 } else { n.saturating_sub(1) })
    } else {
        let g = t.grid_col(r, c);
        let rows: Vec<usize> = (0..t.rows.len()).filter(|&i| t.cell_at_grid(i, g).is_some()).collect();
        let rr = if first { rows.first() } else { rows.last() }.copied().unwrap_or(r);
        (rr, t.cell_at_grid(rr, g).unwrap_or(c))
    };
    let mut path = tpath.0.clone();
    path.extend([nr as u32, nc as u32, 0]);
    let to = Pos { story, path: Path(path), off: 0 };
    if p::bool(v, "extend") == Some(true) {
        // The whole of that cell joins the selection: to its start going back, its end going on.
        s.sel.focus = if first {
            to
        } else {
            let mut cell = tpath.0.clone();
            cell.extend([nr as u32, nc as u32]);
            let last = s.doc.para_paths(story).into_iter().rfind(|q| q.0.starts_with(&cell)).unwrap_or(to.path);
            let off = s.doc.para(story, &last).map_or(0, |x| x.len());
            Pos { story, path: last, off }
        };
        super::table::capture_cell_selection(s);
        return sel_result(s);
    }
    s.sel = Selection::caret(to);
    sel_result(s)
}

fn back_tab(s: &mut Session, _: &Value) -> CmdResult {
    if let Some(r) = form_tab(s, true) {
        return r;
    }
    if let Some((tpath, r, c)) = s.sel.focus.path.cell() {
        let story = s.sel.focus.story;
        let (nr, nc) = if c > 0 {
            (r, c - 1)
        } else if r > 0 {
            (r - 1, s.doc.table(story, &tpath).and_then(|t| t.rows.get(r - 1)).map(|x| x.cells.len().saturating_sub(1)).unwrap_or(0))
        } else {
            return sel_result(s);
        };
        select_cell(s, story, &tpath, nr, nc);
        return sel_result(s);
    }
    let f = s.sel.focus.clone();
    if let Some(n) = s.doc.para_at(&f).and_then(|x| x.props.numbering).filter(|n| n.num != 0) {
        let para = s.doc.para_mut(f.story, &f.path)?;
        para.props.numbering = Some(NumRef { num: n.num, level: n.level.saturating_sub(1) });
        para.touch();
        return sel_result(s);
    }
    super::para::outdent(s, &Value::Null)
}

fn backspace(s: &mut Session, v: &Value) -> CmdResult {
    let r = backspace_inner(s, v)?;
    super::controls::restore_placeholder(s)?;
    Ok(r)
}

fn backspace_inner(s: &mut Session, _: &Value) -> CmdResult {
    s.goal_x = None;
    s.pending = None;
    if !s.sel.is_collapsed() || s.selected_table_cells().is_some() {
        delete_selection(s)?;
        return sel_result(s);
    }
    let f = s.sel.focus.clone();
    let Some(para) = s.doc.para_at(&f) else { return sel_result(s) };
    if f.off > 0 {
        let a = Pos { off: para.backspace_from(f.off), ..f.clone() };
        if let Some(c) = s.autocap.as_mut() {
            c.note_backspace(&a, &f);
        }
        s.sel = Selection { anchor: a, focus: f };
        delete_selection(s)?;
        return sel_result(s);
    }
    // At the start of a paragraph.
    if style_numbered(s, para) {
        drop_style_list(s.doc.para_mut(f.story, &f.path)?);
        return sel_result(s);
    }
    if para.props.numbering.is_some_and(|n| n.num != 0) {
        // First Backspace removes the number but keeps the item's indent (Word).
        let text_at = para.props.numbering.and_then(|n| s.doc.numbering.level(n.num, n.level)).map(|level| level.indent);
        let p = s.doc.para_mut(f.story, &f.path)?;
        if p.props.style.as_deref() == Some("ListParagraph") {
            if p.props.indent_left.is_none() && p.props.indent_left_chars.is_none_or(|chars| chars == 0.0) {
                p.props.indent_left = text_at;
            }
            if p.props.indent_first.is_none() && p.props.indent_first_chars.is_none_or(|chars| chars == 0.0) {
                p.props.indent_first = Some(0.0);
            }
        }
        p.props.numbering = Some(NumRef { num: 0, level: 0 });
        p.touch();
        return sel_result(s);
    }
    if para.props.style.as_deref() == Some("ListParagraph") {
        // The second one takes it out of the list's indent instead of joining paragraphs.
        super::leave_list(s.doc.para_mut(f.story, &f.path)?);
        return sel_result(s);
    }
    if para.props.indent_first.is_some_and(|x| x > 0.0) || para.props.indent_first_chars.is_some_and(|x| x > 0.0) {
        let p = s.doc.para_mut(f.story, &f.path)?;
        p.props.indent_first = Some(0.0);
        p.props.cancel_char_indents(false, false, true);
        p.touch();
        return sel_result(s);
    }
    if tab_indent_on(s) && (para.props.indent_left.is_some_and(|x| x > 0.0) || para.props.indent_left_chars.is_some_and(|x| x > 0.0)) {
        // Set left- and first-indent with tabs and backspaces: the paragraph's own left indent
        // goes back one tab stop at a time before the paragraphs join.
        return super::para::outdent(s, &Value::Null);
    }
    let i = f.path.last();
    if i == 0 {
        return sel_result(s); // start of a story or cell
    }
    let prev_path = f.path.with_last(i - 1);
    match s.doc.block(f.story, &prev_path) {
        Some(Block::Para(prev)) => {
            let break_at_end = prev.text.ends_with(PAGE_BREAK);
            let off = if break_at_end { prev.len().saturating_sub(PAGE_BREAK.len_utf8()) } else { prev.len() };
            let a = Pos { story: f.story, path: prev_path, off };
            if break_at_end {
                s.sel = Selection { anchor: a, focus: f };
                delete_selection(s)?;
                return sel_result(s);
            }
            // An empty paragraph before a non-empty one takes the latter's formatting (Word).
            if s.doc.settings.track_changes {
                // Tracked: the paragraph mark above is marked deleted (or removed, when this
                // author inserted it) and the caret moves before it, as in Word.
                s.sel = Selection { anchor: a, focus: f };
                delete_selection(s)?;
                return sel_result(s);
            }
            let at = s.doc.delete_range(&a, &f)?;
            s.sel = Selection::caret(at);
        }
        Some(Block::Table(_)) => {
            // Move into the table's last cell. The table is matched by its whole path: a table
            // nested in a cell shares only its first index with the table around it.
            let last = s.doc.para_paths(f.story).into_iter().rfind(|q| q.0.len() > prev_path.0.len() && q.0.starts_with(&prev_path.0));
            if let Some(q) = last {
                let off = s.doc.para(f.story, &q).map(|x| x.len()).unwrap_or(0);
                if s.doc.para_at(&f).is_some_and(|x| x.is_empty()) && s.doc.container(f.story, &f.path).is_some_and(|c| c.len() > i + 1) {
                    s.doc.remove_block(f.story, &f.path)?;
                }
                s.sel = Selection::caret(Pos { story: f.story, path: q, off });
            }
        }
        None => {}
    }
    sel_result(s)
}

/// A paragraph numbered by its style (a list level linked to it), not by its own numbering ref.
fn style_numbered(s: &Session, para: &doc4me_doc::Paragraph) -> bool {
    para.props.numbering.is_none() && s.doc.styles.resolve_para(&para.props).numbering.is_some_and(|n| n.num != 0)
}

/// Remove a style-linked list number and return the paragraph to Normal.
fn drop_style_list(para: &mut doc4me_doc::Paragraph) {
    para.props.style = None;
    para.props.numbering = None;
    para.props.indent_left = None;
    para.props.indent_first = None;
    para.props.indent_left_chars = None;
    para.props.indent_first_chars = None;
    para.touch();
}

fn delete(s: &mut Session, v: &Value) -> CmdResult {
    let r = delete_inner(s, v)?;
    super::controls::restore_placeholder(s)?;
    Ok(r)
}

fn delete_inner(s: &mut Session, _: &Value) -> CmdResult {
    s.goal_x = None;
    s.pending = None;
    if !s.sel.is_collapsed() || s.selected_table_cells().is_some() {
        delete_selection(s)?;
        return sel_result(s);
    }
    let f = s.sel.focus.clone();
    let Some(para) = s.doc.para_at(&f) else { return sel_result(s) };
    // Delete in an empty numbered paragraph removes its number rather than joining the next
    // paragraph into the list.
    if para.is_empty() && !s.doc.settings.track_changes {
        if style_numbered(s, para) {
            drop_style_list(s.doc.para_mut(f.story, &f.path)?);
            return sel_result(s);
        }
        if para.props.numbering.is_some_and(|n| n.num != 0) {
            super::leave_list(s.doc.para_mut(f.story, &f.path)?);
            return sel_result(s);
        }
    }
    if f.off < para.len() {
        let next = f.path.with_last(f.path.last().saturating_add(1));
        if para.text.get(f.off..).is_some_and(|suffix| suffix.len() == PAGE_BREAK.len_utf8() && suffix.starts_with(PAGE_BREAK))
            && matches!(s.doc.block(f.story, &next), Some(Block::Para(_)))
        {
            let b = Pos { story: f.story, path: next, off: 0 };
            s.sel = Selection { anchor: f, focus: b };
            delete_selection(s)?;
            return sel_result(s);
        }
        let b = Pos { off: para.next_boundary(f.off), ..f.clone() };
        s.sel = Selection { anchor: f, focus: b };
        delete_selection(s)?;
        return sel_result(s);
    }
    // At the end: join with the next paragraph in the same container.
    let next = f.path.with_last(f.path.last() + 1);
    if let Some(Block::Para(_)) = s.doc.block(f.story, &next) {
        let b = Pos { story: f.story, path: next, off: 0 };
        if s.doc.settings.track_changes {
            // Tracked: the paragraph mark is marked deleted (or removed, when this author
            // inserted it). A mark left in place as a deletion is stepped over, as in Word.
            let blocks = s.doc.container(f.story, &f.path).map(|c| c.len());
            s.sel = Selection { anchor: f.clone(), focus: b.clone() };
            delete_selection(s)?;
            if s.doc.container(f.story, &f.path).map(|c| c.len()) == blocks && s.doc.para_at(&f).is_some_and(|p| p.mark.del.is_some()) {
                s.sel = Selection::caret(b);
            }
            return sel_result(s);
        }
        let at = s.doc.delete_range(&f, &b)?;
        s.sel = Selection::caret(at);
    } else if let Some(Block::Table(_)) = s.doc.block(f.story, &next) {
        // An empty paragraph before a table is removed; else nothing.
        if para.is_empty() && f.path.last() > 0 {
            s.doc.remove_block(f.story, &f.path)?;
            let mut path = next.0.clone();
            if let Some(l) = path.last_mut() {
                *l -= 1;
            }
            path.extend([0, 0, 0]);
            s.sel = Selection::caret(Pos { story: f.story, path: doc4me_doc::Path(path), off: 0 });
        }
    }
    sel_result(s)
}

/// Deletes back to the start of the sentence containing the character before the caret. It
/// keeps paragraph and cell boundaries intact and uses the same protected-content and tracked
/// deletion path as ordinary Delete.
fn delete_sentence_back(s: &mut Session, v: &Value) -> CmdResult {
    if !s.sel.is_collapsed() || s.selected_table_cells().is_some() {
        return backspace(s, v);
    }
    let mut focus = s.sel.focus.clone();
    let Some(para) = s.doc.para_at(&focus) else { return sel_result(s) };
    focus.off = para.clamp(focus.off);
    let Some((previous, _)) = para.text.get(..focus.off).and_then(|text| text.char_indices().next_back()) else { return sel_result(s) };
    let start = para.sentence_at(previous).0;
    if start >= focus.off {
        return sel_result(s);
    }
    s.sel = Selection { anchor: Pos { off: start, ..focus.clone() }, focus };
    delete(s, v)
}

fn delete_word_back(s: &mut Session, v: &Value) -> CmdResult {
    if !s.sel.is_collapsed() || s.selected_table_cells().is_some() {
        return backspace(s, v);
    }
    let f = s.sel.focus.clone();
    let Some(para) = s.doc.para_at(&f) else { return sel_result(s) };
    if f.off == 0 {
        return backspace(s, v);
    }
    let a = Pos { off: para.word_start(f.off), ..f.clone() };
    s.sel = Selection { anchor: a, focus: f };
    delete_selection(s)?;
    super::controls::restore_placeholder(s)?;
    sel_result(s)
}

fn delete_word_fwd(s: &mut Session, v: &Value) -> CmdResult {
    if !s.sel.is_collapsed() || s.selected_table_cells().is_some() {
        return delete(s, v);
    }
    let f = s.sel.focus.clone();
    let Some(para) = s.doc.para_at(&f) else { return sel_result(s) };
    if f.off >= para.len() {
        return delete(s, v);
    }
    let b = Pos { off: para.word_end(f.off), ..f.clone() };
    s.sel = Selection { anchor: f, focus: b };
    delete_selection(s)?;
    super::controls::restore_placeholder(s)?;
    sel_result(s)
}
