//! Spreads parallel runs of *different* arrows a lane apart.
//!
//! Both routers keep two arrows off one line, but a lane is only a soft preference to
//! the grid search (its grid lines sit wherever ports and lanes happen to fall, often
//! half a lane apart) and the channel router packs lanes per gutter without seeing
//! the search's stubs. The result a reader notices: two lines 9px apart for 300px,
//! which read as one thick line — or as a ribbon whose strands can't be followed.
//!
//! This pass runs on the finished plans. Every leg may slide sideways: an interior
//! leg between its two bends, an end leg by sliding its port along the face it meets
//! (within the face's port range, a pitch from the face's other ports). Legs of
//! different arrows that run alongside each other for a real stretch are pushed to a
//! full lane apart, each moved by as little as possible and never into a node, a
//! title, a group border's band, or a new crossing.

use rdg_layout::switches::{self, Topic};
use std::collections::HashMap;

use petgraph::stable_graph::{EdgeIndex, NodeIndex};

use rdg_graph::CompiledGraph;
use rdg_layout::{DesignTokens, LayoutResult};

use crate::routing::{EdgeRoutingPlan, Side, edge_full_path, resolve_edge_layout};

type Pt = (f64, f64);

/// Two legs must run side by side at least this far before they read as parallel.
pub(crate) fn min_parallel(tokens: &DesignTokens) -> f64 {
    tokens.px(1.5)
}

/// One leg of one path, in the axis it can slide along.
#[derive(Debug, Clone, Copy)]
struct Leg {
    path: usize,
    /// Segment index: from `pts[k]` to `pts[k + 1]`.
    k: usize,
    /// Last segment of the run this leg stands for: `k` for one segment; `k + 2` when
    /// two legs on this axis joined by a jog shorter than a readable one move as one
    /// (moving only half of such a pair leaves the other half where it was).
    k2: usize,
    /// The coordinate across the leg (x for a vertical leg).
    at: f64,
    /// Extent along the leg.
    lo: f64,
    hi: f64,
    /// Where it may slide to; `(at, at)` when it can't.
    range: (f64, f64),
}

impl Leg {
    fn movable(&self) -> bool {
        self.range.1 - self.range.0 > 0.5
    }
}

fn overlap(a: &Leg, b: &Leg) -> f64 {
    a.hi.min(b.hi) - a.lo.max(b.lo)
}

/// A port on one face of one node: `(node, side, coordinate along the face)`.
#[derive(Debug, Clone, Copy)]
struct Port {
    node: NodeIndex,
    side: Side,
    at: f64,
}

/// What the pass knows about every path besides its points.
#[derive(Clone)]
pub(crate) struct Ends {
    /// Start and end port of each path.
    ports: Vec<[Port; 2]>,
    /// Allowed span of each path's start / end port along its face, absolute.
    spans: Vec<[(f64, f64); 2]>,
    /// Port pitch on each path's start / end face.
    pitch: Vec<[f64; 2]>,
    /// Room each path's start / end keeps from a neighbour that also carries end text
    /// (`rdg_layout::end_text_room`, docs section 117).
    room: Vec<[f64; 2]>,
}

impl Ends {
    /// The interval the port of path `pi` (start when `start`) may take: its face's
    /// range, kept a pitch (or two texts' room) from every other port on the same face.
    fn port_range(&self, pi: usize, start: bool) -> (f64, f64) {
        let which = usize::from(!start);
        let me = self.ports[pi][which];
        let (mut lo, mut hi) = self.spans[pi][which];
        let ends = if self.room[pi][which] > 0.0 { self.ports.iter().flatten().filter(|o| o.node == me.node && o.side == me.side).count() } else { 0 };
        for (pj, ps) in self.ports.iter().enumerate() {
            for (w, other) in ps.iter().enumerate() {
                if (pj == pi && w == which) || other.node != me.node || other.side != me.side {
                    continue;
                }
                let pitch = rdg_layout::end_pitch(self.pitch[pi][which], self.room[pi][which], self.room[pj][w], ends);
                if other.at <= me.at {
                    lo = lo.max(other.at + pitch);
                } else {
                    hi = hi.min(other.at - pitch);
                }
            }
        }
        if lo <= hi { (lo.min(me.at), hi.max(me.at)) } else { (me.at, me.at) }
    }
}

/// Keeps the leg's neighbour pointing the same way with a readable length: a stub
/// its clearance, any other leg the jog minimum (or what it has now, when shorter).
fn neighbour_bound(at: f64, other: f64, is_stub: bool, min_len: f64, stub: f64, lo: &mut f64, hi: &mut f64) {
    let want = if is_stub { stub } else { min_len };
    let m = want.min((at - other).abs()).max(1.0);
    if at > other {
        *lo = lo.max(other + m);
    } else {
        *hi = hi.min(other - m);
    }
}

/// The legs of every path along `vertical`, with their sliding ranges.
fn legs(paths: &[Vec<Pt>], ends: Option<&Ends>, vertical: bool, min_len: f64, stub: f64) -> Vec<Leg> {
    let axis = |p: Pt| if vertical { p.0 } else { p.1 };
    let along = |p: Pt| if vertical { p.1 } else { p.0 };
    let mut out = Vec::new();
    for (pi, pts) in paths.iter().enumerate() {
        let n = pts.len();
        for k in 0..n.saturating_sub(1) {
            let (a, b) = (pts[k], pts[k + 1]);
            let is_vertical = (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() >= 0.5;
            let is_horizontal = (a.1 - b.1).abs() < 0.5 && (a.0 - b.0).abs() >= 0.5;
            if (vertical && !is_vertical) || (!vertical && !is_horizontal) {
                continue;
            }
            let at = axis(a);
            let (lo, hi) = (along(a).min(along(b)), along(a).max(along(b)));
            let (mut lo_r, mut hi_r) = (f64::NEG_INFINITY, f64::INFINITY);
            let mut fixed = n < 3;
            if k == 0 {
                // An end leg slides by its port, along the face it meets — a vertical
                // leg leaves a top or bottom face.
                match ends {
                    Some(e) if matches!(e.ports[pi][0].side, Side::Top | Side::Bottom) == vertical => {
                        let r = e.port_range(pi, true);
                        lo_r = lo_r.max(r.0);
                        hi_r = hi_r.min(r.1);
                    }
                    _ => fixed = true,
                }
            } else {
                // The leg before is a real stub only when it stands off its face: a
                // leg running along the face it ends on is a jog, not a stub.
                let real_stub = k - 1 == 0 && ends.is_none_or(|e| matches!(e.ports[pi][0].side, Side::Left | Side::Right) == vertical);
                neighbour_bound(at, axis(pts[k - 1]), real_stub, min_len, stub, &mut lo_r, &mut hi_r);
            }
            if k + 2 == n {
                match ends {
                    Some(e) if matches!(e.ports[pi][1].side, Side::Top | Side::Bottom) == vertical => {
                        let r = e.port_range(pi, false);
                        lo_r = lo_r.max(r.0);
                        hi_r = hi_r.min(r.1);
                    }
                    _ => fixed = true,
                }
            } else {
                let real_stub = k + 2 == n - 1 && ends.is_none_or(|e| matches!(e.ports[pi][1].side, Side::Left | Side::Right) == vertical);
                neighbour_bound(at, axis(pts[k + 2]), real_stub, min_len, stub, &mut lo_r, &mut hi_r);
            }
            let range = if fixed || lo_r > hi_r { (at, at) } else { (lo_r.min(at), hi_r.max(at)) };
            out.push(Leg { path: pi, k, k2: k, at, lo, hi, range });
        }
    }
    // Two legs of one path on this axis joined by a jog shorter than a readable one are
    // one leg to the pass: the span of both, moved together within both ranges.
    if min_len > 0.0 {
        let mut merged: Vec<Leg> = Vec::with_capacity(out.len());
        let mut i = 0;
        while i < out.len() {
            let a = out[i];
            if let Some(b) = out.get(i + 1).copied() {
                let jog = (a.at - b.at).abs();
                if b.path == a.path && b.k == a.k + 2 && jog < min_len && a.movable() && b.movable() {
                    let at = if a.hi - a.lo >= b.hi - b.lo { a.at } else { b.at };
                    let (lo_r, hi_r) = (a.range.0.max(b.range.0), a.range.1.min(b.range.1));
                    let range = if lo_r > hi_r { (at, at) } else { (lo_r.min(at), hi_r.max(at)) };
                    merged.push(Leg { path: a.path, k: a.k, k2: b.k, at, lo: a.lo.min(b.lo), hi: a.hi.max(b.hi), range });
                    i += 2;
                    continue;
                }
            }
            merged.push(a);
            i += 1;
        }
        out = merged;
    }
    out
}

/// Whether two legs of different paths run side by side (overlap along their length
/// by [`min_parallel`]) without sharing a *port* — two arrows forking from one port,
/// or joining at one, share a leg on purpose. Legs meeting at a bend are not excused:
/// two arrows that cross, turn at one point and run on as one line are the worst
/// kind of close pair.
fn alongside(paths: &[Vec<Pt>], a: &Leg, b: &Leg, min_parallel: f64) -> bool {
    if a.path == b.path || overlap(a, b) < min_parallel {
        return false;
    }
    let (pa, pb) = (&paths[a.path], &paths[b.path]);
    let same = |p: Pt, q: Pt| (p.0 - q.0).abs() < 1.5 && (p.1 - q.1).abs() < 1.5;
    let shared_port = |p: Pt| same(p, pa[0]) || same(p, pa[pa.len() - 1]) || same(p, pb[0]) || same(p, pb[pb.len() - 1]);
    let ends_a = [pa[a.k], pa[a.k + 1]];
    let ends_b = [pb[b.k], pb[b.k + 1]];
    !ends_a.iter().any(|&p| ends_b.iter().any(|&q| same(p, q) && shared_port(p)))
}

/// One pair of legs of different arrows running side by side closer than a lane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ClosePair {
    pub a: usize,
    pub b: usize,
    /// The legs (segment indices) of `a` and `b`.
    pub ka: usize,
    pub kb: usize,
    /// Distance across and overlap along the legs.
    pub dist: f64,
    pub overlap: f64,
    /// The middle of the shared run.
    pub at: Pt,
}

/// Pairs of legs of different arrows running side by side closer than `pitch`, for
/// the metrics.
pub(crate) fn close_pairs(paths: &[Vec<Pt>], pitch: f64, min_parallel: f64) -> Vec<ClosePair> {
    let mut out = Vec::new();
    for vertical in [true, false] {
        let ls = legs(paths, None, vertical, 0.0, 0.0);
        for (i, a) in ls.iter().enumerate() {
            for b in &ls[i + 1..] {
                let d = (a.at - b.at).abs();
                if d < pitch - 1.0 && alongside(paths, a, b, min_parallel) {
                    let across = (a.at + b.at) / 2.0;
                    let along = (a.lo.max(b.lo) + a.hi.min(b.hi)) / 2.0;
                    let at = if vertical { (across, along) } else { (along, across) };
                    let (a, b) = if a.path <= b.path { (a, b) } else { (b, a) };
                    out.push(ClosePair { a: a.path, b: b.path, ka: a.k, kb: b.k, dist: d, overlap: overlap(a, b), at });
                }
            }
        }
    }
    out
}

