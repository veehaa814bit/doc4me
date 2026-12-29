//! `layout.pageSetup` with `change`: what the Page Setup dialog changed, applied together. Either
//! all of it fits and is one undo step, or nothing changes.

use super::*;

/// What `change` may hold.
const KEYS: [&str; 20] = [
    "width",
    "height",
    "orientation",
    "top",
    "bottom",
    "left",
    "right",
    "gutter",
    "gutterAtTop",
    "mirror",
    "bookFold",
    "sheets",
    "header",
    "footer",
    "start",
    "verticalAlign",
    "differentFirstPage",
    "differentOddEven",
    "rtl",
    "grid",
];

/// The farthest a header or footer can be from the page's edge, as `hf.position` takes it.
const MAX_HF_DISTANCE: f32 = 300.0;

/// A number of points of `change`, refused when it isn't one.
fn points(c: &Value, key: &str) -> Result<Option<f32>, CmdError> {
    match c.get(key) {
        None => Ok(None),
        Some(_) => p::f32(c, key).map(Some).ok_or_else(|| CmdError::Params(format!("`{key}` must be a number of points"))),
    }
}

/// A yes or no of `change`, refused when it isn't one.
fn flag(c: &Value, key: &str) -> Result<Option<bool>, CmdError> {
    match c.get(key) {
        None => Ok(None),
        Some(x) => x.as_bool().map(Some).ok_or_else(|| CmdError::Params(format!("`{key}` must be true or false"))),
    }
}

/// How the section begins, by `start`'s name.
fn start_of(name: &str) -> Option<SectionStart> {
    Some(match name {
        "nextPage" => SectionStart::NextPage,
        "continuous" => SectionStart::Continuous,
        "evenPage" => SectionStart::EvenPage,
        "oddPage" => SectionStart::OddPage,
        "newColumn" => SectionStart::NextColumn,
        _ => return None,
    })
}

/// `start`'s name for how a section begins.
pub fn start_name(start: SectionStart) -> &'static str {
    match start {
        SectionStart::NextPage => "nextPage",
        SectionStart::Continuous => "continuous",
        SectionStart::EvenPage => "evenPage",
        SectionStart::OddPage => "oddPage",
        SectionStart::NextColumn => "newColumn",
    }
}

/// The ends of the sections `apply` names. `forward` and `selection` put a section break at the
/// caret, or at both ends of the selected text, where no section begins or ends already.
fn targets(s: &mut Session, apply: &str) -> Result<Vec<usize>, CmdError> {
    let ends = |s: &Session| s.doc.sections().iter().map(|(end, _)| *end).collect::<Vec<_>>();
    match apply {
        "section" => Ok(match crate::cmd::hf::editing_section_end(s) {
            Some(end) => vec![end],
            None => selected_section_ends(s),
        }),
        "document" => Ok(ends(s)),
        "forward" => {
            let at = s.sel.ordered().0;
            if at.story != StoryRef::Body || at.path.depth() > 0 {
                return Err(CmdError::Failed("section breaks go in the main text".into()));
            }
            let block = at.path.last();
            let begins = at.off == 0 && (block == 0 || ends(s).contains(&(block - 1)));
            if !begins {
                s.sel = Selection::caret(at);
                breaks(s, &json!({"kind": "nextPage"}))?;
            }
            let from = block_of(s);
            Ok(ends(s).into_iter().filter(|end| *end >= from).collect())
        }
        "selection" => {
            let (first, last) = section_selected_text(s, "nextPage")?;
            Ok(ends(s).into_iter().filter(|end| (first..=last).contains(end)).collect())
        }
        x => Err(CmdError::Params(format!("unknown apply `{x}` (section, document, forward or selection)"))),
    }
}

