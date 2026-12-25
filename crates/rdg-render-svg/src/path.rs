//! SVG path-string emission for orthogonal connector routes.
//!
//! This is genuinely SVG-specific (emits raw `M`/`L`/`Q` path syntax), unlike the
//! waypoint *geometry* in `rdg_render_core::routing`, which both backends share.

use std::fmt::Write as _;

/// Compute an orthogonal SVG path with smooth fillet corners passing through all waypoints.
///
/// Returns only the path string: where an edge's label goes is decided in one place,
/// `rdg_render_core::annotate`, which the draw.io backend and the canvas
/// bounds also use. This function used to pick its own anchor (the longest segment's
/// midpoint), so the same edge's label sat on a different leg in SVG than in draw.io.
#[cfg(test)]
pub fn build_orthogonal_svg_path(
    p1: (f64, f64),
    p2: (f64, f64),
    waypoints: &[(f64, f64)],
) -> String {
    build_orthogonal_svg_path_with_jumps(p1, p2, waypoints, &[], 0.0, &[])
}

/// A straight run from `from` to `to`, with a hop of radius `r` over every point of `jumps`
/// that lies on it (horizontal runs only: the horizontal line always jumps the vertical
/// one, so a reader never has to work out which line carries on). A hop with no room for
/// its full radius is not drawn (docs section 430).
fn run_with_jumps(d: &mut String, from: (f64, f64), to: (f64, f64), jumps: &[(f64, f64)], r: f64) {
    if (from.1 - to.1).abs() < 0.5 {
        let dir = if to.0 > from.0 { 1.0 } else { -1.0 };
        let (lo, hi) = (from.0.min(to.0), from.0.max(to.0));
        let mut hops: Vec<f64> =
            jumps.iter().filter(|j| (j.1 - from.1).abs() < 0.75 && (j.0 - lo).min(hi - j.0) > r + 1.0 - 1e-6).map(|j| j.0).collect();
        hops.sort_by(f64::total_cmp);
        if dir < 0.0 {
            hops.reverse();
        }
        hops.dedup_by(|a, b| (*a - *b).abs() < 2.0 * r);
        let sweep = if dir > 0.0 { 1 } else { 0 };
        for x in hops {
            let _ = write!(d, " L {:.1} {:.1} A {r:.1} {r:.1} 0 0 {sweep} {:.1} {:.1}", x - dir * r, from.1, x + dir * r, from.1);
        }
    }
    let _ = write!(d, " L {:.1} {:.1}", to.0, to.1);
}

/// [`build_orthogonal_svg_path`] with line jumps at `jumps` (points on this path's
/// horizontal legs where a vertical leg of another path crosses it), and a square
/// corner wherever a fillet would cut past a tee of `tees` (a bundle's junction dots).
#[cfg(test)]
pub fn build_orthogonal_svg_path_with_jumps(
    p1: (f64, f64),
    p2: (f64, f64),
    waypoints: &[(f64, f64)],
    jumps: &[(f64, f64)],
    jump_radius: f64,
    tees: &[(f64, f64)],
) -> String {
    let mut all_points = Vec::with_capacity(waypoints.len() + 2);
    all_points.push(p1);
    all_points.extend_from_slice(waypoints);
    all_points.push(p2);
    let radii = rdg_render_core::trunk::corner_radii(&all_points, tees, jumps, jump_radius);
    build_with_radii(&all_points, &radii, jumps, jump_radius)
}