/// Axis-aligned box.
#[derive(Debug, Clone, Copy)]
struct Box2 {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Box2 {
    /// Whether the leg at `at` spanning `lo..hi` (vertical or not) passes through.
    fn crossed_by(&self, vertical: bool, at: f64, lo: f64, hi: f64) -> bool {
        if vertical {
            at > self.x0 && at < self.x1 && hi > self.y0 && lo < self.y1
        } else {
            at > self.y0 && at < self.y1 && hi > self.x0 && lo < self.x1
        }
    }
}

/// Whether the neighbour leg that joins the sliding leg at `corner` — running across
/// the slide axis from `from` to the leg's new place `at` — would pass through `b`.
fn neighbour_crosses(b: &Box2, vertical: bool, corner: Pt, from: f64, at: f64) -> bool {
    let (lo, hi) = (from.min(at), from.max(at));
    b.crossed_by(!vertical, if vertical { corner.1 } else { corner.0 }, lo, hi)
}

/// Right-angle crossings between two paths.
pub(crate) fn crossings(a: &[Pt], b: &[Pt]) -> usize {
    crate::polish::crossing_points(a, b).len()
}

/// Port pitch on a face: a lane, or on a small mark (a tile, a logo) what the mark
/// allows — the rule the channel router assigns ports by. (A pitch from the count of
/// ports on the face, a full lane when it fits, was measured worse.)
pub(crate) fn face_pitch(outline: &crate::style::Outline, lane: f64) -> f64 {
    match outline {
        crate::style::Outline::Captioned { mark, .. } => lane.min(crate::style::mark_pitch(*mark)).max(8.0),
        _ => lane,
    }
}

/// Every plan with a path: the paths, their edges, and their ends (ports, spans and
/// pitches). Plans without a path (self-loops, missing ends) are left out.
pub(crate) fn collect_paths(compiled: &CompiledGraph, layout: &LayoutResult, plans: &HashMap<EdgeIndex, EdgeRoutingPlan>, tokens: &DesignTokens) -> (Vec<Vec<Pt>>, Vec<EdgeIndex>, Ends) {
    let lane = tokens.channel_pitch().max(10.0);
    let mut ids: Vec<EdgeIndex> = plans.keys().copied().collect();
    ids.sort_by_key(|e| e.index());
    let mut paths: Vec<Vec<Pt>> = Vec::new();
    let mut path_edge: Vec<EdgeIndex> = Vec::new();
    let mut ends = Ends { ports: Vec::new(), spans: Vec::new(), pitch: Vec::new(), room: Vec::new() };
    for e in ids {
        let plan = &plans[&e];
        let (Some(p), Some((s, d, snl, dnl))) = (edge_full_path(compiled, layout, e, plan), resolve_edge_layout(compiled, layout, e)) else {
            continue;
        };
        let along = |side: Side, q: Pt| if matches!(side, Side::Top | Side::Bottom) { q.0 } else { q.1 };
        let span = |n: NodeIndex, nl: &rdg_layout::NodeLayout, side: Side| {
            let outline = crate::style::outline_of(&compiled.graph[n], tokens);
            let (lo, hi) = crate::ortho::port_range(&outline, side, nl);
            let (lo, hi) = if lo > hi { ((lo + hi) / 2.0, (lo + hi) / 2.0) } else { (lo, hi) };
            let (start, len) = if matches!(side, Side::Top | Side::Bottom) { (nl.x, nl.width) } else { (nl.y, nl.height) };
            ((start + lo * len, start + hi * len), face_pitch(&outline, lane))
        };
        let (ss, sp) = span(s, snl, plan.src_side);
        let (ds, dp) = span(d, dnl, plan.dst_side);
        ends.ports.push([
            Port { node: s, side: plan.src_side, at: along(plan.src_side, p[0]) },
            Port { node: d, side: plan.dst_side, at: along(plan.dst_side, p[p.len() - 1]) },
        ]);
        ends.spans.push([ss, ds]);
        ends.pitch.push([sp, dp]);
        let room = |n: NodeIndex, side: Side| rdg_layout::end_text_room(compiled, e, n, matches!(side, Side::Top | Side::Bottom), tokens);
        ends.room.push([room(s, plan.src_side), room(d, plan.dst_side)]);
        paths.push(p);
        path_edge.push(e);
    }
    (paths, path_edge, ends)
}

/// [`close_pairs`] over the plans, less the pairs that are so by design: two end legs
/// off one face of one node, standing the pitch apart that face allows, and two lines
/// of one bus. Each pair
/// names its edges.
pub(crate) fn close_pairs_of(compiled: &CompiledGraph, layout: &LayoutResult, plans: &HashMap<EdgeIndex, EdgeRoutingPlan>, tokens: &DesignTokens) -> Vec<(EdgeIndex, EdgeIndex, ClosePair)> {
    let (paths, path_edge, ends) = collect_paths(compiled, layout, plans, tokens);
    let buses = crate::trunk::bus_points(compiled, layout, plans);
    unmeant_pairs(&paths, &path_edge, &ends, &buses, tokens.channel_pitch().max(10.0), min_parallel(tokens)).into_iter().map(|c| (path_edge[c.a], path_edge[c.b], c)).collect()
}

/// The [`close_pairs`] under `pitch` that no design explains (see [`close_pairs_of`]).
fn unmeant_pairs(paths: &[Vec<Pt>], path_edge: &[EdgeIndex], ends: &Ends, buses: &HashMap<EdgeIndex, Pt>, pitch: f64, mp: f64) -> Vec<ClosePair> {
    close_pairs(paths, pitch, mp)
        .into_iter()
        // Lines of one bus share their line by design.
        .filter(|c| !crate::trunk::one_bus(buses, path_edge[c.a], path_edge[c.b]))
        .filter(|c| {
            let end = |pi: usize, k: usize| -> Option<(Port, f64)> {
                let n = paths[pi].len();
                if k == 0 {
                    Some((ends.ports[pi][0], ends.pitch[pi][0]))
                } else if k + 2 == n {
                    Some((ends.ports[pi][1], ends.pitch[pi][1]))
                } else {
                    None
                }
            };
            match (end(c.a, c.ka), end(c.b, c.kb)) {
                (Some((pa, pitch_a)), Some((pb, _))) if pa.node == pb.node && pa.side == pb.side => c.dist < pitch_a - 1.0,
                _ => true,
            }
        })
        .collect()
}

/// Spreads the plans' parallel legs apart (see the module doc). Plans without a path
/// (self-loops, missing ends) are left alone.
pub fn spread_parallels(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    plans: &mut HashMap<EdgeIndex, EdgeRoutingPlan>,
    tokens: &DesignTokens,
) {
    let mp = min_parallel(tokens);
    // A px over the lane: positions are rounded to whole px, and a pair rounded to a
    // hair under the lane would still count as close.
    let pitch = tokens.channel_pitch().max(10.0) + 1.0;
    let min_len = tokens.polish_min_jog();
    let stub = tokens.stub_clearance();
    let lane_margin = pitch;
    let border_lane = pitch * 1.25;

    let (mut paths, path_edge, mut ends) = collect_paths(compiled, layout, plans, tokens);
    if paths.len() < 2 {
        return;
    }

    let mut node_ids: Vec<_> = layout.positions.keys().copied().collect();
    node_ids.sort();
    let (boxes, borders) = obstacles(compiled, layout, tokens, lane_margin);
    let debug = switches::debug(Topic::Spread);
    let mut moved_any = false;
    let mut paths_out: Option<Vec<Vec<Pt>>> = None;

    for round in 0..4 {
        let vertical = round % 2 == 0;
        let mut ls = legs(&paths, Some(&ends), vertical, min_len, stub);
        // A leg's range stops at the nearest box or border band on either side: the
        // relaxation then shares a deficit only between moves that can be made,
        // instead of pushing one leg into a wall and leaving the pair as it was.
        for l in &mut ls {
            if !l.movable() {
                continue;
            }
            let (mut lo, mut hi) = l.range;
            for b in &boxes {
                let (s0, s1, c0, c1) = if vertical { (b.y0, b.y1, b.x0, b.x1) } else { (b.x0, b.x1, b.y0, b.y1) };
                if s1 <= l.lo || s0 >= l.hi || (l.at > c0 && l.at < c1) {
                    continue;
                }
                if c1 <= l.at {
                    lo = lo.max(c1);
                } else {
                    hi = hi.min(c0);
                }
            }
            l.range = (lo.min(l.at), hi.max(l.at));
        }
        // Border bands a leg must not land in: the packing hops over them.
        let bands_for = |l: &Leg| -> Vec<(f64, f64)> {
            borders
                .iter()
                .filter(|b| b.0 == vertical && l.hi.min(b.3) - l.lo.max(b.2) > mp && (b.1 - l.at).abs() >= border_lane)
                .map(|b| (b.1 - border_lane, b.1 + border_lane))
                .collect()
        };
        let hop = |l: &Leg, v: f64, up: bool| -> f64 {
            let mut v = v;
            for _ in 0..4 {
                match bands_for(l).into_iter().find(|&(a, b)| v > a && v < b) {
                    Some((a, b)) => v = if up { b } else { a },
                    None => break,
                }
            }
            v
        };
        let mut target: Vec<f64> = ls.iter().map(|l| l.at).collect();
        // Two legs running together for a long stretch read as a ribbon at one lane;
        // they get half a lane more.
        // Side by side this far, two legs want more than a lane between them.
        let long_run = tokens.px(20.0);
        let need = |a: &Leg, b: &Leg| if overlap(a, b) > long_run { pitch * 1.5 } else { pitch };
        // Clusters of legs that run alongside one another, chained; each is packed
        // left to right (or top to bottom) within every leg's own range: forward,
        // each leg a lane past the one before; backward, pulling legs that overshot
        // their range back and the ones before them with it. A fixed leg anchors.
        let mut parent: Vec<usize> = (0..ls.len()).collect();
        fn find(p: &mut [usize], i: usize) -> usize {
            let mut r = i;
            while p[r] != r {
                r = p[r];
            }
            let mut j = i;
            while p[j] != r {
                let n = p[j];
                p[j] = r;
                j = n;
            }
            r
        }
        let mut any_close = false;
        for i in 0..ls.len() {
            for j in i + 1..ls.len() {
                if alongside(&paths, &ls[i], &ls[j], mp) && (ls[i].at - ls[j].at).abs() < need(&ls[i], &ls[j]) + pitch {
                    if (ls[i].at - ls[j].at).abs() < need(&ls[i], &ls[j]) - 0.5 {
                        any_close = true;
                    }
                    let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                    if a != b {
                        parent[a] = b;
                    }
                }
            }
        }
        if debug {
            for i in 0..ls.len() {
                for j in i + 1..ls.len() {
                    if alongside(&paths, &ls[i], &ls[j], mp) && (ls[i].at - ls[j].at).abs() < need(&ls[i], &ls[j]) - 0.5 {
                        eprintln!("pair: path {} leg {} at {:.0} range {:.0}..{:.0} | path {} leg {} at {:.0} range {:.0}..{:.0}", ls[i].path, ls[i].k, ls[i].at, ls[i].range.0, ls[i].range.1, ls[j].path, ls[j].k, ls[j].at, ls[j].range.0, ls[j].range.1);
                    }
                }
            }
        }
        // A leg running along a group border within the border lane (and not on it)
        // moves off to the band's edge on its own side: a line that close to a border
        // reads as part of the box.
        let mut any_hug = false;
        let mut hug_target: Vec<Option<f64>> = vec![None; ls.len()];
        for (i, l) in ls.iter().enumerate() {
            if !l.movable() {
                continue;
            }
            for b in &borders {
                let d = l.at - b.1;
                if b.0 == vertical && l.hi.min(b.3) - l.lo.max(b.2) > mp && d.abs() < border_lane && d.abs() > 0.5 {
                    let want = (b.1 + d.signum() * border_lane).clamp(l.range.0, l.range.1);
                    if (want - l.at).abs() > 0.5 {
                        hug_target[i] = Some(want);
                        any_hug = true;
                    }
                }
            }
        }
        if !any_close && !any_hug {
            continue;
        }
        let mut clusters: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in 0..ls.len() {
            let r = find(&mut parent, i);
            clusters.entry(r).or_default().push(i);
        }
        let mut roots: Vec<usize> = clusters.keys().copied().collect();
        roots.sort_unstable();
        for r in roots {
            let mut members = clusters[&r].clone();
            if members.len() < 2 {
                continue;
            }
            let gap_to = |i: usize, j: usize| if alongside(&paths, &ls[i], &ls[j], mp) { need(&ls[i], &ls[j]) } else { 0.0 };
            let pack = |members: &[usize]| -> Vec<f64> {
                let mut x: Vec<f64> = members.iter().map(|&i| ls[i].at).collect();
                for k in 0..members.len() {
                    let i = members[k];
                    let mut v = ls[i].range.0.max(ls[i].at.min(ls[i].range.1));
                    if k > 0 {
                        // Past every earlier leg it runs alongside, not just the previous.
                        for q in 0..k {
                            v = v.max(x[q] + gap_to(members[q], i));
                        }
                    }
                    x[k] = hop(&ls[i], v, true).clamp(ls[i].range.0, ls[i].range.1);
                }
                for k in (0..members.len()).rev() {
                    let i = members[k];
                    if k + 1 < members.len() {
                        for q in k + 1..members.len() {
                            let limit = x[q] - gap_to(i, members[q]);
                            x[k] = x[k].min(limit);
                        }
                    }
                    x[k] = hop(&ls[i], x[k], false).clamp(ls[i].range.0, ls[i].range.1);
                }
                x
            };
            // Packed in the order they stand today. (Packing them in the order of their
            // ranges' middles, so two pinned stubs could pass each other, was measured
            // worse, with or without judging a pending move by its target: the pair's
            // moves are applied one by one and the second is refused.)
            members.sort_by(|&a, &b| ls[a].at.total_cmp(&ls[b].at).then(a.cmp(&b)));
            let x = pack(&members);
            for (k, &i) in members.iter().enumerate() {
                target[i] = x[k];
            }
        }
        for (i, t) in hug_target.into_iter().enumerate() {
            if let Some(want) = t {
                if (target[i] - ls[i].at).abs() <= 0.5 {
                    target[i] = want;
                }
            }
        }
        // Apply each move that stays clear of nodes and borders and adds no crossing.
        // Moves are checked against where the other legs are *now* (an earlier move
        // may have been refused), so a leg never lands on one that stayed behind.
        let mut cur: Vec<f64> = ls.iter().map(|l| l.at).collect();
        let mut order: Vec<usize> = (0..ls.len()).filter(|&i| ls[i].movable() && (target[i] - ls[i].at).abs() > 0.5).collect();
        order.sort_by(|&i, &j| ls[i].path.cmp(&ls[j].path).then(ls[i].k.cmp(&ls[j].k)));
        // (A second try at the refused moves once the others have moved changed nothing.)
        for i in order {
            let l = ls[i];
            let want = target[i].round();
            let too_close = |at: f64| {
                ls.iter().enumerate().any(|(j, m)| {
                    j != i && alongside(&paths, &l, m, mp) && {
                        let before = (l.at - cur[j]).abs();
                        let after = (at - cur[j]).abs();
                        after < (pitch - 1.0).min(before) - 0.5
                    }
                })
            };
            let pts = paths[l.path].clone();
            let n = pts.len();
            let axis_of = |p: Pt| if vertical { p.0 } else { p.1 };
            let before_n = (l.k > 0).then(|| axis_of(pts[l.k - 1]));
            let after_n = (l.k2 + 2 < n).then(|| axis_of(pts[l.k2 + 2]));
            // Boxes and borders the leg (and its grown neighbours) already touch don't
            // count; new ones do.
            let touches = |at: f64| -> (Vec<usize>, Vec<usize>) {
                let box_hits: Vec<usize> = boxes
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| {
                        b.crossed_by(vertical, at, l.lo, l.hi)
                            || before_n.is_some_and(|p0| neighbour_crosses(b, vertical, pts[l.k], p0, at))
                            || after_n.is_some_and(|p3| neighbour_crosses(b, vertical, pts[l.k2 + 1], p3, at))
                    })
                    .map(|(i, _)| i)
                    .collect();
                let border_hits: Vec<usize> = borders
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| b.0 == vertical && (b.1 - at).abs() < border_lane && l.hi.min(b.3) - l.lo.max(b.2) > mp)
                    .map(|(i, _)| i)
                    .collect();
                (box_hits, border_hits)
            };
            let (boxes_now, borders_now) = touches(l.at);
            // A border the leg is already within a lane of may not come nearer than half
            // a lane, nor nearer than it is when it is closer than that already: the walk
            // back from a blocked target would otherwise stop on the line itself.
            let ok = |at: f64| -> bool {
                let (b, r) = touches(at);
                b.iter().all(|x| boxes_now.contains(x))
                    && r.iter().all(|x| {
                        let (now, then) = ((borders[*x].1 - l.at).abs(), (borders[*x].1 - at).abs());
                        borders_now.contains(x) && (then >= border_lane / 2.0 || then >= now - 0.5)
                    })
                    && !too_close(at)
            };
            // Nearest clear spot to the target, searched a px at a time back toward the
            // leg's present place; nothing clear means it stays.
            let dir = if want > l.at { -1.0 } else { 1.0 };
            let mut at = want.clamp(l.range.0, l.range.1);
            let mut found = None;
            while (at - l.at) * dir < 0.0 {
                if ok(at) {
                    found = Some(at);
                    break;
                }
                at += dir;
            }
            if debug && found != Some(want.clamp(l.range.0, l.range.1)) {
                let probe = want.clamp(l.range.0, l.range.1);
                let (b, r) = touches(probe);
                let new_b: Vec<String> = b.iter().filter(|x| !boxes_now.contains(x)).map(|&i| format!("box{i}=({:.0},{:.0})-({:.0},{:.0})", boxes[i].x0, boxes[i].y0, boxes[i].x1, boxes[i].y1)).collect();
                let new_r: Vec<String> = r.iter().filter(|x| !borders_now.contains(x)).map(|&i| format!("border{i}@{:.0}", borders[i].1)).collect();
                let near: Vec<String> = ls
                    .iter()
                    .enumerate()
                    .filter(|(j, m)| *j != i && alongside(&paths, &l, m, mp) && (probe - cur[*j]).abs() < (pitch - 1.0).min((l.at - cur[*j]).abs()) - 0.5)
                    .map(|(j, m)| format!("leg(path {} k {} at {:.0})", m.path, m.k, cur[j]))
                    .collect();
                let (s, d) = compiled.graph.edge_endpoints(path_edge[l.path]).map_or(("?", "?"), |(a, b)| (compiled.graph[a].id.as_str(), compiled.graph[b].id.as_str()));
                eprintln!("spread: {s} -> {d} (path {}) leg {} at {:.0} blocked at {probe:.0}: {} {} too-close:{}", l.path, l.k, l.at, new_b.join(" "), new_r.join(" "), near.join(","));
            }
            let Some(at) = found else { continue };
            let mut new_pts = pts.clone();
            for p in &mut new_pts[l.k..=l.k2 + 1] {
                if vertical {
                    p.0 = at;
                } else {
                    p.1 = at;
                }
            }
            // A leg lying on another arrow's leg (drawn as one line) counts as a crossing
            // it already has, so lifting it off may cost one.
            let laid_on = |at: f64| -> usize {
                ls.iter().enumerate().filter(|(j, m)| *j != i && alongside(&paths, &l, m, mp) && (at - cur[*j]).abs() < 1.5).count()
            };
            let before: usize = paths.iter().enumerate().filter(|(j, _)| *j != l.path).map(|(_, q)| crossings(&pts, q)).sum::<usize>() + laid_on(l.at);
            let after: usize = paths.iter().enumerate().filter(|(j, _)| *j != l.path).map(|(_, q)| crossings(&new_pts, q)).sum::<usize>() + laid_on(at);
            if after > before {
                if debug {
                    let (s, d) = compiled.graph.edge_endpoints(path_edge[l.path]).map_or(("?", "?"), |(a, b)| (compiled.graph[a].id.as_str(), compiled.graph[b].id.as_str()));
                    eprintln!("spread: {s} -> {d} (path {}) leg {} {:.0} -> {at:.0} refused: crossings {before} -> {after}", l.path, l.k, l.at);
                }
                continue;
            }
            if debug {
                let (s, d) = compiled.graph.edge_endpoints(path_edge[l.path]).map_or(("?", "?"), |(a, b)| (compiled.graph[a].id.as_str(), compiled.graph[b].id.as_str()));
                eprintln!("spread: {s} -> {d} leg {} ({}) {:.0} -> {at:.0} (want {want:.0}, range {:.0}..{:.0}, span {:.0}..{:.0})", l.k, if vertical { "x" } else { "y" }, l.at, l.range.0, l.range.1, l.lo, l.hi);
            }
            if l.k == 0 {
                ends.ports[l.path][0].at = at;
            }
            if l.k2 + 2 == n {
                ends.ports[l.path][1].at = at;
            }
            cur[i] = at;
            paths[l.path] = new_pts;
            moved_any = true;
        }
    }
    // A route that zigzags (four bends or more) is replaced by a two-bend one when a
    // clear line exists: the search settles for a zigzag when the straight way was
    // a lane too close to something at the time, and spreading has since moved it.
    if resimplify(&paths, &ends, &boxes, &borders, pitch, stub, border_lane, mp, debug, &mut paths_out) {
        moved_any = true;
    }
    let paths = paths_out.take().unwrap_or(paths);
    let mut paths = paths;

    // Bends on shared lines: every sliding leg snaps to the lane grid of the channel
    // it runs in (the midline between the node rows or columns either side, a pitch
    // apart), when the spot is clear and keeps a lane from every other leg. Routes
    // that turn in one channel then turn on the same few lines instead of each at
    // its own height.
    let node_rects: Vec<Box2> = node_ids
        .iter()
        .map(|n| {
            let nl = &layout.positions[n];
            Box2 { x0: nl.x, y0: nl.y, x1: nl.x + nl.width, y1: nl.y + nl.height }
        })
        .collect();
    for vertical in [false, true] {
        let ls = legs(&paths, Some(&ends), vertical, min_len, stub);
        let mut cur: Vec<f64> = ls.iter().map(|l| l.at).collect();
        // Interior legs only: an end leg's place is its port's business.
        let order: Vec<usize> = (0..ls.len())
            .filter(|&i| ls[i].movable() && ls[i].k >= 1 && ls[i].k + 2 < paths[ls[i].path].len() && ls[i].hi - ls[i].lo >= mp)
            .collect();
        for i in order {
            let l = ls[i];
            // The channel: nearest node edge on each side across the leg, over its span.
            let (mut below, mut above) = (f64::INFINITY, f64::NEG_INFINITY);
            for b in &node_rects {
                let (s0, s1, c0, c1) = if vertical { (b.y0, b.y1, b.x0, b.x1) } else { (b.x0, b.x1, b.y0, b.y1) };
                if s1 <= l.lo || s0 >= l.hi {
                    continue;
                }
                if c1 <= l.at + 0.5 {
                    above = above.max(c1);
                } else if c0 >= l.at - 0.5 {
                    below = below.min(c0);
                }
            }
            if !above.is_finite() || !below.is_finite() || below - above < 2.0 * pitch {
                continue;
            }
            let mid = ((above + below) / 2.0).round();
            let want = (mid + ((l.at - mid) / pitch).round() * pitch).clamp(l.range.0, l.range.1).round();
            if (want - l.at).abs() < 0.5 || (want - l.at).abs() > pitch {
                continue;
            }
            let Some(new_pts) = clear_move(&paths, &ls, &cur, i, vertical, want, &boxes, &borders, border_lane, pitch, mp) else { continue };
            if debug {
                eprintln!("align: path {} leg {} ({}) {:.0} -> {want:.0}", l.path, l.k, if vertical { "x" } else { "y" }, l.at);
            }
            cur[i] = want;
            paths[l.path] = new_pts;
            moved_any = true;
        }
    }
    if moved_any {
        write_back(compiled, layout, plans, &paths, &path_edge, &ends);
    }
}

