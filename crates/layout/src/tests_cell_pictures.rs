//! A cell's background picture (ODF): drawn over the shading and under the text, cut off at the
//! cell's edges, and going on with the cell over page breaks.

use doc4me_doc::props::{CellPicture, PictureRepeat, Rgb, VMerge};
use doc4me_doc::{Block, Document, Paragraph, Table, para_block};

use crate::{DocLayout, LayoutCache, LayoutOptions, Placed, Rect};

fn lay(d: &Document) -> DocLayout {
    crate::layout(d, &mut LayoutCache::new(), &LayoutOptions::default())
}

fn text(s: &str) -> std::sync::Arc<Block> {
    para_block(Paragraph::with_text(s, Default::default()))
}

fn picture(d: &mut Document, size: [f32; 2], repeat: PictureRepeat, align: [f32; 2]) -> Option<Box<CellPicture>> {
    Some(Box::new(CellPicture { media: d.add_media(vec![0; 8], "png"), size, repeat, align }))
}

fn with(mut d: Document, t: Table) -> Document {
    d.body = vec![std::sync::Arc::new(Block::Table(t)), text("After")];
    d
}

fn clips(l: &DocLayout, page: usize) -> Vec<(Rect, Vec<Rect>)> {
    let image = |it: &Placed| if let Placed::Image { rect, .. } = it { Some(*rect) } else { None };
    l.pages[page]
        .items
        .iter()
        .filter_map(|it| if let Placed::Clip { rect, items, .. } = it { Some((*rect, items.iter().filter_map(image).collect())) } else { None })
        .collect()
}

fn cells(l: &DocLayout, page: usize) -> Vec<Rect> {
    l.pages[page].items.iter().filter_map(|it| if let Placed::Cell { rect, .. } = it { Some(*rect) } else { None }).collect()
}

#[test]
fn it_is_placed_tiled_or_stretched_in_the_cell() {
    let one = |size, repeat, align| {
        let mut d = Document::new();
        let mut t = Table::new(1, 1, 200.0);
        t.rows[0].cells[0].props.picture = picture(&mut d, size, repeat, align);
        t.rows[0].cells[0].props.shading = Some(Rgb(1, 2, 3));
        let l = lay(&with(d, t));
        let fill = l.pages[0].items.iter().position(|it| matches!(it, Placed::Fill { .. })).unwrap();
        let clip = l.pages[0].items.iter().position(|it| matches!(it, Placed::Clip { .. })).unwrap();
        let line = l.pages[0].items.iter().position(|it| matches!(it, Placed::Lines { .. })).unwrap();
        assert!(fill < clip && clip < line, "over the shading, under the text");
        let mut c = clips(&l, 0);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].0, cells(&l, 0)[0]);
        c.remove(0)
    };
    let (cell, images) = one([30.0, 6.0], PictureRepeat::None, [1.0, 0.5]);
    assert!((images[0].right() - cell.right()).abs() < 0.01 && (images[0].y + 3.0 - cell.y - cell.h / 2.0).abs() < 0.01, "{images:?} in {cell:?}");
    let (cell, images) = one([30.0, 6.0], PictureRepeat::Tile, [0.0, 0.0]);
    assert_eq!(images.len(), (cell.w / 30.0).ceil() as usize * (cell.h / 6.0).ceil() as usize);
    // An ordinary small picture is still tiled in a cell as tall as the page.
    let mut d = Document::new();
    let mut t = Table::new(1, 1, 200.0);
    t.rows[0].cells[0].props.picture = picture(&mut d, [12.0, 12.0], PictureRepeat::Tile, [0.0, 0.0]);
    t.rows[0].cells[0].blocks = (0..30).map(|_| text("Line")).collect();
    let l = lay(&with(d, t));
    assert!(clips(&l, 0)[0].1.len() > 400 && clips(&l, 0)[0].1.iter().all(|r| r.w == 12.0));
    // More tiles than are drawn: one over the whole cell.
    let (cell, images) = one([1.0, 0.5], PictureRepeat::Tile, [0.0, 0.0]);
    assert_eq!(images, [cell]);
    let (cell, images) = one([30.0, 6.0], PictureRepeat::Stretch, [0.0, 0.0]);
    assert_eq!(images, [cell]);
}

