//! A straight arrow meets the faces it holds alone at their middles (docs section 68).
//!
//! An arrow whose every leg lies on one line between two nodes (a bus trunk included)
//! reads as a near miss when it meets a face off the face's middle: placement left the
//! two nodes a few pixels apart across the line, and the router drew the line through
//! the overlap of their faces. On the finished drawing, after every layout, router and
//! compaction choice, one of the two nodes slides across the flow onto the other's
//! middle (or the line slides onto both middles, when they already agree), with every
//! other route at the moved node keeping its shape: the leg that leaves the node moves
//! with it and the leg it turns into stretches. A move is kept only when the moved box
//! keeps its spacing from other nodes, stays within its containers' padding and off
//! their titles, every route keeps its clearance from the boxes it passes, and the
//! drawing counts no more of any defect the review measures.

use std::collections::{HashMap, HashSet};

use petgraph::stable_graph::{EdgeIndex, NodeIndex};
use petgraph::visit::EdgeRef;

use rdg_graph::CompiledGraph;
use rdg_layout::switches::{self, Topic};
use rdg_layout::{DesignTokens, LayoutDirection, LayoutResult, NodeLayout, groups};

use crate::routing::{EdgeRoutingPlan, Side, edge_full_path, resolve_edge_layout};

type Pt = (f64, f64);
type Plans = HashMap<EdgeIndex, EdgeRoutingPlan>;

/// Two coordinates closer than this are one line (the routers' own tolerance).
const TOL: f64 = 0.5;

/// A route as the pass reads it: its edge's two nodes, the faces it meets them on,
/// whether each end holds a port there (a bus member's end on its trunk does not), and
/// its points.
#[derive(Clone, Debug)]
struct Route {
    edge: EdgeIndex,
    ends: [NodeIndex; 2],
    sides: [Side; 2],
    port: [bool; 2],
    pts: Vec<Pt>,
}

fn at(p: Pt, ax: usize) -> f64 {
    if ax == 0 { p.0 } else { p.1 }
}

fn set(p: &mut Pt, ax: usize, v: f64) {
    if ax == 0 {
        p.0 = v;
    } else {
        p.1 = v;
    }
}

/// The axis a straight route's points share a coordinate on (0: one vertical line),
/// `None` when it bends.
fn straight_axis(pts: &[Pt]) -> Option<usize> {
    (0..2).find(|&ax| pts.iter().all(|p| (at(*p, ax) - at(pts[0], ax)).abs() < TOL))
}

/// Where a face's port range runs along the face, in drawing coordinates.
fn face_range(compiled: &CompiledGraph, n: NodeIndex, side: Side, nl: &NodeLayout, tokens: &DesignTokens) -> (f64, f64) {
    let (lo, hi) = crate::ortho::port_range(&crate::style::outline_of(&compiled.graph[n], tokens), side, nl);
    let (start, len) = if matches!(side, Side::Top | Side::Bottom) { (nl.x, nl.width) } else { (nl.y, nl.height) };
    (start + lo.min(hi) * len, start + lo.max(hi) * len)
}

fn rect_gap(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> f64 {
    let dx = (a.0 - b.2).max(b.0 - a.2).max(0.0);
    let dy = (a.1 - b.3).max(b.1 - a.3).max(0.0);
    dx.hypot(dy)
}

fn bounds(nl: &NodeLayout) -> (f64, f64, f64, f64) {
    (nl.x, nl.y, nl.x + nl.width, nl.y + nl.height)
}

fn seg_bounds(a: Pt, b: Pt) -> (f64, f64, f64, f64) {
    (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))
}

