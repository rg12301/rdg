//! Levels what almost lines up in one tier of a drawing with groups (docs section 442),
//! last of the finishing passes and on the chosen drawing alone, so no bet turns on it.
//!
//! First the rows: in a top-to-bottom drawing, a row of nodes a few px off the row beside
//! it, in another group or its own, slides up or down onto its line. An arrow into a top
//! or bottom face only gets longer or shorter; one into a side face takes its leg along.
//! Then the borders: of two sibling groups side by side whose tops (or bottoms) differ by
//! a few px, the one that stops short grows to the other's line; no content moves.
//!
//! Each step is kept only when it takes no gap, lane, title or label below what it had or
//! needs, and the review counts no more of any defect. `RDG_DEBUG_GROUPS=1` prints them.

use petgraph::stable_graph::NodeIndex;

use rdg_graph::CompiledGraph;
use rdg_layout::groups::{self, Rect};
use rdg_layout::switches::{self, Topic};
use rdg_layout::{DesignTokens, LayoutConfig, LayoutDirection, LayoutResult};

use crate::lineup::{NEAR_STRAIGHT, Plans, TOL, border_gap, box_fits, crosses, defects, grow_groups, label_air, labels_keep, on_route, rect_gap, routes_of, title_texts};

/// Two lines further apart than this are two lines, not one missed.
fn reach(tokens: &DesignTokens) -> f64 {
    tokens.px(2.0) + TOL
}

fn missed(d: f64, tokens: &DesignTokens) -> bool {
    d.abs() > TOL && d.abs() <= reach(tokens)
}

/// Whether two boxes `(x, y, w, h)` stand side by side in one tier: apart across, and
/// overlapping in height by more than half the shorter.
fn one_tier(a: Rect, b: Rect) -> bool {
    let shared = (a.1 + a.3).min(b.1 + b.3) - a.1.max(b.1);
    shared > a.3.min(b.3) / 2.0 && (a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0)
}

/// A drawn mark (a captioned node's, without its caption) or a whole card.
fn drawn(compiled: &CompiledGraph, layout: &LayoutResult, n: NodeIndex, tokens: &DesignTokens) -> Rect {
    let nl = &layout.positions[&n];
    (nl.x, nl.y, nl.width, rdg_layout::mark_middle(&compiled.graph[n], tokens).map_or(nl.height, |m| 2.0 * m))
}

/// Every node with its nearest neighbour to the right in its tier, and how far below the
/// first's middle the second's is; 0 for a card level with the other at the top, which is
/// how a row that holds a card may stand.
fn neighbours(compiled: &CompiledGraph, layout: &LayoutResult, tokens: &DesignTokens) -> Vec<(NodeIndex, NodeIndex, f64)> {
    let mut ids: Vec<NodeIndex> = layout.positions.keys().copied().collect();
    ids.sort();
    let boxes: Vec<(NodeIndex, Rect)> = ids.into_iter().map(|n| (n, drawn(compiled, layout, n, tokens))).collect();
    let card = |n: NodeIndex| rdg_layout::mark_middle(&compiled.graph[n], tokens).is_none();
    boxes
        .iter()
        .filter_map(|&(a, ra)| {
            let &(b, rb) = boxes.iter().filter(|(_, rb)| rb.0 > ra.0 && one_tier(ra, *rb)).min_by(|x, y| x.1.0.total_cmp(&y.1.0))?;
            let level = (card(a) || card(b)) && (ra.1 - rb.1).abs() < TOL;
            Some((a, b, if level { 0.0 } else { rb.1 + rb.3 / 2.0 - ra.1 - ra.3 / 2.0 }))
        })
        .collect()
}

/// See the module doc. Runs on whole-pixel geometry, before the canvas margin is set.
pub fn level_tiers(compiled: &CompiledGraph, layout: &mut LayoutResult, plans: &mut Plans, config: &LayoutConfig) {
    if layout.sequence_info.is_some() || compiled.groups.is_empty() {
        return;
    }
    // The same boxes, no longer following their content.
    layout.fixed_group_rects = Some(groups::group_rects(compiled, layout, &config.tokens));
    if layout.layered == Some(LayoutDirection::TopToBottom) {
        level_rows(compiled, layout, plans, config);
    }
    level_borders(compiled, layout, plans, config);
}