/// `layout.pageSetup {"change": {…}, "apply"?: …}`.
pub(super) fn change(s: &mut Session, v: &Value) -> CmdResult {
    let c = v.get("change").unwrap_or(&Value::Null);
    let given = c.as_object().ok_or_else(|| CmdError::Params("`change` holds what to change".into()))?;
    if let Some(key) = given.keys().find(|k| !KEYS.contains(&k.as_str())) {
        return Err(CmdError::Params(format!("page setup has no `{key}`")));
    }
    let side = |key: &str| -> Result<Option<f32>, CmdError> {
        match points(c, key)? {
            Some(x) if x <= 0.0 => Err(CmdError::Params("a page's sides are positive numbers of points".into())),
            x => Ok(x.map(|x| x.clamp(MIN_PAGE_SIDE, MAX_PAGE_SIDE))),
        }
    };
    let (width, height) = (side("width")?, side("height")?);
    let landscape = match c.get("orientation").map(|o| o.as_str()) {
        None => None,
        Some(Some("landscape")) => Some(true),
        Some(Some("portrait")) => Some(false),
        _ => return Err(CmdError::Params("`orientation` is portrait or landscape".into())),
    };
    // A top or bottom below zero is an exact one: the text goes under a tall header or footer.
    let across = |key: &str| Ok::<_, CmdError>(points(c, key)?.map(|m| m.max(0.0)));
    let sides = [points(c, "top")?, points(c, "bottom")?, across("left")?, across("right")?];
    let gutter = points(c, "gutter")?.map(|g| g.max(0.0));
    let (header, footer) = (points(c, "header")?, points(c, "footer")?);
    let start = match c.get("start").map(|x| x.as_str().and_then(start_of)) {
        None => None,
        Some(Some(start)) => Some(start),
        Some(None) => return Err(CmdError::Params("`start` is nextPage, continuous, evenPage, oddPage or newColumn".into())),
    };
    let valign = match c.get("verticalAlign").map(|x| x.as_str().and_then(vertical_align)) {
        None => None,
        Some(Some(align)) => Some(align),
        Some(None) => return Err(CmdError::Params("`verticalAlign` is top, center, justify or bottom".into())),
    };
    let (first, rtl) = (flag(c, "differentFirstPage")?, flag(c, "rtl")?);
    let (mirror, at_top, odd_even, fold) = (flag(c, "mirror")?, flag(c, "gutterAtTop")?, flag(c, "differentOddEven")?, flag(c, "bookFold")?);
    let sheets = p::u64(c, "sheets").map(|n| n.min(u64::from(doc4me_doc::MAX_BOOK_FOLD_SHEETS)) as u32);

    let page = crate::cmd::hf::context(s);
    let ends = targets(s, p::str(v, "apply").unwrap_or("section"))?;
    let folded = (s.doc.settings.book_fold, s.doc.settings.book_fold_sheets);
    let fold = (fold.unwrap_or(folded.0), sheets.unwrap_or(folded.1));
    // Out of a booklet the pages are whole sheets again before the rest is set on them.
    if folded.0 && !fold.0 {
        s.doc.set_book_fold(false, 0);
    }
    for end in &ends {
        let x = s.doc.section_mut(*end);
        if width.is_some() || height.is_some() {
            // A booklet's page is half a sheet, which is what its paper size means.
            let half = if folded.0 && fold.0 { 2.0 } else { 1.0 };
            let (w, h) = (width.unwrap_or(x.page_w * half), height.unwrap_or(x.page_h));
            let (long, short) = (w.max(h), w.min(h));
            (x.page_w, x.page_h) = match (half > 1.0, x.landscape) {
                (true, _) => (long / half, short),
                (_, true) => (long, short),
                _ => (short, long),
            };
        }
        if let Some(on) = landscape {
            x.set_landscape(on);
        }
        for (side, m) in [&mut x.margin_top, &mut x.margin_bottom, &mut x.margin_left, &mut x.margin_right].into_iter().zip(sides) {
            if let Some(m) = m {
                *side = m;
            }
        }
        if let Some(g) = gutter {
            x.gutter = g;
        }
        if let Some(h) = header {
            x.header = h.clamp(0.0, MAX_HF_DISTANCE);
        }
        if let Some(f) = footer {
            x.footer = f.clamp(0.0, MAX_HF_DISTANCE);
        }
        if let Some(start) = start {
            x.start = start;
        }
        if let Some(align) = valign {
            x.valign = align;
        }
        if let Some(on) = first {
            x.title_page = on;
        }
        if let Some(on) = rtl {
            x.rtl = on;
        }
    }
    if let Some(on) = mirror {
        s.doc.settings.mirror_margins = on;
    }
    if let Some(on) = at_top {
        s.doc.settings.gutter_at_top = on;
    }
    if let Some(on) = odd_even {
        s.doc.settings.even_odd_headers = on;
    }
    if fold.0 && fold != folded {
        s.doc.set_book_fold(true, fold.1);
    }
    // Page size and margins are checked where they were touched: a file can hold sections that
    // never fitted, and a change of something else leaves those as they are.
    let resized = ["width", "height", "orientation", "top", "bottom", "left", "right", "gutter", "bookFold"].iter().any(|k| given.contains_key(*k));
    let touched: Vec<usize> = if fold.0 != folded.0 { s.doc.sections().iter().map(|(end, _)| *end).collect() } else { ends.clone() };
    let fits = |x: &SectionProps| {
        margins_fit((x.page_w, x.page_h), (x.margin_top.abs(), x.margin_bottom.abs(), x.margin_left.abs(), x.margin_right.abs()), x.gutter)
    };
    if resized && !s.doc.sections().iter().filter(|(end, _)| touched.contains(end)).all(|(_, x)| fits(x)) {
        return Err(CmdError::Params(MARGINS_DONT_FIT.into()));
    }
    if let Some(grid) = c.get("grid") {
        let change = GridChange::read(grid)?;
        let size = grid_font_size(s);
        for end in &ends {
            change.apply(s.doc.section_mut(*end), size);
        }
    }
    crate::cmd::hf::follow_page(s, page);
    Ok(serde_json::to_value(sect_here(s)).unwrap_or(Value::Null))
}