fn routes_of(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans) -> Vec<Route> {
    let mut ids: Vec<EdgeIndex> = plans.keys().copied().collect();
    ids.sort_by_key(|e| e.index());
    ids.into_iter()
        .filter_map(|e| {
            let plan = &plans[&e];
            let (s, d, _, _) = resolve_edge_layout(compiled, layout, e)?;
            let pts = edge_full_path(compiled, layout, e, plan)?;
            (s != d && pts.len() >= 2).then_some(Route { edge: e, ends: [s, d], sides: [plan.src_side, plan.dst_side], port: [plan.start.is_none(), plan.junction.is_none()], pts })
        })
        .collect()
}

/// How many route ends hold a port on each face.
fn face_ports(routes: &[Route]) -> HashMap<(NodeIndex, Side), usize> {
    let mut out: HashMap<(NodeIndex, Side), usize> = HashMap::new();
    for r in routes {
        for j in 0..2 {
            if r.port[j] {
                *out.entry((r.ends[j], r.sides[j])).or_default() += 1;
            }
        }
    }
    out
}

/// Each end's face middle (the middle of its port range).
fn centres(compiled: &CompiledGraph, layout: &LayoutResult, r: &Route, tokens: &DesignTokens) -> [f64; 2] {
    [0, 1].map(|j| {
        let (lo, hi) = face_range(compiled, r.ends[j], r.sides[j], &layout.positions[&r.ends[j]], tokens);
        (lo + hi) / 2.0
    })
}

/// How far, summed, the straight routes between two nodes run from the middles of the
/// faces they hold alone: what the pass lowers.
fn misalignment(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans, tokens: &DesignTokens) -> f64 {
    let routes = routes_of(compiled, layout, plans);
    let ports = face_ports(&routes);
    let mut sum = 0.0;
    for r in routes.iter().filter(|r| r.port[0] && r.port[1]) {
        let Some(ax) = straight_axis(&r.pts) else { continue };
        let c = centres(compiled, layout, r, tokens);
        for (j, cj) in c.iter().enumerate() {
            if ports.get(&(r.ends[j], r.sides[j])) == Some(&1) {
                sum += (at(r.pts[0], ax) - cj).abs();
            }
        }
    }
    sum
}

/// What the review counts against a drawing, for the no-worse test of a move.
fn defects(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans, tokens: &DesignTokens) -> (Vec<usize>, f64) {
    let m = crate::review::spacing_metrics(compiled, layout, plans, tokens);
    let (w, h) = crate::review::estimate_canvas_bounds(layout);
    let anomalies = crate::review::detect_anomalies(compiled, layout, plans, w, h, tokens).len();
    let counts = vec![
        m.crossings,
        m.crossings_near_bend,
        m.bends,
        m.border_hugs,
        m.foreign_crossings,
        m.dangling_junctions,
        m.close_parallels,
        m.micro_jogs,
        m.diagonals,
        m.broken_ladders,
        m.detours,
        m.loops,
        m.hooks,
        m.zigzags,
        m.off_centre_faces,
        m.near_straight,
        anomalies,
    ];
    (counts, m.short_stubs + m.hug_tightness)
}

/// Lines up straight arrows with the middles of the faces they hold alone (see the
/// module doc). Runs on the finished drawing; moves a node only across the flow of a
/// layered layout.
pub fn line_up_straight_arrows(compiled: &CompiledGraph, layout: &mut LayoutResult, plans: &mut Plans, node_spacing: f64, tokens: &DesignTokens) {
    if layout.sequence_info.is_some() || plans.is_empty() {
        return;
    }
    let mut score = defects(compiled, layout, plans, tokens);
    let mut off = misalignment(compiled, layout, plans, tokens);
    let mut tried: HashSet<EdgeIndex> = HashSet::new();
    'search: loop {
        let routes = routes_of(compiled, layout, plans);
        let ports = face_ports(&routes);
        for i in 0..routes.len() {
            if tried.contains(&routes[i].edge) {
                continue;
            }
            tried.insert(routes[i].edge);
            for (m, d, line) in options(compiled, layout, &routes, i, &ports, tokens) {
                let Some((l2, p2)) = moved(compiled, layout, plans, &routes, &ports, i, m, d, line, node_spacing, tokens) else {
                    continue;
                };
                let after = defects(compiled, &l2, &p2, tokens);
                let off2 = misalignment(compiled, &l2, &p2, tokens);
                let no_worse = off2 < off - TOL && after.0.iter().zip(&score.0).all(|(a, b)| a <= b) && after.1 <= score.1 + 1e-6;
                if switches::debug(Topic::Spread) {
                    let r = &routes[i];
                    eprintln!(
                        "lineup: {} -> {} moves {} by {d:.1}, line to {line:.1}: {}",
                        compiled.graph[r.ends[0]].id,
                        compiled.graph[r.ends[1]].id,
                        compiled.graph[r.ends[m]].id,
                        if no_worse { "kept" } else { "worse" }
                    );
                }
                if no_worse {
                    *layout = l2;
                    *plans = p2;
                    score = after;
                    off = off2;
                    continue 'search;
                }
            }
        }
        break;
    }
}

