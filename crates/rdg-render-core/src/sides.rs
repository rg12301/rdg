//! Evens the side padding of the groups (docs section 448), after `tiers.rs` and like it
//! on the chosen drawing alone, so no bet turns on it.
//!
//! The room left of a group's content was measured before the arrows were final: past the
//! end of the title for an arrow from above, or for a lane that a later pass moved. Inner
//! groups first, the border on the wider side moves in, as far as evens the two sides and
//! as its title, the arrows and the labels leave room; nothing else moves. The sides are
//! taken to the members' boxes, then to what shows of them (section 456). Then a nested
//! group that stands alone in its row slides to the middle of the group round it, when its
//! arrows only get longer or shorter by that. `RDG_DEBUG_GROUPS=1` prints the steps.

use rdg_graph::CompiledGraph;
use rdg_layout::groups::{self, Rect};
use rdg_layout::switches::{self, Topic};
use rdg_layout::{DesignTokens, LayoutConfig, LayoutResult};

use crate::lineup::{Plans, TOL, box_fits, routes_of};
use crate::routing::{Side, edge_full_path};
use crate::tiers::keeps;

/// See the module doc. Runs after `level_tiers`, which fixes the boxes.
pub fn even_sides(compiled: &CompiledGraph, layout: &mut LayoutResult, plans: &mut Plans, config: &LayoutConfig) {
    if layout.sequence_info.is_some() || compiled.groups.is_empty() {
        return;
    }
    for g in compiled.group_tree.outer_first().into_iter().rev() {
        // The boxes first, then what shows of them where that still leaves the sides uneven.
        even_borders(compiled, layout, plans, g, None, config);
        even_borders(compiled, layout, plans, g, Some(&config.tokens), config);
        centre_lone_children(compiled, layout, plans, g, config);
    }
}

/// The room between the borders of `g` and its content, left and right. With `ink`, to what
/// a node draws: a logo or a tile with a short caption stands in a box wider than both.
fn room(compiled: &CompiledGraph, layout: &LayoutResult, rects: &[Option<Rect>], g: usize, ink: Option<&DesignTokens>) -> Option<(f64, f64)> {
    let (x, _, w, _) = rects[g]?;
    let nodes = compiled.group_nodes[g].iter().filter_map(|n| {
        let (nd, nl) = (&compiled.graph[*n], layout.positions.get(n)?);
        let drawn = ink.and_then(|t| {
            let (mark, w) = crate::style::drawn_mark(nd, nl, t).map(|m| (m.0, m.2))?;
            let (text, tw) = crate::annotate::caption_rect(nd, nl, t).map_or((mark, w), |c| (c.0, c.2));
            Some((mark.min(text), (mark + w).max(text + tw)))
        });
        drawn.or(Some((nl.x, nl.x + nl.width)))
    });
    let inner = compiled.group_tree.children(g).filter_map(|c| rects[c]).map(|r| (r.0, r.0 + r.2));
    let (lo, hi) = nodes.chain(inner).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
    // A text's width is not whole pixels, a border's place is.
    Some(((lo - x).round(), (x + w - hi).round()))
}

/// Whether `g` has its row of the group round it to itself: no other member beside it.
fn alone_in_row(compiled: &CompiledGraph, layout: &LayoutResult, rects: &[Option<Rect>], g: usize) -> bool {
    let (Some(p), Some(r)) = (compiled.group_tree.parent[g], rects[g]) else { return false };
    let beside = |y: f64, h: f64| y < r.1 + r.3 && r.1 < y + h;
    !compiled.group_tree.children(p).any(|o| o != g && rects[o].is_some_and(|o| beside(o.1, o.3))) && !compiled.group_nodes[p].iter().filter_map(|n| layout.positions.get(n)).any(|nl| beside(nl.y, nl.height))
}