/// A group border line: `(vertical line?, at, lo, hi)`.
type Border = (bool, f64, f64, f64);

/// Node boxes a lane margin out, group title zones, and a band either side of every
/// group border line (`(vertical line?, at, lo, hi)`): what a sliding leg keeps off.
fn obstacles(compiled: &CompiledGraph, layout: &LayoutResult, tokens: &DesignTokens, lane_margin: f64) -> (Vec<Box2>, Vec<Border>) {
    let mut node_ids: Vec<_> = layout.positions.keys().copied().collect();
    node_ids.sort();
    let mut boxes: Vec<Box2> = node_ids
        .iter()
        .map(|n| {
            let nl = &layout.positions[n];
            Box2 { x0: nl.x - lane_margin, y0: nl.y - lane_margin, x1: nl.x + nl.width + lane_margin, y1: nl.y + nl.height + lane_margin }
        })
        .collect();
    // And the boxes themselves: a leg already within a margin may not move on into the box.
    let bare: Vec<Box2> = boxes.iter().map(|b| Box2 { x0: b.x0 + lane_margin, y0: b.y0 + lane_margin, x1: b.x1 - lane_margin, y1: b.y1 - lane_margin }).collect();
    boxes.extend(bare);
    boxes.extend(
        crate::routing::compute_group_title_zones(compiled, layout, tokens)
            .iter()
            .map(|t| Box2 { x0: t.min_x - 2.0, y0: t.min_y - 2.0, x1: t.max_x + 2.0, y1: t.max_y + 2.0 }),
    );
    let mut borders: Vec<Border> = Vec::new();
    for (x, y, w, h) in rdg_layout::groups::group_rects(compiled, layout, tokens).into_iter().flatten() {
        borders.push((true, x, y, y + h));
        borders.push((true, x + w, y, y + h));
        borders.push((false, y, x, x + w));
        borders.push((false, y + h, x, x + w));
    }
    (boxes, borders)
}

