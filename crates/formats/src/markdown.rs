//! Markdown, read and written by `craft-markdown`: a CommonMark subset plus GitHub tables and
//! strikethrough.
//!
//! Import: headings, paragraphs with soft/hard breaks, block quotes (→ Quote style), fenced and
//! indented code (→ one Code paragraph per line), thematic breaks, bullet and ordered lists (their
//! first number, nested ones and an item's further paragraphs included), GFM pipe tables,
//! emphasis, `~~strike~~`, code spans, inline and reference links, autolinks, images (`data:` URIs
//! become pictures, others their alt text), escapes, entities, HTML comments (left out), `<br>`
//! and `<a id>` anchors.
//!
//! Export writes the same constructs; pictures become `![alt](media-name)` placeholders.

use doc4me_doc::Document;
use doc4me_doc::section::SectionProps;

pub use craft_markdown::escape;

use crate::model::{self, Flow};
use crate::shared::{from_shared, section_to_shared, to_shared};

/// Parse Markdown text into a document.
pub fn import(text: &str) -> Document {
    finish(craft_markdown::import(text))
}

/// Import Markdown on the supplied page; Markdown contains no page-size information.
pub fn import_on(text: &str, page: &SectionProps) -> Document {
    match section_to_shared(page) {
        Ok(page) => finish(craft_markdown::import_on(text, &page)),
        Err(_) => import(text),
    }
}

/// The text as a flow (tests and callers that need no layout).
pub fn parse(text: &str) -> Flow {
    model::from_doc(&import(text))
}

/// Markdown text of a document.
pub fn export(doc: &Document) -> Result<String, String> {
    Ok(craft_markdown::export(&to_shared(doc)?))
}

/// The two models hold the same things Markdown can say, so this doesn't fail; the text is kept
/// even if it should.
fn finish(shared: craft_wordmodel::Document) -> Document {
    let text = shared.plain_text(craft_wordmodel::StoryRef::Body);
    from_shared(shared).unwrap_or_else(|e| {
        log::warn!("markdown: {e}");
        Document::from_text(&text)
    })
}

/// Lines looked through for a block's first word: a text whose blocks are written another way (an
/// escape, a character reference) would otherwise be searched to its end once for each of them.
const LINE_SEARCH: usize = 1000;

/// [`import_on`] returning the document and the 0-based starting line of each top-level block.
pub fn import_on_with_lines(text: &str, page: &SectionProps) -> (Document, Vec<usize>) {
    let doc = import_on(text, page);
    let src_lines: Vec<&str> = text.strip_prefix('\u{FEFF}').unwrap_or(text).lines().collect();
    let mut out = Vec::with_capacity(doc.body.len());
    let mut cursor = 0usize;
    for block in &doc.body {
        let needle = match block.as_ref() {
            doc4me_doc::Block::Para(p) => p.text.split_whitespace().next().unwrap_or(""),
            doc4me_doc::Block::Table(t) => t
                .rows
                .first()
                .and_then(|r| r.cells.first())
                .and_then(|c| c.blocks.first())
                .and_then(|b| match b.as_ref() {
                    doc4me_doc::Block::Para(p) => p.text.split_whitespace().next(),
                    _ => None,
                })
                .unwrap_or(""),
        };
        let mut found = cursor;
        if !needle.is_empty() {
            if let Some(rel) = src_lines.iter().skip(cursor).take(LINE_SEARCH).position(|l| l.contains(needle)) {
                found = cursor + rel;
                cursor = found + 1;
                if matches!(block.as_ref(), doc4me_doc::Block::Table(_)) {
                    while src_lines.get(cursor).is_some_and(|l| l.trim_start().starts_with('|')) {
                        cursor += 1;
                    }
                }
            }
        } else if cursor >= src_lines.len() {
            found = src_lines.len();
        } else if let Some(rel) = src_lines.iter().skip(cursor).position(|l| !l.trim().is_empty()) {
            found = cursor + rel;
            cursor = found + 1;
        }
        out.push(found.min(src_lines.len()));
    }
    (doc, out)
}

#[cfg(test)]
mod tests {
    use super::{Document, export, import};
    use craft_flow::{Cell, FBlock, FTable, Flow, Fmt, Inline, MAX_TABLE_CELLS, Para};
    use craft_markdown::{parse, parse_inlines};
    use craft_wordmodel::table::{MAX_COLS, MAX_ROWS};

