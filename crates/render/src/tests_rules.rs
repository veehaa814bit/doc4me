//! Rules on the pixel grid, flat line ends, and paths and dash patterns no canvas can hold
//! (WordCraft #5967, #2892).

use super::*;

#[test]
fn paths_far_past_every_canvas_are_not_flattened() {
    let line = |x: f64| {
        let mut p = kurbo::BezPath::new();
        p.move_to((0.0, 0.0));
        p.curve_to((x, 0.0), (x, x), (0.0, x));
        p
    };
    assert!(path_extent_ok(Affine::IDENTITY, &line(500.0)));
    assert!(path_extent_ok(Affine::scale(4.0), &line(200_000.0)), "a large page at a high zoom");
    assert!(!path_extent_ok(Affine::IDENTITY, &line(1e15)));
    assert!(!path_extent_ok(Affine::scale(1e12), &line(10.0)));
    assert!(!path_extent_ok(Affine::IDENTITY, &line(f64::NAN)));
}

#[test]
fn rules_of_one_width_cover_the_same_whole_pixels_at_every_zoom() {
    for zoom in [0.5, 0.6, 0.75] {
        for ppp in [1.0, 1.25] {
            let k = zoom * ppp * 96.0 / 72.0;
            let view = Affine::new([k, 0.0, 0.0, k, 37.3, 12.9]);
            let mut widths = Vec::new();
            for i in 0..20 {
                let pos = 10.0 + f64::from(i) * 17.37;
                let (w_h, (_, oy)) = snap_rule(view, (800, 1200), (5.0, pos, 400.0, pos), 0.5).unwrap();
                let (w_v, (ox, _)) = snap_rule(view, (800, 1200), (pos, 5.0, pos, 400.0), 0.5).unwrap();
                widths.push(w_h);
                widths.push(w_v);
                for (w, centre) in [(w_h, (pos + oy) * k + 12.9), (w_v, (pos + ox) * k + 37.3)] {
                    let edge = centre - w / 2.0;
                    assert!((edge - edge.round()).abs() < 1e-9, "zoom {zoom} ppp {ppp}: edge {edge} is off the pixel grid");
                }
            }
            assert!(widths.iter().all(|w| *w == widths[0] && *w >= 1.0 && w.fract() == 0.0), "zoom {zoom} ppp {ppp}: {widths:?}");
        }
    }
    assert!(snap_rule(Affine::rotate(0.3), (800, 1200), (0.0, 0.0, 9.0, 0.0), 0.5).is_none());
    assert!(snap_rule(Affine::scale(2.0), (800, 1200), (0.0, 0.0, 9.0, 4.0), 0.5).is_none());
}

#[test]
fn rules_snap_by_the_scale_across_them_on_a_page_scaled_a_little_differently_each_way() {
    // A page raster made to fill a whole number of pixels is scaled a pixel in a thousand or two
    // differently across and down. A level rule lies where the scale down the page puts it, and
    // an upright one where the scale across does.
    for (kx, ky, raster) in [
        (2.0, 2.002, (1190, 1685)),
        (2.002, 2.0, (1192, 1684)),
        (2.933, 2.9334, (1746, 2470)),
        (1.3333, 1.3329, (794, 1122)),
        (198.0 / 595.28, 281.0 / 841.89, (198, 281)),
    ] {
        let view = Affine::new([kx, 0.0, 0.0, ky, 37.3, 12.9]);
        assert!(is_upright(view, raster));
        for i in 0..40 {
            let pos = 10.0 + f64::from(i) * 17.37;
            let (w_h, (_, oy)) = snap_rule(view, raster, (5.0, pos, 400.0, pos), 0.5).unwrap();
            let (w_v, (ox, _)) = snap_rule(view, raster, (pos, 5.0, pos, 400.0), 0.5).unwrap();
            for (w, centre, lies) in [(w_h, (pos + oy) * ky + 12.9, pos * ky + 12.9), (w_v, (pos + ox) * kx + 37.3, pos * kx + 37.3)] {
                let edge = centre - w / 2.0;
                assert!((edge - edge.round()).abs() < 1e-9, "scales {kx} {ky}: edge {edge} is off the pixel grid");
                // Snapped onto the grid from where it lies: never further than its own width and half a pixel.
                assert!((centre - lies).abs() <= w / 2.0 + 0.5 + 1e-9, "scales {kx} {ky}: moved {} px", centre - lies);
            }
        }
    }
    // A level rule at 250 pt, half a point wide, at 2.0 across and 2.002 down, is a pixel
    // wide and centred on 500.5 already. It stays there.
    let view = Affine::scale_non_uniform(2.0, 2.002);
    let (w, (_, oy)) = snap_rule(view, (800, 1200), (5.0, 250.0, 400.0, 250.0), 0.5).unwrap();
    assert_eq!(w, 1.0);
    assert!(((250.0 + oy) * 2.002 - 500.5).abs() < 1e-9, "centre {}", (250.0 + oy) * 2.002);
    assert_eq!((rule_scale(view, true), rule_scale(view, false)), (2.002, 2.0));
}