/// Slides rows that miss each other by a few px onto one line, one row at a time, while
/// that leaves fewer missed pairs of nodes and no more missed borders.
fn level_rows(compiled: &CompiledGraph, layout: &mut LayoutResult, plans: &mut Plans, config: &LayoutConfig) {
    let tokens = &config.tokens;
    'search: loop {
        let pairs = neighbours(compiled, layout, tokens);
        // The borders are levelled next: what they will come to counts, not what they are.
        let borders = |l: &LayoutResult, p: &Plans| {
            let mut l = l.clone();
            level_borders(compiled, &mut l, p, config);
            missed_borders(compiled, &l, tokens)
        };
        if !pairs.iter().any(|p| missed(p.2, tokens)) {
            return;
        }
        let stand = borders(layout, plans);
        let count = |ps: &[(NodeIndex, NodeIndex, f64)]| ps.iter().filter(|p| missed(p.2, tokens)).count();
        for &(a, b, off) in pairs.iter().filter(|p| missed(p.2, tokens)) {
            // The row that moves away from its group's middle goes first: its group grows,
            // and the rows in it do not close up.
            let mut tries = [(a, off), (b, -off)];
            let inward = |(n, d): (NodeIndex, f64)| {
                let r = drawn(compiled, layout, n, tokens);
                compiled.group_of(n).and_then(|g| groups::group_rects(compiled, layout, tokens)[g]).is_none_or(|(_, y, _, h)| (r.1 + r.3 / 2.0 - y - h / 2.0) * d < 0.0)
            };
            tries.sort_by_key(|&t| inward(t));
            for (n, d) in tries {
                let row = row_of(compiled, layout, n, tokens);
                let Some((l2, p2)) = row_moved(compiled, layout, plans, &row, d, tokens) else { continue };
                let after = neighbours(compiled, &l2, tokens);
                // A pair pushed past the reach is not a pair levelled.
                let parted = after.iter().any(|q| q.2.abs() > reach(tokens) && pairs.iter().any(|p| (p.0, p.1) == (q.0, q.1) && p.2.abs() <= reach(tokens)));
                let ok = count(&after) < count(&pairs) && !parted && box_fits(compiled, layout, &l2, &row, 1, d, tokens.min_rank_gap(), tokens).is_ok() && keeps(compiled, (layout, plans), (&l2, &p2), true, config) && borders(&l2, &p2) <= stand;
                if switches::debug(Topic::Groups) {
                    eprintln!("tiers: the row of {} by {d:.0} onto a line with {}: {}", compiled.graph[n].id, compiled.graph[if n == a { b } else { a }].id, if ok { "kept" } else { "worse" });
                }
                if ok {
                    (*layout, *plans) = (l2, p2);
                    continue 'search;
                }
            }
        }
        return;
    }
}

/// The nodes of `n`'s own group (or of none) whose drawn middles are on its line.
fn row_of(compiled: &CompiledGraph, layout: &LayoutResult, n: NodeIndex, tokens: &DesignTokens) -> Vec<NodeIndex> {
    let middle = |n: NodeIndex| {
        let r = drawn(compiled, layout, n, tokens);
        r.1 + r.3 / 2.0
    };
    let mut row: Vec<NodeIndex> = layout.positions.keys().copied().filter(|&m| compiled.group_of(m) == compiled.group_of(n) && (middle(m) - middle(n)).abs() < TOL).collect();
    row.sort();
    row
}