/// How far `g`, alone in its row and with its wider side in by `by` (the left when over 0),
/// would stand off the middle of the content of the group round it; 0 when not alone.
fn lone_off(compiled: &CompiledGraph, layout: &LayoutResult, rects: &[Option<Rect>], g: usize, by: f64, ink: Option<&DesignTokens>) -> f64 {
    let (Some(p), Some(r), true) = (compiled.group_tree.parent[g], rects[g], alone_in_row(compiled, layout, rects, g)) else { return 0.0 };
    let mut rects = rects.to_vec();
    rects[g] = Some((r.0 + by.max(0.0), r.1, r.2 - by.abs(), r.3));
    let (Some((left, right)), Some(o), Some(g)) = (room(compiled, layout, &rects, p, ink), rects[p], rects[g]) else { return 0.0 };
    ((g.0 + g.2 / 2.0) - (o.0 + left + o.0 + o.2 - right) / 2.0).abs()
}

/// Moves the border on the wider side of `g` in.
fn even_borders(compiled: &CompiledGraph, layout: &mut LayoutResult, plans: &Plans, g: usize, ink: Option<&DesignTokens>, config: &LayoutConfig) {
    let tokens = &config.tokens;
    let rects = groups::group_rects(compiled, layout, tokens);
    let (Some((left, right)), Some(r)) = (room(compiled, layout, &rects, g, ink), rects[g]) else { return };
    let min_w = groups::group_min_width(&compiled.groups[g], tokens, layout.group_title_wrapped.contains(&g));
    // Siblings one over the other whose borders are one line keep it.
    let line = |r: Rect| if left > right { r.0 } else { r.0 + r.2 };
    if (0..rects.len()).any(|h| h != g && compiled.group_tree.parent[h] == compiled.group_tree.parent[g] && rects[h].is_some_and(|o| (line(o) - line(r)).abs() < TOL)) {
        return;
    }
    if (left - right).abs() <= tokens.px(1.0) {
        return;
    }
    // How far off a middle the content of `g` and, alone in its row, `g` itself stand.
    let off = |by: f64| ((left - right).abs() - by) / 2.0 + lone_off(compiled, layout, &rects, g, by * (left - right).signum(), ink);
    // The box round a tile stays inside, though it does not show.
    let boxed = room(compiled, layout, &rects, g, None).map_or(0.0, |b| if left > right { b.0 } else { b.1 });
    let mut by = (left - right).abs().min(r.2 - min_w).min(boxed).floor();
    // A move too small to see is not made, nor one that only hands the slip to `g` itself.
    while by >= tokens.px(1.0) && off(by) < off(0.0) - tokens.px(0.5) {
        let moved = (if left > right { r.0 + by } else { r.0 }, r.1, r.2 - by, r.3);
        let mut fixed = rects.clone();
        fixed[g] = Some(moved);
        let l2 = LayoutResult { fixed_group_rects: Some(fixed), ..layout.clone() };
        if loops_inside(compiled, layout, plans, r, moved, tokens) && keeps(compiled, (layout, plans), (&l2, plans), true, config) && cut_labels(compiled, &l2, plans, tokens) <= cut_labels(compiled, layout, plans, tokens) {
            if switches::debug(Topic::Groups) {
                eprintln!("sides: {} had {left:.0} left and {right:.0} right; its border moves in {by:.0}", compiled.groups[g].id);
            }
            *layout = l2;
            return;
        }
        by -= tokens.px(0.25);
    }
    if switches::debug(Topic::Groups) {
        eprintln!("sides: {} keeps {left:.0} left and {right:.0} right", compiled.groups[g].id);
    }
}

