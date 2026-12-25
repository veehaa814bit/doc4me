use super::*;

/// Points along a closed polygon, `per` to a side, with a little deterministic hand wobble.
fn around(corners: &[[f32; 2]], per: usize) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    for (i, a) in corners.iter().enumerate() {
        let b = corners[(i + 1) % corners.len()];
        for k in 0..per {
            let t = k as f32 / per as f32;
            let wob = (out.len() as f32 * 1.7).sin() * 0.6;
            out.push([a[0] + (b[0] - a[0]) * t + wob, a[1] + (b[1] - a[1]) * t - wob]);
        }
    }
    out.push(corners[0]);
    out
}

/// Points from `a` towards `b` (not including `b`), `n` of them.
fn line(a: [f32; 2], b: [f32; 2], n: usize) -> Vec<[f32; 2]> {
    (0..n).map(|k| k as f32 / n as f32).map(|t| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]).collect()
}

/// A shaft from `tail` to `tip`, then a closed triangle head drawn round the tip in the same
/// stroke (tip, one barb end, the other, back to the tip); `n` shaft points, `m` per side.
fn closed_arrow_n(tail: [f32; 2], tip: [f32; 2], barb: f32, spread_deg: f32, n: usize, m: usize) -> Vec<[f32; 2]> {
    let [b1, b2] = barb_ends(tail, tip, barb, spread_deg);
    let mut pts = line(tail, tip, n);
    pts.extend(line(tip, b1, m));
    pts.extend(line(b1, b2, m));
    pts.extend(line(b2, tip, m));
    pts.push(tip);
    pts
}

/// The ends of a head's two barbs at `tip`, `barb` long, `spread_deg` either side of the shaft.
fn barb_ends(tail: [f32; 2], tip: [f32; 2], barb: f32, spread_deg: f32) -> [[f32; 2]; 2] {
    let back = (tail[1] - tip[1]).atan2(tail[0] - tip[0]);
    let end = |sign: f32| {
        let a = back + sign * spread_deg.to_radians();
        [tip[0] + barb * a.cos(), tip[1] + barb * a.sin()]
    };
    [end(1.0), end(-1.0)]
}

#[test]
fn arrows_with_a_closed_triangle_head_in_one_stroke_are_recognised_both_ways() {
    for (tail, tip) in
        [([20.0, 100.0], [180.0, 100.0]), ([180.0, 100.0], [20.0, 100.0]), ([100.0, 180.0], [100.0, 20.0]), ([150.0, 120.0], [30.0, 30.0])]
    {
        for stroke in [closed_arrow_n(tail, tip, 25.0, 30.0, 24, 5), closed_arrow_n(tail, tip, 20.0, 25.0, dist(tail, tip).round() as usize, 15)] {
            let Some(InkShape::Arrow { a, b, head_at_end, head_at_start }) = recognise(&stroke) else {
                panic!("{tail:?}->{tip:?}: {:?}", recognise(&stroke))
            };
            assert!(head_at_end && !head_at_start);
            assert!(dist(a, tail) < 2.0 && dist(b, tip) < 2.0, "{a:?} {b:?} for {tail:?} {tip:?}");
            // The loop round the head first, then the shaft: the same arrow.
            let mut rev = stroke;
            rev.reverse();
            let Some(InkShape::Arrow { a, b, .. }) = recognise(&rev) else { panic!("head first {tail:?}->{tip:?}: {:?}", recognise(&rev)) };
            assert!(dist(a, tail) < 2.0 && dist(b, tip) < 2.0, "head first {a:?} {b:?}");
        }
    }
    // The head size limits hold: 5 to 50 % of a 160 pt shaft, 15 to 75 degrees.
    let (tail, tip) = ([20.0, 100.0], [180.0, 100.0]);
    let is_arrow = |l: f32, deg: f32| matches!(recognise(&closed_arrow_n(tail, tip, l, deg, 24, 5)), Some(InkShape::Arrow { .. }));
    assert!(is_arrow(12.0, 30.0) && is_arrow(70.0, 30.0) && is_arrow(25.0, 20.0) && is_arrow(25.0, 70.0));
    assert!(!is_arrow(6.0, 30.0) && !is_arrow(90.0, 30.0) && !is_arrow(25.0, 8.0) && !is_arrow(25.0, 85.0));
}

#[test]
fn triangles_without_a_shaft_stay_triangles() {
    // Closed, and closed with the pen running on past the start along the first side.
    let tri = around(&[[0.0, 80.0], [45.0, 0.0], [90.0, 80.0]], 15);
    assert_eq!(recognise(&tri).map(|s| s.name()), Some("triangle"));
    let mut over = tri.clone();
    over.extend(line([0.0, 80.0], [45.0, 0.0], 15).into_iter().skip(1).take(8));
    assert!(!matches!(recognise(&over), Some(InkShape::Arrow { .. })), "{:?}", recognise(&over));
    // A long thin triangle is not a shaft with a head.
    let thin = around(&[[0.0, 0.0], [160.0, 10.0], [0.0, 20.0]], 20);
    assert!(!matches!(recognise(&thin), Some(InkShape::Arrow { .. })), "{:?}", recognise(&thin));
    // A shaft with a triangle as big as the shaft is not an arrow.
    let (tail, tip) = ([20.0, 100.0], [180.0, 100.0]);
    assert!(!matches!(recognise(&closed_arrow_n(tail, tip, 150.0, 30.0, 24, 5)), Some(InkShape::Arrow { .. })));
    // Hostile points around a closed head never panic.
    let mut junk = closed_arrow_n(tail, tip, 25.0, 30.0, 24, 5);
    junk.insert(30, [f32::NAN, f32::INFINITY]);
    assert!(matches!(recognise(&junk), Some(InkShape::Arrow { .. })));
}