/// The drawing with `row` moved down by `d` and its groups grown to hold it; `None` when an
/// arrow could not follow with the shape it has.
fn row_moved(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans, row: &[NodeIndex], d: f64, tokens: &DesignTokens) -> Option<(LayoutResult, Plans)> {
    let routes = routes_of(compiled, layout, plans);
    // A loop on the row has a shape of its own (`routes_of` leaves loops out).
    if plans.keys().any(|e| compiled.graph.edge_endpoints(*e).is_some_and(|(s, t)| s == t && row.contains(&s))) {
        return None;
    }
    let (mut l2, mut p2) = (layout.clone(), plans.clone());
    for n in row {
        l2.positions.get_mut(n)?.y += d;
    }
    for r in &routes {
        for j in 0..2 {
            // Into a top or bottom face the last leg stretches by itself.
            if !row.contains(&r.ends[j]) || !r.port[j] || matches!(r.sides[j], crate::routing::Side::Top | crate::routing::Side::Bottom) {
                continue;
            }
            let ways = &mut p2.get_mut(&r.edge)?.waypoints;
            if r.pts.len() == 2 {
                if !(r.port[1 - j] && row.contains(&r.ends[1 - j])) {
                    return None;
                }
                continue;
            }
            // The leg into the side face moves with the node, and the leg it turns from
            // stretches; a bus that meets the moved leg would be left behind.
            let pts: Vec<_> = if j == 0 { r.pts.clone() } else { r.pts.iter().rev().copied().collect() };
            let w = if j == 0 { ways.first_mut() } else { ways.last_mut() }?;
            let turns = (w.0 - pts[1].0).abs() < TOL && (w.1 - pts[1].1).abs() < TOL && (pts[2].0 - pts[1].0).abs() < TOL;
            let met = routes.iter().filter(|o| o.edge != r.edge).any(|o| (0..2).any(|k| !o.port[k] && on_route(if k == 0 { o.pts[0] } else { o.pts[o.pts.len() - 1] }, &pts[..2])));
            if !turns || met {
                return None;
            }
            w.1 += d;
        }
    }
    grow_groups(compiled, layout, &mut l2, &[], tokens);
    Some((l2, p2))
}

/// Whether the drawing `after` a step takes nothing below what the one `before` had or
/// needs: a grown group's gaps to what is not in it, the air between its moved borders and
/// the arrows along them, its title clear of arrows, the edge labels' seats, and the
/// review's counts (`slips`: the arrows a slide would make straight among them).
pub(crate) fn keeps(compiled: &CompiledGraph, before: (&LayoutResult, &Plans), after: (&LayoutResult, &Plans), slips: bool, config: &LayoutConfig) -> bool {
    let tokens = &config.tokens;
    let tree = &compiled.group_tree;
    let (r1, r2) = (groups::group_rects(compiled, before.0, tokens), groups::group_rects(compiled, after.0, tokens));
    let (routes1, routes2) = (routes_of(compiled, before.0, before.1), routes_of(compiled, after.0, after.1));
    let (t1, t2) = (title_texts(compiled, before.0, tokens), title_texts(compiled, after.0, tokens));
    let ext = |r: Rect| (r.0, r.1, r.0 + r.2, r.1 + r.3);
    let node = |l: &LayoutResult, n: NodeIndex| l.positions.get(&n).map(|nl| (nl.x, nl.y, nl.width, nl.height));
    // A row moved down in the lowest group must not make the page taller.
    let foot = |rects: &[Option<Rect>]| rects.iter().flatten().map(|r| r.1 + r.3).fold(f64::NEG_INFINITY, f64::max);
    if foot(&r2) > foot(&r1) + TOL {
        return false;
    }
    // Over or under each other two boxes want the group gap; beside each other, a padding.
    let near = |was: (Rect, Rect), now: (Rect, Rect)| {
        let stacked = now.0.0 < now.1.0 + now.1.2 && now.1.0 < now.0.0 + now.0.2;
        let want = if stacked { config.group_gap_y } else { tokens.group_pad() };
        rect_gap(ext(now.0), ext(now.1)) < rect_gap(ext(was.0), ext(was.1)).min(want) - TOL
    };
    for g in 0..r1.len() {
        let (Some(a1), Some(a2)) = (r1[g], r2[g]) else { continue };
        if a1 == a2 {
            continue;
        }
        let beside_group = (0..r1.len()).any(|h| !tree.contains(g, h) && !tree.contains(h, g) && r1[h].zip(r2[h]).is_some_and(|(b1, b2)| near((a1, b1), (a2, b2))));
        let beside_node = before.0.positions.keys().any(|&n| {
            let inside = compiled.group_of(n).is_some_and(|h| tree.contains(g, h));
            !inside && node(before.0, n).zip(node(after.0, n)).is_some_and(|(b1, b2)| near((a1, b1), (a2, b2)))
        });
        // An arrow that ran along outside a border stays outside it, a hug band off.
        let lane = routes1.iter().zip(&routes2).any(|(p, q)| {
            let swept = |y: f64| (a2.1 - TOL..a1.1).contains(&y) || (a1.1 + a1.3..a2.1 + a2.3 + TOL).contains(&y);
            let caught = q.pts.windows(2).any(|w| (w[0].1 - w[1].1).abs() < TOL && swept(w[0].1) && w[0].0.max(w[1].0).min(a2.0 + a2.2) - w[0].0.min(w[1].0).max(a2.0) > TOL);
            // Nor does a side border move over one that ran beside it, inside or outside.
            let side = |r: Rect, k: f64| r.0 + k * r.2;
            let passed = p.pts.windows(2).zip(q.pts.windows(2)).any(|(v, w)| {
                let upright = (w[0].0 - w[1].0).abs() < TOL && (v[0].0 - v[1].0).abs() < TOL && w[0].1.max(w[1].1).min(a2.1 + a2.3) - w[0].1.min(w[1].1).max(a2.1) > TOL;
                upright && [0.0, 1.0].iter().any(|&k| (v[0].0 - side(a1, k)) * (w[0].0 - side(a2, k)) < 0.0)
            });
            caught || passed || border_gap(&q.pts, a2) < border_gap(&p.pts, a1).min(crate::review::hug_band(tokens)) - TOL
        });
        let titled = t1[g].zip(t2[g]).is_some_and(|(z1, z2)| routes1.iter().zip(&routes2).any(|(p, q)| crosses(&q.pts, z2) && !crosses(&p.pts, z1)));
        if beside_group || beside_node || lane || titled {
            if switches::debug(Topic::Groups) {
                eprintln!("tiers: {} grown: too near a group {beside_group}, a node {beside_node}, an arrow {lane}, its title {titled}", compiled.groups[g].id);
            }
            return false;
        }
    }
    let (was, now) = (defects(compiled, before.0, before.1, tokens), defects(compiled, after.0, after.1, tokens));
    now.0.iter().zip(&was.0).enumerate().all(|(k, (a, b))| a <= b || (!slips && k == NEAR_STRAIGHT))
        && now.1 <= was.1 + 1e-6
        && labels_keep(&label_air(compiled, before.0, before.1, tokens), &label_air(compiled, after.0, after.1, tokens), tokens)
}

