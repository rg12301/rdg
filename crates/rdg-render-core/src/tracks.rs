//! Tracks for the search router's routes (layout rules section 13, step 2).
//!
//! The search finds each route's topology — which gaps between rows and which gutters
//! between columns it runs through — on a grid whose lines fall wherever ports and
//! lanes happen to lie, so the legs of different arrows in one gap end up a few px
//! apart or on top of each other, and a spreading pass has to pull them apart after.
//! This pass gives every interior leg in a gap a *track* instead, the way the channel
//! router does: the legs of one gap are ordered so that the connectors rising and
//! falling from them cross as little as possible (a leg goes above another when that
//! crosses less), packed into as few tracks as the overlaps allow, and the tracks are
//! spaced a pitch apart about the gap's middle. Column gutters get the same treatment
//! for vertical legs. Runs before spreading, which then has only the leftovers.

use rdg_layout::switches::{self, Topic};
use std::collections::HashMap;

use petgraph::stable_graph::EdgeIndex;
use rdg_graph::CompiledGraph;
use rdg_layout::{DesignTokens, LayoutResult};

use crate::routing::EdgeRoutingPlan;

type Pt = (f64, f64);

/// One interior leg lying in a gap, on the axis being tracked.
#[derive(Debug, Clone)]
struct Leg {
    path: usize,
    k: usize,
    /// Extent along the gap.
    lo: f64,
    hi: f64,
    /// Place across the gap now.
    at: f64,
    /// Where connectors leave the leg toward the row before the gap (`rise`) and the
    /// row after it (`fall`), as positions along the gap.
    rise: Vec<f64>,
    fall: Vec<f64>,
    gap: usize,
}

/// Right-angle crossings between every pair of paths.
fn total_crossings(paths: &[Vec<Pt>]) -> usize {
    let mut n = 0;
    for i in 0..paths.len() {
        for j in i + 1..paths.len() {
            n += crate::polish::crossing_points(&paths[i], &paths[j]).len();
        }
    }
    n
}