/// The moves that would line up route `i` (straight, both ends on node faces), best
/// first: which end's node moves (`0` source, `1` target), by how much across the line,
/// and where the line then runs. An end lines up when it holds its face alone; an end
/// whose face holds other ports keeps its port where it is on the face.
fn options(compiled: &CompiledGraph, layout: &LayoutResult, routes: &[Route], i: usize, face_ports: &HashMap<(NodeIndex, Side), usize>, tokens: &DesignTokens) -> Vec<(usize, f64, f64)> {
    let r = &routes[i];
    let Some(ax) = straight_axis(&r.pts) else { return Vec::new() };
    if !r.port[0] || !r.port[1] {
        return Vec::new();
    }
    let line = at(r.pts[0], ax);
    let alone = [0, 1].map(|j| face_ports.get(&(r.ends[j], r.sides[j])) == Some(&1));
    let centre = centres(compiled, layout, r, tokens);
    if !(0..2).any(|j| alone[j] && (line - centre[j]).abs() > TOL) {
        return Vec::new();
    }
    // A layered layout's rows stay rows: a node moves across the flow only.
    let across = match layout.layered {
        Some(LayoutDirection::TopToBottom) => ax == 0,
        Some(LayoutDirection::LeftToRight) => ax == 1,
        None => true,
    };
    // How many straight routes and route ends a node holds: the node with fewer moves
    // first, so a node another straight arrow already lines up with stays put.
    let held = |n: NodeIndex| {
        let ends = routes.iter().flat_map(|q| (0..2).filter(move |&j| q.port[j] && q.ends[j] == n)).count();
        let straight = routes.iter().filter(|q| (q.port[0] && q.ends[0] == n || q.port[1] && q.ends[1] == n) && straight_axis(&q.pts).is_some()).count();
        (straight, ends)
    };
    let mut out: Vec<(usize, f64, f64, (usize, usize))> = Vec::new();
    for m in [1, 0] {
        let o = 1 - m;
        let to = if alone[o] { centre[o] } else { line };
        let d = if alone[m] { to - centre[m] } else { to - line };
        if (d.abs() < TOL && (to - line).abs() < TOL) || (d.abs() >= TOL && !across) {
            continue;
        }
        out.push((m, d, to, held(r.ends[m])));
    }
    out.sort_by_key(|a| a.3);
    out.into_iter().map(|(m, d, to, _)| (m, d, to)).collect()
}