#[test]
fn hostile_sizes_draw_nothing_odd() {
    for size in [[0.0, 0.0], [f32::NAN, 5.0], [f32::INFINITY, 5.0], [-3.0, 9.0], [f32::MAX, f32::MAX]] {
        for repeat in [PictureRepeat::None, PictureRepeat::Tile, PictureRepeat::Stretch] {
            let mut d = Document::new();
            let mut t = Table::new(1, 1, 200.0);
            t.rows[0].cells[0].props.picture = picture(&mut d, size, repeat, [f32::NAN, 9.0]);
            let l = lay(&with(d, t));
            assert!(clips(&l, 0).iter().all(|(r, items)| r.h.is_finite() && items.len() <= 400));
        }
    }
}

#[test]
fn a_row_split_over_two_pages_shows_it_on_both() {
    for repeat in [PictureRepeat::Tile, PictureRepeat::Stretch] {
        let mut d = Document::new();
        let mut t = Table::new(1, 1, 200.0);
        t.rows[0].cells[0].props.picture = picture(&mut d, [30.0, 40.0], repeat, [0.0, 0.0]);
        t.rows[0].cells[0].blocks = (0..90).map(|i| text(&format!("Line {i}"))).collect();
        let l = lay(&with(d, t));
        assert!(l.pages.len() >= 2, "the row splits");
        for n in 0..2 {
            let c = clips(&l, n);
            assert_eq!(c.len(), 1, "page {n}");
            let (clip, images) = &c[0];
            let cell = cells(&l, n)[0];
            assert!((clip.y - cell.y).abs() < 0.01 && (clip.h - cell.h).abs() < 0.01, "page {n}: {clip:?} in {cell:?}");
            assert!(images.iter().any(|r| r.y <= clip.y + 0.01) && images.iter().any(|r| r.bottom() >= clip.bottom() - 0.01), "page {n} is covered");
            let first = l.pages[n].items.iter().find_map(|it| if let Placed::Lines { y, .. } = it { Some(*y) } else { None }).unwrap();
            assert!(first - clip.y < 20.0, "page {n}: the text starts at the top");
        }
    }
}

#[test]
fn a_merged_cell_shows_it_on_every_page() {
    for repeat in [PictureRepeat::Tile, PictureRepeat::Stretch] {
        let mut d = Document::new();
        let mut t = Table::new(60, 2, 200.0);
        t.rows[0].cells[0].props.vmerge = VMerge::Restart;
        t.rows[0].cells[0].props.picture = picture(&mut d, [30.0, 20.0], repeat, [0.0, 0.0]);
        for (r, row) in t.rows.iter_mut().enumerate() {
            if r > 0 {
                row.cells[0].props.vmerge = VMerge::Continue;
            }
            row.cells[1].blocks = vec![text(&format!("Row {r}"))];
        }
        let l = lay(&with(d, t));
        assert!(l.pages.len() >= 2);
        for n in 0..2 {
            let c = clips(&l, n);
            assert_eq!(c.len(), 1, "page {n}: {c:?}");
            let (clip, images) = &c[0];
            let bottom = cells(&l, n).iter().map(|r| r.bottom()).fold(0.0, f32::max);
            assert!((clip.bottom() - bottom).abs() < 0.01, "page {n}: ends with the rows there, {clip:?} vs {bottom}");
            assert!(images.iter().all(|r| r.y < clip.bottom()) && images.iter().any(|r| r.bottom() >= clip.bottom() - 0.01), "page {n} is covered");
        }
    }
}