/// The moved paths written back to their plans: ports as face fractions, waypoints
/// simplified.
fn write_back(compiled: &CompiledGraph, layout: &LayoutResult, plans: &mut HashMap<EdgeIndex, EdgeRoutingPlan>, paths: &[Vec<Pt>], path_edge: &[EdgeIndex], ends: &Ends) {
    for (pi, (p, e)) in paths.iter().zip(path_edge).enumerate() {
        let plan = plans.get_mut(e).expect("path came from a plan");
        let Some((_, _, snl, dnl)) = resolve_edge_layout(compiled, layout, *e) else { continue };
        let frac = |nl: &rdg_layout::NodeLayout, side: Side, q: Pt| match side {
            Side::Top | Side::Bottom => (q.0 - nl.x) / nl.width,
            Side::Left | Side::Right => (q.1 - nl.y) / nl.height,
        };
        plan.exit_port = frac(snl, ends.ports[pi][0].side, p[0]);
        plan.entry_port = frac(dnl, ends.ports[pi][1].side, p[p.len() - 1]);
        let simplified = simplify(p);
        plan.waypoints = simplified[1..simplified.len() - 1].to_vec();
    }
}

/// An arrow end on a square mark within a port pitch of the mark's corner moves a
/// pitch in from the corner when the face has the room and the move is clear
/// ([`clear_move`]): the search spreads ports to the mark's edges, and an arrowhead
/// at the corner reads as missing the face. An end on a state pill's curve moves onto
/// the face's straight part the same way, as far as the room allows (docs section 76).
/// Runs once on the finished drawing, after every layout and router choice, so it
/// moves ports and decides nothing (docs section 57). With `near`, an end whose whole
/// move is not clear goes as far as it can: on the chosen drawing alone, since a judged
/// candidate would score differently (docs section 414).
pub fn slide_corner_ends(compiled: &CompiledGraph, layout: &LayoutResult, plans: &mut HashMap<EdgeIndex, EdgeRoutingPlan>, tokens: &DesignTokens, near: bool) {
    if switches::no_spread() {
        return;
    }
    let mp = min_parallel(tokens);
    let pitch = tokens.channel_pitch().max(10.0) + 1.0;
    let min_len = tokens.polish_min_jog();
    let stub = tokens.stub_clearance();
    let border_lane = pitch * 1.25;
    let (mut paths, path_edge, mut ends) = collect_paths(compiled, layout, plans, tokens);
    if paths.is_empty() {
        return;
    }
    let (boxes, borders) = obstacles(compiled, layout, tokens, pitch);
    let tees: Vec<(EdgeIndex, Pt)> = plans.iter().flat_map(|(e, p)| [p.start, p.junction].into_iter().flatten().map(move |t| (*e, t))).collect();
    let debug = switches::debug(Topic::Spread);
    let mut moved_any = false;
    for vertical in [false, true] {
        let ls = legs(&paths, Some(&ends), vertical, min_len, stub);
        let mut cur: Vec<f64> = ls.iter().map(|l| l.at).collect();
        for i in 0..ls.len() {
            let l = ls[i];
            let pts = &paths[l.path];
            let n = pts.len();
            let which = if l.k == 0 { 0 } else if l.k2 + 2 == n { 1 } else { continue };
            // A bus member's end on a junction holds no port.
            let edge = path_edge[l.path];
            let plan = &plans[&edge];
            if !l.movable() || (which == 0 && plan.start.is_some()) || (which == 1 && plan.junction.is_some()) {
                continue;
            }
            if holds_tee(&tees, edge, pts, &l) {
                continue;
            }
            let port = ends.ports[l.path][which];
            let nl = &layout.positions[&port.node];
            let (lo, hi, in_from_corner) = match crate::style::outline_of(&compiled.graph[port.node], tokens) {
                crate::style::Outline::Captioned { mark, shape: crate::style::MarkShape::Square } => {
                    let (lo, hi) = match port.side {
                        Side::Top => {
                            let cx = nl.x + nl.width / 2.0;
                            (cx - mark / 2.0, cx + mark / 2.0)
                        }
                        Side::Left | Side::Right => (nl.y, nl.y + mark),
                        Side::Bottom => continue,
                    };
                    (lo, hi, ends.pitch[l.path][which])
                }
                // A pill's end on its curve slides onto the face's straight part.
                crate::style::Outline::Pill => {
                    let (start, len) = if matches!(port.side, Side::Top | Side::Bottom) { (nl.x, nl.width) } else { (nl.y, nl.height) };
                    (start, start + len, crate::style::pill_radius(nl).min(len / 2.0))
                }
                _ => continue,
            };
            let want = l.at.clamp(lo + in_from_corner, hi - in_from_corner).clamp(l.range.0, l.range.1).round();
            if (want - l.at).abs() < 0.5 {
                continue;
            }
            // Never toward a group border the leg runs within a lane of: a port off the
            // corner is not worth a line that reads as part of a box.
            let toward_border = borders.iter().any(|b| {
                b.0 == vertical && l.hi.min(b.3) - l.lo.max(b.2) > mp && (b.1 - want).abs() < border_lane && (b.1 - want).abs() < (b.1 - l.at).abs() - 0.5
            });
            if toward_border {
                continue;
            }
            let tries = if near { ((want - l.at).abs() as i32).max(1) } else { 1 };
            let moved = (0..tries).map(|k| want - f64::from(k) * (want - l.at).signum()).find_map(|at| Some((at, clear_move(&paths, &ls, &cur, i, vertical, at, &boxes, &borders, border_lane, pitch, mp)?)));
            let Some((want, new_pts)) = moved else { continue };
            if debug {
                eprintln!("corner: path {} leg {} ({}) {:.0} -> {want:.0}", l.path, l.k, if vertical { "x" } else { "y" }, l.at);
            }
            ends.ports[l.path][which].at = want;
            cur[i] = want;
            paths[l.path] = new_pts;
            moved_any = true;
        }
    }
    if moved_any {
        write_back(compiled, layout, plans, &paths, &path_edge, &ends);
    }
}

/// Whether another bus member's junction (`tees`) stands on the legs a move of leg `l` of
/// `edge` reshapes: it would lose its line.
fn holds_tee(tees: &[(EdgeIndex, Pt)], edge: EdgeIndex, pts: &[Pt], l: &Leg) -> bool {
    tees.iter().filter(|(e, _)| *e != edge).any(|(_, t)| {
        (l.k.saturating_sub(1)..=(l.k2 + 1).min(pts.len() - 2)).any(|k| {
            let (a, b) = (pts[k], pts[k + 1]);
            let on_x = (a.0 - b.0).abs() < 0.5 && (t.0 - a.0).abs() < 0.5 && t.1 >= a.1.min(b.1) - 0.5 && t.1 <= a.1.max(b.1) + 0.5;
            let on_y = (a.1 - b.1).abs() < 0.5 && (t.1 - a.1).abs() < 0.5 && t.0 >= a.0.min(b.0) - 0.5 && t.0 <= a.0.max(b.0) + 0.5;
            on_x || on_y
        })
    })
}