/// Moves end `j` of `pts` by `d` along axis `ax`, the rest of the route keeping its
/// shape: a first leg across the axis moves with the end and the leg it turns into
/// stretches; a first leg along the axis stretches. `None` when the route is one line
/// across the axis (it would have to move whole), or a stretched leg would turn back or
/// fall shorter than `floor` (a stub's clearance for a first leg, a jog for one inside).
fn move_end(pts: &mut [Pt], j: usize, ax: usize, d: f64, stub: f64, jog: f64) -> Option<()> {
    let n = pts.len();
    let idx = |k: usize| if j == 0 { k } else { n - 1 - k };
    let end = at(pts[idx(0)], ax);
    let run = (1..n).take_while(|&k| (at(pts[idx(k)], ax) - end).abs() < TOL).count();
    let (moved, floor) = if run == 0 { (0, stub) } else { (run, jog) };
    if moved + 1 >= n {
        return None;
    }
    let before = at(pts[idx(moved + 1)], ax) - at(pts[idx(moved)], ax);
    for k in 0..=moved {
        let v = at(pts[idx(k)], ax) + d;
        set(&mut pts[idx(k)], ax, v);
    }
    let after = at(pts[idx(moved + 1)], ax) - at(pts[idx(moved)], ax);
    (after * before > 0.0 && after.abs() >= before.abs().min(floor) - 1e-6).then_some(())
}

/// Where a point on segment `k` of a route lands when the route's points move from
/// `old` to `new`: with the segment when it moved whole, in place when it only
/// stretched and still covers the point; `None` when it no longer does.
fn follow(t: Pt, old: &[Pt], new: &[Pt], k: usize) -> Option<Pt> {
    let (da, db) = ((new[k].0 - old[k].0, new[k].1 - old[k].1), (new[k + 1].0 - old[k + 1].0, new[k + 1].1 - old[k + 1].1));
    if (da.0 - db.0).abs() < 1e-9 && (da.1 - db.1).abs() < 1e-9 {
        return Some((t.0 + da.0, t.1 + da.1));
    }
    let (x0, y0, x1, y1) = seg_bounds(new[k], new[k + 1]);
    (t.0 >= x0 - TOL && t.0 <= x1 + TOL && t.1 >= y0 - TOL && t.1 <= y1 + TOL).then_some(t)
}