    /// One block as Markdown.
    fn block_md(b: FBlock) -> String {
        craft_markdown::export(&craft_flow::to_doc(&Flow { blocks: vec![b], ..Default::default() })).trim_end().to_string()
    }

    fn inlines_md(i: &[Inline]) -> String {
        block_md(FBlock::Para(Para { inlines: i.to_vec(), ..Default::default() }))
    }

    fn table_md(t: &FTable, out: &mut Vec<String>) {
        out.push(block_md(FBlock::Table(t.clone())));
    }

    fn inl(s: &str) -> Vec<Inline> {
        parse_inlines(s, &Fmt::default(), 0, &Default::default())
    }

    fn spans(s: &str) -> Vec<(String, bool, bool)> {
        inl(s).into_iter().filter_map(|i| if let Inline::Text(t, f) = i { Some((t, f.bold, f.italic)) } else { None }).collect()
    }

    #[test]
    fn emphasis() {
        assert_eq!(spans("a *b* c"), vec![("a ".into(), false, false), ("b".into(), false, true), (" c".into(), false, false)]);
        assert_eq!(spans("**b**"), vec![("b".into(), true, false)]);
        assert_eq!(spans("***x***"), vec![("x".into(), true, true)]);
        assert_eq!(spans("*a **b** c*"), vec![("a ".into(), false, true), ("b".into(), true, true), (" c".into(), false, true)]);
        assert_eq!(spans("snake_case_name"), vec![("snake_case_name".into(), false, false)]);
        assert_eq!(spans("2 * 3 * 4"), vec![("2 * 3 * 4".into(), false, false)]);
        assert_eq!(spans("**unclosed"), vec![("**unclosed".into(), false, false)]);
        let s = inl("~~gone~~");
        assert!(matches!(&s[0], Inline::Text(t, f) if t == "gone" && f.strike));
    }

    #[test]
    fn links_code_escapes() {
        let s = inl("see [the *site*](http://x.org \"T\") and `a*b*` \\*lit\\* &amp; <https://y.com>");
        let link: Vec<_> = s
            .iter()
            .filter_map(|i| if let Inline::Text(t, f) = i { f.link.as_ref().map(|l| (t.clone(), l.clone(), f.italic)) } else { None })
            .collect();
        assert_eq!(link[0], ("the ".into(), "http://x.org".into(), false));
        assert_eq!(link[1], ("site".into(), "http://x.org".into(), true));
        assert!(link.iter().any(|l| &*l.1 == "https://y.com"));
        assert!(s.iter().any(|i| matches!(i, Inline::Text(t, f) if t == "a*b*" && f.code)));
        let text: String = s.iter().filter_map(|i| if let Inline::Text(t, _) = i { Some(t.as_str()) } else { None }).collect();
        assert!(text.contains("*lit* & "), "{text}");
    }

    #[test]
    fn blocks() {
        let f = parse(
            "# Title\n\nPara one\ncontinues.\n\n> quoted\n\n- a\n- b\n    1. nested\n\n```\ncode *x*\n```\n\n---\n\n| A | B |\n|---|:-:|\n| 1 | 2 |\n",
        );
        let kinds: Vec<String> = f
            .blocks
            .iter()
            .map(|b| match b {
                FBlock::Para(p) => format!("{:?}{:?}:{}", p.kind, p.list.map(|l| (l.ordered, l.level)), p.text()),
                FBlock::Table(t) => format!("table{}", t.rows.len()),
            })
            .collect();
        assert_eq!(
            kinds,
            vec![
                "Heading(1)None:Title",
                "NormalNone:Para one continues.",
                "QuoteNone:quoted",
                "NormalSome((false, 0)):a",
                "NormalSome((false, 0)):b",
                "NormalSome((true, 1)):nested",
                "CodeNone:code *x*",
                "RuleNone:",
                "table2",
            ]
        );
    }

    #[test]
    fn export_escapes_round_trip() {
        let mut p = Para::default();
        p.push_text("1. not a list *really*", &Fmt::default());
        let md = inlines_md(&p.inlines);
        let back = parse(&md);
        let FBlock::Para(q) = &back.blocks[0] else { panic!() };
        assert_eq!(q.text(), "1. not a list *really*");
        assert!(q.list.is_none());
    }