/// Whether every self-loop drawn inside the box `was` keeps a lane inside the box `now`:
/// `keeps` looks at the arrows between two nodes only.
fn loops_inside(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans, was: Rect, now: Rect, tokens: &DesignTokens) -> bool {
    let lane = tokens.min_port_pitch();
    plans.iter().filter(|(e, _)| compiled.graph.edge_endpoints(**e).is_some_and(|(s, t)| s == t)).filter_map(|(e, p)| edge_full_path(compiled, layout, *e, p)).flatten().all(|(x, y)| {
        let inside = |r: Rect, air: f64| x >= r.0 + air && x <= r.0 + r.2 - air && y >= r.1 && y <= r.1 + r.3;
        !inside(was, 0.0) || inside(now, lane)
    })
}

/// How many times a group's side border runs through an edge label.
fn cut_labels(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans, tokens: &DesignTokens) -> usize {
    let ann = crate::annotate::place_edge_annotations(compiled, layout, plans, tokens, crate::annotate::Seat::Judged);
    let rects = groups::group_rects(compiled, layout, tokens);
    ann.all_labels()
        .map(|(_, s)| {
            let (x, y, w, h) = s.rect();
            rects.iter().flatten().filter(|r| y < r.1 + r.3 && y + h > r.1).flat_map(|r| [r.0, r.0 + r.2]).filter(|b| x < *b && *b < x + w).count()
        })
        .sum()
}

/// Slides each group nested in `g` that has its row to itself to the middle of `g`.
fn centre_lone_children(compiled: &CompiledGraph, layout: &mut LayoutResult, plans: &mut Plans, g: usize, config: &LayoutConfig) {
    let tokens = &config.tokens;
    let tree = &compiled.group_tree;
    for c in tree.children(g) {
        let rects = groups::group_rects(compiled, layout, tokens);
        let (Some(outer), Some(r)) = (rects[g], rects[c]) else { continue };
        let d = (outer.0 + outer.2 / 2.0 - r.0 - r.2 / 2.0).round();
        if d.abs() <= tokens.px(0.5) || !alone_in_row(compiled, layout, &rects, c) {
            continue;
        }
        let ok = slid(compiled, layout, plans, c, d, tokens).filter(|(l2, p2, moving)| {
            box_fits(compiled, layout, l2, moving, 0, d, f64::from(config.node_spacing), tokens).is_ok() && keeps(compiled, (layout, plans), (l2, p2), false, config) && cut_labels(compiled, l2, p2, tokens) <= cut_labels(compiled, layout, plans, tokens)
        });
        if switches::debug(Topic::Groups) {
            eprintln!("sides: {} alone in its row of {}, {d:.0} px off its middle: {}", compiled.groups[c].id, compiled.groups[g].id, if ok.is_some() { "slides there" } else { "stays" });
        }
        if let Some((l2, p2, _)) = ok {
            (*layout, *plans) = (l2, p2);
        }
    }
}