/// A rule is stroked with flat ends, as the PDF export and Word draw them: a round cap sticks half
/// the width out past every end, over the neighbouring border at each corner of a table.
#[test]
fn a_thick_rule_ends_flat_not_round() {
    let d = Document::new();
    let rule = |stroke| Draw::Line { x0: 10.0, y0: 10.0, x1: 30.0, y1: 10.0, width: 8.0, color: Rgb::BLACK, stroke, alpha: 1.0, text_bg: None };
    let shot = |stroke| render_items(&d, &[rule(stroke)], doc4me_geom::Rect::new(0.0, 0.0, 40.0, 20.0), 1.0, &RenderOptions::default());
    let ink = |img: &Rendered, x: u32, y: u32| img.pixel(x, y)[3] > 128;
    // An 8 pt rule from x=10 to x=30 covers y 6..14, and nothing beyond either end.
    let img = shot(Stroke::Solid);
    assert!(ink(&img, 15, 10), "the rule itself is drawn");
    assert!(!ink(&img, 6, 10) && !ink(&img, 33, 10), "no round cap past x=10 or x=30");
    for stroke in [Stroke::Double, Stroke::Triple] {
        let img = shot(stroke);
        let drawn: Vec<u32> = (0..20).filter(|y| ink(&img, 15, *y)).collect();
        assert!(!drawn.is_empty(), "{stroke:?} is drawn");
        assert!(drawn.iter().all(|y| !ink(&img, 31, *y)), "{stroke:?} ends at x=30");
    }
}

/// A thin border keeps one weight wherever it falls on the page: whole dark pixel rows, never two
/// half-dark ones.
#[test]
fn thin_borders_are_one_whole_pixel_row_wherever_they_fall() {
    let d = Document::new();
    for y in [10.0f32, 10.2, 10.37, 10.5, 10.81] {
        let rule = Draw::Line { x0: 5.0, y0: y, x1: 35.0, y1: y, width: 0.5, color: Rgb::BLACK, stroke: Stroke::Solid, alpha: 1.0, text_bg: None };
        let img = render_items(&d, &[rule], doc4me_geom::Rect::new(0.0, 0.0, 40.0, 20.0), 1.0, &RenderOptions::default());
        let rows: Vec<u8> = (0..20).map(|py| img.pixel(20, py)[3]).filter(|a| *a > 0).collect();
        assert_eq!(rows, [255], "y {y}");
    }
}

/// Dash lengths come from files (`a:custDash`): a pattern that can't be drawn is a solid line.
#[test]
fn hostile_dash_patterns_draw_solid_and_finish() {
    for dash in [vec![1e-30, 1e-30], vec![1e-30], vec![-1.0, 2.0], vec![f64::NAN, 1.0], vec![f64::INFINITY, 1.0], vec![0.0, 0.0], vec![]] {
        assert!(safe_dashes(dash.clone(), 80.0).is_empty(), "{dash:?} draws solid");
    }
    assert_eq!(safe_dashes([3.0, 1.0], 1000.0).len(), 2);
    assert!(safe_dashes([1e-3, 1e-3], 1000.0).is_empty(), "a million pieces");
    assert!(safe_dashes(std::iter::repeat_n(1.0, 200_000), 1.0).is_empty(), "too many entries");
    let square = kurbo::Rect::new(0.0, 0.0, 10.0, 10.0).to_path(0.1);
    assert!((path_len_bound(&square) - 40.0).abs() < 1e-9);
}