/// Two legs of different arrows closer than a tile's port pitch read as one smudged line.
/// The passes before keep the number of close pairs from rising, not how close each is, so
/// the few such pairs are parted here (docs section 443), first to a lane, else to that
/// pitch: one leg drops a short jog of its own or slides alone, by as little as it can; or
/// the two trade the lines they turn on, so that they pass and no longer run side by side;
/// or both slide apart. A move is made only when each step is clear ([`clear_move`]) and the
/// review counts no more of any defect, so a pair with no room stays as it is. Runs on
/// the chosen drawing alone, after every bet is settled, so it decides nothing.
pub fn part_twins(compiled: &CompiledGraph, layout: &LayoutResult, plans: &mut HashMap<EdgeIndex, EdgeRoutingPlan>, tokens: &DesignTokens) {
    if switches::no_spread() {
        return;
    }
    let mp = min_parallel(tokens);
    let lane = tokens.channel_pitch().max(10.0);
    let pitch = crate::style::mark_pitch(tokens.tile_mark()).floor();
    let min_len = tokens.polish_min_jog();
    let (mut paths, path_edge, mut ends) = collect_paths(compiled, layout, plans, tokens);
    let buses = crate::trunk::bus_points(compiled, layout, plans);
    let under = |gap: f64, paths: &[Vec<Pt>], ends: &Ends| unmeant_pairs(paths, &path_edge, ends, &buses, gap, mp);
    let twins = under(pitch, &paths, &ends);
    if twins.is_empty() {
        return;
    }
    let (wide, borders) = obstacles(compiled, layout, tokens, lane + 1.0);
    // Where that leaves no room, a leg may pass a node as near as a short run may (R3).
    let (tight, _) = obstacles(compiled, layout, tokens, tokens.px(1.5));
    let tees: Vec<(EdgeIndex, Pt)> = plans.iter().flat_map(|(e, p)| [p.start, p.junction].into_iter().flatten().map(move |t| (*e, t))).collect();
    // A bus member's end on a junction holds no port.
    let on_junction: Vec<[bool; 2]> = path_edge.iter().map(|e| [plans[e].start.is_some(), plans[e].junction.is_some()]).collect();
    let across = |p: Pt, vertical: bool| if vertical { p.0 } else { p.1 };
    type Drawing = (Vec<Vec<Pt>>, Ends);
    // Leg `k` of path `pi` moved to `at`, `gap` from every leg it runs along but those of
    // path `but`, on its way out of there.
    let slide = |(paths, ends): &Drawing, vertical: bool, (pi, k): (usize, usize), at: f64, (gap, boxes): (f64, &[Box2]), but: Option<usize>| -> Option<Drawing> {
        let ls = legs(paths, Some(ends), vertical, min_len, tokens.stub_clearance());
        let i = ls.iter().position(|l| l.path == pi && l.k <= k && k <= l.k2)?;
        let l = ls[i];
        let pts = &paths[pi];
        let n = pts.len();
        // Two halves joined by a short jog may also run on as one line, wherever a single
        // leg in the place of either could.
        let ranges: Vec<(f64, f64)> = if l.k2 > l.k {
            [l.k, l.k2]
                .into_iter()
                .filter_map(|h| {
                    let mut one = paths.clone();
                    let place = across(pts[h], vertical);
                    for p in &mut one[pi][l.k..=l.k2 + 1] {
                        *if vertical { &mut p.0 } else { &mut p.1 } = place;
                    }
                    one[pi].drain(l.k + 1..=l.k2);
                    let mut e = ends.clone();
                    if l.k == 0 {
                        e.ports[pi][0].at = place;
                    }
                    if l.k2 + 2 == n {
                        e.ports[pi][1].at = place;
                    }
                    legs(&one, Some(&e), vertical, min_len, tokens.stub_clearance()).iter().find(|m| m.path == pi && m.k == l.k).map(|m| m.range)
                })
                .collect()
        } else {
            vec![l.range]
        };
        if !ranges.iter().any(|r| at >= r.0 - 1e-6 && at <= r.1 + 1e-6) {
            return None;
        }
        let held: Vec<usize> = [(l.k == 0, 0), (l.k2 + 2 == n, 1)].into_iter().filter_map(|(at_end, w)| at_end.then_some(w)).collect();
        if held.iter().any(|&w| on_junction[pi][w]) || holds_tee(&tees, path_edge[pi], pts, &l) {
            return None;
        }
        // An end leg off the same face keeps that face's pitch (`port_range`), not a lane.
        let face = |j: usize, w: usize| (ends.ports[j][w].node, ends.ports[j][w].side);
        let one_face = |m: &Leg| held.iter().any(|&w| (m.k == 0 && face(m.path, 0) == face(pi, w)) || (m.k2 + 2 == paths[m.path].len() && face(m.path, 1) == face(pi, w)));
        let cur: Vec<f64> = ls.iter().map(|m| if Some(m.path) == but || one_face(m) { f64::INFINITY } else { m.at }).collect();
        // A hair under the gap plus the px [`clear_move`] forgives.
        let moved = clear_move(paths, &ls, &cur, i, vertical, at, boxes, &borders, (lane + 1.0) * 1.25, gap + 0.9, mp)?;
        let (mut paths, mut ends) = (paths.clone(), ends.clone());
        paths[pi] = moved;
        for w in held {
            ends.ports[pi][w].at = at;
        }
        Some((paths, ends))
    };
    let counts = |plans: &HashMap<EdgeIndex, EdgeRoutingPlan>| {
        let m = crate::review::spacing_metrics(compiled, layout, plans, tokens);
        // A label off its own line counts too, twice when it stands off on a leader.
        let ann = crate::annotate::place_edge_annotations(compiled, layout, plans, tokens, crate::annotate::Seat::OnLine);
        let off_line = ann.labels.values().map(|s| if s.leader { 2 } else { usize::from(!s.on_line) }).sum::<usize>();
        [off_line, m.crossings, m.crossings_near_bend, m.bends, m.border_hugs, m.foreign_crossings, m.dangling_junctions, m.micro_jogs, m.diagonals, m.broken_ladders, m.detours, m.loops, m.hooks, m.zigzags, m.off_centre_faces, m.near_straight, m.off_rows, m.slanted_ends]
    };
    for c in twins {
        // An earlier move may have parted this pair, or moved it.
        let now = under(pitch, &paths, &ends);
        let Some(c) = now.iter().find(|d| (d.a, d.b, d.ka, d.kb) == (c.a, c.b, c.ka, c.kb)) else { continue };
        let vertical = (paths[c.a][c.ka].0 - paths[c.a][c.ka + 1].0).abs() < 0.5;
        let at = |(pi, k): (usize, usize)| across(paths[pi][k], vertical);
        let (one, other) = ((c.a, c.ka), (c.b, c.kb));
        let (low, high) = if at(one) <= at(other) { (one, other) } else { (other, one) };
        let before = counts(plans);
        let kept = |m: Drawing| -> Option<(Drawing, HashMap<EdgeIndex, EdgeRoutingPlan>)> {
            // Nor may another pair come under a lane for it, but for two ends on one face.
            if under(pitch, &m.0, &m.1).len() >= now.len() || under(lane, &m.0, &m.1).len() > under(lane, &paths, &m.1).len() {
                return None;
            }
            let mut trial = plans.clone();
            write_back(compiled, layout, &mut trial, &m.0, &path_edge, &m.1);
            counts(&trial).iter().zip(&before).all(|(a, b)| a <= b).then_some((m, trial))
        };
        // The last gap is what the count of close pairs forgives a pitch for rounding.
        let parted = [(lane, &wide), (pitch, &wide), (lane, &tight), (pitch, &tight), (pitch - 1.0, &tight)].into_iter().find_map(|(gap, boxes)| {
            let keep = (gap, boxes.as_slice());
            // Short of a lane, ends on one face may stand the pitch of a tile's apart too.
            let mut close_ends = ends.clone();
            for p in close_ends.pitch.iter_mut().flatten() {
                *p = p.min(gap.max(pitch));
            }
            let from: Drawing = (paths.clone(), close_ends);
            let mut alone: Vec<((usize, usize), f64)> = Vec::new();
            for (me, it) in [(one, other), (other, one)] {
                let own = [me.1.checked_sub(2), Some(me.1 + 2).filter(|&k| k + 1 < paths[me.0].len())];
                alone.extend(own.into_iter().flatten().map(|k| (me, at((me.0, k)))));
                alone.extend([-gap, gap].map(|d| (me, at(it) + d)));
            }
            alone.sort_by(|p, q| (p.1 - at(p.0)).abs().total_cmp(&(q.1 - at(q.0)).abs()));
            alone
                .into_iter()
                .find_map(|(me, to)| slide(&from, vertical, me, to, keep, None).and_then(kept))
                .or_else(|| {
                    // The legs the two turn onto within the run they share.
                    let turn = |(pi, k): (usize, usize), (qi, q): (usize, usize)| {
                        let line = |p: Pt| across(p, !vertical);
                        let (a, b) = (line(paths[qi][q]), line(paths[qi][q + 1]));
                        [(k, k.checked_sub(1)), (k + 1, Some(k + 1))].into_iter().find_map(|(corner, leg)| {
                            let v = line(paths[pi][corner]);
                            let leg = leg.filter(|&l| l + 1 < paths[pi].len())?;
                            (v > a.min(b) && v < a.max(b)).then_some(((pi, leg), v))
                        })
                    };
                    let ((p, x), (q, y)) = (turn(one, other)?, turn(other, one)?);
                    // One takes the other's line or one a little to a side of it; the other
                    // turns the gap before it.
                    let before = (y - x).signum() * gap;
                    let mut offs: Vec<i32> = (-(gap as i32)..=gap as i32).collect();
                    offs.sort_by_key(|o| o.abs());
                    offs.into_iter().map(f64::from).flat_map(|o| [(p, y + o, q, y + o - before), (q, x + o, p, x + o + before)]).find_map(|(first, to, second, back)| {
                        let half = slide(&from, !vertical, first, to, keep, Some(second.0))?;
                        slide(&half, !vertical, second, back, keep, None).and_then(kept)
                    })
                })
                .or_else(|| {
                    // Both, away from each other, shared as evenly as there is room.
                    let need = (gap - (at(high) - at(low))).ceil() as i32;
                    let mut shares: Vec<i32> = (1..need).collect();
                    shares.sort_by_key(|s| (2 * s - need).abs());
                    shares.into_iter().find_map(|s| {
                        let to = at(low) - f64::from(s);
                        let half = slide(&from, vertical, low, to, keep, Some(high.0))?;
                        slide(&half, vertical, high, to + gap, keep, None).and_then(kept)
                    })
                })
        });
        if switches::debug(Topic::Spread) {
            let name = |pi: usize| compiled.graph.edge_endpoints(path_edge[pi]).map_or(String::from("?"), |(s, t)| format!("{} -> {}", compiled.graph[s].id, compiled.graph[t].id));
            eprintln!("twins: {} | {} at {:.0}px near ({:.0},{:.0}): {}", name(c.a), name(c.b), c.dist, c.at.0, c.at.1, if parted.is_some() { "parted" } else { "no room" });
        }
        if let Some(((p, e), trial)) = parted {
            (paths, ends.ports) = (p, e.ports);
            *plans = trial;
        }
    }
}