/// The segment of `pts` that `t` lies on, preferring one whose two ends moved alike
/// between `pts` and `new` (a junction at a corner goes with the leg that moved whole).
fn host_segment(t: Pt, pts: &[Pt], new: &[Pt]) -> Option<usize> {
    let on = |k: usize| {
        let (x0, y0, x1, y1) = seg_bounds(pts[k], pts[k + 1]);
        t.0 >= x0 - TOL && t.0 <= x1 + TOL && t.1 >= y0 - TOL && t.1 <= y1 + TOL
    };
    let whole = |k: usize| {
        let (a, b) = ((new[k].0 - pts[k].0, new[k].1 - pts[k].1), (new[k + 1].0 - pts[k + 1].0, new[k + 1].1 - pts[k + 1].1));
        (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
    };
    let segs: Vec<usize> = (0..pts.len() - 1).filter(|&k| on(k)).collect();
    segs.iter().copied().find(|&k| whole(k)).or(segs.first().copied())
}

/// The drawing with node `routes[i].ends[m]` moved `d` across route `i`'s line and the
/// line at `line`, when the move keeps every clearance (see the module doc).
#[allow(clippy::too_many_arguments)]
fn moved(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    plans: &Plans,
    routes: &[Route],
    ports: &HashMap<(NodeIndex, Side), usize>,
    i: usize,
    m: usize,
    d: f64,
    line: f64,
    node_spacing: f64,
    tokens: &DesignTokens,
) -> Option<(LayoutResult, Plans)> {
    let ax = straight_axis(&routes[i].pts)?;
    let x = routes[i].ends[m];
    let (stub, jog) = (tokens.stub_clearance(), tokens.polish_min_jog());
    let shifts = d.abs() >= TOL;
    let mut l2 = layout.clone();
    if shifts {
        // A loop on the node has a shape of its own the pass does not move.
        if compiled.graph.edges(x).any(|e| e.source() == e.target()) {
            return None;
        }
        let nl = l2.positions.get_mut(&x)?;
        if ax == 0 {
            nl.x += d;
        } else {
            nl.y += d;
        }
    }
    // The line runs inside both faces' port ranges.
    for j in 0..2 {
        let n = routes[i].ends[j];
        let (lo, hi) = face_range(compiled, n, routes[i].sides[j], &l2.positions[&n], tokens);
        if line < lo - TOL || line > hi + TOL {
            return None;
        }
    }
    let mut pts: Vec<Vec<Pt>> = routes.iter().map(|r| r.pts.clone()).collect();
    let mut changed = vec![false; routes.len()];
    for p in &mut pts[i] {
        set(p, ax, line);
    }
    changed[i] = true;
    if shifts {
        for (k, r) in routes.iter().enumerate() {
            if k == i {
                continue;
            }
            for j in 0..2 {
                if !(r.port[j] && r.ends[j] == x) {
                    continue;
                }
                // Another straight line from the node across the move goes with it whole
                // when its far end holds its face alone, the face still takes it, and
                // the line comes no further off that face's middle.
                if straight_axis(&r.pts) == Some(ax) {
                    let o = 1 - j;
                    let (lo, hi) = face_range(compiled, r.ends[o], r.sides[o], &l2.positions[&r.ends[o]], tokens);
                    let (from, to) = (at(r.pts[0], ax), at(r.pts[0], ax) + d);
                    let mid = (lo + hi) / 2.0;
                    if !r.port[o] || ports.get(&(r.ends[o], r.sides[o])) != Some(&1) || to < lo - TOL || to > hi + TOL || (to - mid).abs() > (from - mid).abs() + TOL {
                        return None;
                    }
                    for p in &mut pts[k] {
                        set(p, ax, to);
                    }
                    changed[k] = true;
                    continue;
                }
                move_end(&mut pts[k], j, ax, d, stub, jog)?;
                changed[k] = true;
            }
        }
    }
    // A bus member's end on a moved line goes with it: its own route then keeps its
    // shape the same way, and so on for members joining it.
    for _ in 0..routes.len() {
        let mut more = false;
        for (k, r) in routes.iter().enumerate() {
            for j in 0..2 {
                if r.port[j] {
                    continue;
                }
                let end = if j == 0 { 0 } else { r.pts.len() - 1 };
                let t = r.pts[end];
                if (pts[k][end].0 - t.0).abs() > 1e-9 || (pts[k][end].1 - t.1).abs() > 1e-9 {
                    continue;
                }
                let Some(h) = (0..routes.len()).find(|&h| h != k && changed[h] && host_segment(t, &routes[h].pts, &pts[h]).is_some()) else { continue };
                let seg = host_segment(t, &routes[h].pts, &pts[h])?;
                let t2 = follow(t, &routes[h].pts, &pts[h], seg)?;
                let delta = (t2.0 - t.0, t2.1 - t.1);
                if delta.0.abs() < 1e-9 && delta.1.abs() < 1e-9 {
                    continue;
                }
                if at(delta, 1 - ax).abs() > 1e-9 {
                    return None;
                }
                move_end(&mut pts[k], j, ax, at(delta, ax), stub, jog)?;
                changed[k] = true;
                more = true;
            }
        }
        if !more {
            break;
        }
    }
    if shifts && !box_fits(compiled, layout, &l2, x, node_spacing, tokens) {
        return None;
    }
    // Every route keeps its clearance from the boxes it passes (its own ends' aside).
    for (k, r) in routes.iter().enumerate() {
        if !changed[k] && !shifts {
            continue;
        }
        for (n, nl) in &l2.positions {
            if r.ends.contains(n) || (!changed[k] && *n != x) {
                continue;
            }
            let gap = |ps: &[Pt], b: (f64, f64, f64, f64)| ps.windows(2).map(|w| rect_gap(seg_bounds(w[0], w[1]), b)).fold(f64::INFINITY, f64::min);
            let (before, after) = (gap(&r.pts, bounds(&layout.positions[n])), gap(&pts[k], bounds(nl)));
            if after < before.min(stub) - 1e-6 {
                return None;
            }
        }
    }
    let mut p2 = plans.clone();
    for (k, r) in routes.iter().enumerate() {
        if !changed[k] {
            continue;
        }
        let plan = p2.get_mut(&r.edge)?;
        let ps = &pts[k];
        let frac = |n: NodeIndex, side: Side, q: Pt| {
            let nl = &l2.positions[&n];
            match side {
                Side::Top | Side::Bottom => (q.0 - nl.x) / nl.width,
                Side::Left | Side::Right => (q.1 - nl.y) / nl.height,
            }
        };
        if r.port[0] {
            plan.exit_port = frac(r.ends[0], r.sides[0], ps[0]);
        } else {
            plan.start = Some(ps[0]);
        }
        if r.port[1] {
            plan.entry_port = frac(r.ends[1], r.sides[1], ps[ps.len() - 1]);
        } else {
            plan.junction = Some(ps[ps.len() - 1]);
        }
        plan.waypoints = ps[1..ps.len() - 1].to_vec();
    }
    Some((l2, p2))
}

/// Whether node `x`, moved from its place in `before` to its place in `after`, keeps
/// the node spacing (or the gap it had, if less) from every other node, stays within
/// each container it is in by that container's padding (or as far out as the
/// container's content already reaches), keeps a group's padding from containers it is
/// not in, and comes onto no title it was not already on.
fn box_fits(compiled: &CompiledGraph, before: &LayoutResult, after: &LayoutResult, x: NodeIndex, node_spacing: f64, tokens: &DesignTokens) -> bool {
    let (old, new) = (bounds(&before.positions[&x]), bounds(&after.positions[&x]));
    for (n, nl) in &before.positions {
        if *n != x && rect_gap(new, bounds(nl)) < rect_gap(old, bounds(nl)).min(node_spacing) - 1e-6 {
            return false;
        }
    }
    let rects = groups::group_rects(compiled, before, tokens);
    let home = compiled.group_of(x);
    for (g, r) in rects.iter().enumerate() {
        let Some((gx, gy, gw, gh)) = *r else { continue };
        let rect = (gx, gy, gx + gw, gy + gh);
        if home.is_some_and(|h| compiled.group_tree.contains(g, h)) {
            // The content's reach, and the padding in from the border.
            let mut hull = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            let mut add = |b: (f64, f64, f64, f64)| hull = (hull.0.min(b.0), hull.1.min(b.1), hull.2.max(b.2), hull.3.max(b.3));
            for n in &compiled.group_nodes[g] {
                if let Some(nl) = before.positions.get(n) {
                    add(bounds(nl));
                }
            }
            for c in compiled.group_tree.children(g) {
                if let Some((cx, cy, cw, ch)) = rects[c] {
                    add((cx, cy, cx + cw, cy + ch));
                }
            }
            let pad = groups::group_padding(tokens, &compiled.groups[g], hull.2 - hull.0, hull.3 - hull.1, before.group_title_wrapped.contains(&g));
            let shift = before.group_title_shift.get(&g).copied().unwrap_or(0.0);
            let inner = (hull.0.min(rect.0 + pad.left + shift), hull.1, hull.2.max(rect.2 - pad.right), hull.3.max(rect.3 - pad.bottom));
            if new.0 < inner.0 - 1e-6 || new.1 < inner.1 - 1e-6 || new.2 > inner.2 + 1e-6 || new.3 > inner.3 + 1e-6 {
                return false;
            }
        } else if rect_gap(new, rect) < rect_gap(old, rect).min(tokens.group_pad()) - 1e-6 {
            return false;
        }
    }
    let overlaps = |b: (f64, f64, f64, f64), z: &crate::routing::GroupTitleZone| b.0 < z.max_x && b.2 > z.min_x && b.1 < z.max_y && b.3 > z.min_y;
    crate::routing::compute_group_title_zones(compiled, before, tokens).iter().all(|z| !overlaps(new, z) || overlaps(old, z))
}