/// The drawing with group `c` and all in it moved right by `d`, and the nodes that moved;
/// `None` when an arrow between it and the rest would have to bend, or would turn back.
fn slid(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans, c: usize, d: f64, tokens: &DesignTokens) -> Option<(LayoutResult, Plans, Vec<petgraph::stable_graph::NodeIndex>)> {
    let within = |n| compiled.group_of(n).is_some_and(|h| compiled.group_tree.contains(c, h));
    let (mut l2, mut p2) = (layout.clone(), plans.clone());
    let mut moving: Vec<_> = layout.positions.keys().copied().filter(|&n| within(n)).collect();
    moving.sort();
    for n in &moving {
        l2.positions.get_mut(n)?.x += d;
    }
    for (h, r) in l2.fixed_group_rects.as_mut()?.iter_mut().enumerate() {
        if let Some(r) = r.as_mut().filter(|_| compiled.group_tree.contains(c, h)) {
            r.0 += d;
        }
    }
    for r in routes_of(compiled, layout, plans) {
        let inside = r.ends.map(within);
        if inside == [false; 2] {
            continue;
        }
        if inside == [true; 2] {
            if r.port != [true; 2] {
                return None;
            }
            p2.get_mut(&r.edge)?.waypoints.iter_mut().for_each(|w| w.0 += d);
            continue;
        }
        // The leg into a side face stretches; into a top or bottom it would have to bend.
        let j = usize::from(inside[1]);
        let (end, turn) = if j == 0 { (r.pts[0], r.pts[1]) } else { (r.pts[r.pts.len() - 1], r.pts[r.pts.len() - 2]) };
        let (was, now) = (turn.0 - end.0, turn.0 - end.0 - d);
        if !r.port[j] || !matches!(r.sides[j], Side::Left | Side::Right) || was * now < 0.0 || now.abs() < was.abs().min(2.0 * tokens.stub_clearance()) - TOL {
            return None;
        }
    }
    // A loop has its corner taken again after this pass.
    Some((l2, p2, moving))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routing::EdgeRoutingPlan;
    use rdg_layout::{LayoutDirection, NodeLayout};

    /// An arrow's sides and waypoints.
    type Way<'a> = (Side, Side, &'a [(f64, f64)]);

    /// The diagram with its nodes (120 x 60) at `spots`, its groups boxed at `boxes` and its
    /// arrows on `routes` (their sides and waypoints, ports at the middles), evened: the
    /// groups' boxes and the nodes' lefts.
    fn evened(yaml: &str, spots: &[(&str, f64, f64)], boxes: &[Rect], routes: &[Way]) -> (Vec<Rect>, Vec<f64>) {
        let mut compiled = rdg_graph::build_graph(&rdg_schema::DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        // As `look::prepare_graph` does.
        compiled.graph.node_weights_mut().for_each(|n| n.shape = n.shape_override.clone());
        let positions = spots.iter().map(|&(id, x, y)| (compiled.node_map[id], NodeLayout { x, y, width: 120.0, height: 60.0 })).collect();
        let mut layout = LayoutResult { positions, layered: Some(LayoutDirection::TopToBottom), fixed_group_rects: Some(boxes.iter().copied().map(Some).collect()), ..Default::default() };
        let plan = |&(src_side, dst_side, ways): &Way| EdgeRoutingPlan { src_side, dst_side, exit_port: 0.5, entry_port: 0.5, channel_y: 0.0, corridor_x: 0.0, waypoints: ways.to_vec(), corridor_bucket_size: 1, searched: true, junction: None, start: None };
        let mut plans: Plans = compiled.graph.edge_indices().zip(routes.iter().map(plan)).collect();
        even_sides(&compiled, &mut layout, &mut plans, &LayoutConfig::default());
        (layout.fixed_group_rects.unwrap().into_iter().flatten().collect(), spots.iter().map(|s| layout.positions[&compiled.node_map[s.0]].x).collect())
    }

    const ONE: &str = "groups: [{id: g, label: Core, members: [a]}]\nnodes: [{id: a}, {id: b}]\nedges: [{from: a, to: b}]\n";

    #[test]
    fn a_groups_member_stands_centred_when_nothing_uses_the_wider_side() {
        let (boxes, lefts) = evened(ONE, &[("a", 200.0, 200.0), ("b", 200.0, 500.0)], &[(100.0, 140.0, 252.0, 152.0)], &[(Side::Bottom, Side::Top, &[])]);
        assert_eq!((boxes[0].0, boxes[0].2, lefts[0]), (168.0, 184.0, 200.0), "the room left of the card stayed, or the card moved");
    }

    #[test]
    fn a_groups_sides_are_even_to_the_tile_that_shows_not_to_the_box_it_stands_in() {
        // The tile and its one-letter caption, 44 px wide, stand in the middle of a box of
        // 120; the card beside it fills its box. Both boxes are as far from a border.
        let yaml = "groups: [{id: g, label: G, members: [a, b]}]\nnodes: [{id: a, label: A, shape: tile}, {id: b}]\nedges: [{from: a, to: b}]\n";
        let left = |pad: f64| {
            let (boxes, lefts) = evened(yaml, &[("a", 200.0, 200.0), ("b", 400.0, 200.0)], &[(200.0 - pad, 140.0, 320.0 + 2.0 * pad, 152.0)], &[(Side::Right, Side::Left, &[])]);
            assert_eq!((boxes[0].0 + boxes[0].2, lefts[0]), (520.0 + pad, 200.0), "the other border or the tile moved");
            boxes[0].0
        };
        assert_eq!(238.0 - left(44.0), 44.0, "the tile stands further from its border than the card");
        assert_eq!(left(32.0), 200.0, "the border runs through the tile's box");
    }

    #[test]
    fn a_groups_border_keeps_off_an_arrow_that_runs_down_its_wider_side() {
        // Out of the left side, down at x = 150, and into `b` from the left.
        let (boxes, _) = evened(ONE, &[("a", 200.0, 200.0), ("b", 200.0, 500.0)], &[(100.0, 140.0, 252.0, 152.0)], &[(Side::Left, Side::Left, &[(150.0, 230.0), (150.0, 530.0)])]);
        let air = 150.0 - boxes[0].0;
        assert!(boxes[0].0 > 100.0 && air >= 22.0, "the border stands {air} px left of the arrow");
    }

    #[test]
    fn a_groups_border_brings_its_title_onto_no_arrow_from_above() {
        let yaml = "groups: [{id: g, label: Payments core, members: [a]}]\nnodes: [{id: a}, {id: b}]\nedges: [{from: b, to: a}]\n";
        // The title is about 90 px wide; the arrow comes down at x = 260.
        let (boxes, _) = evened(yaml, &[("a", 200.0, 300.0), ("b", 200.0, 60.0)], &[(80.0, 240.0, 272.0, 152.0)], &[(Side::Bottom, Side::Top, &[])]);
        let tokens = DesignTokens::default();
        let title = groups::title_text_width(&rdg_schema::DiagramPayload::from_yaml(yaml).unwrap().groups[0], &tokens, false);
        let end = boxes[0].0 + groups::group_title_inset(&tokens).0 + title;
        assert!(boxes[0].0 > 80.0 && end < 260.0 - 5.0, "the title ends at {end}, the arrow is at 260");
    }

    #[test]
    fn a_nested_group_alone_in_its_row_stands_in_the_middle_of_the_group_round_it() {
        let yaml = "groups: [{id: o, label: O, members: [p, q]}, {id: p, label: P, members: [a, b]}, {id: q, label: Q, members: [c]}]\nnodes: [{id: a}, {id: b}, {id: c}]\nedges: [{from: a, to: c}]\n";
        let spots = [("a", 200.0, 200.0), ("b", 400.0, 200.0), ("c", 240.0, 500.0)];
        let boxes = [(136.0, 90.0, 416.0, 534.0), (168.0, 140.0, 352.0, 152.0), (208.0, 440.0, 184.0, 152.0)];
        let (boxes, lefts) = evened(yaml, &spots, &boxes, &[(Side::Left, Side::Left, &[(152.0, 230.0), (152.0, 530.0)])]);
        assert_eq!((boxes[2].0 + boxes[2].2 / 2.0, lefts[2]), (boxes[0].0 + boxes[0].2 / 2.0, 284.0), "the lone group stands off the middle");
        // An arrow straight down into it would have to bend, so there it stays.
        let boxes = [(136.0, 90.0, 416.0, 534.0), (168.0, 140.0, 352.0, 152.0), (208.0, 440.0, 184.0, 152.0)];
        let (_, lefts) = evened(yaml, &[spots[0], spots[1], ("c", 200.0, 500.0)], &[boxes[0], boxes[1], (168.0, 440.0, 184.0, 152.0)], &[(Side::Bottom, Side::Top, &[])]);
        assert_eq!(lefts[2], 200.0, "a straight arrow was bent");
    }
}