/// Maximal bands the node boxes cover across the axis, merged, sorted.
fn bands(mut spans: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (a, b) in spans {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// Moves every interior leg lying in a gap between rows (horizontal legs) or between
/// columns (vertical legs) onto a track. Returns how many legs moved.
pub fn assign_tracks(compiled: &CompiledGraph, layout: &LayoutResult, plans: &mut HashMap<EdgeIndex, EdgeRoutingPlan>, tokens: &DesignTokens) -> usize {
    if layout.sequence_info.is_some() {
        return 0;
    }
    let (mut paths, path_edge, _ends) = crate::spread::collect_paths(compiled, layout, plans, tokens);
    let pitch = tokens.channel_pitch().max(10.0);
    let clearance = tokens.stub_clearance();
    // A track on a group's border line draws the arrow as part of the box: a track
    // keeps the hug band off every border it would run beside (section 39).
    let border_lane = crate::review::hug_band(tokens);
    let rects = rdg_layout::groups::group_rects(compiled, layout, tokens);
    let titles = crate::lineup::title_texts(compiled, layout, tokens);
    let debug = switches::debug(Topic::Tracks);
    let mut moved = 0;
    for vertical in [false, true] {
        // Rows (for horizontal legs) or columns (for vertical ones), and the gaps between.
        let node_spans: Vec<(f64, f64)> = layout.positions.values().map(|nl| if vertical { (nl.x, nl.x + nl.width) } else { (nl.y, nl.y + nl.height) }).collect();
        let rows = bands(node_spans);
        if rows.len() < 2 {
            continue;
        }
        let gaps: Vec<(f64, f64)> = rows.windows(2).map(|w| (w[0].1, w[1].0)).collect();
        let across = |p: Pt| if vertical { p.0 } else { p.1 };
        let along = |p: Pt| if vertical { p.1 } else { p.0 };
        // Interior legs in a gap, with their connectors.
        let mut legs: Vec<Leg> = Vec::new();
        for (pi, pts) in paths.iter().enumerate() {
            let n = pts.len();
            for k in 1..n.saturating_sub(2) {
                let (a, b) = (pts[k], pts[k + 1]);
                let on_axis = (across(a) - across(b)).abs() < 0.5 && (along(a) - along(b)).abs() >= 0.5;
                if !on_axis {
                    continue;
                }
                let at = across(a);
                let Some(gap) = gaps.iter().position(|&(g0, g1)| at > g0 + 1.0 && at < g1 - 1.0) else { continue };
                let (lo, hi) = (along(a).min(along(b)), along(a).max(along(b)));
                let mut rise = Vec::new();
                let mut fall = Vec::new();
                for (end, nb) in [(a, pts[k - 1]), (b, pts[k + 2])] {
                    if across(nb) < at - 0.5 {
                        rise.push(along(end));
                    } else if across(nb) > at + 0.5 {
                        fall.push(along(end));
                    }
                }
                legs.push(Leg { path: pi, k, lo, hi, at, rise, fall, gap });
            }
        }
        let mut gap_ids: Vec<usize> = legs.iter().map(|l| l.gap).collect();
        gap_ids.sort_unstable();
        gap_ids.dedup();
        for g in gap_ids {
            let idx: Vec<usize> = (0..legs.len()).filter(|&i| legs[i].gap == g).collect();
            let n = idx.len();
            if n < 2 {
                continue;
            }
            let spans = |x: f64, l: &Leg| x > l.lo + 0.5 && x < l.hi - 0.5;
            // Two legs within this of each other along the gap share a track only when
            // their spans are at least this far apart.
            let share_gap = tokens.px(3.0);
            let overlap = |p: &Leg, q: &Leg| p.hi.min(q.hi) - p.lo.max(q.lo) > -share_gap;
            // p above q (nearer the row before the gap) crosses: q's rising connectors
            // inside p's span, p's falling connectors inside q's span.
            let cross = |p: &Leg, q: &Leg| -> usize { q.rise.iter().filter(|&&x| spans(x, p)).count() + p.fall.iter().filter(|&&x| spans(x, q)).count() };
            let mut above = vec![vec![false; n]; n];
            for a in 0..n {
                for b in 0..n {
                    if a == b {
                        continue;
                    }
                    let (p, q) = (&legs[idx[a]], &legs[idx[b]]);
                    if !overlap(p, q) {
                        continue;
                    }
                    let (c_ab, c_ba) = (cross(p, q), cross(q, p));
                    // Legs of one path joined by a connector keep their order.
                    let joined = p.path == q.path && (p.k + 2 == q.k || q.k + 2 == p.k);
                    if c_ab < c_ba || (c_ab == c_ba && (joined || p.at < q.at)) {
                        above[a][b] = true;
                    }
                }
            }
            // Topological order, cycles broken by the leg nearest the row before.
            let mut order: Vec<usize> = Vec::with_capacity(n);
            let mut placed = vec![false; n];
            while order.len() < n {
                let next = (0..n).filter(|&b| !placed[b] && (0..n).all(|a| placed[a] || !above[a][b])).min_by(|&a, &b| legs[idx[a]].at.total_cmp(&legs[idx[b]].at));
                let b = next.unwrap_or_else(|| (0..n).filter(|&b| !placed[b]).min_by(|&a, &b| legs[idx[a]].at.total_cmp(&legs[idx[b]].at)).expect("unplaced leg"));
                placed[b] = true;
                order.push(b);
            }
            // Left-edge packing: the first track past every leg that must be above, free
            // of overlapping legs.
            let mut track = vec![0usize; n];
            let mut tracks: Vec<Vec<usize>> = Vec::new();
            for &b in &order {
                let floor = (0..n).filter(|&a| above[a][b] && placed[a]).map(|a| track[a] + 1).max().unwrap_or(0);
                let mut t = floor;
                while tracks.get(t).is_some_and(|members| members.iter().any(|&a| overlap(&legs[idx[a]], &legs[idx[b]]))) {
                    t += 1;
                }
                if t >= tracks.len() {
                    tracks.resize_with(t + 1, Vec::new);
                }
                tracks[t].push(b);
                track[b] = t;
            }
            // Track positions: a pitch apart about the gap's middle, a clearance off the
            // rows; closer when the gap is short of room.
            let (g0, g1) = gaps[g];
            let (free0, free1) = (g0 + clearance, g1 - clearance);
            let n_tracks = tracks.len() as f64;
            let step = if n_tracks > 1.0 { pitch.min((free1 - free0).max(0.0) / (n_tracks - 1.0)) } else { 0.0 };
            let mid = (g0 + g1) / 2.0;
            let first = mid - step * (n_tracks - 1.0) / 2.0;
            // Where a track may stand: the clearance off both rows, or the middle of a gap
            // too short for that.
            let (lo, hi) = if free0 <= free1 { (free0, free1) } else { (mid, mid) };
            // The gap's moves stand only when they add no crossing over the whole
            // drawing: the order rule sees the connectors of the gap's own legs, not
            // every line that passes through it.
            let before_pts = paths.clone();
            let before_crossings = total_crossings(&paths);
            let mut gap_moved = 0;
            for b in 0..n {
                let l = &legs[idx[b]];
                // The borders the leg would run beside: the lines across the gap of
                // every group box the leg's span overlaps.
                let beside: Vec<f64> = rects
                    .iter()
                    .flatten()
                    .filter(|&&(x, y, w, h)| if vertical { y < l.hi && y + h > l.lo } else { x < l.hi && x + w > l.lo })
                    .flat_map(|&(x, y, w, h)| if vertical { [x, x + w] } else { [y, y + h] })
                    .collect();
                let want0 = (first + step * track[b] as f64).round();
                // A border pushes the track a hug band off it, but never into a row's
                // clearance, where the leg's stub would bend short of its port: with no
                // place that does both, the leg keeps the router's position (section 54).
                // A leg joined to a port keeps the stub its clearance long as well: the
                // rows are bands over the whole width, not the leg's own node.
                let path = &paths[l.path];
                let stubs: Vec<f64> = [(l.k == 1).then(|| across(path[0])), (l.k + 3 == path.len()).then(|| across(path[path.len() - 1]))].into_iter().flatten().collect();
                // Nor does it bring the leg, or the two legs it joins, onto a group's title
                // (section 421).
                let clear_of_titles = |y: f64| {
                    let mut run = path[l.k - 1..=l.k + 2].to_vec();
                    for p in &mut run[1..=2] {
                        *(if vertical { &mut p.0 } else { &mut p.1 }) = y;
                    }
                    !titles.iter().flatten().any(|&t| crate::lineup::crosses(&run, t))
                };
                let fits = |y: f64| {
                    y >= lo - 0.5
                        && y <= hi + 0.5
                        && beside.iter().all(|bd| (bd - y).abs() >= border_lane - 0.5)
                        && stubs.iter().all(|&port| (y - port).abs() >= clearance - 0.5 && (y - port).signum() == (l.at - port).signum())
                        && clear_of_titles(y)
                };
                let Some(want) = std::iter::once(want0)
                    .chain(beside.iter().flat_map(|bd| [bd + border_lane, bd - border_lane]))
                    .chain(titles.iter().flatten().flat_map(|t| if vertical { [t.0.floor(), t.2.ceil()] } else { [t.1.floor(), t.3.ceil()] }))
                    .map(f64::round)
                    .filter(|&y| fits(y))
                    .min_by(|a, b| (a - want0).abs().total_cmp(&(b - want0).abs()))
                else {
                    continue;
                };
                if (want - l.at).abs() < 0.5 {
                    continue;
                }
                let pts = &mut paths[l.path];
                for p in &mut pts[l.k..=l.k + 1] {
                    if vertical {
                        p.0 = want;
                    } else {
                        p.1 = want;
                    }
                }
                gap_moved += 1;
                if debug {
                    let name = compiled.graph.edge_endpoints(path_edge[l.path]).map_or(String::new(), |(s, d)| format!("{} -> {}", compiled.graph[s].id, compiled.graph[d].id));
                    eprintln!("track: {name} leg {} ({}) {:.0} -> {want:.0} (gap {g}, track {} of {})", l.k, if vertical { "x" } else { "y" }, l.at, track[b], tracks.len());
                }
            }
            if gap_moved > 0 && total_crossings(&paths) > before_crossings {
                if debug {
                    eprintln!("track: gap {g} ({}) kept as it was: the tracks would cross more", if vertical { "columns" } else { "rows" });
                }
                paths = before_pts;
            } else {
                moved += gap_moved;
            }
        }
    }
    if moved > 0 {
        for (pi, p) in paths.iter().enumerate() {
            let mut q = p.clone();
            crate::routing::simplify_orthogonal_polyline(&mut q);
            let plan = plans.get_mut(&path_edge[pi]).expect("path came from a plan");
            plan.waypoints = q[1..q.len() - 1].to_vec();
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routing::Side;

    /// Two rows 140 apart, `a` and `b` in the first, `c` and `d` in the second, `a -> d`
    /// and `b -> c` crossing in the gap on legs at `ya` and `yb`, and one group box whose
    /// bottom border runs through the gap at `border`.
    fn crossing_pair(ya: f64, yb: f64, border: f64) -> (CompiledGraph, LayoutResult, HashMap<EdgeIndex, EdgeRoutingPlan>) {
        use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};
        let node = |id: &str| NodeDef { id: id.into(), label: id.into(), ..Default::default() };
        let edge = |f: &str, t: &str| EdgeDef { from: f.into(), to: t.into(), ..Default::default() };
        let mut compiled = rdg_graph::build_graph(&DiagramPayload { nodes: ["a", "b", "c", "d"].map(node).to_vec(), edges: vec![edge("a", "d"), edge("b", "c")], ..Default::default() }).unwrap();
        compiled.groups = vec![rdg_schema::GroupDef { id: "g".into(), ..Default::default() }];
        let mut positions = HashMap::new();
        for (id, x, y) in [("a", 0.0, 0.0), ("b", 300.0, 0.0), ("c", 0.0, 140.0), ("d", 300.0, 140.0)] {
            positions.insert(compiled.node_map[id], rdg_layout::NodeLayout { x, y, width: 120.0, height: 60.0 });
        }
        let layout = LayoutResult { positions, layered: Some(rdg_layout::LayoutDirection::TopToBottom), fixed_group_rects: Some(vec![Some((-20.0, -20.0, 460.0, border + 20.0))]), ..Default::default() };
        let mut plans = HashMap::new();
        for e in compiled.graph.edge_indices() {
            let (s, _) = compiled.graph.edge_endpoints(e).unwrap();
            let waypoints = if compiled.graph[s].id == "a" { vec![(60.0, ya), (360.0, ya)] } else { vec![(360.0, yb), (60.0, yb)] };
            plans.insert(e, EdgeRoutingPlan { src_side: Side::Bottom, dst_side: Side::Top, exit_port: 0.5, entry_port: 0.5, channel_y: 100.0, corridor_x: 60.0, waypoints, corridor_bucket_size: 1, searched: true, junction: None, start: None });
        }
        (compiled, layout, plans)
    }

    #[test]
    fn a_border_never_pushes_a_track_into_the_rows_clearance() {
        // Tracks would stand at 91 and 109 (a pitch about the gap's middle); the border at
        // 100 is within a hug band of both, and the far side of it is inside a row's
        // clearance either way, so the legs stay where the router put them.
        let tokens = DesignTokens::default();
        let (compiled, layout, mut plans) = crossing_pair(88.0, 112.0, 100.0);
        assert_eq!(assign_tracks(&compiled, &layout, &mut plans, &tokens), 0);
        let ys: Vec<f64> = plans.values().map(|p| p.waypoints[0].1).collect();
        assert!(ys.contains(&88.0) && ys.contains(&112.0), "{ys:?}");
    }

    #[test]
    fn a_border_with_room_past_it_still_pushes_the_track() {
        // Tracks would stand at 91 and 109; the border at 70 is within a hug band of 91,
        // and a hug band below it (93) is still a clearance off the row, so the upper
        // track moves there and the lower one stands.
        let (compiled, layout, mut plans) = crossing_pair(88.0, 112.0, 70.0);
        assert_eq!(assign_tracks(&compiled, &layout, &mut plans, &DesignTokens::default()), 2);
        let mut ys: Vec<f64> = plans.values().map(|p| p.waypoints[0].1).collect();
        ys.sort_by(f64::total_cmp);
        assert_eq!(ys, vec![93.0, 109.0]);
    }

    #[test]
    fn a_track_never_runs_along_a_groups_title() {
        // The box's top border at 70 and its title under it, over the tracks' middle: the
        // hug band alone puts the upper track at 93, along the title's foot.
        let tokens = DesignTokens::default();
        let (mut compiled, mut layout, mut plans) = crossing_pair(101.0, 112.0, 70.0);
        compiled.groups[0].label = "Persistent storage".into();
        layout.fixed_group_rects = Some(vec![Some((100.0, 70.0, 360.0, 180.0))]);
        assign_tracks(&compiled, &layout, &mut plans, &tokens);
        let foot = crate::lineup::title_texts(&compiled, &layout, &tokens)[0].unwrap().3;
        let ys: Vec<f64> = plans.values().map(|p| p.waypoints[0].1).collect();
        assert!(ys.iter().all(|&y| y >= foot), "tracks at {ys:?}, the title's air ends at {foot:.1}");
    }

    #[test]
    fn bands_merge_overlapping_spans_in_order() {
        assert_eq!(bands(vec![(100.0, 150.0), (0.0, 50.0), (40.0, 60.0)]), vec![(0.0, 60.0), (100.0, 150.0)]);
    }
}