/// How many tops and bottoms of sibling groups in one tier miss each other by a few px.
fn missed_borders(compiled: &CompiledGraph, layout: &LayoutResult, tokens: &DesignTokens) -> usize {
    let rects = groups::group_rects(compiled, layout, tokens);
    let pairs = (0..rects.len()).flat_map(|g| (0..g).map(move |h| (g, h)));
    pairs
        .filter(|&(g, h)| compiled.group_tree.parent[g] == compiled.group_tree.parent[h])
        .filter_map(|(g, h)| rects[g].zip(rects[h]).filter(|&(a, b)| one_tier(a, b)))
        .map(|(a, b)| usize::from(missed(a.1 - b.1, tokens)) + usize::from(missed(a.1 + a.3 - b.1 - b.3, tokens)))
        .sum()
}

/// Grows the border that stops a few px short of its neighbour's, one at a time.
fn level_borders(compiled: &CompiledGraph, layout: &mut LayoutResult, plans: &Plans, config: &LayoutConfig) {
    let tokens = &config.tokens;
    let first = groups::group_rects(compiled, layout, tokens);
    'search: loop {
        let rects = groups::group_rects(compiled, layout, tokens);
        for g in 0..rects.len() {
            for h in 0..rects.len() {
                let (Some(a), Some(b)) = (rects[g], rects[h]) else { continue };
                if g == h || compiled.group_tree.parent[g] != compiled.group_tree.parent[h] || !one_tier(a, b) {
                    continue;
                }
                let (up, down) = (a.1 - b.1, b.1 + b.3 - a.1 - a.3);
                for (d, grown, side) in [(up, (a.0, b.1, a.2, a.3 + up), "top"), (down, (a.0, a.1, a.2, a.3 + down), "bottom")] {
                    if d < 0.0 || !missed(d, tokens) {
                        continue;
                    }
                    // No border goes further in several steps than it may in one.
                    if first[g].is_none_or(|f| f.1 - grown.1 > reach(tokens) || grown.1 + grown.3 - f.1 - f.3 > reach(tokens)) {
                        continue;
                    }
                    let mut fixed = rects.clone();
                    fixed[g] = Some(grown);
                    let l2 = LayoutResult { fixed_group_rects: Some(fixed), ..layout.clone() };
                    let ok = keeps(compiled, (layout, plans), (&l2, plans), true, config);
                    if switches::debug(Topic::Groups) {
                        eprintln!("tiers: the {side} of {} grows {d:.0} to the line of {}: {}", compiled.groups[g].id, compiled.groups[h].id, if ok { "kept" } else { "worse" });
                    }
                    if ok {
                        *layout = l2;
                        continue 'search;
                    }
                }
            }
        }
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routing::{EdgeRoutingPlan, Side};
    use rdg_layout::NodeLayout;

    /// Two groups side by side, `right`'s content `low` px below `left`'s, and an arrow
    /// from `p` to `q`, over both, that runs along `lane` px above the content of `left`.
    /// Gives the drawing levelled: the groups' boxes and the tops of their nodes.
    fn levelled(direction: LayoutDirection, low: f64, lane: f64) -> ([Rect; 2], [f64; 2]) {
        let yaml = "groups: [{id: left, label: L, members: [a]}, {id: right, label: R, members: [b]}]\nnodes: [{id: a}, {id: b}, {id: p}, {id: q}]\nedges: [{from: p, to: q}]\n";
        let compiled = rdg_graph::build_graph(&rdg_schema::DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        let spots = [("a", 100.0, 500.0), ("b", 500.0, 500.0 + low), ("p", 300.0, 100.0), ("q", 900.0, 500.0 - lane - 30.0)];
        let positions = spots.iter().map(|&(id, x, y)| (compiled.node_map[id], NodeLayout { x, y, width: 120.0, height: 60.0 })).collect();
        let mut layout = LayoutResult { positions, layered: Some(direction), ..Default::default() };
        let plan = EdgeRoutingPlan { src_side: Side::Bottom, dst_side: Side::Left, exit_port: 0.5, entry_port: 0.5, channel_y: 0.0, corridor_x: 0.0, waypoints: vec![(360.0, 500.0 - lane)], corridor_bucket_size: 1, searched: true, junction: None, start: None };
        let mut plans: Plans = compiled.graph.edge_indices().map(|e| (e, plan.clone())).collect();
        let config = LayoutConfig::default();
        level_tiers(&compiled, &mut layout, &mut plans, &config);
        let rects = groups::group_rects(&compiled, &layout, &config.tokens);
        ([rects[0].unwrap(), rects[1].unwrap()], ["a", "b"].map(|id| layout.positions[&compiled.node_map[id]].y))
    }

    #[test]
    fn rows_a_few_px_apart_in_two_groups_side_by_side_stand_on_one_line() {
        let ([left, right], [a, b]) = levelled(LayoutDirection::TopToBottom, 8.0, 250.0);
        assert_eq!(a, b, "the rows miss each other");
        assert_eq!((left.1, left.1 + left.3), (right.1, right.1 + right.3), "the borders miss each other");
    }

    #[test]
    fn the_shorter_of_two_groups_side_by_side_grows_to_the_others_line() {
        let ([left, right], tops) = levelled(LayoutDirection::LeftToRight, 8.0, 250.0);
        assert_eq!(tops, [500.0, 508.0], "content moved");
        assert_eq!((left.1, left.1 + left.3), (right.1, right.1 + right.3), "the borders miss each other");
    }

    #[test]
    fn a_group_does_not_grow_over_an_arrow_that_runs_along_it() {
        let top = levelled(LayoutDirection::LeftToRight, 0.0, 250.0).0[1].1;
        // The arrow passes 4 px above where `right`'s top is, on its way under `left`'s.
        let lane = 500.0 - (top + 8.0 - 4.0);
        let ([_, right], _) = levelled(LayoutDirection::LeftToRight, 8.0, lane);
        assert_eq!(right.1, top + 8.0, "the top border crossed the arrow");
    }

    #[test]
    fn groups_further_apart_than_a_slip_keep_their_own_lines() {
        let ([left, right], tops) = levelled(LayoutDirection::TopToBottom, 25.0, 250.0);
        assert_eq!((tops, right.1 - left.1), ([500.0, 525.0], 25.0));
    }
}