    #[test]
    fn single_backtick_code_span_escaped_pipe() {
        let md = "| Command | Status |\n| --- | --- |\n| `cmd \\| grep` | pass |\n";
        let flow = parse(md);
        let FBlock::Table(t) = &flow.blocks[0] else { panic!("expected table") };
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[1].len(), 2);
        let FBlock::Para(p0) = &t.rows[1][0].blocks[0] else { panic!() };
        assert_eq!(p0.inlines.len(), 1);
        assert!(matches!(&p0.inlines[0], Inline::Text(t, f) if t == "cmd | grep" && f.code));
        let FBlock::Para(p1) = &t.rows[1][1].blocks[0] else { panic!() };
        assert_eq!(p1.text(), "pass");

        let mut out = Vec::new();
        table_md(t, &mut out);
        let exported = out.join("\n");
        assert!(exported.contains("`cmd \\| grep`"), "Exported: {exported}");
    }

    #[test]
    fn double_backtick_code_span_escaped_pipe() {
        let md = "| Syntax | Note |\n| --- | --- |\n| ``a \\| b`` | second |\n";
        let flow = parse(md);
        let FBlock::Table(t) = &flow.blocks[0] else { panic!("expected table") };
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[1].len(), 2);
        let FBlock::Para(p0) = &t.rows[1][0].blocks[0] else { panic!() };
        assert_eq!(p0.inlines.len(), 1);
        assert!(matches!(&p0.inlines[0], Inline::Text(t, f) if t == "a | b" && f.code));
        let FBlock::Para(p1) = &t.rows[1][1].blocks[0] else { panic!() };
        assert_eq!(p1.text(), "second");
    }

    #[test]
    fn code_span_literal_backtick_and_escaped_pipe() {
        let md = "| Expression | Detail |\n| --- | --- |\n| ``a`b\\|c`` | distinct |\n";
        let flow = parse(md);
        let FBlock::Table(t) = &flow.blocks[0] else { panic!("expected table") };
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[1].len(), 2);
        let FBlock::Para(p0) = &t.rows[1][0].blocks[0] else { panic!() };
        assert_eq!(p0.inlines.len(), 1);
        assert!(matches!(&p0.inlines[0], Inline::Text(t, f) if t == "a`b|c" && f.code));
        let FBlock::Para(p1) = &t.rows[1][1].blocks[0] else { panic!() };
        assert_eq!(p1.text(), "distinct");
    }

    #[test]
    fn three_column_table_with_distinctive_text() {
        let md = "| Col1 | Col2 | Col3 |\n| --- | --- | --- |\n| `p1\\|q1` | Distinctive Two | Distinctive Three |\n";
        let flow = parse(md);
        let FBlock::Table(t) = &flow.blocks[0] else { panic!("expected table") };
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[1].len(), 3);
        assert_eq!(t.rows[1][0].text(), "p1|q1");
        assert_eq!(t.rows[1][1].text(), "Distinctive Two");
        assert_eq!(t.rows[1][2].text(), "Distinctive Three");
        let FBlock::Para(p0) = &t.rows[1][0].blocks[0] else { panic!() };
        assert!(matches!(&p0.inlines[0], Inline::Text(_, f) if f.code));
        let FBlock::Para(p1) = &t.rows[1][1].blocks[0] else { panic!() };
        assert!(matches!(&p1.inlines[0], Inline::Text(_, f) if !f.code));
        let FBlock::Para(p2) = &t.rows[1][2].blocks[0] else { panic!() };
        assert!(matches!(&p2.inlines[0], Inline::Text(_, f) if !f.code));
    }

    #[test]
    fn regular_table_cells_containing_escaped_pipes() {
        let md = "| Option | Description |\n| --- | --- |\n| Regular \\| Pipe | Normal text cell |\n";
        let flow = parse(md);
        let FBlock::Table(t) = &flow.blocks[0] else { panic!("expected table") };
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[1].len(), 2);
        assert_eq!(t.rows[1][0].text(), "Regular | Pipe");
        assert_eq!(t.rows[1][1].text(), "Normal text cell");
        let FBlock::Para(p0) = &t.rows[1][0].blocks[0] else { panic!() };
        assert!(matches!(&p0.inlines[0], Inline::Text(_, f) if !f.code));

        let mut out = Vec::new();
        table_md(t, &mut out);
        let exported = out.join("\n");
        assert!(exported.contains("Regular \\| Pipe"), "Exported: {exported}");
        assert!(!exported.contains("Regular \\\\| Pipe"), "Exported: {exported}");
    }

    #[test]
    fn unescaped_pipes_behave_as_gfm_column_separators() {
        let md = "| Header 1 | Header 2 |\n| --- | --- |\n| `raw|pipe` | Extra Column |\n";
        let flow = parse(md);
        let FBlock::Table(t) = &flow.blocks[0] else { panic!("expected table") };
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[1].len(), 2);
        assert_eq!(t.rows[1][0].text(), "`raw");
        assert_eq!(t.rows[1][1].text(), "pipe`");
    }

    #[test]
    fn ordinary_tables_and_standalone_code_spans_unchanged() {
        let md = "| Alpha | Beta |\n| --- | --- |\n| 1 | 2 |\n";
        let flow = parse(md);
        let FBlock::Table(t) = &flow.blocks[0] else { panic!() };
        let mut out = Vec::new();
        table_md(t, &mut out);
        assert_eq!(out.join("\n"), "| Alpha | Beta |\n| --- | --- |\n| 1 | 2 |");

        let mut p = Para::default();
        let f = Fmt { code: true, ..Default::default() };
        p.push_text("cmd | grep", &f);
        let exported = inlines_md(&p.inlines);
        assert_eq!(exported, "`cmd | grep`");
    }

    #[test]
    fn table_code_pipe_export_import_round_trip() {
        let mut table = FTable::default();
        let mut cell_a = Cell::default();
        let mut para_a = Para::default();
        let fmt_a = Fmt { code: true, ..Default::default() };
        para_a.push_text("a`b|c", &fmt_a);
        cell_a.blocks.push(FBlock::Para(para_a));

        let mut cell_b = Cell::default();
        let mut para_b = Para::default();
        para_b.push_text("CRITICAL_DISTINCTIVE_INFO", &Fmt::default());
        cell_b.blocks.push(FBlock::Para(para_b));

        let mut head_a = Cell::default();
        let mut head_para_a = Para::default();
        head_para_a.push_text("Col A", &Fmt::default());
        head_a.blocks.push(FBlock::Para(head_para_a));

        let mut head_b = Cell::default();
        let mut head_para_b = Para::default();
        head_para_b.push_text("Col B", &Fmt::default());
        head_b.blocks.push(FBlock::Para(head_para_b));

        table.rows.push(vec![head_a, head_b]);
        table.rows.push(vec![cell_a, cell_b]);

        let mut out = Vec::new();
        table_md(&table, &mut out);
        let exported_md = out.join("\n");

        assert!(exported_md.contains("``a`b\\|c``"), "Exported: {exported_md}");
        assert!(exported_md.contains("CRITICAL\\_DISTINCTIVE\\_INFO"), "Exported: {exported_md}");

        let back_flow = parse(&exported_md);
        let FBlock::Table(back_table) = &back_flow.blocks[0] else { panic!("expected table") };

        assert_eq!(back_table.rows.len(), 2, "Both rows must exist");
        let row1 = &back_table.rows[1];
        assert_eq!(row1.len(), 2, "Both cells must exist in row 1");

        let back_cell_a = &row1[0];
        let back_cell_b = &row1[1];
        assert_eq!(back_cell_a.text(), "a`b|c", "Cell A text must be preserved");
        assert_eq!(back_cell_b.text(), "CRITICAL_DISTINCTIVE_INFO", "Cell B text must be preserved");

        let FBlock::Para(back_p_a) = &back_cell_a.blocks[0] else { panic!() };
        assert_eq!(back_p_a.inlines.len(), 1);
        assert!(
            matches!(&back_p_a.inlines[0], Inline::Text(t, f) if t == "a`b|c" && f.code),
            "Code formatting must remain intact on Cell A: {:?}",
            back_p_a.inlines
        );

        let FBlock::Para(back_p_b) = &back_cell_b.blocks[0] else { panic!() };
        assert_eq!(back_p_b.inlines.len(), 1);
        assert!(
            matches!(&back_p_b.inlines[0], Inline::Text(t, f) if t == "CRITICAL_DISTINCTIVE_INFO" && !f.code),
            "Cell B formatting must remain plain text: {:?}",
            back_p_b.inlines
        );

        assert_eq!(back_cell_a.text(), "a`b|c");
        assert_eq!(back_cell_b.text(), "CRITICAL_DISTINCTIVE_INFO");

        assert!(!back_cell_a.text().contains("CRITICAL_DISTINCTIVE_INFO"));
        assert!(!back_cell_b.text().contains("a`b|c"));

        let doc = import(&exported_md);
        let re_exported = export(&doc).unwrap();
        assert!(re_exported.contains("``a`b\\|c``"), "Re-exported: {re_exported}");
        assert!(re_exported.contains("CRITICAL\\_DISTINCTIVE\\_INFO"), "Re-exported: {re_exported}");
        let doc2 = import(&re_exported);
        let back_flow2 = super::model::from_doc(&doc2);
        let super::model::FBlock::Table(back_table2) = &back_flow2.blocks[0] else { panic!() };
        assert_eq!(back_table2.rows[1][0].text(), "a`b|c");
        assert_eq!(back_table2.rows[1][1].text(), "CRITICAL_DISTINCTIVE_INFO");
    }

    #[test]
    fn exported_link_destinations_read_back_unchanged() {
        // Removing `<` and `>` from a destination after the safety check could make a relative
        // target a script or network-path one (`java<script:…` → `javascript:…`). They are
        // escaped instead, as are backslash escapes and entity references a reader would decode.
        let md = |l: &str| inlines_md(&[Inline::Text("x".into(), Fmt { link: Some(l.into()), ..Default::default() })]);
        assert_eq!(md("java<script:alert(1)"), "[x](<java\\<script:alert(1)>)");
        for l in [
            "java<script:alert(1)",
            "/</evil.example/(x)",
            "a>b c",
            "&#106;avascript:alert(1)",
            "&#x6A;avascript:x",
            "&amp;",
            "javascript\\:x",
            "dir\\",
            "dir\\(1)\\",
            "q?a=1&b=2",
        ] {
            let out = md(l);
            let back = inl(&out);
            let got: Vec<_> =
                back.iter().filter_map(|i| if let Inline::Text(_, f) = i { f.link.as_deref().map(str::to_string) } else { None }).collect();
            assert_eq!(got, [l.to_string()], "{l:?} → {out:?}");
        }
        // Ordinary destinations are written as before.
        assert_eq!(md("https://example.com/a?b=1&c=2"), "[x](https://example.com/a?b=1&c=2)");
        assert_eq!(md("https://example.com/a b"), "[x](<https://example.com/a b>)");
        assert_eq!(md("https://e.com/x\ny"), "[x](https://e.com/xy)");
    }

    #[test]
    fn a_paragraph_of_delimiters_parses_in_linear_time() {
        // #3714: each delimiter's literal looked back for the text before it, to the start of
        // the paragraph when there was none (quadratic).
        let src = "*_".repeat(200_000);
        let t = std::time::Instant::now();
        let out = inl(&src);
        assert!(t.elapsed() < std::time::Duration::from_secs(2), "{:?}", t.elapsed());
        let text: String = out.iter().filter_map(|i| if let Inline::Text(t, _) = i { Some(t.as_str()) } else { None }).collect();
        assert!(text.chars().all(|c| matches!(c, '*' | '_')), "only delimiters come out");
        // Literal delimiters still take the link of the text before them.
        let s = inl("[a](http://x.org) [b*](http://y.org)");
        assert!(s.iter().any(|i| matches!(i, Inline::Text(t, f) if t == "b*" && f.link.as_deref() == Some("http://y.org"))), "{s:?}");
    }

    #[test]
    fn table_cells_past_the_document_limits_are_not_built() {
        // Every body row was padded to the header's width before any cap.
        let wide = format!("{}|\n{}|\n|\n| b |\n", "|a".repeat(50_000), "|-".repeat(50_000));
        let flow = parse(&wide);
        let FBlock::Table(t) = &flow.blocks[0] else { panic!("expected table") };
        assert_eq!(t.rows.len(), 3);
        assert!(t.rows.iter().all(|r| r.len() == MAX_COLS));
        assert_eq!(t.rows[2][0].text(), "b");
        // Rows past the limit still belong to the table, so the text after it reads as before.
        let tall = format!("| a |\n| - |\n{}\nafter\n", "| x |\n".repeat(MAX_ROWS + 10));
        let flow = parse(&tall);
        let FBlock::Table(t) = &flow.blocks[0] else { panic!("expected table") };
        assert_eq!(t.rows.len(), MAX_ROWS);
        let FBlock::Para(p) = &flow.blocks[1] else { panic!("expected paragraph") };
        assert_eq!(p.text(), "after");
        assert_eq!(flow.blocks.len(), 2);
    }

    #[test]
    fn tables_share_one_cell_budget() {
        // A short row is padded to its header's width, so a small file of one-cell rows under wide
        // headers made millions of cells. Rows past the budget are left out, and their lines make
        // no paragraphs.
        let header = |n: usize| format!("|{}|\n|{}|\n", vec![" h "; n].join("|"), vec!["-"; n].join("|"));
        let fits = MAX_TABLE_CELLS / MAX_COLS;
        let src = format!("{}{}\nafter\n\n{}| 1 | 2 |\n", header(MAX_COLS), "| x |\n".repeat(fits + 100), header(2));
        let flow = parse(&src);
        let tables: Vec<&FTable> = flow.blocks.iter().filter_map(|b| if let FBlock::Table(t) = b { Some(t) } else { None }).collect();
        let cells: usize = tables.iter().flat_map(|t| &t.rows).map(Vec::len).sum();
        assert!(cells <= MAX_TABLE_CELLS, "{cells} cells");
        assert_eq!(tables.iter().map(|t| t.rows.len()).collect::<Vec<_>>(), [fits], "the second table is past the budget");
        let texts: Vec<String> = flow.blocks.iter().filter_map(|b| if let FBlock::Para(p) = b { Some(p.text()) } else { None }).collect();
        assert_eq!(texts, ["after"]);
        // Each document has a budget of its own.
        let flow = parse(&format!("{}| 1 | 2 |\n", header(2)));
        let [FBlock::Table(t)] = flow.blocks.as_slice() else { panic!("{:?}", flow.blocks) };
        assert_eq!(t.rows.len(), 2);
    }

    #[test]
    fn a_wide_table_still_checks_every_header_and_delimiter_cell() {
        // Only the first 63 columns are kept, but every cell is counted and checked.
        let head = "|a".repeat(100) + "|\n";
        let delim = |bad: Option<usize>| (0..100).map(|i| if Some(i) == bad { "|x" } else { "|-" }).collect::<String>() + "|\n";
        let is_table = |md: String| matches!(parse(&md).blocks.first(), Some(FBlock::Table(_)));
        assert!(is_table(format!("{head}{}| b |\n", delim(None))));
        assert!(!is_table(format!("{head}{}| b |\n", delim(Some(80)))), "a bad delimiter cell past the kept ones");
        assert!(!is_table(format!("{}|\n{}| b |\n", "|a".repeat(99), delim(None))), "99 header cells, 100 delimiter cells");
    }

    fn paras(d: &Document) -> Vec<(String, Option<doc4me_doc::props::NumRef>, Option<u8>)> {
        d.body.iter().filter_map(|b| b.as_para()).map(|p| (p.text.clone(), p.props.numbering, p.props.list_item)).collect()
    }

    /// Links by reference work, and their definitions and HTML comments are no text of the document.
    #[test]
    fn reference_links_and_comments() {
        let d = import("See [the *guide*][g] and [คู่มือ].\n\n<!-- hidden\nnote -->\n\n[g]: https://e.com/a \"T\"\n[คู่มือ]: https://e.com/b\n");
        assert_eq!(paras(&d).iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["See the guide and คู่มือ."]);
        let md = export(&d).unwrap();
        assert!(md.contains("https://e.com/a") && md.contains("[คู่มือ](https://e.com/b)"), "{md}");
    }

    /// A list keeps its first number, and an item's further paragraph stays in it without a number:
    /// the next item goes on counting, before and after saving.
    #[test]
    fn lists_keep_their_start_and_their_items_paragraphs() {
        let src = "5. หนึ่ง\n\n   ย่อหน้าต่อ\n\n6. สอง\n";
        let mut d = import(src);
        for _ in 0..2 {
            let p = paras(&d);
            assert_eq!(p.len(), 3, "{p:?}");
            assert_eq!((p[1].0.as_str(), p[1].1, p[1].2), ("ย่อหน้าต่อ", None, Some(0)));
            assert!(p[0].1.is_some() && p[0].1 == p[2].1, "one list: {p:?}");
            let num = p[0].1.unwrap();
            assert_eq!(d.numbering.level(num.num, num.level).map(|l| l.start), Some(5));
            let md = export(&d).unwrap();
            assert!(md.contains("5. หนึ่ง") && md.contains("6. สอง"), "{md}");
            d = import(&md);
        }
    }

    /// A list in a block quote stays in the quote, and a tab may follow a list marker.
    #[test]
    fn quoted_lists_and_tabbed_markers() {
        let d = import("> - a\n> - b\n\n-\tc\n");
        let p = paras(&d);
        assert_eq!(p.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert!(p.iter().all(|p| p.1.is_some()), "{p:?}");
        assert!(export(&d).unwrap().contains("> - a"));
    }
}