/// An arrow end on a tile's right face within 2 px of its badge's ring slides up the face
/// with its end leg, straight, to the nearest place that is clear of the ring by 2 px: no
/// higher than a pitch under the mark's top (the corner, as in [`slide_corner_ends`]),
/// within the leg's range, a pitch from the other ends on the faces it reaches, and only
/// when the move is clear ([`clear_move`]). When the next end up the face is all that is in
/// the way, that end goes up first, as far as the two need and clear in the same way (docs
/// section 429). Otherwise the end stays. A straight arrow between two side faces
/// slides with both its ends. A side end on or under the bottom edge of the mark drawn
/// above a caption slides up onto it the same way (docs section 411). Runs on the chosen
/// drawing alone, after every bet is settled, so it decides nothing (docs section 131).
pub fn slide_off_badges(compiled: &CompiledGraph, layout: &LayoutResult, plans: &mut HashMap<EdgeIndex, EdgeRoutingPlan>, tokens: &DesignTokens) {
    // Air kept from the badge's ring.
    const AIR: f64 = 2.0;
    if switches::no_spread() {
        return;
    }
    // Each badge with the x of its tile's right edge, where an arrow on it is drawn
    // (docs section 414; a path ends on the box, as wide as the caption).
    let mut badges: Vec<(NodeIndex, (f64, f64, f64), f64)> = layout
        .positions
        .iter()
        .filter_map(|(n, nl)| crate::style::tile_badge(&compiled.graph[*n], nl, tokens).map(|d| (*n, d, nl.x + (nl.width + tokens.tile_size) / 2.0)))
        .collect();
    badges.sort_by_key(|(n, ..)| *n);
    // The lowest place clear of the badge on a port's face, when `at` is below it. An
    // arrowhead there widens away from the ring, so the line's own distance is enough.
    let off_disc = |port: Port, at: f64| {
        let &(_, (cx, cy, r), face) = badges.iter().find(|(b, ..)| *b == port.node && port.side == Side::Right)?;
        let reach = ((r + 0.5 + AIR).powi(2) - (face - cx).powi(2)).max(0.0).sqrt();
        Some(cy - reach).filter(|&y| at > y && at < cy + reach)
    };
    // The bottom edge of the mark drawn above a caption, when a side end at `at` stands
    // on it or under it: the outline the search pins ports to is a tile and its badge.
    let under = |port: Port, at: f64| {
        let (_, y, size) = crate::style::drawn_mark(&compiled.graph[port.node], &layout.positions[&port.node], tokens).filter(|_| matches!(port.side, Side::Left | Side::Right))?;
        Some(y + size).filter(|&bottom| at > bottom - 1.0)
    };
    let (mut paths, path_edge, mut ends) = collect_paths(compiled, layout, plans, tokens);
    if !ends.ports.iter().flatten().any(|p| off_disc(*p, p.at).is_some() || under(*p, p.at).is_some()) {
        return;
    }
    let mp = min_parallel(tokens);
    let pitch = tokens.channel_pitch().max(10.0) + 1.0;
    let (boxes, borders) = obstacles(compiled, layout, tokens, pitch);
    let debug = switches::debug(Topic::Spread);
    let on_junction = |pi: usize, which: usize| {
        let plan = &plans[&path_edge[pi]];
        if which == 0 { plan.start.is_some() } else { plan.junction.is_some() }
    };
    // The drawing with end `which` of path `pi` moved up to the first of `tries` (each
    // with the lane it keeps) that is clear. `in_from_corner` is what it keeps from the top
    // of each face it reaches, or a pitch.
    let slide = |paths: &[Vec<Pt>], ends: &Ends, pi: usize, which: usize, tries: &[(f64, f64)], in_from_corner: Option<f64>| -> Option<(Vec<Vec<Pt>>, Ends)> {
        let ls = legs(paths, Some(ends), false, tokens.polish_min_jog(), tokens.stub_clearance());
        let n = paths[pi].len();
        let i = ls.iter().position(|l| l.path == pi && if which == 0 { l.k == 0 } else { l.k2 + 2 == n })?;
        let l = ls[i];
        // A straight arrow between two side faces is one leg: it slides with both its
        // ends, within both faces' ranges.
        let both = n == 2 && !on_junction(pi, 0) && !on_junction(pi, 1) && ends.ports[pi].iter().all(|p| matches!(p.side, Side::Left | Side::Right));
        let range = if both {
            let (a, b) = (ends.port_range(pi, true), ends.port_range(pi, false));
            (a.0.max(b.0), a.1.min(b.1))
        } else {
            l.range
        };
        let moved: &[usize] = if both { &[0, 1] } else { std::slice::from_ref(&which) };
        // An end leg off a face the move reaches keeps that face's pitch (`crowded`), not a lane.
        let on_face = |j: usize, w: usize| moved.iter().any(|&m| (ends.ports[j][w].node, ends.ports[j][w].side) == (ends.ports[pi][m].node, ends.ports[pi][m].side));
        let cur: Vec<f64> = ls.iter().map(|l| if (l.k == 0 && on_face(l.path, 0)) || (l.k2 + 2 == paths[l.path].len() && on_face(l.path, 1)) { f64::INFINITY } else { l.at }).collect();
        let corner = moved.iter().map(|&w| layout.positions[&ends.ports[pi][w].node].y + in_from_corner.unwrap_or(ends.pitch[pi][w])).fold(range.0 - 0.5, f64::max);
        // A pitch, to the pixel, from every other end on the faces the move reaches.
        let crowded = |want: f64| {
            moved.iter().any(|&w| {
                let (me, pitch) = (ends.ports[pi][w], ends.pitch[pi][w]);
                ends.ports.iter().enumerate().filter(|(pj, _)| *pj != pi).flat_map(|(_, ps)| ps.iter()).any(|o| o.node == me.node && o.side == me.side && (o.at - want).abs() < pitch - 0.5)
            })
        };
        // Each goal, then every pixel above it up to the corner.
        for &(top, lane) in tries {
            let first = top.min(range.1).floor();
            for want in (0..=(first - corner.ceil()).max(-1.0) as i32).map(|k| first - f64::from(k)) {
                if !crowded(want)
                    && let Some(new_pts) = clear_move(paths, &ls, &cur, i, false, want, &boxes, &borders, pitch * 1.25, lane, mp)
                    && moved.iter().all(|&w| under(ends.ports[pi][w], want).is_none() && !(lane == pitch && off_disc(ends.ports[pi][w], want).is_some()))
                {
                    if debug {
                        eprintln!("badge: path {pi} leg {} y {:.0} -> {want:.0}", l.k, l.at);
                    }
                    let (mut paths, mut ends) = (paths.to_vec(), ends.clone());
                    for &w in moved {
                        ends.ports[pi][w].at = want;
                    }
                    paths[pi] = new_pts;
                    return Some((paths, ends));
                }
            }
        }
        None
    };
    let mut moved_any = false;
    for pi in 0..paths.len() {
        for which in [0, 1] {
            let port = ends.ports[pi][which];
            if on_junction(pi, which) {
                continue;
            }
            // Clear of the badge, else at least on the mark: 2 px over its bottom edge, or 1.
            // An end under its mark takes the closest lane `close_pairs` calls clear.
            let clear = off_disc(port, port.at);
            let bottom = under(port, port.at);
            let clear_try = clear.map(|y| (y, pitch));
            let onto_mark: Vec<(f64, f64)> = bottom.iter().flat_map(|y| [(y - AIR, pitch - 1.0), (y - 1.0, pitch - 1.0)]).collect();
            // The next end up the face, moved up as far as this one needs. A straight arrow
            // stays: off its middle it cost its label the place on the line.
            let after_neighbour = |y: f64| {
                let (pj, w) = (0..paths.len()).flat_map(|pj| [(pj, 0), (pj, 1)]).filter(|&(pj, w)| {
                    let o = ends.ports[pj][w];
                    pj != pi && o.node == port.node && o.side == port.side && o.at < port.at && !on_junction(pj, w)
                }).max_by(|a, b| ends.ports[a.0][a.1].at.total_cmp(&ends.ports[b.0][b.1].at)).filter(|&(pj, _)| paths[pj].len() > 2)?;
                let up = (y.floor() - ends.pitch[pj][w] + 0.5).floor().min(ends.ports[pj][w].at);
                let (paths, ends) = slide(&paths, &ends, pj, w, &[(up, pitch)], Some(up - layout.positions[&port.node].y))?;
                slide(&paths, &ends, pi, which, &[(y, pitch)], None)
            };
            let moved = clear_try
                .and_then(|t| slide(&paths, &ends, pi, which, &[t], None))
                .or_else(|| clear.and_then(after_neighbour))
                .or_else(|| slide(&paths, &ends, pi, which, &onto_mark, None));
            if let Some(m) = moved {
                (paths, ends) = m;
                moved_any = true;
            } else if debug && clear.is_some() {
                eprintln!("badge: path {pi} end {which} stays at y {:.0}, under a badge", port.at);
            }
        }
    }
    if moved_any {
        write_back(compiled, layout, plans, &paths, &path_edge, &ends);
    }
}

/// The path of leg `i` with the leg moved to `at`, when the move keeps clear of boxes
/// the leg does not already touch, comes no nearer than half a lane to a border it is
/// not already within a lane of, keeps a lane from every leg it runs alongside (where
/// those stand now, `cur`) and adds no crossing; `None` when it does not.
#[allow(clippy::too_many_arguments)]
fn clear_move(
    paths: &[Vec<Pt>],
    ls: &[Leg],
    cur: &[f64],
    i: usize,
    vertical: bool,
    at: f64,
    boxes: &[Box2],
    borders: &[Border],
    border_lane: f64,
    pitch: f64,
    mp: f64,
) -> Option<Vec<Pt>> {
    let l = ls[i];
    // A lane from every leg it runs alongside, where those are now.
    if ls.iter().enumerate().any(|(j, m)| j != i && alongside(paths, &l, m, mp) && (at - cur[j]).abs() < pitch - 1.0) {
        return None;
    }
    let pts = paths[l.path].clone();
    let n = pts.len();
    let mut new_pts = pts.clone();
    for p in &mut new_pts[l.k..=l.k2 + 1] {
        if vertical {
            p.0 = at;
        } else {
            p.1 = at;
        }
    }
    // Clear of boxes it did not already touch, no new crossing, no new close pair.
    let axis_of = |p: Pt| if vertical { p.0 } else { p.1 };
    let touches = |at: f64| -> Vec<usize> {
        boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                b.crossed_by(vertical, at, l.lo, l.hi)
                    || (l.k > 0 && neighbour_crosses(b, vertical, pts[l.k], axis_of(pts[l.k - 1]), at))
                    || (l.k2 + 2 < n && neighbour_crosses(b, vertical, pts[l.k2 + 1], axis_of(pts[l.k2 + 2]), at))
            })
            .map(|(i, _)| i)
            .collect()
    };
    let now = touches(l.at);
    if !touches(at).iter().all(|x| now.contains(x)) {
        return None;
    }
    let border_hits = |at: f64| -> Vec<usize> {
        borders
            .iter()
            .enumerate()
            .filter(|(_, b)| b.0 == vertical && (b.1 - at).abs() < border_lane && l.hi.min(b.3) - l.lo.max(b.2) > mp)
            .map(|(i, _)| i)
            .collect()
    };
    // A border the leg is already within a lane of may not come nearer than half a
    // lane, as in the apply step of the rounds.
    let borders_now = border_hits(l.at);
    let nearer = |x: &usize| {
        let (now, then) = ((borders[*x].1 - l.at).abs(), (borders[*x].1 - at).abs());
        then < border_lane / 2.0 && then < now - 0.5
    };
    if !border_hits(at).iter().all(|x| borders_now.contains(x) && !nearer(x)) {
        return None;
    }
    let before: usize = paths.iter().enumerate().filter(|(j, _)| *j != l.path).map(|(_, q)| crossings(&pts, q)).sum();
    let after: usize = paths.iter().enumerate().filter(|(j, _)| *j != l.path).map(|(_, q)| crossings(&new_pts, q)).sum();
    if after > before {
        return None;
    }
    Some(new_pts)
}