/// The path through `points` with the fillet `radii[i]` at inner corner `i` (square
/// under 1 px), each no longer than the legs beside it: a stroke cut from a longer
/// line keeps that line's corners (docs section 62).
pub fn build_with_radii(points: &[(f64, f64)], radii: &[f64], jumps: &[(f64, f64)], jump_radius: f64) -> String {
    let n = points.len();
    if n <= 1 {
        return String::new();
    }
    let mut d = format!("M {:.1} {:.1}", points[0].0, points[0].1);
    let mut current_pt = points[0];
    for (w, &r) in points.windows(3).zip(radii) {
        let (corner, next) = (w[1], w[2]);
        let (d1_x, d1_y) = (corner.0 - current_pt.0, corner.1 - current_pt.1);
        let len1 = d1_x.hypot(d1_y);
        let (d2_x, d2_y) = (next.0 - corner.0, next.1 - corner.1);
        let len2 = d2_x.hypot(d2_y);
        let r = r.min(len1).min(len2);
        if r < 1.0 {
            run_with_jumps(&mut d, current_pt, corner, jumps, jump_radius);
            current_pt = corner;
        } else {
            let in_pt = (corner.0 - d1_x / len1 * r, corner.1 - d1_y / len1 * r);
            let out_pt = (corner.0 + d2_x / len2 * r, corner.1 + d2_y / len2 * r);
            // A stroke cut where a fillet begins starts on the curve.
            if (in_pt.0 - current_pt.0).hypot(in_pt.1 - current_pt.1) > 1e-6 {
                run_with_jumps(&mut d, current_pt, in_pt, jumps, jump_radius);
            }
            d.push_str(&format!(" Q {:.1} {:.1} {:.1} {:.1}", corner.0, corner.1, out_pt.0, out_pt.1));
            current_pt = out_pt;
        }
    }
    // ...and one cut where a fillet ends stops on it.
    if n == 2 || (points[n - 1].0 - current_pt.0).hypot(points[n - 1].1 - current_pt.1) > 1e-6 {
        run_with_jumps(&mut d, current_pt, points[n - 1], jumps, jump_radius);
    }
    d
}

/// Move `pts[end]` up to `by` towards its neighbour `pts[next]`, keeping 1 px of their
/// leg so a marker there still points along it; returns how far it moved.
pub fn cut_end(pts: &mut [(f64, f64)], end: usize, next: usize, by: f64) -> f64 {
    let (a, b) = (pts[end], pts[next]);
    let len = (b.0 - a.0).hypot(b.1 - a.1);
    let cut = by.min(len - 1.0);
    if cut <= 0.0 {
        return 0.0;
    }
    pts[end] = (a.0 + (b.0 - a.0) / len * cut, a.1 + (b.1 - a.1) / len * cut);
    cut
}

/// The length of a path [`build_orthogonal_svg_path_with_jumps`] wrote (`M`, `L`, `Q`
/// and the jumps' `A`), which a dash pattern laid back from its end needs; each
/// quadratic is measured as 16 chords.
pub fn path_length(d: &str) -> f64 {
    let mut toks = d.split_whitespace();
    let num = |t: &mut std::str::SplitWhitespace| -> f64 { t.next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) };
    let (mut at, mut len) = ((0.0, 0.0), 0.0);
    while let Some(cmd) = toks.next() {
        match cmd {
            "M" => at = (num(&mut toks), num(&mut toks)),
            "L" => {
                let p = (num(&mut toks), num(&mut toks));
                len += (p.0 - at.0).hypot(p.1 - at.1);
                at = p;
            }
            "Q" => {
                let (c, p) = ((num(&mut toks), num(&mut toks)), (num(&mut toks), num(&mut toks)));
                let point = |t: f64| ((1.0 - t) * (1.0 - t) * at.0 + 2.0 * t * (1.0 - t) * c.0 + t * t * p.0, (1.0 - t) * (1.0 - t) * at.1 + 2.0 * t * (1.0 - t) * c.1 + t * t * p.1);
                len += (0..16).map(|k| (point(k as f64 / 16.0), point((k + 1) as f64 / 16.0))).map(|(a, b)| (b.0 - a.0).hypot(b.1 - a.1)).sum::<f64>();
                at = p;
            }
            "A" => {
                let r = num(&mut toks);
                for _ in 0..4 {
                    num(&mut toks);
                }
                let p = (num(&mut toks), num(&mut toks));
                len += 2.0 * r * ((p.0 - at.0).hypot(p.1 - at.1) / (2.0 * r)).min(1.0).asin();
                at = p;
            }
            _ => {}
        }
    }
    len
}