/// Replaces every route of four or more bends by a two-bend route (a Z between two
/// facing faces, an L between a vertical and a horizontal face) when one is clear of
/// boxes and border bands, crosses no more routes and runs alongside none within a
/// lane. Writes the new paths to `out`; returns whether any route changed.
#[allow(clippy::too_many_arguments)]
fn resimplify(
    paths: &[Vec<Pt>],
    ends: &Ends,
    boxes: &[Box2],
    borders: &[(bool, f64, f64, f64)],
    pitch: f64,
    stub: f64,
    border_lane: f64,
    min_parallel: f64,
    debug: bool,
    out: &mut Option<Vec<Vec<Pt>>>,
) -> bool {
    let mut work = paths.to_vec();
    let mut changed = false;
    let is_v = |side: Side| matches!(side, Side::Top | Side::Bottom);
    let sign = |side: Side| match side {
        Side::Top | Side::Left => -1.0,
        Side::Bottom | Side::Right => 1.0,
    };
    for pi in 0..work.len() {
        let pts = work[pi].clone();
        if pts.len() < 6 {
            continue;
        }
        let (p0, pn) = (pts[0], pts[pts.len() - 1]);
        let (s, d) = (ends.ports[pi][0].side, ends.ports[pi][1].side);
        let (ss, ds) = (sign(s), sign(d));
        // Candidate routes, nearest the midpoint first.
        let mut cands: Vec<Vec<Pt>> = Vec::new();
        match (is_v(s), is_v(d)) {
            (true, true) => {
                // Z: a horizontal middle leg at y, beyond both stubs in their directions.
                let (lo, hi) = {
                    let a = if ss > 0.0 { (p0.1 + stub, f64::INFINITY) } else { (f64::NEG_INFINITY, p0.1 - stub) };
                    let b = if ds > 0.0 { (pn.1 + stub, f64::INFINITY) } else { (f64::NEG_INFINITY, pn.1 - stub) };
                    (a.0.max(b.0), a.1.min(b.1))
                };
                if lo <= hi {
                    let mid = ((p0.1 + pn.1) / 2.0).clamp(lo.min(hi), hi.max(lo));
                    for k in 0..12 {
                        for dir in [1.0, -1.0] {
                            let y = (mid + dir * k as f64 * pitch).round();
                            if y >= lo && y <= hi && (k > 0 || dir > 0.0) {
                                cands.push(vec![p0, (p0.0, y), (pn.0, y), pn]);
                            }
                        }
                    }
                }
            }
            (false, false) => {
                let (lo, hi) = {
                    let a = if ss > 0.0 { (p0.0 + stub, f64::INFINITY) } else { (f64::NEG_INFINITY, p0.0 - stub) };
                    let b = if ds > 0.0 { (pn.0 + stub, f64::INFINITY) } else { (f64::NEG_INFINITY, pn.0 - stub) };
                    (a.0.max(b.0), a.1.min(b.1))
                };
                if lo <= hi {
                    let mid = ((p0.0 + pn.0) / 2.0).clamp(lo.min(hi), hi.max(lo));
                    for k in 0..12 {
                        for dir in [1.0, -1.0] {
                            let x = (mid + dir * k as f64 * pitch).round();
                            if x >= lo && x <= hi && (k > 0 || dir > 0.0) {
                                cands.push(vec![p0, (x, p0.1), (x, pn.1), pn]);
                            }
                        }
                    }
                }
            }
            (true, false) => {
                // L: down/up from the source, then across into the side face.
                let corner = (p0.0, pn.1);
                if (corner.1 - p0.1) * ss >= stub && (corner.0 - pn.0) * ds >= stub {
                    cands.push(vec![p0, corner, pn]);
                }
            }
            (false, true) => {
                let corner = (pn.0, p0.1);
                if (corner.0 - p0.0) * ss >= stub && (corner.1 - pn.1) * ds >= stub {
                    cands.push(vec![p0, corner, pn]);
                }
            }
        }
        let others: Vec<&Vec<Pt>> = work.iter().enumerate().filter(|(j, _)| *j != pi).map(|(_, q)| q).collect();
        let before: usize = others.iter().map(|q| crossings(&pts, q)).sum();
        let leg_clear = |a: Pt, b: Pt, first: bool, last: bool| -> bool {
            let vertical = (a.0 - b.0).abs() < 0.5;
            let (at, mut lo, mut hi) = if vertical { (a.0, a.1.min(b.1), a.1.max(b.1)) } else { (a.1, a.0.min(b.0), a.0.max(b.0)) };
            // The ends of a port leg sit inside their own node's inflated box.
            let trim = pitch + 2.0;
            if first {
                if (vertical && a.1 < b.1) || (!vertical && a.0 < b.0) { lo += trim } else { hi -= trim }
            }
            if last {
                if (vertical && b.1 < a.1) || (!vertical && b.0 < a.0) { lo += trim } else { hi -= trim }
            }
            if hi <= lo {
                return true;
            }
            if boxes.iter().any(|bx| bx.crossed_by(vertical, at, lo, hi)) {
                return false;
            }
            !borders.iter().any(|bd| bd.0 == vertical && (bd.1 - at).abs() < border_lane && hi.min(bd.3) - lo.max(bd.2) > min_parallel)
        };
        let alongside_any = |cand: &[Pt]| -> bool {
            for (k, w) in cand.windows(2).enumerate() {
                if k == 0 || k + 2 == cand.len() {
                    continue;
                }
                let vertical = (w[0].0 - w[1].0).abs() < 0.5;
                let (at, lo, hi) = if vertical { (w[0].0, w[0].1.min(w[1].1), w[0].1.max(w[1].1)) } else { (w[0].1, w[0].0.min(w[1].0), w[0].0.max(w[1].0)) };
                for q in &others {
                    for v in q.windows(2) {
                        let ov = (v[0].0 - v[1].0).abs() < 0.5 && (v[0].1 - v[1].1).abs() >= 0.5;
                        let oh = (v[0].1 - v[1].1).abs() < 0.5 && (v[0].0 - v[1].0).abs() >= 0.5;
                        if (vertical && !ov) || (!vertical && !oh) {
                            continue;
                        }
                        let (oat, olo, ohi) = if vertical { (v[0].0, v[0].1.min(v[1].1), v[0].1.max(v[1].1)) } else { (v[0].1, v[0].0.min(v[1].0), v[0].0.max(v[1].0)) };
                        if (oat - at).abs() < pitch - 1.0 && hi.min(ohi) - lo.max(olo) >= min_parallel {
                            return true;
                        }
                    }
                }
            }
            false
        };
        let (mut n_box, mut n_cross, mut n_along) = (0, 0, 0);
        let n_cands = cands.len();
        let chosen = cands.into_iter().find(|cand| {
            let n = cand.len();
            if !cand.windows(2).enumerate().all(|(k, w)| leg_clear(w[0], w[1], k == 0, k + 2 == n)) {
                n_box += 1;
                return false;
            }
            if others.iter().map(|q| crossings(cand, q)).sum::<usize>() > before {
                n_cross += 1;
                return false;
            }
            if alongside_any(cand) {
                n_along += 1;
                return false;
            }
            true
        });
        if debug && chosen.is_none() {
            eprintln!("resimplify: path {pi} ({} bends, {s:?}->{d:?}) kept: {n_cands} candidates, {n_box} blocked, {n_cross} cross more, {n_along} alongside", pts.len() - 2);
        }
        if let Some(cand) = chosen {
            if debug {
                eprintln!("resimplify: path {pi} {} bends -> {}", pts.len() - 2, cand.len() - 2);
            }
            work[pi] = cand;
            changed = true;
        }
    }
    if changed {
        *out = Some(work);
    }
    changed
}

/// Drops collinear interior points and zero-length segments.
fn simplify(pts: &[Pt]) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::with_capacity(pts.len());
    for &p in pts {
        if out.last().is_some_and(|q| (q.0 - p.0).abs() < 0.01 && (q.1 - p.1).abs() < 0.01) {
            continue;
        }
        if out.len() >= 2 {
            let (a, b) = (out[out.len() - 2], out[out.len() - 1]);
            let collinear = ((a.0 - b.0).abs() < 0.01 && (b.0 - p.0).abs() < 0.01) || ((a.1 - b.1).abs() < 0.01 && (b.1 - p.1).abs() < 0.01);
            if collinear {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_pairs_sees_parallel_legs_of_different_paths_only() {
        let a = vec![(0.0, 0.0), (0.0, 50.0), (100.0, 50.0), (100.0, 100.0)];
        let b = vec![(10.0, 0.0), (10.0, 50.0), (110.0, 50.0), (110.0, 100.0)];
        // Two vertical runs 10px apart and one horizontal one 0px apart.
        let pairs = close_pairs(&[a.clone(), b], 18.0, 12.0);
        assert_eq!(pairs.len(), 3, "{pairs:?}");
        // Sharing the first leg end to end is a fork, not a clash.
        let fork = vec![(0.0, 0.0), (0.0, 50.0), (-100.0, 50.0), (-100.0, 100.0)];
        assert!(close_pairs(&[a, fork], 18.0, 12.0).is_empty());
    }

    #[test]
    fn a_middle_leg_slides_within_its_neighbours_and_end_legs_only_by_their_ports() {
        let paths = vec![vec![(0.0, 0.0), (0.0, 40.0), (100.0, 40.0), (100.0, 100.0)]];
        let ls = legs(&paths, None, false, 6.0, 12.0);
        let mid = ls.iter().find(|l| l.movable()).expect("the horizontal leg can slide");
        assert_eq!(mid.k, 1);
        // Stubs of 12px above and below bound the slide.
        assert_eq!(mid.range, (12.0, 88.0));
        // Without port information the vertical end legs are fixed.
        assert!(legs(&paths, None, true, 6.0, 12.0).iter().all(|l| !l.movable()));
        // With it, the start leg slides along its bottom face, a pitch from the
        // face's other port at x=20 and never closer than a jog to the next bend.
        let n = NodeIndex::new(0);
        let ends = Ends {
            ports: vec![
                [Port { node: n, side: Side::Bottom, at: 0.0 }, Port { node: n, side: Side::Top, at: 100.0 }],
                [Port { node: n, side: Side::Bottom, at: 20.0 }, Port { node: NodeIndex::new(1), side: Side::Top, at: 0.0 }],
            ],
            spans: vec![[(-30.0, 30.0), (90.0, 110.0)], [(-30.0, 30.0), (0.0, 0.0)]],
            pitch: vec![[12.0; 2], [12.0; 2]],
            room: vec![[0.0; 2]; 2],
        };
        let paths2 = vec![paths[0].clone(), vec![(20.0, 0.0), (20.0, 10.0)]];
        let ls = legs(&paths2, Some(&ends), true, 6.0, 12.0);
        let first = ls.iter().find(|l| l.path == 0 && l.k == 0).unwrap();
        assert_eq!(first.range, (-30.0, 8.0));
    }

    #[test]
    fn an_arrow_end_just_under_a_tile_slides_up_onto_it() {
        use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};
        // The 44 px tile of b spans y 100..144; the arrow enters its left face at 145,
        // the lowest port of a tile measured with its badge's overhang.
        let payload = DiagramPayload {
            nodes: ["a", "b"].map(|id| NodeDef { id: id.into(), label: id.into(), ..Default::default() }).into(),
            edges: vec![EdgeDef { from: "a".into(), to: "b".into(), ..Default::default() }],
            ..Default::default()
        };
        let mut compiled = rdg_graph::build_graph(&payload).unwrap();
        let (a, b) = (compiled.node_map["a"], compiled.node_map["b"]);
        compiled.graph[b].shape = Some("tile".into());
        let positions = HashMap::from_iter([(a, rdg_layout::NodeLayout { x: 0.0, y: 0.0, width: 120.0, height: 60.0 }), (b, rdg_layout::NodeLayout { x: 300.0, y: 100.0, width: 60.0, height: 70.0 })]);
        let layout = LayoutResult { positions, ..Default::default() };
        let edge = compiled.edge_order[0];
        let plan = EdgeRoutingPlan {
            src_side: Side::Right,
            dst_side: Side::Left,
            exit_port: 0.5,
            entry_port: 45.0 / 70.0,
            channel_y: 0.0,
            corridor_x: 0.0,
            waypoints: vec![(200.0, 30.0), (200.0, 145.0)],
            corridor_bucket_size: 1,
            searched: true,
            junction: None,
            start: None,
        };
        let mut plans: HashMap<_, _> = [(edge, plan)].into_iter().collect();
        slide_off_badges(&compiled, &layout, &mut plans, &DesignTokens::default());
        let y = 100.0 + plans[&edge].entry_port * 70.0;
        assert!((y - 142.0).abs() < 0.6, "the arrow enters at y {y:.1}, the tile ends at 144");
        assert!((plans[&edge].waypoints[1].1 - y).abs() < 0.6, "{:?}", plans[&edge].waypoints);
    }

    /// Where two arrows leave the right face of a badged tile (y 0..44) after the pass: from
    /// 15 and 35 down it, the first to a box at `c_y` and by `bends`, the second bent.
    fn ends_on_a_badged_face(c_y: f64, bends: Vec<Pt>) -> [f64; 2] {
        use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};
        let to = |id: &str| EdgeDef { from: "a".into(), to: id.into(), ..Default::default() };
        let payload = DiagramPayload {
            nodes: ["a", "c", "d"].map(|id| NodeDef { id: id.into(), label: id.into(), ..Default::default() }).into(),
            edges: vec![to("c"), to("d")],
            ..Default::default()
        };
        let mut compiled = rdg_graph::build_graph(&payload).unwrap();
        let (a, c, d) = (compiled.node_map["a"], compiled.node_map["c"], compiled.node_map["d"]);
        compiled.graph[a].shape = Some("tile".into());
        compiled.graph[a].icon = Some("java".into());
        let at = |x: f64, y: f64, height: f64| rdg_layout::NodeLayout { x, y, width: 60.0, height };
        let positions = HashMap::from_iter([(a, at(0.0, 0.0, 70.0)), (c, at(300.0, c_y, 60.0)), (d, at(300.0, 200.0, 60.0))]);
        let layout = LayoutResult { positions, ..Default::default() };
        let plan = |exit: f64, waypoints: Vec<Pt>| EdgeRoutingPlan { src_side: Side::Right, dst_side: Side::Left, exit_port: exit / 70.0, entry_port: 0.5, channel_y: 0.0, corridor_x: 0.0, waypoints, corridor_bucket_size: 1, searched: true, junction: None, start: None };
        let (first, second) = (compiled.edge_order[0], compiled.edge_order[1]);
        let mut plans: HashMap<_, _> = [(first, plan(15.0, bends)), (second, plan(35.0, vec![(150.0, 35.0), (150.0, 230.0)]))].into_iter().collect();
        slide_off_badges(&compiled, &layout, &mut plans, &DesignTokens::default());
        [first, second].map(|e| plans[&e].exit_port * 70.0)
    }

    #[test]
    fn two_arrows_on_a_badged_face_both_stand_clear_of_the_badge() {
        // Docs section 429: the badge's disc (r 10.5) is centred 37.7 down the tile and 6.3
        // in from its edge, so 26 is the lowest clear place. The upper arrow makes room.
        let [upper, lower] = ends_on_a_badged_face(-200.0, vec![(200.0, 15.0), (200.0, -170.0)]);
        assert!((lower - 37.7).hypot(6.3) >= 13.0, "the lower arrow leaves {lower:.1} down the tile, on the badge");
        assert!(lower - upper >= 13.5 && upper >= 10.0, "the arrows leave {upper:.1} and {lower:.1} down the tile");
    }

    /// An arrow: its box, face and port at each end, then its bends.
    type Arrow = (usize, Side, f64, usize, Side, f64, Vec<Pt>);

    /// The paths of two arrows between four plain boxes (x, y, width, height), once
    /// [`part_twins`] has run.
    fn parted(boxes: [(f64, f64, f64, f64); 4], arrows: [Arrow; 2]) -> [Vec<Pt>; 2] {
        use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};
        let ids = ["a", "b", "c", "d"];
        let payload = DiagramPayload {
            nodes: ids.map(|id| NodeDef { id: id.into(), label: id.into(), ..Default::default() }).into(),
            edges: arrows.iter().map(|a| EdgeDef { from: ids[a.0].into(), to: ids[a.3].into(), ..Default::default() }).collect(),
            ..Default::default()
        };
        let compiled = rdg_graph::build_graph(&payload).unwrap();
        let positions = ids.iter().zip(boxes).map(|(id, (x, y, width, height))| (compiled.node_map[*id], rdg_layout::NodeLayout { x, y, width, height })).collect();
        let layout = LayoutResult { positions, ..Default::default() };
        let edges = [compiled.edge_order[0], compiled.edge_order[1]];
        let mut plans: HashMap<_, _> = edges
            .into_iter()
            .zip(arrows)
            .map(|(e, (_, src_side, exit_port, _, dst_side, entry_port, waypoints))| {
                (e, EdgeRoutingPlan { src_side, dst_side, exit_port, entry_port, channel_y: 0.0, corridor_x: 0.0, waypoints, corridor_bucket_size: 1, searched: true, junction: None, start: None })
            })
            .collect();
        let tokens = DesignTokens::default();
        assert!(!close_pairs_of(&compiled, &layout, &plans, &tokens).is_empty(), "the two start as one smudged line");
        part_twins(&compiled, &layout, &mut plans, &tokens);
        assert!(close_pairs_of(&compiled, &layout, &plans, &tokens).is_empty(), "two legs still run under a lane apart: {plans:?}");
        edges.map(|e| edge_full_path(&compiled, &layout, e, &plans[&e]).unwrap())
    }

    #[test]
    fn two_arrows_never_run_side_by_side_as_one_smudged_line() {
        // Docs section 443: a's arrow drops onto d at x 355, 5 px from b's going down at 350.
        let boxes = [(0.0, 0.0, 120.0, 60.0), (300.0, 0.0, 100.0, 60.0), (0.0, 220.0, 120.0, 60.0), (275.0, 220.0, 160.0, 60.0)];
        let paths = parted(boxes, [
            (0, Side::Bottom, 0.5, 3, Side::Top, 0.5, vec![(60.0, 110.0), (355.0, 110.0)]),
            (1, Side::Bottom, 0.5, 2, Side::Top, 0.5, vec![(350.0, 150.0), (60.0, 150.0)]),
        ]);
        assert!(paths.iter().all(|p| p.len() == 4), "a bend was added: {paths:?}");
    }

    #[test]
    fn two_arrows_with_no_room_to_slide_trade_the_lines_they_turn_on() {
        // c and d are too low for an end to slide: the runs into them stay 4 px apart, so
        // the arrows turn where those runs end before they meet.
        let boxes = [(0.0, 100.0, 60.0, 40.0), (300.0, 50.0, 60.0, 40.0), (0.0, 207.0, 60.0, 10.0), (300.0, 203.0, 60.0, 10.0)];
        let [to_d, to_c] = parted(boxes, [
            (0, Side::Right, 0.5, 3, Side::Left, 0.5, vec![(170.0, 120.0), (170.0, 208.0)]),
            (1, Side::Left, 0.5, 2, Side::Right, 0.5, vec![(190.0, 70.0), (190.0, 212.0)]),
        ]);
        assert!(to_d[1].0 - to_c[1].0 >= 18.0, "turns at {:?} and {:?}", to_d[1], to_c[1]);
    }

    #[test]
    fn a_straight_arrow_does_not_give_way_to_one_under_the_badge() {
        let [upper, lower] = ends_on_a_badged_face(-15.0, Vec::new());
        assert!((upper - 15.0).abs() < 0.1 && (lower - 35.0).abs() < 0.1, "the arrows leave {upper:.1} and {lower:.1} down the tile");
    }

    #[test]
    fn an_arrow_end_never_slides_into_a_box_it_passes_under() {
        use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};
        // The arrow into b's tile (y 100..144) at 145 passes 1 px under c, already within
        // a lane of it: up at 142 it would run through c.
        let payload = DiagramPayload {
            nodes: ["a", "b", "c"].map(|id| NodeDef { id: id.into(), label: id.into(), ..Default::default() }).into(),
            edges: vec![EdgeDef { from: "a".into(), to: "b".into(), ..Default::default() }],
            ..Default::default()
        };
        let mut compiled = rdg_graph::build_graph(&payload).unwrap();
        let (a, b, c) = (compiled.node_map["a"], compiled.node_map["b"], compiled.node_map["c"]);
        compiled.graph[b].shape = Some("tile".into());
        let at = |x: f64, y: f64, width: f64, height: f64| rdg_layout::NodeLayout { x, y, width, height };
        let positions = HashMap::from_iter([(a, at(0.0, 0.0, 120.0, 60.0)), (b, at(400.0, 100.0, 60.0, 70.0)), (c, at(240.0, 84.0, 60.0, 60.0))]);
        let layout = LayoutResult { positions, ..Default::default() };
        let edge = compiled.edge_order[0];
        let plan = EdgeRoutingPlan { src_side: Side::Right, dst_side: Side::Left, exit_port: 0.5, entry_port: 45.0 / 70.0, channel_y: 0.0, corridor_x: 0.0, waypoints: vec![(200.0, 30.0), (200.0, 145.0)], corridor_bucket_size: 1, searched: true, junction: None, start: None };
        let mut plans: HashMap<_, _> = [(edge, plan)].into_iter().collect();
        slide_off_badges(&compiled, &layout, &mut plans, &DesignTokens::default());
        let y = plans[&edge].waypoints[1].1;
        assert!(y >= 144.0, "the arrow runs at y {y:.1}, through c, which ends at 144");
    }

    #[test]
    fn an_arrow_end_at_a_tiles_corner_slides_a_pitch_in() {
        use rdg_graph::build_graph;
        use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};
        // a, a plain box, above the tile b; the arrow drops onto b's top face 4.4 px in
        // from the mark's left corner, where the search's outermost port lies.
        let payload = DiagramPayload {
            nodes: vec![
                NodeDef { id: "a".into(), label: "A".into(), ..Default::default() },
                NodeDef { id: "b".into(), label: "B".into(), shape: Some("tile".into()), ..Default::default() },
            ],
            edges: vec![EdgeDef { from: "a".into(), to: "b".into(), ..Default::default() }],
            ..Default::default()
        };
        let mut compiled = build_graph(&payload).unwrap();
        let tokens = DesignTokens::default();
        let mark = tokens.tile_mark();
        // The theme resolves a node's drawn shape after the graph is built.
        compiled.graph[compiled.node_map["b"]].shape = Some("tile".into());
        let (a, b) = (compiled.node_map["a"], compiled.node_map["b"]);
        let mut positions = HashMap::new();
        positions.insert(a, rdg_layout::NodeLayout { x: 0.0, y: 0.0, width: 120.0, height: 60.0 });
        positions.insert(b, rdg_layout::NodeLayout { x: 0.0, y: 200.0, width: 60.0, height: 70.0 });
        let layout = LayoutResult { positions, ..Default::default() };
        let corner = 30.0 - mark / 2.0;
        let port_x = corner + 0.2 * mark / 2.0;
        let edge = compiled.edge_order[0];
        let plan = EdgeRoutingPlan {
            src_side: Side::Bottom,
            dst_side: Side::Top,
            exit_port: 0.5,
            entry_port: port_x / 60.0,
            channel_y: 0.0,
            corridor_x: 0.0,
            waypoints: vec![(60.0, 130.0), (port_x, 130.0)],
            corridor_bucket_size: 1,
            searched: true,
            junction: None,
            start: None,
        };
        let mut plans: HashMap<_, _> = [(edge, plan)].into_iter().collect();
        slide_corner_ends(&compiled, &layout, &mut plans, &tokens, false);
        let moved = &plans[&edge];
        let want = corner + crate::style::mark_pitch(mark);
        assert!((moved.entry_port * 60.0 - want.round()).abs() < 0.6, "entry at {} px, wanted {want:.1}", moved.entry_port * 60.0);
        assert_eq!(moved.exit_port, 0.5);
        assert_eq!(moved.waypoints.len(), 2);
        assert!((moved.waypoints[1].0 - want.round()).abs() < 0.6, "{:?}", moved.waypoints);
    }

    #[test]
    fn an_arrow_end_at_a_crowded_corner_slides_in_as_far_as_it_can() {
        use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};
        // The arrow drops onto b's top face 1 px in from the tile's left corner; c's own
        // arrow runs down alongside, 24 px to the right of it, so the whole move (to 14 px
        // in from the mark's corner) would come within a lane of it.
        let payload = DiagramPayload {
            nodes: ["a", "b", "c", "d"].map(|id| NodeDef { id: id.into(), label: id.into(), ..Default::default() }).into(),
            edges: [("a", "b"), ("c", "d")].map(|(from, to)| EdgeDef { from: from.into(), to: to.into(), ..Default::default() }).into(),
            ..Default::default()
        };
        let mut compiled = rdg_graph::build_graph(&payload).unwrap();
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|id| compiled.node_map[id]);
        compiled.graph[b].shape = Some("tile".into());
        let nl = |x, y, width, height| rdg_layout::NodeLayout { x, y, width, height };
        let positions = HashMap::from_iter([(a, nl(-200.0, 0.0, 120.0, 60.0)), (b, nl(0.0, 200.0, 50.0, 70.0)), (c, nl(18.0, 50.0, 20.0, 20.0)), (d, nl(18.0, 150.0, 20.0, 20.0))]);
        let layout = LayoutResult { positions, ..Default::default() };
        let plan = |entry_port: f64, src_side, waypoints| EdgeRoutingPlan {
            src_side,
            dst_side: Side::Top,
            exit_port: 0.5,
            entry_port,
            channel_y: 0.0,
            corridor_x: 0.0,
            waypoints,
            corridor_bucket_size: 1,
            searched: true,
            junction: None,
            start: None,
        };
        let edges = [compiled.edge_order[0], compiled.edge_order[1]];
        let mut plans = HashMap::from([(edges[0], plan(4.0 / 50.0, Side::Right, vec![(4.0, 30.0)])), (edges[1], plan(0.5, Side::Bottom, vec![]))]);
        slide_corner_ends(&compiled, &layout, &mut plans, &DesignTokens::default(), false);
        assert_eq!(plans[&edges[0]].entry_port, 4.0 / 50.0);
        slide_corner_ends(&compiled, &layout, &mut plans, &DesignTokens::default(), true);
        let x = plans[&edges[0]].entry_port * 50.0;
        assert!(x > 7.0 && x < 14.0, "the arrow enters {x:.1} px along the face");
    }

    #[test]
    fn two_legs_joined_by_a_hairline_jog_are_one_leg() {
        // A vertical run at x=100 steps 0.3px at y=50 and runs on at x=100.3: one leg
        // to the pass, so it never moves half of it and leaves a real jog behind.
        let paths = vec![vec![(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (100.3, 50.0), (100.3, 100.0), (200.0, 100.0)]];
        let ls = legs(&paths, None, true, 6.0, 12.0);
        assert_eq!(ls.len(), 1, "{ls:?}");
        assert_eq!((ls[0].k, ls[0].k2, ls[0].lo, ls[0].hi), (1, 3, 0.0, 100.0));
    }
}