/// Where a path [`build_with_radii`] wrote runs under the box `r` (x, y, width, height) on
/// a straight run: the lengths along it at which it goes in and comes out.
pub fn under(d: &str, r: (f64, f64, f64, f64)) -> Option<(f64, f64)> {
    let toks: Vec<&str> = d.split_whitespace().collect();
    let point = |k: usize| Some((toks.get(k)?.parse::<f64>().ok()?, toks.get(k + 1)?.parse::<f64>().ok()?));
    for k in (2..toks.len()).filter(|&k| toks[k] == "L") {
        let (a, b) = (point(k - 2)?, point(k + 1)?);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        // Where the run is within the box's span on one axis.
        let span = |a: f64, b: f64, lo: f64, hi: f64| {
            let u = (b - a) / len;
            if u.abs() < 1e-6 {
                return if a > lo && a < hi { (f64::MIN, f64::MAX) } else { (f64::MAX, f64::MIN) };
            }
            let (s, t) = ((lo - a) / u, (hi - a) / u);
            (s.min(t), s.max(t))
        };
        let (x, y) = (span(a.0, b.0, r.0, r.0 + r.2), span(a.1, b.1, r.1, r.1 + r.3));
        let (from, to) = (x.0.max(y.0), x.1.min(y.1));
        if from < to && from > 0.0 && to < len {
            let before = path_length(&toks[..k].join(" "));
            return Some((before + from, before + to));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_measured_along_its_curves_and_jumps() {
        assert!((path_length("M 0.0 0.0 L 30.0 0.0 L 30.0 40.0") - 70.0).abs() < 1e-9);
        // A straight quadratic, and a half-circle hop of radius 2 on a 20 px run.
        assert!((path_length("M 0.0 0.0 Q 5.0 0.0 10.0 0.0") - 10.0).abs() < 1e-9);
        let hop = path_length("M 0.0 0.0 L 8.0 0.0 A 2.0 2.0 0 0 1 12.0 0.0 L 20.0 0.0");
        assert!((hop - (16.0 + 2.0 * std::f64::consts::PI)).abs() < 1e-9, "{hop}");
        // A quarter bend of 14: |B'| = 28·√((1−t)² + t²), whose integral is 22.716.
        let bend = path_length("M 0.0 0.0 Q 14.0 0.0 14.0 14.0");
        assert!((bend - 22.716).abs() < 0.01, "{bend}");
    }

    #[test]
    fn a_leg_shorter_than_its_hollow_head_keeps_a_px_of_line() {
        let mut long = [(0.0, 0.0), (0.0, 40.0)];
        assert_eq!((cut_end(&mut long, 1, 0, 14.0), long[1]), (14.0, (0.0, 26.0)));
        let mut short = [(0.0, 0.0), (30.0, 0.0), (30.0, 9.0)];
        assert_eq!((cut_end(&mut short, 2, 1, 14.0), short[2]), (8.0, (30.0, 1.0)));
        // The corner before it tightens to what is left, so the line still ends along the leg.
        assert_eq!(build_with_radii(&short, &[4.0], &[], 0.0), "M 0.0 0.0 L 29.0 0.0 Q 30.0 0.0 30.0 1.0");
    }

    #[test]
    fn a_corner_that_holds_a_tee_is_square() {
        let bend = [(20.0, 0.0)];
        let filleted = build_orthogonal_svg_path_with_jumps((0.0, 0.0), (20.0, 60.0), &bend, &[], 0.0, &[]);
        assert!(filleted.contains(" Q 20.0 0.0 "), "{filleted}");
        // A tee on the corner, and one 3 px down the leg (inside the fillet).
        for tee in [(20.0, 0.0), (20.0, 3.0)] {
            let d = build_orthogonal_svg_path_with_jumps((0.0, 0.0), (20.0, 60.0), &bend, &[], 0.0, &[tee]);
            assert_eq!(d, "M 0.0 0.0 L 20.0 0.0 L 20.0 60.0", "{tee:?}");
        }
        // A tee past the fillet leaves it be.
        let d = build_orthogonal_svg_path_with_jumps((0.0, 0.0), (20.0, 60.0), &bend, &[], 0.0, &[(20.0, 30.0)]);
        assert_eq!(d, filleted);
    }

    #[test]
    fn a_horizontal_leg_hops_over_a_crossing() {
        let d = build_orthogonal_svg_path_with_jumps((0.0, 10.0), (100.0, 10.0), &[], &[(50.0, 10.0)], 5.0, &[]);
        assert_eq!(d, "M 0.0 10.0 L 45.0 10.0 A 5.0 5.0 0 0 1 55.0 10.0 L 100.0 10.0");
        // Right to left sweeps the other way; a vertical leg never hops.
        let back = build_orthogonal_svg_path_with_jumps((100.0, 10.0), (0.0, 10.0), &[], &[(50.0, 10.0)], 5.0, &[]);
        assert!(back.contains("A 5.0 5.0 0 0 0 45.0 10.0"), "{back}");
        let vertical = build_orthogonal_svg_path_with_jumps((10.0, 0.0), (10.0, 100.0), &[], &[(10.0, 50.0)], 5.0, &[]);
        assert!(!vertical.contains('A'), "{vertical}");
    }

    #[test]
    fn a_crossing_one_lane_before_a_bend_still_hops() {
        // Docs section 130: a vertical line 15 px before the bend; the 14 px fillet
        // shrinks so the hop keeps 1 px of straight line on each side.
        let d = build_orthogonal_svg_path_with_jumps((0.0, 10.0), (100.0, 60.0), &[(100.0, 10.0)], &[(85.0, 10.0)], 5.0, &[]);
        assert_eq!(d, "M 0.0 10.0 L 80.0 10.0 A 5.0 5.0 0 0 1 90.0 10.0 L 91.0 10.0 Q 100.0 10.0 100.0 19.0 L 100.0 60.0");
    }

    #[test]
    fn every_corner_of_an_arrow_has_one_radius() {
        // Docs section 430: a 24 px jog under a long leg; its corners take half of it each,
        // and the corner far above them is drawn alike.
        let d = build_orthogonal_svg_path((0.0, 0.0), (124.0, 300.0), &[(100.0, 0.0), (100.0, 200.0), (124.0, 200.0)]);
        assert_eq!(d, "M 0.0 0.0 L 88.0 0.0 Q 100.0 0.0 100.0 12.0 L 100.0 188.0 Q 100.0 200.0 112.0 200.0 Q 124.0 200.0 124.0 212.0 L 124.0 300.0");
        // A 6 px jog has no room for a round corner: both of its corners are square.
        let d = build_orthogonal_svg_path((0.0, 0.0), (106.0, 300.0), &[(100.0, 0.0), (100.0, 200.0), (106.0, 200.0)]);
        assert_eq!(d, "M 0.0 0.0 L 86.0 0.0 Q 100.0 0.0 100.0 14.0 L 100.0 200.0 L 106.0 200.0 L 106.0 300.0");
    }

    #[test]
    fn no_hop_sits_on_a_bend() {
        // Docs section 430: crossed 9 px before the bend, a hop would end on the smallest
        // corner; at 10 px it fits, whole, beside a corner of 4.
        let bend: &[(f64, f64)] = &[(0.0, 10.0), (100.0, 10.0), (100.0, 60.0)];
        let hops = |x: f64, top: f64| rdg_render_core::trunk::hop_points(0, &[(0.into(), bend), (1.into(), &[(0.0, top), (x, top), (x, 90.0)])], 5.0);
        assert_eq!((hops(91.0, -40.0), hops(90.0, -40.0)), (vec![], vec![(90.0, 10.0)]));
        // Nor where the line it crosses turns 4 px above.
        assert_eq!(hops(50.0, 6.0), vec![]);
        // Nor on a straight line where one it runs along bends beside the crossing.
        let along = [(0.into(), &[(0.0, 10.0), (200.0, 10.0)][..]), (1.into(), bend), (2.into(), &[(92.0, -40.0), (92.0, 90.0)])];
        assert_eq!(rdg_render_core::trunk::hop_points(0, &along, 5.0), vec![]);
        let d = build_orthogonal_svg_path_with_jumps((0.0, 10.0), (100.0, 60.0), &[(100.0, 10.0)], &[(90.0, 10.0)], 5.0, &[]);
        assert_eq!(d, "M 0.0 10.0 L 85.0 10.0 A 5.0 5.0 0 0 1 95.0 10.0 L 96.0 10.0 Q 100.0 10.0 100.0 14.0 L 100.0 60.0");
    }

    #[test]
    fn test_two_point_path_is_a_straight_line() {
        let d = build_orthogonal_svg_path((0.0, 0.0), (10.0, 0.0), &[]);
        assert_eq!(d, "M 0.0 0.0 L 10.0 0.0");
    }

    #[test]
    fn test_path_with_waypoints_has_fillet_curves() {
        let d = build_orthogonal_svg_path((0.0, 0.0), (20.0, 20.0), &[(20.0, 0.0)]);
        assert!(
            d.contains('Q'),
            "a corner between two segments should be filleted"
        );
    }
}
