//! Deterministic self-review: detects geometric anomalies in a computed layout (overlaps,
//! edges cutting through unrelated nodes, labels too big for their box, a canvas so
//! lopsided it can't be a sane diagram) and retries layout with wider spacing until they
//! clear or a retry budget runs out.
//!
//! This is not an LLM-based review — `rdg` stays deterministic and offline. It's a
//! geometry linter with an auto-fix loop, in the same spirit as the FAS cycle-breaker: a
//! mechanical safety net under the layout algorithm, not a second opinion from a model.

use rdg_layout::switches::{self, Topic};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use anyhow::Result;
use petgraph::stable_graph::{EdgeIndex, NodeIndex};

use rdg_dispatch::{AlgorithmDecision, LayoutFramework};
use rdg_graph::CompiledGraph;
use rdg_schema::Fold;
use rdg_layout::{
    DesignTokens, LayoutConfig, LayoutResult, NodeLayout, compute_fcose_layout, compute_force_layout,
    compute_layout, compute_sequence_layout, refine_positions, request_extra_clearance,
};

use crate::routing::{
    EdgeRoutingPlan, ObstacleRect, Side, edge_full_path, first_clipping_segment, plan_all_edge_routes, port_point,
};


/// The kind of geometric problem an [`Anomaly`] describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnomalyKind {
    /// Two node boxes overlap.
    NodeOverlap,
    /// An edge's routed path cuts through a node it doesn't connect to.
    EdgeThroughNode,
    /// A node's content needs more room than its (usually explicitly overridden) box gives it.
    LabelOverflow,
    /// The overall canvas is too far from a sane aspect ratio to read as a diagram.
    ExtremeAspectRatio,
    /// A shared routing corridor carries more parallel edges than can read cleanly.
    CongestedCorridor,
    /// An edge has far more turns than its face-pair geometrically needs.
    ExcessiveBend,
    /// An edge's path doesn't leave/enter its own endpoint from outside the face it is
    /// attached to — e.g. it arrives at a face from the far side, crossing the node's body.
    EdgeThroughOwnNode,
    /// An edge's route is far longer than the distance between its ports: it loops round
    /// the drawing instead of going through it, which the layout, not the router, must fix.
    Detour,
    /// A searched route with more than [`MAX_ROUTE_BENDS`] bends: the obstacles between
    /// its ends leave no straighter way, which the layout, not the router, must fix.
    TangledRoute,
}

impl AnomalyKind {
    /// Advisory kinds name a layout problem (a container in the way, no corridor through
    /// the tiers) that wider spacing does not fix: they are reported, but they neither
    /// drive the retry loop nor fail `--strict`.
    pub fn is_advisory(self) -> bool {
        matches!(self, AnomalyKind::Detour | AnomalyKind::TangledRoute)
    }
}

/// A routing bottleneck a layout retry can act on directly — unlike [`Anomaly`] (a
/// human-readable report line), this names the specific node pair a fix should push
/// apart and by how much.
#[derive(Debug, Clone)]
pub struct RoutingBottleneck {
    pub node_a: NodeIndex,
    pub node_b: NodeIndex,
    /// Extra clearance, beyond the normal minimum, this bottleneck is requesting
    /// between `node_a` and `node_b`, in px.
    pub extra_gap: f64,
}

/// A single detected geometric anomaly.
#[derive(Debug, Clone)]
pub struct Anomaly {
    pub kind: AnomalyKind,
    pub description: String,
}

fn rects_overlap(a: &NodeLayout, b: &NodeLayout) -> bool {
    a.x < b.x + b.width && a.x + a.width > b.x && a.y < b.y + b.height && a.y + a.height > b.y
}

/// Runs every geometric check against a computed `layout`/`edge_plans` pair.
pub fn detect_anomalies(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    edge_plans: &HashMap<EdgeIndex, EdgeRoutingPlan>,
    canvas_w: f64,
    canvas_h: f64,
    tokens: &DesignTokens,
) -> Vec<Anomaly> {
    let mut anomalies = Vec::new();

    // Sequence diagrams have their own lifeline/message geometry with different invariants
    // (participants are deliberately laid out in a single row) — none of these checks apply.
    if layout.sequence_info.is_some() {
        return anomalies;
    }

    detect_node_overlaps(compiled, layout, &mut anomalies);
    detect_edges_through_nodes(compiled, layout, edge_plans, &mut anomalies, tokens);
    detect_label_overflow(compiled, layout, &mut anomalies, tokens);
    detect_extreme_aspect_ratio(canvas_w, canvas_h, &mut anomalies, tokens);
    detect_congested_corridor(compiled, edge_plans, &mut anomalies, tokens);
    detect_overlapping_edge_paths(compiled, layout, edge_plans, &mut anomalies, tokens);
    detect_excessive_bend(compiled, layout, edge_plans, &mut anomalies, tokens);
    detect_edges_through_own_nodes(compiled, layout, edge_plans, &mut anomalies);
    detect_detours(compiled, layout, edge_plans, &mut anomalies, tokens);

    anomalies
}

/// A route counts as a detour when it is longer than [`DETOUR_RATIO`] times the Manhattan
/// distance between its ports and the excess is more than [`detour_min_excess`]: a
/// short U round a neighbour is not one, a lap of the canvas is.
pub const DETOUR_RATIO: f64 = 2.5;

/// The least excess over the Manhattan distance of a route's ends that makes it a
/// detour or a loop: twenty units, a lap round a neighbour and back.
fn detour_min_excess(tokens: &DesignTokens) -> f64 {
    tokens.px(20.0)
}
/// What a reader pays per crossing, per bend and per px of arrow, in every choice the
/// review and the routing passes make between two drawings of one arrow.
pub(crate) const W_CROSSING: f64 = 100.0;
pub(crate) const W_BEND: f64 = 55.0;
pub(crate) const W_LEN: f64 = 0.1;
/// Per px of room left of a group's content under its title, in the choice between
/// tight and wide titles: a crossing (100) buys 100 px. Measured on the fixtures' finished
/// drawings (docs section 65): at 2 the wide layout kept 1375 px of room for 195
/// crossings and 964 bends, at 1 1969 px for 194 and 956 with two fewer foreign
/// crossings, at 0.5 2139 px (a group with an empty column), at 0 3031 px for 188.
const W_TITLE_ROOM: f64 = 1.0;
/// Per label with no seat on its own line, in the same choice, and as much again for one
/// that stands off on a leader: what an off-centre face costs. Tight titles let a group's
/// content climb beside its title, so groups come out smaller and the straight runs a
/// label can sit on shorter. Over the 28 bundled bets (docs section 412) the
/// term turns one, youtube_architecture, at 10 as at 20; from 27 it would turn
/// multiplayer_game_backend too, whose wide drawing sends a line round the whole page.
const W_LABEL_OFF_LINE: f64 = 20.0;
/// How many variants of the layout bets are settled and finished before they are
/// judged, best raw badness first (docs section 108): finishing one costs about what the
/// rest of the review does, and over the fixtures the finished winner was the raw best
/// or second in 44 of 47 bets.
const FINISHED_VARIANTS: usize = 2;
/// How far over the raw best a variant's raw badness may stand and still be finished:
/// the finishing passes change two candidates' badness by 7 % of each other at the
/// median and 13 % at the third quartile, and over the fixtures the raw second finished
/// better in 12 of the 26 bets where it stood within 10 % and in 2 of 21 beyond (docs
/// section 108).
const FINISH_WITHIN: f64 = 1.10;
/// Per px of the canvas's side (the square root of its area), in the choice between
/// whole layouts: a drawing a reader must shrink or scroll costs, so a layout that routes
/// as well on a smaller page wins, and one that needs the page to beat a crossing (100)
/// must save about 170 px of side.
const W_AREA: f64 = 0.6;
/// Per unit of [`aspect_penalty`]: a strip twice too tall (ln 2) costs about four crossings.
const W_ASPECT: f64 = 600.0;
/// Canvas aspect ratios (width / height) that read as a page or a screen; outside them
/// the drawing is a strip or a ribbon.
const ASPECT_LOW: f64 = 0.6;
const ASPECT_HIGH: f64 = 2.0;

/// How far a canvas is from page-shaped: zero within `ASPECT_LOW..=ASPECT_HIGH`, else
/// the log of the overshoot, so the charge grows with the ratio, not the pixels.
fn aspect_penalty(w: f64, h: f64) -> f64 {
    let r = w / h.max(1.0);
    (ASPECT_LOW / r).ln().max((r / ASPECT_HIGH).ln()).max(0.0)
}

/// Scales the rank and node spacing a try or a retry reads. The gap between containers
/// is left alone: scaling it too was measured on the fixtures as a wash (canvas side
/// unchanged, two more foreign crossings), since the tighter layouts lose on routing.
fn scale_spacing(config: &mut LayoutConfig, scale: f64) {
    config.rank_spacing = ((config.rank_spacing as f64) * scale).round() as u32;
    config.node_spacing = ((config.node_spacing as f64) * scale).round() as u32;
}

/// What a wider retry can fix: a lopsided canvas only gets more lopsided, and an
/// advisory names a layout problem spacing does not touch.
fn retryable(a: &Anomaly) -> bool {
    !matches!(a.kind, AnomalyKind::ExtremeAspectRatio) && !a.kind.is_advisory()
}

/// What a reader pays for a routed layout, in the choice between whole layouts: the plan
/// score, a steep charge per anomaly a retry could fix, and the page itself (its size and
/// how far its shape is from a page). Router candidates are compared by [`plan_score`]
/// alone, since they share one layout.
fn badness(compiled: &CompiledGraph, layout: &LayoutResult, plans: &HashMap<EdgeIndex, EdgeRoutingPlan>, tokens: &DesignTokens) -> f64 {
    let (w, h) = estimate_canvas_bounds(layout);
    let anomalies = detect_anomalies(compiled, layout, plans, w, h, tokens).iter().filter(|a| retryable(a)).count();
    let plan = plan_score(&spacing_metrics(compiled, layout, plans, tokens), tokens);
    let (page, shape) = (switches::tune("W_AREA", W_AREA) * (w * h).sqrt(), switches::tune("W_ASPECT", W_ASPECT) * aspect_penalty(w, h));
    if switches::debug(Topic::Anomalies) {
        eprintln!("  badness {:.0}: plan {plan:.0} anomalies {anomalies} page {page:.0} shape {shape:.0} ({w:.0}x{h:.0})", plan + 500.0 * anomalies as f64 + page + shape);
    }
    plan + 500.0 * anomalies as f64 + page + shape
}
/// A searched route with more bends than this is wrong as a layout, not as a route.
pub const MAX_ROUTE_BENDS: usize = 5;

/// `(length, Manhattan distance of the ends)` of a path.
fn path_len_and_span(p: &[(f64, f64)]) -> (f64, f64) {
    let len: f64 = p.windows(2).map(|w| (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs()).sum();
    let (a, b) = (p[0], p[p.len() - 1]);
    (len, (b.0 - a.0).abs() + (b.1 - a.1).abs())
}

fn is_detour(len: f64, span: f64, min_excess: f64) -> bool {
    len > DETOUR_RATIO * span && len - span > min_excess
}

fn is_loop(len: f64, span: f64, min_excess: f64) -> bool {
    len - span > min_excess.max(0.3 * span)
}

/// Whether an arrow end on `side` of a node is a hook, given `(dx, dy)` from that
/// node's centre to the other end's and the half-sums of the two boxes' sides plus a
/// stub (`reach`): the face faces away from the other node, or it is a side face while
/// the boxes are stacked (their columns overlap, so the arrow must come back to the
/// column), or a top/bottom face while they sit side by side. Two boxes clear of each
/// other on both axes take an L from either face.
pub fn is_hook(side: Side, (dx, dy): (f64, f64), reach: (f64, f64)) -> bool {
    let stacked = dx.abs() < reach.0;
    let beside = dy.abs() < reach.1;
    if stacked && beside {
        return false;
    }
    match side {
        Side::Top => beside || dy > 0.0,
        Side::Bottom => beside || dy < 0.0,
        Side::Left => stacked || dx > 0.0,
        Side::Right => stacked || dx < 0.0,
    }
}

/// Where arrows may attach to a node, per face: the span along each face (the mark of
/// a captioned node, a cylinder's body, see [`crate::ortho::port_range`]) in absolute
/// coordinates, and whether an arrow may end on the face (not under a caption).
struct Faces {
    top: (f64, f64),
    bottom: (f64, f64),
    left: (f64, f64),
    right: (f64, f64),
    bottom_entry: bool,
}

impl Faces {
    fn of(compiled: &CompiledGraph, n: NodeIndex, nl: &NodeLayout, tokens: &DesignTokens) -> Faces {
        let outline = crate::style::outline_of(&compiled.graph[n], tokens);
        let span = |side: Side| {
            let (lo, hi) = crate::ortho::port_range(&outline, side, nl);
            match side {
                Side::Top | Side::Bottom => (nl.x + nl.width * lo, nl.x + nl.width * hi),
                Side::Left | Side::Right => (nl.y + nl.height * lo, nl.y + nl.height * hi),
            }
        };
        Faces { top: span(Side::Top), bottom: span(Side::Bottom), left: span(Side::Left), right: span(Side::Right), bottom_entry: !matches!(outline, crate::style::Outline::Captioned { .. }) }
    }
}

fn mid(span: (f64, f64)) -> f64 {
    (span.0 + span.1) / 2.0
}

/// The fewest bends of an orthogonal route from box `a` to box `b` that stays clear of
/// `blocked` and attaches where arrows may: `Some(0)` for a straight line between
/// facing spans, `Some(1)` for an L round one corner, `Some(2)` for a Z through the gap
/// between them, `None` when none of those is clear (the route needs three bends or
/// more, which this does not judge). Each leg is tested with `clearance` off every
/// box in `blocked`: the stub clearance a route keeps off a node (foreign containers
/// are passed shrunk by the difference, since a leg may run just outside them).
fn min_free_bends(a: &NodeLayout, fa: &Faces, b: &NodeLayout, fb: &Faces, blocked: &[ObstacleRect], clearance: f64) -> Option<usize> {
    let clear = |p: (f64, f64), q: (f64, f64)| !blocked.iter().any(|o| o.clips_segment(p.0, p.1, q.0, q.1, clearance));
    let (ax0, ay0, ax1, ay1) = (a.x, a.y, a.x + a.width, a.y + a.height);
    let (bx0, by0, bx1, by1) = (b.x, b.y, b.x + b.width, b.y + b.height);
    let below = ay1 < by0;
    let above = by1 < ay0;
    let right = ax1 < bx0;
    let left = bx1 < ax0;
    // A straight line where the facing spans overlap.
    let overlap = |p: (f64, f64), q: (f64, f64)| (p.0.max(q.0), p.1.min(q.1));
    if below {
        let (o0, o1) = overlap(fa.bottom, fb.top);
        if o1 > o0 && clear(((o0 + o1) / 2.0, ay1), ((o0 + o1) / 2.0, by0)) {
            return Some(0);
        }
    }
    if above && fb.bottom_entry {
        let (o0, o1) = overlap(fa.top, fb.bottom);
        if o1 > o0 && clear(((o0 + o1) / 2.0, ay0), ((o0 + o1) / 2.0, by1)) {
            return Some(0);
        }
    }
    if right || left {
        let (o0, o1) = if right { overlap(fa.right, fb.left) } else { overlap(fa.left, fb.right) };
        if o1 > o0 && clear((if right { ax1 } else { ax0 }, (o0 + o1) / 2.0), (if right { bx0 } else { bx1 }, (o0 + o1) / 2.0)) {
            return Some(0);
        }
    }
    // Where an arrow leaves `a` toward `b` and arrives at `b` from `a`, per axis.
    let (a_out_x, a_y) = if mid(fb.top) > ax1 { (ax1, mid(fa.right)) } else { (ax0, mid(fa.left)) };
    let (a_out_y, a_x) = if mid(fb.left) > ay1 { (ay1, mid(fa.bottom)) } else { (ay0, mid(fa.top)) };
    let (b_in_x, b_y) = if mid(fa.top) > bx1 { (bx1, mid(fb.right)) } else { (bx0, mid(fb.left)) };
    let (b_in_y, b_x, b_in_ok) = if mid(fa.left) > by1 { (by1, mid(fb.bottom), fb.bottom_entry) } else { (by0, mid(fb.top), true) };
    // An L: out of one box along one axis to the other's line, then across.
    let x_apart = b_x < ax0 || b_x > ax1;
    let y_apart = b_y < ay0 || b_y > ay1;
    if x_apart && b_in_ok && (a_y < by0 || a_y > by1) && clear((a_out_x, a_y), (b_x, a_y)) && clear((b_x, a_y), (b_x, b_in_y)) {
        return Some(1);
    }
    if y_apart && (a_x < bx0 || a_x > bx1) && clear((a_x, a_out_y), (a_x, b_y)) && clear((a_x, b_y), (b_in_x, b_y)) {
        return Some(1);
    }
    // A Z through the gap between the boxes, at the gap's middle or either quarter.
    let quarters = |lo: f64, hi: f64| [(lo + hi) / 2.0, lo + (hi - lo) / 4.0, hi - (hi - lo) / 4.0];
    if (below || above) && b_in_ok {
        let (lo, hi) = if below { (ay1, by0) } else { (by1, ay0) };
        for c in quarters(lo, hi) {
            if clear((a_x, a_out_y), (a_x, c)) && clear((a_x, c), (b_x, c)) && clear((b_x, c), (b_x, b_in_y)) {
                return Some(2);
            }
        }
    }
    if right || left {
        let (lo, hi) = if right { (ax1, bx0) } else { (bx1, ax0) };
        for c in quarters(lo, hi) {
            if clear((a_out_x, a_y), (c, a_y)) && clear((c, a_y), (c, b_y)) && clear((c, b_y), (b_in_x, b_y)) {
                return Some(2);
            }
        }
    }
    None
}

fn detect_detours(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    edge_plans: &HashMap<EdgeIndex, EdgeRoutingPlan>,
    out: &mut Vec<Anomaly>,
    tokens: &DesignTokens,
) {
    let mut ids: Vec<&EdgeIndex> = edge_plans.keys().collect();
    ids.sort_by_key(|e| e.index());
    for &e in ids {
        let Some(p) = edge_full_path(compiled, layout, e, &edge_plans[&e]) else { continue };
        if p.len() < 2 {
            continue;
        }
        let (len, span) = path_len_and_span(&p);
        if is_detour(len, span, detour_min_excess(tokens)) {
            let (s, d) = edge_endpoint_ids(compiled, e).map_or((String::from("?"), String::from("?")), |(s, d)| (compiled.graph[s].id.clone(), compiled.graph[d].id.clone()));
            out.push(Anomaly { kind: AnomalyKind::Detour, description: format!("edge '{s}' -> '{d}' runs {len:.0}px for ports {span:.0}px apart") });
        }
    }
}

/// Resolves an edge to its (possibly cycle-reversed) endpoint node ids, for anomaly
/// descriptions — mirrors `routing::resolve_edge_layout`'s reversal handling without
/// needing the laid-out boxes it also returns.
fn edge_endpoint_ids(compiled: &CompiledGraph, edge_idx: EdgeIndex) -> Option<(NodeIndex, NodeIndex)> {
    let (src, dst) = compiled.graph.edge_endpoints(edge_idx)?;
    let edge_data = &compiled.graph[edge_idx];
    Some(if edge_data.reversed { (dst, src) } else { (src, dst) })
}

/// The minimum waypoint count a direct Manhattan path between `plan`'s two faces
/// needs, given where `src_nl`/`dst_nl` actually sit. Zero only for the two face-pairs
/// *and* actually aligned along their shared axis (`Side::Bottom`→`Side::Top` with
/// matching x, `Side::Right`→`Side::Left` with matching y — see
/// `ideal_waypoints_for_faces`'s same-column/same-row branches, the only cases that
/// return no intermediate points at all); two for every other pairing, or an aligned
/// pair whose ports just don't happen to land on the same line, which always needs at
/// least an entry and exit stub corner.
fn min_bend_waypoints(plan: &EdgeRoutingPlan, src_nl: &NodeLayout, dst_nl: &NodeLayout) -> usize {
    use crate::routing::{Side, port_point};
    match (plan.src_side, plan.dst_side) {
        (Side::Bottom, Side::Top) => {
            let (x1, _) = port_point(src_nl, plan.src_side, plan.exit_port);
            let (x2, _) = port_point(dst_nl, plan.dst_side, plan.entry_port);
            if (x1 - x2).abs() < 1.5 { 0 } else { 2 }
        }
        (Side::Right, Side::Left) => {
            let (_, y1) = port_point(src_nl, plan.src_side, plan.exit_port);
            let (_, y2) = port_point(dst_nl, plan.dst_side, plan.entry_port);
            if (y1 - y2).abs() < 1.5 { 0 } else { 2 }
        }
        _ => 2,
    }
}

/// Minimum collinear-overlap length, in px, before two independently-routed edges'
/// segments are treated as "drawn on top of each other" rather than a coincidental
/// hairline touch — the same order of magnitude as a stub clearance, since anything
/// shorter isn't going to read as an overlap at normal zoom.
fn overlap_segment_min_len(tokens: &DesignTokens) -> f64 {
    tokens.px(1.5)
}

/// Above this many edges, the O(E² · segments²) all-pairs scan in
/// `detect_overlapping_edge_paths` is skipped — a safety valve for very large diagrams,
/// not a design value tied to any particular diagram size.
const OVERLAP_SCAN_MAX_EDGES: usize = 400;

/// `Some(true)` if the segment is vertical (within `tol`), `Some(false)` if horizontal,
/// `None` if it's neither (a diagonal segment shouldn't occur in orthogonal routing,
/// but this stays total rather than panicking if one ever does).
fn segment_orientation(a: (f64, f64), b: (f64, f64), tol: f64) -> Option<bool> {
    if (a.0 - b.0).abs() < tol {
        Some(true)
    } else if (a.1 - b.1).abs() < tol {
        Some(false)
    } else {
        None
    }
}

/// How far two segments overlap when they're collinear (both vertical at nearly the
/// same x, or both horizontal at nearly the same y) — zero when they aren't collinear,
/// or are collinear but don't share any span. This is what actually distinguishes two
/// edges that happen to cross at a point (fine, ordinary orthogonal routing) from two
/// edges whose paths run on top of each other for a real stretch (the signature of
/// independently-routed edges — most often two A*-routed ones, which have no awareness
/// of each other's chosen path — visually merging into a single thick, illegible line).
fn collinear_overlap_len(a0: (f64, f64), a1: (f64, f64), b0: (f64, f64), b1: (f64, f64), tol: f64) -> f64 {
    match (segment_orientation(a0, a1, tol), segment_orientation(b0, b1, tol)) {
        (Some(true), Some(true)) if (a0.0 - b0.0).abs() < tol => {
            let (a_lo, a_hi) = (a0.1.min(a1.1), a0.1.max(a1.1));
            let (b_lo, b_hi) = (b0.1.min(b1.1), b0.1.max(b1.1));
            (a_hi.min(b_hi) - a_lo.max(b_lo)).max(0.0)
        }
        (Some(false), Some(false)) if (a0.1 - b0.1).abs() < tol => {
            let (a_lo, a_hi) = (a0.0.min(a1.0), a0.0.max(a1.0));
            let (b_lo, b_hi) = (b0.0.min(b1.0), b0.0.max(b1.0));
            (a_hi.min(b_hi) - a_lo.max(b_lo)).max(0.0)
        }
        _ => 0.0,
    }
}

/// Finds every pair of *different* edges whose routed paths run collinear-overlapping
/// (see [`collinear_overlap_len`]) for at least [`overlap_segment_min_len`], returning
/// `(edge_a, edge_b, worst_overlap_px)` — the gap [`detect_congested_corridor`] leaves
/// uncaught: that check only sees edges Step 4 deliberately grouped into one shared
/// corridor bucket (the `CornerHeuristic` router's own bookkeeping), while the
/// `VisibilityGraphAStar` router picks each edge's path independently with no such
/// bookkeeping at all, so two of its edges can end up drawing on top of each other in
/// open space without either ever being flagged. Shared by [`detect_overlapping_edge_paths`]
/// (reports it) and [`collect_routing_bottlenecks`] (acts on it) so the scan itself
/// isn't duplicated.
fn find_overlapping_edge_pairs(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    edge_plans: &HashMap<EdgeIndex, EdgeRoutingPlan>,
    tokens: &DesignTokens,
) -> Vec<(EdgeIndex, EdgeIndex, f64)> {
    if edge_plans.len() > OVERLAP_SCAN_MAX_EDGES {
        return Vec::new();
    }
    let tol = 1.5;
    let buses = crate::trunk::bus_points(compiled, layout, edge_plans);
    let paths: Vec<(EdgeIndex, Vec<(f64, f64)>)> = edge_plans
        .iter()
        .filter_map(|(&edge_idx, plan)| edge_full_path(compiled, layout, edge_idx, plan).map(|p| (edge_idx, p)))
        .collect();

    let mut pairs = Vec::new();
    for i in 0..paths.len() {
        for j in (i + 1)..paths.len() {
            let (edge_a, path_a) = &paths[i];
            let (edge_b, path_b) = &paths[j];
            // Lines of one bus run on top of each other by design.
            if crate::trunk::one_bus(&buses, *edge_a, *edge_b) {
                continue;
            }
            let mut worst = 0.0_f64;
            let same = |p: (f64, f64), q: (f64, f64)| (p.0 - q.0).abs() < tol && (p.1 - q.1).abs() < tol;
            let port = |p: (f64, f64)| same(p, path_a[0]) || same(p, path_a[path_a.len() - 1]) || same(p, path_b[0]) || same(p, path_b[path_b.len() - 1]);
            for wa in path_a.windows(2) {
                for wb in path_b.windows(2) {
                    // Two arrows forking from, or joining at, one port share their
                    // first or last leg on purpose; two meeting at a bend do not.
                    if (same(wa[0], wb[0]) && port(wa[0])) || (same(wa[1], wb[1]) && port(wa[1])) {
                        continue;
                    }
                    worst = worst.max(collinear_overlap_len(wa[0], wa[1], wb[0], wb[1], tol));
                }
            }
            if worst >= overlap_segment_min_len(tokens) {
                pairs.push((*edge_a, *edge_b, worst));
            }
        }
    }
    pairs
}

/// Reports [`find_overlapping_edge_pairs`]' findings as [`Anomaly`]s. Reuses
/// [`AnomalyKind::CongestedCorridor`] — a real, unbucketed overlap is the same reader-
/// facing problem as a bucketed one, just a different reason it happened.
fn detect_overlapping_edge_paths(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    edge_plans: &HashMap<EdgeIndex, EdgeRoutingPlan>,
    out: &mut Vec<Anomaly>,
    tokens: &DesignTokens,
) {
    for (edge_a, edge_b, worst) in find_overlapping_edge_pairs(compiled, layout, edge_plans, tokens) {
        let Some((sa, da)) = edge_endpoint_ids(compiled, edge_a) else { continue };
        let Some((sb, db)) = edge_endpoint_ids(compiled, edge_b) else { continue };
        out.push(Anomaly {
            kind: AnomalyKind::CongestedCorridor,
            description: format!(
                "edges '{}' -> '{}' and '{}' -> '{}' overlap for {worst:.0}px",
                compiled.graph[sa].id, compiled.graph[da].id, compiled.graph[sb].id, compiled.graph[db].id
            ),
        });
    }
}

/// Flags any edge whose routed path shares its Step-4 corridor bucket (see
/// `EdgeRoutingPlan::corridor_bucket_size`) with more than
/// `tokens.congested_corridor_threshold` siblings — a shared channel with that many
/// parallel lines packed into it reads as a tangle no matter how cleanly each
/// individual edge is routed.
fn detect_congested_corridor(
    compiled: &CompiledGraph,
    edge_plans: &HashMap<EdgeIndex, EdgeRoutingPlan>,
    out: &mut Vec<Anomaly>,
    tokens: &DesignTokens,
) {
    for (&edge_idx, plan) in edge_plans {
        if plan.corridor_bucket_size <= tokens.congested_corridor_threshold {
            continue;
        }
        let Some((s_idx, d_idx)) = edge_endpoint_ids(compiled, edge_idx) else {
            continue;
        };
        let src_id = &compiled.graph[s_idx].id;
        let dst_id = &compiled.graph[d_idx].id;
        out.push(Anomaly {
            kind: AnomalyKind::CongestedCorridor,
            description: format!(
                "edge '{src_id}' -> '{dst_id}' shares a routing corridor with {} other edge(s)",
                plan.corridor_bucket_size - 1
            ),
        });
    }
}

/// Flags any edge whose waypoint count exceeds what its face-pair geometrically needs
/// (see [`min_bend_waypoints`]) by more than `tokens.excessive_bend_slack` — a sign the
/// route had to zigzag around obstacles/other edges rather than take a clean path.
fn detect_excessive_bend(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    edge_plans: &HashMap<EdgeIndex, EdgeRoutingPlan>,
    out: &mut Vec<Anomaly>,
    tokens: &DesignTokens,
) {
    let title_zones = crate::routing::compute_group_title_zones(compiled, layout, tokens);
    for (&edge_idx, plan) in edge_plans {
        let Some((s_idx, d_idx)) = edge_endpoint_ids(compiled, edge_idx) else {
            continue;
        };
        // The search router already takes the fewest bends the obstacles allow; past
        // [`MAX_ROUTE_BENDS`] the obstacles themselves are the problem (a container in
        // the way, no corridor through the tiers), which the layout must fix.
        if plan.searched {
            if let Some(p) = edge_full_path(compiled, layout, edge_idx, plan) {
                let bends = crate::polish::bend_count(&p);
                if bends > MAX_ROUTE_BENDS {
                    let (src_id, dst_id) = (&compiled.graph[s_idx].id, &compiled.graph[d_idx].id);
                    out.push(Anomaly { kind: AnomalyKind::TangledRoute, description: format!("edge '{src_id}' -> '{dst_id}' has {bends} bends (at most {MAX_ROUTE_BENDS})") });
                }
            }
            continue;
        }
        let (Some(src_nl), Some(dst_nl)) =
            (layout.positions.get(&s_idx), layout.positions.get(&d_idx))
        else {
            continue;
        };
        let min_bends = min_bend_waypoints(plan, src_nl, dst_nl);
        // Stepping around a group title costs up to two extra bends and, unlike a
        // node in the way, can't be cleared by widening spacing (the title has a fixed
        // size) — so a title sitting in the corridor between the two endpoints earns
        // that much extra allowance instead of triggering a pointless retry.
        let (cx0, cx1) = (src_nl.x.min(dst_nl.x), (src_nl.x + src_nl.width).max(dst_nl.x + dst_nl.width));
        let (cy0, cy1) = (src_nl.y.min(dst_nl.y), (src_nl.y + src_nl.height).max(dst_nl.y + dst_nl.height));
        let title_detours = title_zones
            .iter()
            .filter(|z| z.min_x < cx1 && z.max_x > cx0 && z.min_y < cy1 && z.max_y > cy0)
            .count();
        if plan.waypoints.len() <= min_bends + tokens.excessive_bend_slack + 2 * title_detours {
            continue;
        }
        let src_id = &compiled.graph[s_idx].id;
        let dst_id = &compiled.graph[d_idx].id;
        out.push(Anomaly {
            kind: AnomalyKind::ExcessiveBend,
            description: format!(
                "edge '{src_id}' -> '{dst_id}' has {} waypoints (expected around {min_bends})",
                plan.waypoints.len()
            ),
        });
    }
}

/// Flags edges whose path crosses the body of their own source or destination node, or
/// doesn't leave/enter it straight out of its face. `detect_edges_through_nodes` can't see
/// this — it deliberately skips an edge's own endpoints, since the exit/entry stub touches
/// them by design.
fn detect_edges_through_own_nodes(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    edge_plans: &HashMap<EdgeIndex, EdgeRoutingPlan>,
    out: &mut Vec<Anomaly>,
) {
    let rect = |nl: &NodeLayout| ObstacleRect { x: nl.x, y: nl.y, w: nl.width, h: nl.height };
    let mut ids: Vec<&EdgeIndex> = edge_plans.keys().collect();
    ids.sort_by_key(|e| e.index());
    for &edge_idx in ids {
        let plan = &edge_plans[&edge_idx];
        let Some((s_idx, d_idx)) = edge_endpoint_ids(compiled, edge_idx) else { continue };
        // A bundled arrow ends at (or starts from) its trunk, not at a face.
        if s_idx == d_idx || plan.junction.is_some() || plan.start.is_some() {
            continue;
        }
        let (Some(src_nl), Some(dst_nl)) = (layout.positions.get(&s_idx), layout.positions.get(&d_idx)) else {
            continue;
        };
        let p1 = port_point(src_nl, plan.src_side, plan.exit_port);
        let p2 = port_point(dst_nl, plan.dst_side, plan.entry_port);
        if !crate::routing::path_respects_faces(
            p1,
            plan.src_side,
            &plan.waypoints,
            p2,
            plan.dst_side,
            &rect(src_nl),
            &rect(dst_nl),
        ) {
            out.push(Anomaly {
                kind: AnomalyKind::EdgeThroughOwnNode,
                description: format!(
                    "edge '{}' -> '{}' doesn't leave/enter its endpoint straight out of the attached face ({:?}->{:?}: {})",
                    compiled.graph[s_idx].id,
                    compiled.graph[d_idx].id,
                    plan.src_side,
                    plan.dst_side,
                    std::iter::once(p1)
                        .chain(plan.waypoints.iter().copied())
                        .chain(std::iter::once(p2))
                        .map(|p| format!("({:.0},{:.0})", p.0, p.1))
                        .collect::<String>()
                ),
            });
        }
    }
}

/// Collects the subset of anomalies that name a specific, actionable node pair —
/// [`compute_reviewed_layout`]'s incremental feedback pass consumes this directly
/// instead of re-deriving it from `Anomaly`'s free-text descriptions.
pub fn collect_routing_bottlenecks(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    edge_plans: &HashMap<EdgeIndex, EdgeRoutingPlan>,
    tokens: &DesignTokens,
) -> Vec<RoutingBottleneck> {
    let mut bottlenecks = Vec::new();
    for (&edge_idx, plan) in edge_plans {
        let Some((s_idx, d_idx)) = edge_endpoint_ids(compiled, edge_idx) else {
            continue;
        };
        let (Some(src_nl), Some(dst_nl)) =
            (layout.positions.get(&s_idx), layout.positions.get(&d_idx))
        else {
            continue;
        };
        let congested = plan.corridor_bucket_size > tokens.congested_corridor_threshold;
        let min_bends = min_bend_waypoints(plan, src_nl, dst_nl);
        let bent = plan.waypoints.len() > min_bends + tokens.excessive_bend_slack;
        if !congested && !bent {
            continue;
        }
        // A flat extra push proportional to how far over the threshold this edge is —
        // enough for `hillclimb::refine`'s incremental nudging to actually open the
        // channel up, not so much it fights the rest of the layout in one jump.
        let overshoot = if congested {
            (plan.corridor_bucket_size - tokens.congested_corridor_threshold) as f64
        } else {
            (plan.waypoints.len() - min_bends - tokens.excessive_bend_slack) as f64
        };
        bottlenecks.push(RoutingBottleneck {
            node_a: s_idx,
            node_b: d_idx,
            extra_gap: tokens.px(2.5) * overshoot,
        });
    }

    // Two edges overlapping in open space (see `find_overlapping_edge_pairs`) most
    // often means whatever nodes bound that shared corridor need more room between
    // them — approximated here by requesting extra clearance between the two edges'
    // same-role endpoints (source-to-source, destination-to-destination), the pair
    // most likely to be sitting in the same rank/column actually causing it.
    for (edge_a, edge_b, worst) in find_overlapping_edge_pairs(compiled, layout, edge_plans, tokens) {
        let (Some((sa, da)), Some((sb, db))) =
            (edge_endpoint_ids(compiled, edge_a), edge_endpoint_ids(compiled, edge_b))
        else {
            continue;
        };
        let extra_gap = tokens.px(2.5) * (worst / overlap_segment_min_len(tokens)).max(1.0);
        if sa != sb {
            bottlenecks.push(RoutingBottleneck { node_a: sa, node_b: sb, extra_gap });
        }
        if da != db {
            bottlenecks.push(RoutingBottleneck { node_a: da, node_b: db, extra_gap });
        }
    }
    bottlenecks
}

fn detect_node_overlaps(compiled: &CompiledGraph, layout: &LayoutResult, out: &mut Vec<Anomaly>) {
    let entries: Vec<_> = layout.positions.iter().collect();
    for i in 0..entries.len() {
        for j in (i + 1)..entries.len() {
            let (idx_a, a) = entries[i];
            let (idx_b, b) = entries[j];
            if rects_overlap(a, b) {
                let id_a = &compiled.graph[*idx_a].id;
                let id_b = &compiled.graph[*idx_b].id;
                out.push(Anomaly {
                    kind: AnomalyKind::NodeOverlap,
                    description: format!("nodes '{id_a}' and '{id_b}' overlap"),
                });
            }
        }
    }
}

fn detect_edges_through_nodes(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    edge_plans: &HashMap<EdgeIndex, EdgeRoutingPlan>,
    out: &mut Vec<Anomaly>,
    tokens: &DesignTokens,
) {
    for (&edge_idx, plan) in edge_plans {
        let Some((src, dst)) = compiled.graph.edge_endpoints(edge_idx) else {
            continue;
        };
        let edge_data = &compiled.graph[edge_idx];
        let (s_idx, d_idx) = if edge_data.reversed {
            (dst, src)
        } else {
            (src, dst)
        };
        let (Some(src_nl), Some(dst_nl)) =
            (layout.positions.get(&s_idx), layout.positions.get(&d_idx))
        else {
            continue;
        };
        // The path as drawn: a trunk member starts at its branch point or ends at its
        // junction, and the trunk carries the rest.
        let p1 = plan.start.unwrap_or_else(|| port_point(src_nl, plan.src_side, plan.exit_port));
        let p2 = plan.junction.unwrap_or_else(|| port_point(dst_nl, plan.dst_side, plan.entry_port));

        for (&other_idx, other_nl) in &layout.positions {
            if other_idx == s_idx || other_idx == d_idx {
                continue;
            }
            let obstacle = ObstacleRect {
                x: other_nl.x,
                y: other_nl.y,
                w: other_nl.width,
                h: other_nl.height,
            };
            if first_clipping_segment(p1, &plan.waypoints, p2, std::slice::from_ref(&obstacle), crate::routing::clip_margin(tokens))
                .is_some()
            {
                let src_id = &compiled.graph[s_idx].id;
                let dst_id = &compiled.graph[d_idx].id;
                let through_id = &compiled.graph[other_idx].id;
                out.push(Anomaly {
                    kind: AnomalyKind::EdgeThroughNode,
                    description: format!(
                        "edge '{src_id}' -> '{dst_id}' cuts through node '{through_id}'"
                    ),
                });
            }
        }
    }
}

fn detect_label_overflow(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    out: &mut Vec<Anomaly>,
    tokens: &DesignTokens,
) {
    for (&idx, nl) in &layout.positions {
        let data = &compiled.graph[idx];
        // Only meaningful when the node's box came from an explicit width/height override —
        // otherwise the box *is* the estimate, so it can never "overflow" itself.
        if data.width.is_none() && data.height.is_none() {
            continue;
        }
        // What the content needs with the override lifted — measured from the text as
        // drawn (explicit title/description included) and the icon actually shown.
        let free = rdg_graph::NodeData { width: None, height: None, ..data.clone() };
        let (natural_w, natural_h) = rdg_layout::estimate_node_box(&free, data.icon.is_some(), 0.0, 0.0, tokens);
        if nl.width + 0.5 < natural_w || nl.height + 0.5 < natural_h {
            out.push(Anomaly {
                kind: AnomalyKind::LabelOverflow,
                description: format!(
                    "node '{}' content needs about {natural_w:.0}x{natural_h:.0}px but its box is {:.0}x{:.0}px",
                    data.id, nl.width, nl.height
                ),
            });
        }
    }
}

fn detect_extreme_aspect_ratio(canvas_w: f64, canvas_h: f64, out: &mut Vec<Anomaly>, tokens: &DesignTokens) {
    if canvas_w <= 0.0 || canvas_h <= 0.0 {
        return;
    }
    let ratio = canvas_w / canvas_h;
    if !(tokens.min_aspect_ratio..=tokens.max_aspect_ratio).contains(&ratio) {
        out.push(Anomaly {
            kind: AnomalyKind::ExtremeAspectRatio,
            description: format!("canvas is {canvas_w:.0}x{canvas_h:.0}px (aspect ratio {ratio:.2}), too lopsided to read as a diagram"),
        });
    }
}

/// Estimates final canvas bounds from a computed layout — good enough for the aspect-ratio
/// check, doesn't need to match a renderer's own margin/padding math exactly.
pub(crate) fn estimate_canvas_bounds(layout: &LayoutResult) -> (f64, f64) {
    let mut max_x = 0.0_f64;
    let mut max_y = 0.0_f64;
    for nl in layout.positions.values() {
        max_x = max_x.max(nl.x + nl.width);
        max_y = max_y.max(nl.y + nl.height);
    }
    (max_x, max_y)
}

/// Whitespace measurements for a computed layout/routing — the numbers behind "arrows
/// too short" and "components too close", so spacing work can be judged by measurement
/// instead of by eye. `None` fields mean there was nothing to measure (no edges, one node).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpacingMetrics {
    /// Shortest final segment (the one carrying the arrowhead) over all non-self-loop edges.
    pub min_arrow_len: Option<f64>,
    /// Smallest edge-to-edge distance between any two node boxes (0 when they touch/overlap).
    pub min_node_gap: Option<f64>,
    /// Smallest distance between two ports sharing one face of one node.
    pub min_port_pitch: Option<f64>,
    /// `from -> to` of the edge behind [`Self::min_arrow_len`], for diagnostics.
    pub min_arrow_edge: Option<String>,
    /// `node.face` behind [`Self::min_port_pitch`], for diagnostics.
    pub min_pitch_face: Option<String>,
    /// Interior segments shorter than `polish_min_jog` (see `polish::micro_jog_segments`).
    pub micro_jogs: usize,
    /// Arrow ends that turn inside the stub clearance, each counted as the fraction of
    /// the clearance its first or last leg falls short by (docs section 55).
    pub short_stubs: f64,
    /// Right-angle crossings between different edges.
    pub crossings: usize,
    /// Crossings within 16px of a bend or an end of either edge — where a reader can't
    /// tell which line turns and which carries on.
    pub crossings_near_bend: usize,
    /// Edge segments running parallel within a lane of a group border for over 24px.
    pub border_hugs: usize,
    /// How tightly those segments hug, summed: 1 for one on the border line itself,
    /// fading to 0 at the band's edge, so a hug on the line counts twice one with room.
    pub hug_tightness: f64,
    /// Bends over all routed edges.
    pub bends: usize,
    /// Bends on the arrows of the flow's main path (`LayoutResult::spine`), which a
    /// reader traces first and expects to run as one line. Counted, not charged: the
    /// straightening holds the path on every fixture but a mesh, and charging it
    /// changed no pick (docs section 16).
    pub spine_bends: usize,
    /// Total routed length, px.
    pub total_len: f64,
    /// Node faces whose nearest port sits more than a port pitch from the face's
    /// midpoint (the mark's midpoint for a captioned node) — an arrow that meets the
    /// box near a corner instead of its middle.
    pub off_centre_faces: usize,
    /// Relationship ends on a table's side off the row they name (docs section 107):
    /// each reads as naming another column.
    pub off_rows: usize,
    /// Arrow ends on a state pill's rounded end more than 20° off square (docs sections
    /// 80 and 108): a glancing touch.
    pub slanted_ends: usize,
    /// Times an edge crosses the border of a group neither of its ends is in — an
    /// arrow cutting through a container it has no business in.
    pub foreign_crossings: usize,
    /// Junctions (a bundle member's start on a fan-out bus, or its end on a fan-in
    /// one) that no other arrow's line runs through: a dot with nothing behind it.
    pub dangling_junctions: usize,
    /// Pairs of legs of different edges running side by side closer than a lane
    /// (see `spread::close_pairs`) — lines a reader can't tell apart.
    pub close_parallels: usize,
    /// One line per close pair (`a -> b | c -> d at Npx for Mpx`), for diagnostics.
    pub close_list: Vec<String>,
    /// Routes with four or more bends — the W and M shapes a reader has to trace.
    pub zigzags: usize,
    /// Routes that loop round the drawing (see [`DETOUR_RATIO`]).
    pub detours: usize,
    /// One line per detour (`a -> b: Npx for Mpx`), for diagnostics.
    pub detour_list: Vec<String>,
    /// Most bends on any one route.
    pub max_bends: usize,
    /// Routes with more bends than the simplest route their two boxes allow (a straight
    /// line, an L or a Z clear of every other node and of every container neither end
    /// is in, see [`min_free_bends`]), and the bends they carry over that. Counted, not
    /// charged: the instrument of docs section 18.
    pub overbent: usize,
    pub excess_bends: usize,
    /// Container room beside its rows: per group, for each row of its direct items
    /// (those whose extents along the flow overlap), the box's extent across the flow
    /// less the row's, times the row's extent along it; summed over the groups, in
    /// thousands of px². The empty quarter beside a narrower tier, measured (docs
    /// section 20).
    pub box_slack: f64,
    /// Room a container's content is pushed right of its title so an arrow from above
    /// clears the text (`LayoutResult::group_title_shift`), summed over the groups, px.
    pub title_room: f64,
    /// Room between a container's top border and its first row beyond the padding,
    /// summed over the containers, px: a band that holds only routing lanes (docs
    /// section 27).
    pub band_room: f64,
    /// Arrows of exactly two bends (a Z) between two nodes whose centres across the
    /// flow differ by less than the node spacing: a slide of one node would make them
    /// straight (docs section 22).
    pub near_straight: usize,
    /// Arrow ends on the wrong face: an exit or entry on a face whose axis is not the
    /// one the two nodes are mainly apart on, or whose side faces away from the other
    /// node (an arrow that leaves a node sideways and turns at once, or comes into a
    /// node from below in a top-down flow, see [`is_hook`]). Counted, not charged: the
    /// instrument of docs section 23.
    pub hooks: usize,
    /// Segments that are neither vertical nor horizontal: a slanted stroke among
    /// orthogonal arrows, which no router means to draw (a plan whose end the renderer
    /// moves onto the icon inside a caption-wide box, with no leg along the face's
    /// normal to absorb the move).
    pub diagonals: usize,
    /// Routes whose length over the Manhattan distance of their ends exceeds that
    /// distance by 30 % or by [`detour_min_excess`], whichever is more: a loop round
    /// a neighbour or a box where the eye expects a short route (docs section 23);
    /// looser than [`is_detour`], which only names a lap of the canvas.
    pub loops: usize,
    /// Pairs of sibling arrows on one face turning opposite ways, and how many of them
    /// turn at different depths (see `siblings`).
    pub sibling_pairs: usize,
    pub unaligned_siblings: usize,
    /// Members of a fan arrow drawn on their own while the rest of the fan joined its
    /// trunk: a ladder the gap had no room for, so one arrow reads as several.
    pub broken_ladders: usize,
}

/// The shortest arrow that reads as one rather than as its own arrowhead on a stub:
/// 2.5 units (20 px), the floor every bundled drawing is held to. A plan with a shorter
/// one is cramped (docs section 108; it was 0.6 of the stub clearance, 14.4 px, laxer
/// than the drawings' own budget).
pub(crate) fn min_arrow(tokens: &DesignTokens) -> f64 {
    tokens.px(2.5)
}

/// Per arrow end on a state pill's rounded end more than 20° off square
/// (`SpacingMetrics::slanted_ends`): a glancing touch, which leaves the reader unsure
/// the arrow meets the state, costs what a crossing does (docs section 108).
const W_SLANTED: f64 = W_CROSSING;

/// How badly a routed diagram reads, as one number: crossings first (worse at a
/// bend or port), then slanted segments, detours, bends, border hugs, jogs, off-centre ports, foreign
/// container crossings, close parallels and length; a plan with ports crushed
/// together or arrows shorter than a stub is marked down outright. Used to choose
/// between the two routers' plans and between candidate layouts.
pub fn plan_score(m: &SpacingMetrics, tokens: &DesignTokens) -> f64 {
    let cramped = m.min_port_pitch.is_some_and(|p| p < 8.0) || m.min_arrow_len.is_some_and(|a| a < min_arrow(tokens));
    W_CROSSING * m.crossings as f64
        + 70.0 * m.crossings_near_bend as f64
        + W_BEND * m.bends as f64
        + 40.0 * m.border_hugs as f64
        + switches::tune("W_TIGHT_HUG", 40.0) * m.hug_tightness
        + 30.0 * m.micro_jogs as f64
        + W_BEND * m.short_stubs
        + 20.0 * m.off_centre_faces as f64
        + switches::tune("W_FOREIGN_JUDGE", 160.0) * m.foreign_crossings as f64
        + switches::tune("W_FOREIGN_JUDGE", 160.0) * m.dangling_junctions as f64
        + 45.0 * m.close_parallels as f64
        + 200.0 * m.detours as f64
        + 300.0 * m.diagonals as f64
        + 150.0 * m.broken_ladders as f64
        + W_SLANTED * m.slanted_ends as f64
        + switches::tune("W_ZIGZAG", 0.0) * m.zigzags as f64
        + switches::tune("W_WORST", 0.0) * m.max_bends.saturating_sub(3) as f64
        + switches::tune("W_EXCESS", 0.0) * m.excess_bends as f64
        + W_LEN * m.total_len
        + if cramped { 1000.0 } else { 0.0 }
}

fn min_opt(cur: Option<f64>, v: f64) -> Option<f64> {
    Some(cur.map_or(v, |c| c.min(v)))
}

fn rect_gap(a: &NodeLayout, b: &NodeLayout) -> f64 {
    let dx = (a.x - (b.x + b.width)).max(b.x - (a.x + a.width)).max(0.0);
    let dy = (a.y - (b.y + b.height)).max(b.y - (a.y + a.height)).max(0.0);
    dx.hypot(dy)
}

/// How close to a group border a leg counts as hugging it.
pub(crate) fn hug_band(tokens: &DesignTokens) -> f64 {
    tokens.channel_pitch() * 1.25
}

/// Bundle junctions no other arrow's line runs through (`SpacingMetrics::dangling_junctions`).
fn dangling_junctions(compiled: &CompiledGraph, layout: &LayoutResult, plans: &HashMap<EdgeIndex, EdgeRoutingPlan>) -> usize {
    let paths: Vec<(EdgeIndex, Vec<(f64, f64)>)> = plans.iter().filter_map(|(e, p)| Some((*e, edge_full_path(compiled, layout, *e, p)?))).collect();
    plans
        .iter()
        .filter_map(|(e, p)| p.start.or(p.junction).map(|j| (*e, j)))
        .filter(|&(e, j)| {
            let near = |p: (f64, f64)| (p.0 - j.0).abs() < 0.5 && (p.1 - j.1).abs() < 0.5;
            !paths.iter().filter(|(o, _)| *o != e).any(|(_, path)| {
                path.windows(2).enumerate().any(|(k, w)| {
                    let on = (w[0].0 - w[1].0).abs() < 0.5 && (w[0].0 - j.0).abs() < 0.5 && j.1 >= w[0].1.min(w[1].1) - 0.5 && j.1 <= w[0].1.max(w[1].1) + 0.5
                        || (w[0].1 - w[1].1).abs() < 0.5 && (w[0].1 - j.1).abs() < 0.5 && j.0 >= w[0].0.min(w[1].0) - 0.5 && j.0 <= w[0].0.max(w[1].0) + 0.5;
                    // Inside the segment, or at a vertex that is not the path's end.
                    on && ((!near(w[0]) && !near(w[1])) || (near(w[0]) && k > 0) || (near(w[1]) && k + 2 < path.len()))
                })
            })
        })
        .count()
}

/// Measures the whitespace of a laid-out, routed diagram. Sequence diagrams (lifeline
/// geometry, no routed edges) yield an empty result.
pub fn spacing_metrics(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    edge_plans: &HashMap<EdgeIndex, EdgeRoutingPlan>,
    tokens: &DesignTokens,
) -> SpacingMetrics {
    let mut m = SpacingMetrics { dangling_junctions: dangling_junctions(compiled, layout, edge_plans), ..Default::default() };
    if layout.sequence_info.is_some() {
        return m;
    }
    for (k, set) in compiled.sets.iter().enumerate() {
        let plans: Vec<&EdgeRoutingPlan> = compiled.graph.edge_indices().filter(|&e| compiled.graph[e].set == Some(k)).filter_map(|e| edge_plans.get(&e)).collect();
        // The trunk member carries neither a junction nor a start; the others join it.
        let joined = plans.iter().filter(|p| p.junction.is_some() || p.start.is_some()).count();
        if joined > 0 {
            m.broken_ladders += set.members.len().saturating_sub(joined + 1);
        }
    }

    let mut ids: Vec<&NodeIndex> = layout.positions.keys().collect();
    ids.sort_by_key(|n| n.index());
    for (i, a) in ids.iter().enumerate() {
        for b in &ids[i + 1..] {
            m.min_node_gap = min_opt(m.min_node_gap, rect_gap(&layout.positions[a], &layout.positions[b]));
        }
    }

    // Micro-jogs and crossings, over every edge's full path in a fixed (EdgeIndex) order.
    let mut edge_ids: Vec<&EdgeIndex> = edge_plans.keys().collect();
    edge_ids.sort_by_key(|e| e.index());
    let (path_edges, paths): (Vec<EdgeIndex>, Vec<Vec<(f64, f64)>>) = edge_ids
        .iter()
        .filter_map(|&&e| edge_full_path(compiled, layout, e, &edge_plans[&e]).map(|p| (e, p)))
        .unzip();
    let min_jog = tokens.polish_min_jog();
    let (pairs, unaligned) = crate::siblings::sibling_turns(compiled, layout, edge_plans);
    m.sibling_pairs = pairs;
    m.unaligned_siblings = unaligned;
    let close = crate::spread::close_pairs_of(compiled, layout, edge_plans, tokens);
    m.close_parallels = close.len();
    for (ea, eb, c) in &close {
        let name = |e: EdgeIndex| compiled.graph.edge_endpoints(e).map_or(String::from("?"), |(s, t)| format!("{} -> {}", compiled.graph[s].id, compiled.graph[t].id));
        m.close_list.push(format!("{} | {} at {:.0}px for {:.0}px near ({:.0},{:.0})", name(*ea), name(*eb), c.dist, c.overlap, c.at.0, c.at.1));
        if switches::debug(Topic::Metrics) {
            eprintln!("close: {}", m.close_list.last().expect("just pushed"));
        }
    }
    let buses = crate::trunk::bus_points(compiled, layout, edge_plans);
    let listed: Vec<(EdgeIndex, &[(f64, f64)])> = path_edges.iter().copied().zip(paths.iter().map(Vec::as_slice)).collect();
    // A bus's shared stretch is drawn once.
    m.total_len -= crate::trunk::overlapped_len(&listed, &buses);
    for (i, j, x) in crate::trunk::crossings_once(&listed, &buses) {
        m.crossings += 1;
        // Every path point is a bend or an end.
        m.crossings_near_bend += usize::from(paths[i].iter().chain(&paths[j]).any(|c| (c.0 - x.0).abs() + (c.1 - x.1).abs() < 16.0));
    }
    for (i, pa) in paths.iter().enumerate() {
        m.bends += pa.len().saturating_sub(2);
        m.max_bends = m.max_bends.max(pa.len().saturating_sub(2));
        if layout.spine.contains(&path_edges[i]) {
            m.spine_bends += pa.len().saturating_sub(2);
        }
        if pa.len() >= 6 {
            m.zigzags += 1;
        }
        let (len, span) = path_len_and_span(pa);
        if is_detour(len, span, detour_min_excess(tokens)) {
            m.detours += 1;
            let name = compiled.graph.edge_endpoints(path_edges[i]).map_or(String::from("?"), |(s, t)| format!("{} -> {}", compiled.graph[s].id, compiled.graph[t].id));
            m.detour_list.push(format!("{name}: {len:.0}px for {span:.0}px"));
        }
        m.total_len += pa.windows(2).map(|w| (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs()).sum::<f64>();
        m.diagonals += pa.windows(2).filter(|w| (w[1].0 - w[0].0).abs() > 1.0 && (w[1].1 - w[0].1).abs() > 1.0).count();
        m.micro_jogs += crate::polish::micro_jog_segments(pa, min_jog).len();
    }
    // Every group a node is in, outermost included.
    let mut node_groups: HashMap<NodeIndex, Vec<usize>> = HashMap::new();
    for (g, members) in compiled.group_nodes.iter().enumerate() {
        let chain: Vec<usize> = std::iter::successors(Some(g), |&p| compiled.group_tree.parent[p]).collect();
        for &n in members {
            node_groups.entry(n).or_default().extend(chain.iter().copied());
        }
    }
    let group_rects = rdg_layout::groups::group_rects(compiled, layout, tokens);
    // Nearly straight: a Z between two nodes whose centres across the flow are less
    // than the default node spacing (36 px, which the metrics do not carry) apart.
    let node_spacing = tokens.px(4.5);
    let lr = layout.layered == Some(rdg_layout::LayoutDirection::LeftToRight);
    for (pe, p) in path_edges.iter().zip(&paths) {
        let plan = &edge_plans[pe];
        if plan.junction.is_some() || plan.start.is_some() || p.len() != 4 {
            continue;
        }
        let Some((es, ed)) = edge_endpoint_ids(compiled, *pe) else { continue };
        let (Some(a), Some(b)) = (layout.positions.get(&es), layout.positions.get(&ed)) else { continue };
        let along_first = (p[0].0 - p[1].0).abs() < 0.5;
        let along_last = (p[2].0 - p[3].0).abs() < 0.5;
        let off = if lr { (a.y + a.height / 2.0) - (b.y + b.height / 2.0) } else { (a.x + a.width / 2.0) - (b.x + b.width / 2.0) };
        if along_first == along_last && off.abs() > 0.5 && off.abs() < node_spacing {
            m.near_straight += 1;
            if switches::debug(Topic::Metrics) {
                eprintln!("near_straight: {} -> {} off by {off:.0}px", compiled.graph[es].id, compiled.graph[ed].id);
            }
        }
    }
    for (pe, p) in path_edges.iter().zip(&paths) {
        let plan = &edge_plans[pe];
        if plan.junction.is_some() || plan.start.is_some() || p.len() < 2 {
            continue;
        }
        let Some((es, ed)) = edge_endpoint_ids(compiled, *pe) else { continue };
        if es == ed {
            continue;
        }
        let (Some(a), Some(b)) = (layout.positions.get(&es), layout.positions.get(&ed)) else { continue };
        // Centres and spans of the marks (a captioned node's box is as wide as its
        // caption; the eye sees the icon), so a column is the icon's column.
        let (fa, fb) = (Faces::of(compiled, es, a, tokens), Faces::of(compiled, ed, b, tokens));
        let mid = |f: &Faces| ((f.top.0 + f.top.1) / 2.0, (f.left.0 + f.left.1) / 2.0);
        let (ca, cb) = (mid(&fa), mid(&fb));
        let (dx, dy) = (cb.0 - ca.0, cb.1 - ca.1);
        let reach = ((fa.top.1 - fa.top.0 + fb.top.1 - fb.top.0) / 2.0 + tokens.stub_clearance(), (fa.left.1 - fa.left.0 + fb.left.1 - fb.left.0) / 2.0 + tokens.stub_clearance());
        // A back edge (against the flow) loops up a side by convention: its side faces
        // are not hooks.
        let back = if lr { dx < -reach.0 } else { dy < -reach.1 };
        let side_ok = |side: Side| back && if lr { matches!(side, Side::Top | Side::Bottom) } else { matches!(side, Side::Left | Side::Right) };
        for (end, side, hook) in [("exit", plan.src_side, is_hook(plan.src_side, (dx, dy), reach) && !side_ok(plan.src_side)), ("entry", plan.dst_side, is_hook(plan.dst_side, (-dx, -dy), reach) && !side_ok(plan.dst_side))] {
            if hook {
                m.hooks += 1;
                if switches::debug(Topic::Metrics) {
                    let why = if dx.abs() < reach.0 { "stacked" } else if dy.abs() < reach.1 { "beside" } else { "facing away" };
                    eprintln!("hook: {} -> {} {end} on {side:?}, {why} ({dx:.0},{dy:.0}){}", compiled.graph[es].id, compiled.graph[ed].id, if plan.searched { " (searched)" } else { "" });
                }
            }
        }
        let (len, span) = path_len_and_span(p);
        if is_loop(len, span, detour_min_excess(tokens)) {
            m.loops += 1;
            if switches::debug(Topic::Metrics) {
                eprintln!("loop: {} -> {} runs {len:.0}px for {span:.0}px", compiled.graph[es].id, compiled.graph[ed].id);
            }
        }
    }
    // Each whole arrow (a trunk member's drawn path is a piece of one) against the
    // simplest route its boxes allow, clear of other nodes and of foreign containers.
    for (pe, p) in path_edges.iter().zip(&paths) {
        let plan = &edge_plans[pe];
        if plan.junction.is_some() || plan.start.is_some() {
            continue;
        }
        let Some((es, ed)) = edge_endpoint_ids(compiled, *pe) else { continue };
        let (Some(a), Some(b)) = (layout.positions.get(&es), layout.positions.get(&ed)) else { continue };
        let own = |n: NodeIndex, g: usize| node_groups.get(&n).is_some_and(|v| v.contains(&g));
        let mut blocked: Vec<ObstacleRect> = layout.positions.iter().filter(|(n, _)| **n != es && **n != ed).map(|(_, nl)| ObstacleRect { x: nl.x, y: nl.y, w: nl.width, h: nl.height }).collect();
        let clearance = tokens.stub_clearance();
        blocked.extend(group_rects.iter().enumerate().filter_map(|(g, r)| r.filter(|_| !own(es, g) && !own(ed, g))).map(|(x, y, w, h)| ObstacleRect { x: x + clearance, y: y + clearance, w: w - 2.0 * clearance, h: h - 2.0 * clearance }));
        let bends = p.len().saturating_sub(2);
        let (fa, fb) = (Faces::of(compiled, es, a, tokens), Faces::of(compiled, ed, b, tokens));
        if let Some(free) = min_free_bends(a, &fa, b, &fb, &blocked, clearance).filter(|&f| f < bends) {
            m.overbent += 1;
            m.excess_bends += bends - free;
            if switches::debug(Topic::Metrics) {
                eprintln!("overbent: {} -> {} has {bends} bends, {free} would do{}", compiled.graph[es].id, compiled.graph[ed].id, if plan.searched { " (searched)" } else { "" });
            }
        }
    }
    m.title_room = layout.group_title_shift.values().sum();
    for (g, rect) in group_rects.iter().enumerate() {
        let Some((_, ry, _, _)) = *rect else { continue };
        let tops = compiled.group_nodes[g].iter().filter_map(|n| layout.positions.get(n)).map(|nl| nl.y).chain(compiled.group_tree.children(g).filter_map(|c| group_rects[c]).map(|r| r.1));
        let Some(first) = tops.fold(None, |m: Option<f64>, y| Some(m.map_or(y, |m| m.min(y)))) else { continue };
        // The padding the title needs; anything more is a band.
        let pad = rdg_layout::groups::group_padding(tokens, &compiled.groups[g], 0.0, 0.0, layout.group_title_wrapped.contains(&g)).top;
        let band = first - ry - pad;
        if band > 1.0 {
            m.band_room += band;
            if switches::debug(Topic::Metrics) {
                eprintln!("band: group {} has {band:.0}px between its top and its first row", compiled.groups[g].id);
            }
        }
    }
    if switches::debug(Topic::Metrics) {
        for (g, shift) in &layout.group_title_shift {
            if *shift > 0.0 {
                eprintln!("title: group {} shifts its content {shift:.0}px{}", compiled.groups[*g].id, if layout.group_title_wrapped.contains(g) { " (title on two lines)" } else { "" });
            }
        }
    }
    // Each group's room outside its rows.
    for (g, (_, _, gw, gh)) in group_rects.iter().enumerate().filter_map(|(i, r)| r.map(|r| (i, r))) {
        // Direct items: own nodes and child groups' boxes, as (x, y, w, h).
        let mut items: Vec<(f64, f64, f64, f64)> = compiled.group_nodes[g].iter().filter_map(|n| layout.positions.get(n)).map(|nl| (nl.x, nl.y, nl.width, nl.height)).collect();
        items.extend(compiled.group_tree.children(g).filter_map(|c| group_rects[c]));
        // Rows: items whose extents along the flow overlap, merged transitively.
        let along = |it: &(f64, f64, f64, f64)| if lr { (it.0, it.0 + it.2) } else { (it.1, it.1 + it.3) };
        items.sort_by(|a, b| along(a).0.total_cmp(&along(b).0));
        let mut rows: Vec<(f64, f64, f64, f64)> = Vec::new();
        let mut row_end = f64::NEG_INFINITY;
        for it in &items {
            let (a0, a1) = along(it);
            if a0 < row_end {
                let r = rows.last_mut().expect("a row is open");
                let (x1, y1) = ((r.0 + r.2).max(it.0 + it.2), (r.1 + r.3).max(it.1 + it.3));
                r.0 = r.0.min(it.0);
                r.1 = r.1.min(it.1);
                r.2 = x1 - r.0;
                r.3 = y1 - r.1;
                row_end = row_end.max(a1);
            } else {
                rows.push(*it);
                row_end = a1;
            }
        }
        // Beside each row: the box's extent across the flow less the row's, times the
        // row's extent along it.
        let beside: f64 = rows.iter().map(|r| if lr { (gh - r.3).max(0.0) * r.2 } else { (gw - r.2).max(0.0) * r.3 }).sum();
        m.box_slack += beside / 1000.0;
        if switches::debug(Topic::Metrics) {
            let widest = rows.iter().map(|r| if lr { r.3 } else { r.2 }).fold(0.0, f64::max);
            let narrowest = rows.iter().map(|r| if lr { r.3 } else { r.2 }).fold(f64::INFINITY, f64::min);
            eprintln!("slack: group {} box {gw:.0}x{gh:.0} rows {} widest {widest:.0} narrowest {narrowest:.0} beside {:.0}k", compiled.groups[g].id, rows.len(), beside / 1000.0);
        }
    }
    for (gi, (gx, gy, gw, gh)) in group_rects.iter().enumerate().filter_map(|(i, r)| r.map(|r| (i, r))) {
        for (pe, p) in path_edges.iter().zip(&paths) {
            let Some((es, ed)) = compiled.graph.edge_endpoints(*pe) else { continue };
            let own = |n: NodeIndex| node_groups.get(&n).is_some_and(|v| v.contains(&gi));
            if own(es) || own(ed) {
                continue;
            }
            let inside = |q: (f64, f64)| q.0 > gx + 0.5 && q.0 < gx + gw - 0.5 && q.1 > gy + 0.5 && q.1 < gy + gh - 0.5;
            for w in p.windows(2) {
                // A segment with an end inside the box crosses its border once; one
                // passing right through, twice.
                let (a, b) = (inside(w[0]), inside(w[1]));
                let through = !a && !b && {
                    let horiz = (w[0].1 - w[1].1).abs() < 0.5;
                    if horiz {
                        w[0].1 > gy && w[0].1 < gy + gh && w[0].0.min(w[1].0) < gx && w[0].0.max(w[1].0) > gx + gw
                    } else {
                        w[0].0 > gx && w[0].0 < gx + gw && w[0].1.min(w[1].1) < gy && w[0].1.max(w[1].1) > gy + gh
                    }
                };
                m.foreign_crossings += usize::from(a != b) + 2 * usize::from(through);
            }
        }
        if switches::debug(Topic::Metrics) {
            eprintln!("group {gi} {:?} rect=({gx:.0},{gy:.0})-({:.0},{:.0})", compiled.groups.get(gi).map(|g| g.id.as_str()).unwrap_or("?"), gx + gw, gy + gh);
        }
        let lines = [(true, gy, gx, gx + gw), (true, gy + gh, gx, gx + gw), (false, gx, gy, gy + gh), (false, gx + gw, gy, gy + gh)];
        for (pe, p) in path_edges.iter().zip(&paths) {
            for w in p.windows(2) {
                let (a, b) = (w[0], w[1]);
                let horiz = (a.1 - b.1).abs() < 0.5;
                for &(lh, at, lo, hi) in &lines {
                    if lh != horiz {
                        continue;
                    }
                    let (c, s0, s1) = if horiz { (a.1, a.0.min(b.0), a.0.max(b.0)) } else { (a.0, a.1.min(b.1), a.1.max(b.1)) };
                    if (c - at).abs() < hug_band(tokens) && s1.min(hi) - s0.max(lo) > tokens.px(3.0) {
                        m.border_hugs += 1;
                        m.hug_tightness += 1.0 - (c - at).abs() / hug_band(tokens);
                        if switches::debug(Topic::Metrics) {
                            let (es, ed) = compiled.graph.edge_endpoints(*pe).map_or(("?", "?"), |(x, y)| (compiled.graph[x].id.as_str(), compiled.graph[y].id.as_str()));
                            eprintln!("hug: {es} -> {ed} segment ({:.0},{:.0})-({:.0},{:.0}) along border at {at:.0} ({}) by {:.0}px", a.0, a.1, b.0, b.1, if horiz { "y" } else { "x" }, (c - at).abs());
                        }
                    }
                }
            }
        }
    }

    let mut face_ports: HashMap<(NodeIndex, crate::routing::Side), Vec<f64>> = HashMap::new();
    for (&edge_idx, plan) in edge_plans {
        let Some((s_idx, d_idx)) = edge_endpoint_ids(compiled, edge_idx) else { continue };
        if s_idx == d_idx {
            continue;
        }
        if let Some(mut pts) = edge_full_path(compiled, layout, edge_idx, plan) {
            // The arrow as drawn: into the outline (a round shape, a logo's halo), not
            // just to the bounding box. The stub is measured to the box, the router's
            // promise: under a caption the drawn line stops a caption's air short of it.
            let stub = pts.as_slice().windows(2).last().map_or(0.0, |w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1));
            if let (Some(last), Some(nl)) = (pts.last_mut(), layout.positions.get(&d_idx)) {
                *last = crate::routing::node_attach_point(compiled, d_idx, nl, plan.dst_side, plan.entry_port, tokens);
            }
            // A leg that turns short of the clearance at either end costs the fraction
            // of a bend it falls short by: a one-bend route that leaves its node by a
            // few pixels reads worse than the two-bend route that leaves it properly.
            if plan.start.is_none() {
                if let [a, b, _, ..] = pts.as_slice() {
                    let first = (b.0 - a.0).hypot(b.1 - a.1);
                    m.short_stubs += (1.0 - first / tokens.stub_clearance()).max(0.0);
                }
            }
            if let [.., a, b] = pts.as_slice() {
                let len = (b.0 - a.0).hypot(b.1 - a.1).max(stub.min(tokens.stub_clearance()));
                if pts.len() > 2 {
                    m.short_stubs += (1.0 - len / tokens.stub_clearance()).max(0.0);
                }
                if m.min_arrow_len.is_none_or(|c| len < c) {
                    let path: Vec<String> = pts.iter().map(|p| format!("({:.0},{:.0})", p.0, p.1)).collect();
                    m.min_arrow_edge = Some(format!(
                        "{} -{:?}->{:?}- {} via {}",
                        compiled.graph[s_idx].id,
                        plan.src_side,
                        plan.dst_side,
                        compiled.graph[d_idx].id,
                        path.join("")
                    ));
                }
                m.min_arrow_len = min_opt(m.min_arrow_len, len);
            }
        }
        // A relationship's end on a table's side names the row it meets (docs section 107).
        for (n, side, frac, port) in [(s_idx, plan.src_side, plan.exit_port, plan.start.is_none()), (d_idx, plan.dst_side, plan.entry_port, plan.junction.is_none())] {
            if let Some(nl) = layout.positions.get(&n).filter(|_| port) {
                m.off_rows += usize::from(!crate::lineup::on_bound_place(compiled, edge_idx, n, side, nl, nl.y + frac * nl.height, tokens));
                let at = if matches!(side, Side::Top | Side::Bottom) { nl.x + frac * nl.width } else { nl.y + frac * nl.height };
                m.slanted_ends += usize::from(crate::lineup::off_square(compiled, n, side, nl, at, tokens));
            }
        }
        // An end on a bus (a bundle member's start or junction) holds no port.
        if plan.start.is_none() {
            face_ports.entry((s_idx, plan.src_side)).or_default().push(plan.exit_port);
        }
        if plan.junction.is_none() {
            face_ports.entry((d_idx, plan.dst_side)).or_default().push(plan.entry_port);
        }
    }
    for ((node, side), mut fracs) in face_ports {
        let Some(nl) = layout.positions.get(&node) else { continue };
        fracs.sort_by(f64::total_cmp);
        let face_len = match side {
            crate::routing::Side::Top | crate::routing::Side::Bottom => nl.width,
            crate::routing::Side::Left | crate::routing::Side::Right => nl.height,
        };
        let outline = crate::style::outline_of(&compiled.graph[node], tokens);
        let (lo, hi) = crate::ortho::port_range(&outline, side, nl);
        // A face that is one point (a diamond's corner) is shared on purpose: arrows
        // forking from or joining at it are not ports crowding each other.
        if hi - lo > 1e-6 {
            for w in fracs.windows(2) {
                let pitch = (w[1] - w[0]) * face_len;
                if m.min_port_pitch.is_none_or(|c| pitch < c) {
                    m.min_pitch_face = Some(format!("{}.{:?}", compiled.graph[node].id, side));
                }
                m.min_port_pitch = min_opt(m.min_port_pitch, pitch);
            }
        }
        let mid = (lo + hi) / 2.0;
        let nearest = fracs.iter().map(|f| (f - mid).abs() * face_len).fold(f64::INFINITY, f64::min);
        if nearest > tokens.min_port_pitch() + 0.5 {
            m.off_centre_faces += 1;
            if switches::debug(Topic::Metrics) {
                eprintln!("offc: {}.{side:?} outline={outline:?} range=({lo:.2},{hi:.2}) ports={fracs:?} nearest={nearest:.0}px face={face_len:.0}", compiled.graph[node].id);
            }
        }
    }
    m
}

/// A spawned candidate's stack: a main thread's, since layout and routing recurse
/// (a spawned thread gets 2 MB by default).
const CANDIDATE_STACK: usize = 8 << 20;

/// The threads one review may use, shared by its nested levels (titles, variants, grids)
/// so that they never add up to more than the limit.
struct Threads {
    serial: bool,
    /// Threads that may still be started beside the ones running.
    spare: AtomicUsize,
}

impl Threads {
    fn new(limit: usize) -> Self {
        Threads { serial: limit <= 1, spare: AtomicUsize::new(limit.saturating_sub(1)) }
    }

    fn take(&self) -> bool {
        self.spare.fetch_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_ok()
    }

    /// `work` on every item, the results in the items' order: at once on the calling
    /// thread and as many more as are spare, or, when serial, each as it is asked for (a
    /// debug trace then reads candidate by candidate, and an error stops the rest).
    fn map<'a, T: Send + 'a, R: Send + 'a>(&self, items: Vec<T>, work: impl Fn(T) -> R + Sync + 'a) -> Box<dyn Iterator<Item = R> + 'a> {
        if self.serial {
            return Box::new(items.into_iter().map(work));
        }
        let count = items.len();
        let queue = Mutex::new(items.into_iter().enumerate());
        let done = Mutex::new(Vec::with_capacity(count));
        let drain = || {
            loop {
                let next = queue.lock().expect("no panic while the queue is held").next();
                let Some((k, item)) = next else { return };
                let result = work(item);
                done.lock().expect("no panic while the results are held").push((k, result));
            }
        };
        std::thread::scope(|scope| {
            for _ in 1..count {
                if !self.take() {
                    break;
                }
                let helper = std::thread::Builder::new().stack_size(CANDIDATE_STACK).spawn_scoped(scope, || {
                    drain();
                    self.spare.fetch_add(1, SeqCst);
                });
                // The system has no thread to give: this thread does the work alone.
                if helper.is_err() {
                    self.spare.fetch_add(1, SeqCst);
                    break;
                }
            }
            drain();
        });
        let mut done = done.into_inner().expect("no panic while the results are held");
        done.sort_unstable_by_key(|&(k, _)| k);
        Box::new(done.into_iter().map(|(_, result)| result))
    }
}

/// One layout attempt's outcome, for the stderr diagnostic the CLI prints.
#[derive(Debug, Clone)]
pub struct PassReport {
    pub attempt: u32,
    pub anomaly_count: usize,
    pub rank_spacing: u32,
    pub node_spacing: u32,
}

/// The result of [`compute_reviewed_layout`]: the best layout/routing found, plus a record
/// of every attempt made.
pub struct ReviewedLayout {
    pub layout: LayoutResult,
    pub edge_plans: HashMap<EdgeIndex, EdgeRoutingPlan>,
    pub passes: Vec<PassReport>,
    /// What the final polish pass changed (empty when polish is disabled).
    pub polish: crate::polish::PolishReport,
}

impl ReviewedLayout {
    /// Anomalies remaining in the final chosen layout (empty if a pass fully cleared).
    pub fn remaining_anomalies(&self, compiled: &CompiledGraph, tokens: &DesignTokens) -> Vec<Anomaly> {
        let (w, h) = estimate_canvas_bounds(&self.layout);
        detect_anomalies(compiled, &self.layout, &self.edge_plans, w, h, tokens)
    }
}

/// Computes a layout, plans its edge routes, and checks both for geometric anomalies —
/// retrying with progressively wider spacing (up to `max_passes` attempts) until a pass
/// comes back clean or the budget runs out, in which case the fewest-anomaly attempt seen
/// is returned. Widening spacing mainly helps [`AnomalyKind::NodeOverlap`] and
/// [`AnomalyKind::EdgeThroughNode`] — [`AnomalyKind::LabelOverflow`] (an explicit size
/// override too small for its content) and [`AnomalyKind::ExtremeAspectRatio`] usually
/// need a YAML change instead, so they may legitimately still be present in the returned
/// report even after every retry; that's the report doing its job, not a bug.
///
/// `decision` (from `rdg_dispatch::dispatch`) selects which layout framework and edge
/// router this runs — sequence diagrams are the one exception, keeping their existing
/// unconditional lifeline layout regardless of what `decision` says, exactly as
/// [`rdg_layout::compute_layout`] itself special-cases them. Widening `rank_spacing`/
/// `node_spacing` on retry generalizes across all three frameworks for free: Sugiyama
/// reads them directly, and the force-directed/fCoSE engines derive their ideal edge
/// length from the same two fields, so one retry mechanism serves every framework
/// without needing framework-specific scaling logic.
///
/// # Errors
///
/// Returns an error only if the underlying layout computation itself fails.
pub fn compute_reviewed_layout(
    compiled: &CompiledGraph,
    base_config: &LayoutConfig,
    max_passes: u32,
    decision: &AlgorithmDecision,
) -> Result<ReviewedLayout> {
    review_on(compiled, base_config, max_passes, decision, &Threads::new(switches::threads()))
}

/// [`compute_reviewed_layout`] on a given number of threads. The candidates are whole
/// drawings that share nothing and are judged in listed order once they are in, so the
/// result does not depend on that number.
fn review_on(compiled: &CompiledGraph, base_config: &LayoutConfig, max_passes: u32, decision: &AlgorithmDecision, threads: &Threads) -> Result<ReviewedLayout> {
    // Tight group titles are a bet settled on the drawing the reader sees: the same run
    // with wide titles, each compacted and finished, and the one that reads better wins
    // (its plan score, the anomalies left, a charge per px of room under titles and one
    // per label with no seat on its own line).
    // Judged before compaction, the bet chose drawings that compaction then made worse.
    // Arrows are lined up (docs section 69) on the winner alone: the pass moves
    // nodes a few px, and a variant that happened to admit more such moves won bets.
    let forced = switches::forced_titles();
    let try_wide = base_config.tight_titles && !compiled.groups.is_empty() && compiled.diagram_type != "sequence" && forced.as_deref() != Some("tight");
    let mut configs = vec![base_config.clone()];
    if try_wide {
        configs.push(LayoutConfig { tight_titles: false, ..base_config.clone() });
    }
    let mut routed = threads.map(configs, |config| compute_reviewed_layout_with(compiled, &config, max_passes, decision, threads));
    let tight = routed.next().expect("the tight titles are always tried")?;
    let Some(wide) = routed.next().transpose()? else {
        return Ok(finish(compiled, tight, decision, true));
    };
    let judge = |r: &Routed| {
        let f = finish(compiled, r.clone(), decision, false);
        let room: f64 = f.layout.group_title_shift.values().sum();
        // What the drawing's labels are left with (docs section 412): one unit per label
        // with no seat on its own line, two when it stands off on a leader.
        let ann = crate::annotate::place_edge_annotations(compiled, &f.layout, &f.edge_plans, &base_config.tokens, crate::annotate::Seat::OnLine);
        let off_line: usize = ann.labels.values().map(|s| if s.leader { 2 } else { usize::from(!s.on_line) }).sum();
        badness(compiled, &f.layout, &f.edge_plans, &base_config.tokens) + W_TITLE_ROOM * room + W_LABEL_OFF_LINE * off_line as f64
    };
    let scores: Vec<f64> = threads.map(vec![&tight, &wide], judge).collect();
    let (bt, bw) = (scores[0], scores[1]);
    if switches::debug(Topic::Groups) {
        eprintln!("titles: tight {bt:.0} against wide {bw:.0}");
    }
    Ok(finish(compiled, if forced.as_deref() == Some("wide") || bw < bt { wide } else { tight }, decision, true))
}

/// A laid-out, routed diagram the review has settled on, before the finishing passes.
#[derive(Clone)]
struct Routed {
    layout: LayoutResult,
    edge_plans: HashMap<EdgeIndex, EdgeRoutingPlan>,
    passes: Vec<PassReport>,
    config: LayoutConfig,
}

/// The routed drawing compacted along the flow and across it (every gap that holds
/// nothing closes to its spacing; the routes keep their shape), kept when the whole
/// judges better. Last of the whole-layout choices but the titles bet, which judges each
/// variant after it, so it only ever shrinks the drawing the other bets settled on.
fn compacted(compiled: &CompiledGraph, routed: Routed, decision: &AlgorithmDecision) -> Routed {
    if switches::no_compact_pass() {
        return routed;
    }
    let Some((layout, edge_plans)) = crate::compact::compact(compiled, &routed.layout, &routed.edge_plans, &routed.config) else {
        return routed;
    };
    let tokens = &routed.config.tokens;
    // The compacted drawing routed afresh as well: the pass moves the routes with
    // their nodes and keeps their shape, but nodes it lined up or brought together may
    // now have a straighter route than the one that was moved with them (docs section
    // 18). Kept when it judges better than the moved routes.
    let rerouted = plan_all_edge_routes(compiled, &layout, decision.routing.algorithm, tokens, 0.0);
    let (moved, fresh) = (badness(compiled, &layout, &edge_plans, tokens), badness(compiled, &layout, &rerouted, tokens));
    if switches::debug(Topic::Compact) {
        eprintln!("  compacted drawing rerouted: {fresh:.0} against {moved:.0}");
    }
    let edge_plans = if fresh < moved { rerouted } else { edge_plans };
    let (now, then) = (badness(compiled, &routed.layout, &routed.edge_plans, tokens), badness(compiled, &layout, &edge_plans, tokens));
    if switches::debug(Topic::Compact) || switches::debug(Topic::Anomalies) {
        // The measures the pass must keep, before and after, and every anomaly of each.
        eprintln!("  compaction of the routed drawing: {then:.0} against {now:.0}");
        for (name, l, p) in [("before", &routed.layout, &routed.edge_plans), ("after", &layout, &edge_plans)] {
            let m = spacing_metrics(compiled, l, p, tokens);
            let (w, h) = estimate_canvas_bounds(l);
            eprintln!("    {name}: crossings={} near_bend={} bends={} spine_bends={} hugs={} close={} jogs={} foreign={} ladders={} len={:.0} canvas={w:.0}x{h:.0}", m.crossings, m.crossings_near_bend, m.bends, m.spine_bends, m.border_hugs, m.close_parallels, m.micro_jogs, m.foreign_crossings, m.broken_ladders, m.total_len);
            for a in detect_anomalies(compiled, l, p, w, h, tokens) {
                eprintln!("    {name}: [{:?}] {}", a.kind, a.description);
            }
        }
    }
    if then < now { Routed { layout, edge_plans, ..routed } } else { routed }
}

/// Arrows lined up (when `line_up`), final polish (small guarded port/waypoint
/// adjustments), whole-pixel geometry, and the canvas margin. Polish runs before
/// `finalize_canvas` (which shifts everything onto the margin) so any geometry it
/// touches is covered by that translation, and before
/// anomalies are re-checked so `--strict` judges the polished result; the snap comes
/// before the canvas shift, which is itself rounded to whole pixels, so the shift can't
/// undo it.
fn finish(compiled: &CompiledGraph, routed: Routed, decision: &AlgorithmDecision, line_up: bool) -> ReviewedLayout {
    let Routed { mut layout, mut edge_plans, passes, config } = routed;
    if line_up {
        crate::lineup::line_up_arrows(compiled, &mut layout, &mut edge_plans, f64::from(config.node_spacing), &config.tokens);
    }
    crate::spread::slide_corner_ends(compiled, &layout, &mut edge_plans, &config.tokens, false);
    let polish = crate::polish::polish(compiled, &mut layout, &mut edge_plans, decision.routing.algorithm, &config.tokens);
    crate::polish::snap_to_pixels(compiled, &mut layout, &mut edge_plans, &config.tokens);
    // Two lines that read as one part, an end under a tile's badge slides up its face, and
    // one at a corner as far in as it can, on the chosen drawing alone (docs sections 131,
    // 414 and 443): the judge's finish leaves them be, so no bet turns on it.
    if line_up {
        crate::spread::part_twins(compiled, &layout, &mut edge_plans, &config.tokens);
        crate::spread::slide_off_badges(compiled, &layout, &mut edge_plans, &config.tokens);
        crate::spread::slide_corner_ends(compiled, &layout, &mut edge_plans, &config.tokens, true);
        crate::tiers::level_tiers(compiled, &mut layout, &mut edge_plans, &config);
        crate::sides::even_sides(compiled, &mut layout, &mut edge_plans, &config);
    }
    // The passes above move nodes and arrows a loop was placed among: it takes its
    // corner again on the finished drawing, on the snapped boxes.
    crate::routing::loop_self_edges(compiled, &layout, &mut edge_plans, &config.tokens);
    crate::canvas::finalize_canvas(compiled, &mut layout, &mut edge_plans, config.margin_x, config.margin_y, &config.tokens);
    ReviewedLayout { layout, edge_plans, passes, polish }
}

/// A layout configuration laid out by the decided framework and routed (sequence
/// diagrams keep their lifeline layout and draw their own messages).
fn lay(compiled: &CompiledGraph, cfg: &LayoutConfig, decision: &AlgorithmDecision) -> Result<(LayoutResult, HashMap<EdgeIndex, EdgeRoutingPlan>)> {
    let layout = if compiled.diagram_type == "sequence" {
        compute_sequence_layout(compiled, cfg)?
    } else {
        match decision.framework {
            LayoutFramework::Sugiyama => compute_layout(compiled, cfg)?,
            LayoutFramework::ForceDirected => compute_force_layout(compiled, cfg)?,
            LayoutFramework::FCose => compute_fcose_layout(compiled, cfg)?,
        }
    };
    let edge_plans = if layout.sequence_info.is_none() {
        plan_all_edge_routes(compiled, &layout, decision.routing.algorithm, &cfg.tokens, 0.0)
    } else {
        HashMap::new()
    };
    Ok((layout, edge_plans))
}

/// The layout bets settled, each on the drawing it ships as (docs section 108): side
/// columns and pass-through lanes (short arrows against crossings through what they run
/// across), the fold, sub-flow tiers and outside siblings set side by side are each
/// tried off whenever the first layout used them, and the best variant by its raw
/// badness, with the second when it stands close ([`FINISH_WITHIN`]), is settled
/// (regridded, retried, compacted) and finished before it is judged. Judged on the
/// freshly routed layout, a bet was won by a drawing the later passes then made worse.
/// `RDG_SIDE`, `RDG_PASS`, `RDG_FOLD` and `RDG_TIERS` force a bet either way.
fn compute_reviewed_layout_with(
    compiled: &CompiledGraph,
    base_config: &LayoutConfig,
    max_passes: u32,
    decision: &AlgorithmDecision,
    threads: &Threads,
) -> Result<Routed> {
    let mut config = base_config.clone();
    if switches::forced_side_columns().as_deref() == Some("off") {
        config.side_columns = false;
    }
    if switches::forced_pass_through().as_deref() == Some("off") {
        config.pass_through = false;
    }
    match switches::forced_fold().as_deref() {
        Some("off") => config.fold = Fold::Straight,
        Some("on") => config.fold = Fold::Fold,
        _ => {}
    }
    if switches::forced_tiers().as_deref() == Some("plain") {
        config.sub_flow_gaps = false;
    }
    let (layout, edge_plans) = lay(compiled, &config, decision)?;
    let used_side = layout.side_columns > 0 && switches::forced_side_columns().as_deref() != Some("on");
    let used_pass = !layout.corridors.is_empty() && switches::forced_pass_through().as_deref() != Some("on");
    // The fold is a bet only when the YAML leaves it to the review (`fold: auto`).
    let used_fold = layout.folded && config.fold == Fold::Auto;
    // Sub-flow gaps inside containers: placement in a flowchart, a bet here, since
    // a tier of services set apart routes better on some drawings and worse on
    // others (measured both ways over the fixtures).
    let used_tiers = config.sub_flow_gaps && !compiled.groups.is_empty() && switches::forced_tiers().as_deref() != Some("wide");
    // Two containers fed from outside their scope set side by side: two regions
    // under one DNS read as a pair, two domains under one gateway may route better
    // stacked (measured both ways over the fixtures, docs section 29).
    let used_outside = layout.outside_siblings;
    // (what the variant turns off, its name, whether the bet was in play).
    type Variant = (fn(&mut LayoutConfig), &'static str, bool);
    let variants: [Variant; 6] = [
        (|c| c.side_columns = false, "no side columns", used_side),
        (|c| c.pass_through = false, "no pass-through", used_pass),
        (|c| (c.side_columns, c.pass_through) = (false, false), "neither", used_side && used_pass),
        (|c| c.fold = Fold::Straight, "no fold", used_fold),
        (|c| c.sub_flow_gaps = false, "plain tiers", used_tiers),
        (|c| c.outside_siblings = false, "stacked siblings", used_outside),
    ];
    // A variant laid out and routed: (its name, config, layout, routes, raw badness).
    type Candidate = (String, LayoutConfig, LayoutResult, HashMap<EdgeIndex, EdgeRoutingPlan>, f64);
    let debug = switches::debug(Topic::Side) || switches::debug(Topic::Corridors);
    // A variant joins the candidates unless its first drawing is one already listed
    // (a bet that changed nothing): it would settle and finish the same way.
    let add = |cands: &mut Vec<Candidate>, seen: &mut Vec<(LayoutResult, f64)>, tries: Vec<(String, LayoutConfig)>| -> Result<()> {
        let laid = threads.map(tries, |(name, cfg)| -> Result<Candidate> {
            let (l, p) = lay(compiled, &cfg, decision)?;
            let raw = badness(compiled, &l, &p, &cfg.tokens);
            Ok((name, cfg, l, p, raw))
        });
        for candidate in laid {
            let (name, cfg, l, p, raw) = candidate?;
            if seen.iter().any(|(d, r)| same_drawing(d, *r, &l, raw)) {
                if debug {
                    eprintln!("layout {name}: the drawing of an earlier variant");
                }
                continue;
            }
            seen.push((l.clone(), raw));
            cands.push((name, cfg, l, p, raw));
        }
        Ok(())
    };
    // The best candidate by its raw badness settled and finished, and the second when
    // its raw badness is within `FINISH_WITHIN` of the best's, each judged against
    // `pick` (finished badness, the routed whole, its name) in listed order.
    let settle_best = |cands: Vec<Candidate>, mut pick: Option<(f64, Routed, String)>| -> Result<(f64, Routed, String)> {
        let mut order: Vec<usize> = (0..cands.len()).collect();
        order.sort_by(|&a, &b| cands[a].4.total_cmp(&cands[b].4).then(a.cmp(&b)));
        let best_raw = cands[order[0]].4;
        order.truncate(FINISHED_VARIANTS);
        order.retain(|&i| cands[i].4 <= best_raw * FINISH_WITHIN);
        let finished = threads.map(cands.into_iter().enumerate().collect(), |(i, (name, cfg, l, p, raw)): (usize, Candidate)| -> Result<Option<(f64, Routed, String)>> {
            if !order.contains(&i) {
                if debug {
                    eprintln!("layout {name}: not finished (raw {raw:.0})");
                }
                return Ok(None);
            }
            let routed = compacted(compiled, settled(compiled, cfg, (l, p), max_passes, decision, threads)?, decision);
            let f = finish(compiled, routed.clone(), decision, false);
            let s = badness(compiled, &f.layout, &f.edge_plans, &routed.config.tokens);
            if debug {
                eprintln!("layout {name}: {s:.0} finished (raw {raw:.0})");
            }
            Ok(Some((s, routed, name)))
        });
        for candidate in finished {
            let Some(c) = candidate? else { continue };
            if pick.as_ref().is_none_or(|b| c.0 < b.0) {
                pick = Some(c);
            }
        }
        Ok(pick.expect("a candidate list is never empty"))
    };
    let raw = badness(compiled, &layout, &edge_plans, &config.tokens);
    let mut seen = vec![(layout.clone(), raw)];
    let mut cands = vec![("as laid out".to_string(), config.clone(), layout, edge_plans, raw)];
    let without = |off: fn(&mut LayoutConfig), from: &LayoutConfig| {
        let mut cfg = from.clone();
        off(&mut cfg);
        cfg
    };
    add(&mut cands, &mut seen, variants.into_iter().filter(|v| v.2).map(|(off, name, _)| (name.to_string(), without(off, &config))).collect())?;
    let pick = settle_best(cands, None)?;
    // Stacking the siblings changes the tiers the other bets are made on: when it
    // wins, the others are tried again on top of it.
    if pick.2 != "stacked siblings" {
        return Ok(pick.1);
    }
    let base = pick.1.config.clone();
    let mut cands = Vec::new();
    let others = variants.into_iter().filter(|v| v.2 && v.1 != "stacked siblings");
    add(&mut cands, &mut seen, others.map(|(off, name, _)| (format!("stacked siblings + {name}"), without(off, &base))).collect())?;
    if cands.is_empty() {
        return Ok(pick.1);
    }
    Ok(settle_best(cands, Some(pick))?.1)
}

/// Two first drawings of the bets are one drawing: the same raw score, every node in
/// the same box, the same lanes and side columns.
fn same_drawing(a: &LayoutResult, sa: f64, b: &LayoutResult, sb: f64) -> bool {
    let boxes = |l: &LayoutResult| {
        let mut v: Vec<_> = l.positions.iter().map(|(n, p)| (n.index(), p.x.to_bits(), p.y.to_bits(), p.width.to_bits(), p.height.to_bits())).collect();
        v.sort_unstable();
        v
    };
    sa.to_bits() == sb.to_bits()
        && (a.side_columns, a.folded, a.outside_siblings) == (b.side_columns, b.folded, b.outside_siblings)
        && a.corridors == b.corridors
        && boxes(a) == boxes(b)
}

/// One layout configuration settled: routed on the neighbouring grids too, laid out
/// wider while anomalies remain, then tried wider or tighter as a whole. `first` is the
/// configuration's own first layout and routes.
fn settled(
    compiled: &CompiledGraph,
    mut config: LayoutConfig,
    first: (LayoutResult, HashMap<EdgeIndex, EdgeRoutingPlan>),
    max_passes: u32,
    decision: &AlgorithmDecision,
    threads: &Threads,
) -> Result<Routed> {
    let mut passes = Vec::new();
    let mut best: Option<(LayoutResult, HashMap<EdgeIndex, EdgeRoutingPlan>, usize)> = None;
    let mut first = Some(first);
    for attempt in 1..=max_passes.max(1) {
        let (layout, edge_plans) = match first.take() {
            Some(f) => f,
            None => lay(compiled, &config, decision)?,
        };
        // The search's grid is noisy at the pixel scale (docs section 17): the chosen
        // layout is routed on the grids two px either way as well, and the routed
        // whole that judges best stands. `RDG_REGRID=off` keeps the one grid.
        let edge_plans = if switches::regrid_off() || layout.sequence_info.is_some() {
            edge_plans
        } else {
            let mut best = (badness(compiled, &layout, &edge_plans, &config.tokens), edge_plans);
            let regridded = threads.map(vec![-2.0, 2.0], |offset| {
                let plans = plan_all_edge_routes(compiled, &layout, decision.routing.algorithm, &config.tokens, offset);
                (badness(compiled, &layout, &plans, &config.tokens), plans)
            });
            for grid in regridded {
                if grid.0 < best.0 {
                    best = grid;
                }
            }
            best.1
        };
        let (canvas_w, canvas_h) = estimate_canvas_bounds(&layout);
        let anomalies = detect_anomalies(compiled, &layout, &edge_plans, canvas_w, canvas_h, &config.tokens);
        let count = anomalies.iter().filter(|a| retryable(a)).count();
        if switches::debug(Topic::Anomalies) {
            for a in &anomalies {
                eprintln!("  pass {attempt}: [{:?}] {}", a.kind, a.description);
            }
        }

        // Incremental routing-feedback nudge: force-directed/fCoSE attempts only —
        // `hillclimb::refine` (the incremental local-search nudger this pushes into via
        // `refine_positions`) doesn't run in the Sugiyama path at all (it has its own
        // `straighten_layers` stabilizer instead; see `hillclimb`'s own module doc), so
        // a per-pair clearance request has nothing to act on there. Cheap relative to a
        // full retry pass above: it starts from this attempt's own positions rather
        // than recomputing layout from scratch, which is what keeps it "incremental" —
        // only kept if it strictly reduces this attempt's anomaly count.
        let (layout, edge_plans, count) = if count > 0
            && matches!(decision.framework, LayoutFramework::ForceDirected | LayoutFramework::FCose)
        {
            let bottlenecks = collect_routing_bottlenecks(compiled, &layout, &edge_plans, &config.tokens);
            if bottlenecks.is_empty() {
                (layout, edge_plans, count)
            } else {
                let mut extra_clearance = HashMap::new();
                for b in &bottlenecks {
                    request_extra_clearance(&mut extra_clearance, b.node_a, b.node_b, b.extra_gap);
                }
                let mut nudged_positions = layout.positions.clone();
                refine_positions(&mut nudged_positions, compiled, &config.tokens, &extra_clearance);
                // The nudge moves nodes only: group sizing, title shifts and the flow
                // direction carry over.
                let nudged_layout = LayoutResult { positions: nudged_positions, ..layout.clone() };
                let nudged_edge_plans =
                    plan_all_edge_routes(compiled, &nudged_layout, decision.routing.algorithm, &config.tokens, 0.0);
                let (nw, nh) = estimate_canvas_bounds(&nudged_layout);
                let nudged_count =
                    detect_anomalies(compiled, &nudged_layout, &nudged_edge_plans, nw, nh, &config.tokens).iter().filter(|a| retryable(a)).count();
                if nudged_count < count {
                    (nudged_layout, nudged_edge_plans, nudged_count)
                } else {
                    (layout, edge_plans, count)
                }
            }
        } else {
            (layout, edge_plans, count)
        };

        passes.push(PassReport {
            attempt,
            anomaly_count: count,
            rank_spacing: config.rank_spacing,
            node_spacing: config.node_spacing,
        });

        let is_better = best
            .as_ref()
            .is_none_or(|(_, _, best_count)| count < *best_count);
        if is_better {
            best = Some((layout, edge_plans, count));
        }
        if count == 0 {
            break;
        }

        let factor = config.tokens.retry_spacing_factor;
        scale_spacing(&mut config, factor);
    }

    let (mut layout, mut edge_plans, count) = best.expect("the loop always runs at least one pass");
    // The retries above widen on anomalies only. The result gets up to two more tries,
    // each kept when the whole routed layout judges better: wider, when it is clean but
    // over its crossing ceiling (more than half the edge count), since a wider spacing
    // often routes with fewer crossings when the tight one merely avoided an overlap;
    // and tighter, when it is clean, since the same routes on a smaller page read better.
    let crossings = spacing_metrics(compiled, &layout, &edge_plans, &config.tokens).crossings;
    let factor = config.tokens.retry_spacing_factor;
    let wider = (passes.len() as u32) < max_passes.max(1) && crossings * 2 > compiled.graph.edge_count() && !switches::no_quality_retry();
    let tighter = count == 0 && !switches::no_compaction();
    for (scale, why) in [(factor, "quality retry"), (1.0 / factor, "compaction")] {
        if (scale > 1.0 && !wider) || (scale < 1.0 && !tighter) {
            continue;
        }
        let mut cfg = config.clone();
        scale_spacing(&mut cfg, scale);
        let Ok((l2, p2)) = lay(compiled, &cfg, decision) else { continue };
        let (now, then) = (badness(compiled, &layout, &edge_plans, &config.tokens), badness(compiled, &l2, &p2, &cfg.tokens));
        if switches::debug(Topic::Anomalies) {
            eprintln!("  {why}: {then:.0} against {now:.0} (rank_spacing={}, node_spacing={})", cfg.rank_spacing, cfg.node_spacing);
        }
        if then < now {
            let (w, h) = estimate_canvas_bounds(&l2);
            let count = detect_anomalies(compiled, &l2, &p2, w, h, &cfg.tokens).iter().filter(|a| retryable(a)).count();
            passes.push(PassReport { attempt: passes.len() as u32 + 1, anomaly_count: count, rank_spacing: cfg.rank_spacing, node_spacing: cfg.node_spacing });
            layout = l2;
            edge_plans = p2;
            config = cfg;
        }
    }
    Ok(Routed { layout, edge_plans, passes, config })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_side_face_of_a_stacked_pair_is_a_hook_and_a_back_edge_is_not_judged_here() {
        use crate::routing::Side;
        let reach = (60.0, 60.0);
        // b straight under a, 40 px off its column: side faces hook, the bottom does not.
        assert!(super::is_hook(Side::Left, (40.0, 300.0), reach));
        assert!(super::is_hook(Side::Right, (40.0, 300.0), reach));
        assert!(!super::is_hook(Side::Bottom, (40.0, 300.0), reach));
        // The top faces away from a target below.
        assert!(super::is_hook(Side::Top, (40.0, 300.0), reach));
        // Clear of each other on both axes: either facing face takes an L.
        assert!(!super::is_hook(Side::Right, (200.0, 300.0), reach));
        assert!(!super::is_hook(Side::Bottom, (200.0, 300.0), reach));
        assert!(super::is_hook(Side::Left, (200.0, 300.0), reach));
        // Side by side: the top and bottom faces hook.
        assert!(super::is_hook(Side::Bottom, (300.0, 10.0), reach));
        assert!(!super::is_hook(Side::Right, (300.0, 10.0), reach));
    }

    use super::*;

    #[test]
    fn aspect_penalty_is_zero_on_a_page_and_grows_with_the_ratio() {
        assert_eq!(aspect_penalty(800.0, 1000.0), 0.0);
        assert_eq!(aspect_penalty(1600.0, 1000.0), 0.0);
        let strip = aspect_penalty(300.0, 1000.0);
        let ribbon = aspect_penalty(4000.0, 1000.0);
        assert!(strip > 0.0 && ribbon > 0.0);
        // Twice as tall again costs the same again (the log of the ratio).
        assert!((aspect_penalty(150.0, 1000.0) - 2.0 * strip).abs() < 1e-9);
    }
    use rdg_graph::build_graph;
    use rdg_layout::NodeLayout as NL;
    use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};
    use std::collections::HashMap as Map;

    fn dispatch_for(compiled: &CompiledGraph) -> AlgorithmDecision {
        let tokens = DesignTokens::default();
        rdg_dispatch::dispatch(&rdg_dispatch::analyze(compiled, &tokens), &tokens)
    }

    #[test]
    fn candidates_come_back_in_their_order_whichever_ends_first() {
        // The first item ends only once the last has: results in finishing order would
        // put it last.
        let last_done = std::sync::Barrier::new(2);
        let out: Vec<usize> = Threads::new(2)
            .map(vec![0, 1, 2], |k| {
                if k != 1 {
                    last_done.wait();
                }
                k * 10
            })
            .collect();
        assert_eq!(out, [0, 10, 20]);
    }

    #[test]
    fn nested_candidates_never_run_on_more_threads_than_the_limit() {
        let threads = Threads::new(3);
        let (running, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let sums: Vec<usize> = threads
            .map((0..4).collect(), |a: usize| {
                threads
                    .map((0..4).collect(), |b: usize| {
                        most.fetch_max(running.fetch_add(1, SeqCst) + 1, SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(2));
                        running.fetch_sub(1, SeqCst);
                        a * b
                    })
                    .sum()
            })
            .collect();
        assert_eq!(sums, [0, 6, 12, 18]);
        assert!((2..=3).contains(&most.load(SeqCst)), "{most:?} at once");
    }

    #[test]
    fn a_review_on_threads_settles_on_the_serial_drawing() {
        let yaml = include_str!("../../../examples/kubernetes_cluster/kubernetes_cluster.yaml");
        let compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        let config = LayoutConfig::default();
        let review = |limit| {
            let r = review_on(&compiled, &config, config.tokens.max_review_passes, &dispatch_for(&compiled), &Threads::new(limit)).unwrap();
            let mut boxes: Vec<String> = r.layout.positions.iter().map(|(n, b)| format!("{} {b:?}", compiled.graph[*n].id)).collect();
            boxes.sort();
            let routes: Vec<String> = compiled.edge_order.iter().map(|e| format!("{:?}", r.edge_plans.get(e))).collect();
            (boxes, routes, format!("{:?}", r.passes))
        };
        let serial = review(1);
        assert!(!serial.1.is_empty());
        assert_eq!(review(8), serial);
    }

    fn payload_two_nodes() -> DiagramPayload {
        DiagramPayload {
            nodes: vec![
                NodeDef {
                    id: "a".into(),
                    label: "A".into(),
                    ..Default::default()
                },
                NodeDef {
                    id: "b".into(),
                    label: "B".into(),
                    ..Default::default()
                },
            ],
            edges: vec![EdgeDef {
                from: "a".into(),
                to: "b".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn test_no_anomalies_on_a_normal_layout() {
        let payload = payload_two_nodes();
        let compiled = build_graph(&payload).unwrap();
        let decision = dispatch_for(&compiled);
        let reviewed =
            compute_reviewed_layout(&compiled, &LayoutConfig::default(), LayoutConfig::default().tokens.max_review_passes, &decision)
                .unwrap();
        assert!(reviewed.remaining_anomalies(&compiled, &LayoutConfig::default().tokens).is_empty());
        // A clean first pass never retries wider; the one pass it may add is the
        // tighter try, kept when it reads as well.
        let first = reviewed.passes[0].rank_spacing;
        assert!(
            reviewed.passes.len() <= 2 && reviewed.passes.iter().all(|p| p.anomaly_count == 0 && p.rank_spacing <= first),
            "a clean first pass shouldn't retry: {:?}",
            reviewed.passes
        );
    }

    #[test]
    fn test_detects_forced_node_overlap() {
        let compiled = build_graph(&payload_two_nodes()).unwrap();
        let idx_a = compiled.node_map["a"];
        let idx_b = compiled.node_map["b"];
        let mut positions = Map::new();
        positions.insert(
            idx_a,
            NL {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 50.0,
            },
        );
        positions.insert(
            idx_b,
            NL {
                x: 50.0,
                y: 10.0,
                width: 100.0,
                height: 50.0,
            },
        );
        let layout = LayoutResult {
            positions,
            ..Default::default()
        };
        let anomalies = detect_anomalies(&compiled, &layout, &Map::new(), 200.0, 100.0, &DesignTokens::default());
        assert!(anomalies.iter().any(|a| a.kind == AnomalyKind::NodeOverlap));
    }

    #[test]
    fn test_detects_label_overflow_only_with_explicit_override() {
        let mut payload = payload_two_nodes();
        payload.nodes[0].width = Some(5.0);
        payload.nodes[0].height = Some(5.0);
        let compiled = build_graph(&payload).unwrap();
        let decision = dispatch_for(&compiled);
        let reviewed = compute_reviewed_layout(&compiled, &LayoutConfig::default(), 1, &decision).unwrap();
        let anomalies = reviewed.remaining_anomalies(&compiled, &LayoutConfig::default().tokens);
        assert!(
            anomalies
                .iter()
                .any(|a| a.kind == AnomalyKind::LabelOverflow)
        );
    }

    #[test]
    fn a_long_chain_folds_as_the_yaml_says() {
        // A twelve-step chain is a strip: `fold: straight` keeps it one column and
        // `fold: fold` folds it, whichever the review would judge better (docs section 109).
        for (fold, folded) in [("straight", false), ("fold", true)] {
            let nodes: Vec<String> = (0..12).map(|i| format!("{{id: s{i}}}")).collect();
            let edges: Vec<String> = (0..11).map(|i| format!("{{from: s{i}, to: s{}}}", i + 1)).collect();
            let yaml = format!("fold: {fold}\nnodes: [{}]\nedges: [{}]\n", nodes.join(", "), edges.join(", "));
            let payload = DiagramPayload::from_yaml(&yaml).unwrap();
            let compiled = build_graph(&payload).unwrap();
            let config = LayoutConfig { fold: payload.fold, ..LayoutConfig::default() };
            let reviewed = compute_reviewed_layout(&compiled, &config, 1, &dispatch_for(&compiled)).unwrap();
            assert_eq!(reviewed.layout.folded, folded, "fold: {fold}");
        }
    }

    #[test]
    fn test_no_label_overflow_without_override() {
        let compiled = build_graph(&payload_two_nodes()).unwrap();
        let decision = dispatch_for(&compiled);
        let reviewed = compute_reviewed_layout(&compiled, &LayoutConfig::default(), 1, &decision).unwrap();
        let anomalies = reviewed.remaining_anomalies(&compiled, &LayoutConfig::default().tokens);
        assert!(
            !anomalies
                .iter()
                .any(|a| a.kind == AnomalyKind::LabelOverflow)
        );
    }

    #[test]
    fn a_bend_on_the_main_path_is_counted() {
        // a over b, b set to the right, the route stepping across between them: two
        // bends, which count as spine bends only when the arrow is on the spine.
        let compiled = build_graph(&payload_two_nodes()).unwrap();
        let (idx_a, idx_b) = (compiled.node_map["a"], compiled.node_map["b"]);
        let mut positions = Map::new();
        positions.insert(idx_a, NL { x: 0.0, y: 0.0, width: 60.0, height: 40.0 });
        positions.insert(idx_b, NL { x: 200.0, y: 100.0, width: 60.0, height: 40.0 });
        let edge = compiled.edge_order[0];
        let plan = EdgeRoutingPlan {
            src_side: crate::routing::Side::Bottom,
            dst_side: crate::routing::Side::Top,
            exit_port: 0.5,
            entry_port: 0.5,
            channel_y: 0.0,
            corridor_x: 0.0,
            waypoints: vec![(30.0, 70.0), (230.0, 70.0)],
            corridor_bucket_size: 1,
            searched: true,
            junction: None,
            start: None,
        };
        let plans: Map<_, _> = [(edge, plan)].into_iter().collect();
        let tokens = DesignTokens::default();
        let plain = spacing_metrics(&compiled, &LayoutResult { positions: positions.clone(), ..Default::default() }, &plans, &tokens);
        let on_spine = spacing_metrics(&compiled, &LayoutResult { positions, spine: vec![edge], ..Default::default() }, &plans, &tokens);
        assert_eq!((plain.bends, plain.spine_bends), (2, 0));
        assert_eq!((on_spine.bends, on_spine.spine_bends), (2, 2));
    }

    #[test]
    fn a_slanted_segment_is_counted_and_charged() {
        // A side exit with no leg along its face's normal, the target straight below:
        // the drawn stroke is slanted, which the score must see.
        let compiled = build_graph(&payload_two_nodes()).unwrap();
        let (idx_a, idx_b) = (compiled.node_map["a"], compiled.node_map["b"]);
        let mut positions = Map::new();
        positions.insert(idx_a, NL { x: 0.0, y: 0.0, width: 60.0, height: 40.0 });
        positions.insert(idx_b, NL { x: 0.0, y: 200.0, width: 60.0, height: 40.0 });
        let edge = compiled.edge_order[0];
        let plan = |src_side, waypoints| EdgeRoutingPlan {
            src_side,
            dst_side: crate::routing::Side::Top,
            exit_port: 0.5,
            entry_port: 0.5,
            channel_y: 0.0,
            corridor_x: 0.0,
            waypoints,
            corridor_bucket_size: 1,
            searched: true,
            junction: None,
            start: None,
        };
        let tokens = DesignTokens::default();
        let layout = LayoutResult { positions, ..Default::default() };
        let slanted: Map<_, _> = [(edge, plan(crate::routing::Side::Left, vec![]))].into_iter().collect();
        let straight: Map<_, _> = [(edge, plan(crate::routing::Side::Bottom, vec![]))].into_iter().collect();
        let (bad, good) = (spacing_metrics(&compiled, &layout, &slanted, &tokens), spacing_metrics(&compiled, &layout, &straight, &tokens));
        assert_eq!((bad.diagonals, good.diagonals), (1, 0));
        assert!(plan_score(&bad, &tokens) >= plan_score(&good, &tokens) + 300.0);
    }

    #[test]
    fn a_leg_that_turns_inside_the_stub_clearance_costs_its_shortfall() {
        // The same one-bend route, up from a's top and right into b's left face, with
        // b's port 10 px above a and then 30 px above it: the longer stub costs a
        // little length and the shorter one most of a bend (docs section 55).
        let compiled = build_graph(&payload_two_nodes()).unwrap();
        let (idx_a, idx_b) = (compiled.node_map["a"], compiled.node_map["b"]);
        let edge = compiled.edge_order[0];
        let tokens = DesignTokens::default();
        let judge = |b_y: f64| {
            let mut positions = Map::new();
            positions.insert(idx_a, NL { x: 0.0, y: 0.0, width: 60.0, height: 40.0 });
            positions.insert(idx_b, NL { x: 300.0, y: b_y, width: 60.0, height: 40.0 });
            let plan = EdgeRoutingPlan {
                src_side: crate::routing::Side::Top,
                dst_side: crate::routing::Side::Left,
                exit_port: 0.5,
                entry_port: 0.5,
                channel_y: 0.0,
                corridor_x: 0.0,
                waypoints: vec![(30.0, b_y + 20.0)],
                corridor_bucket_size: 1,
                searched: true,
                junction: None,
                start: None,
            };
            let plans: Map<_, _> = [(edge, plan)].into_iter().collect();
            spacing_metrics(&compiled, &LayoutResult { positions, ..Default::default() }, &plans, &tokens)
        };
        let (short, long) = (judge(-30.0), judge(-50.0));
        assert!((short.short_stubs - (1.0 - 10.0 / tokens.stub_clearance())).abs() < 1e-9, "{}", short.short_stubs);
        assert_eq!(long.short_stubs, 0.0);
        assert_eq!((short.bends, long.bends), (1, 1));
        assert!(plan_score(&short, &tokens) > plan_score(&long, &tokens));
    }

    #[test]
    fn test_extreme_aspect_ratio_flagged() {
        let mut anomalies = Vec::new();
        detect_extreme_aspect_ratio(2000.0, 50.0, &mut anomalies, &DesignTokens::default());
        assert_eq!(anomalies.len(), 1);
        assert_eq!(anomalies[0].kind, AnomalyKind::ExtremeAspectRatio);
    }

    #[test]
    fn test_sane_aspect_ratio_not_flagged() {
        let mut anomalies = Vec::new();
        detect_extreme_aspect_ratio(800.0, 600.0, &mut anomalies, &DesignTokens::default());
        assert!(anomalies.is_empty());
    }

    /// Three nodes in one column, a over b over c, and one edge a -> c.
    fn column_of_three() -> (CompiledGraph, LayoutResult) {
        let payload = DiagramPayload {
            nodes: vec![
                NodeDef {
                    id: "a".into(),
                    label: "A".into(),
                    ..Default::default()
                },
                NodeDef {
                    id: "b".into(),
                    label: "B".into(),
                    ..Default::default()
                },
                NodeDef {
                    id: "c".into(),
                    label: "C".into(),
                    ..Default::default()
                },
            ],
            edges: vec![EdgeDef {
                from: "a".into(),
                to: "c".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let compiled = build_graph(&payload).unwrap();
        let idx_a = compiled.node_map["a"];
        let idx_b = compiled.node_map["b"];
        let idx_c = compiled.node_map["c"];
        let mut positions = Map::new();
        positions.insert(
            idx_a,
            NL {
                x: 0.0,
                y: 0.0,
                width: 60.0,
                height: 40.0,
            },
        );
        positions.insert(
            idx_b,
            NL {
                x: 0.0,
                y: 60.0,
                width: 60.0,
                height: 40.0,
            },
        );
        positions.insert(
            idx_c,
            NL {
                x: 0.0,
                y: 120.0,
                width: 60.0,
                height: 40.0,
            },
        );
        let layout = LayoutResult {
            positions,
            ..Default::default()
        };
        (compiled, layout)
    }

    #[test]
    fn test_edge_through_unrelated_node_detected() {
        // a -> c routed straight through b, which sits directly between them.
        let (compiled, layout) = column_of_three();
        let edge_idx = compiled.edge_order[0];
        let mut edge_plans = Map::new();
        edge_plans.insert(
            edge_idx,
            EdgeRoutingPlan {
                src_side: crate::routing::Side::Bottom,
                dst_side: crate::routing::Side::Top,
                exit_port: 0.5,
                entry_port: 0.5,
                channel_y: 0.0,
                corridor_x: 0.0,
                waypoints: vec![],
                corridor_bucket_size: 1,
                searched: false,
                junction: None,
                start: None,
            },
        );
        let anomalies = detect_anomalies(&compiled, &layout, &edge_plans, 60.0, 160.0, &DesignTokens::default());
        assert!(
            anomalies
                .iter()
                .any(|a| a.kind == AnomalyKind::EdgeThroughNode)
        );
    }

    #[test]
    fn the_simplest_free_route_is_a_line_an_l_or_a_z_and_never_enters_under_a_caption() {
        let compiled = build_graph(&payload_two_nodes()).unwrap();
        let (ia, ib) = (compiled.node_map["a"], compiled.node_map["b"]);
        let tokens = DesignTokens::default();
        let plain = |x: f64, y: f64| NL { x, y, width: 60.0, height: 40.0 };
        let faces = |n, nl: &NL| Faces::of(&compiled, n, nl, &tokens);
        let block = |x: f64, y: f64| ObstacleRect { x, y, w: 60.0, h: 40.0 };
        // b under a: a straight line; a wall across the whole gap: three bends or more.
        let (a, b) = (plain(0.0, 0.0), plain(0.0, 200.0));
        assert_eq!(min_free_bends(&a, &faces(ia, &a), &b, &faces(ib, &b), &[], 6.0), Some(0));
        assert_eq!(min_free_bends(&a, &faces(ia, &a), &b, &faces(ib, &b), &[ObstacleRect { x: -500.0, y: 100.0, w: 1000.0, h: 40.0 }], 6.0), None);
        // b to the lower right: an L round the corner; both corners blocked: a Z
        // through the gap between them.
        let b = plain(200.0, 200.0);
        assert_eq!(min_free_bends(&a, &faces(ia, &a), &b, &faces(ib, &b), &[], 6.0), Some(1));
        let b = plain(80.0, 200.0);
        assert_eq!(min_free_bends(&a, &faces(ia, &a), &b, &faces(ib, &b), &[block(90.0, 0.0), block(0.0, 160.0)], 6.0), Some(2));
        // b above a and captioned (an icon under a caption): no straight line up into
        // its bottom, and from a's own column no L or Z reaches another face.
        // The drawn shape is resolved from the theme before layout; here it is set.
        let mut captioned = build_graph(&payload_two_nodes()).unwrap();
        let (ca, cb) = (captioned.node_map["a"], captioned.node_map["b"]);
        captioned.graph[cb].shape = Some("icon".into());
        let (a, b) = (plain(0.0, 200.0), NL { x: 0.0, y: 0.0, width: 60.0, height: 70.0 });
        let fb = Faces::of(&captioned, cb, &b, &tokens);
        assert!(!fb.bottom_entry, "{:?}", crate::style::outline_of(&captioned.graph[cb], &tokens));
        assert_eq!(min_free_bends(&a, &Faces::of(&captioned, ca, &a, &tokens), &b, &fb, &[], 6.0), None);
        let plain_b = build_graph(&payload_two_nodes()).unwrap();
        assert_eq!(min_free_bends(&a, &faces(ia, &a), &plain(0.0, 0.0), &Faces::of(&plain_b, plain_b.node_map["b"], &plain(0.0, 0.0), &tokens), &[], 6.0), Some(0));
    }

    #[test]
    fn a_trunk_member_is_judged_as_drawn_to_its_junction() {
        // The same column, but a -> c is a trunk member that ends at its junction just
        // under a, so the drawn path never reaches b; the leg from the junction to c's
        // port is the trunk's, not this edge's.
        let (compiled, layout) = column_of_three();
        let edge_idx = compiled.edge_order[0];
        let plan = EdgeRoutingPlan {
            src_side: crate::routing::Side::Bottom,
            dst_side: crate::routing::Side::Top,
            exit_port: 0.5,
            entry_port: 0.5,
            channel_y: 0.0,
            corridor_x: 0.0,
            waypoints: vec![],
            corridor_bucket_size: 1,
            searched: false,
            junction: Some((30.0, 48.0)),
            start: None,
        };
        let edge_plans: Map<_, _> = [(edge_idx, plan)].into_iter().collect();
        let anomalies = detect_anomalies(&compiled, &layout, &edge_plans, 60.0, 160.0, &DesignTokens::default());
        assert!(!anomalies.iter().any(|a| a.kind == AnomalyKind::EdgeThroughNode), "{anomalies:?}");
    }

    /// A dense, near-mesh graph (same shape as the `social_graph_dense` sample that
    /// surfaced the gap `detect_overlapping_edge_paths` closes) — enough nodes/edges to
    /// dispatch to `ForceDirected` and produce genuinely overlapping A*-routed edges.
    fn dense_mesh_payload() -> DiagramPayload {
        let ids = ["n0", "n1", "n2", "n3", "n4", "n5", "n6", "n7", "n8", "n9", "n10", "n11"];
        let mut yaml = String::from("nodes:\n");
        for id in ids {
            yaml.push_str(&format!("  - id: {id}\n    label: {id}\n"));
        }
        yaml.push_str("edges:\n");
        // Every node to its next 5 neighbors (wrapping) — dense (well above the
        // density_threshold that routes this to ForceDirected) without being a full
        // mesh, so it's a nontrivial routing problem rather than a degenerate one.
        for i in 0..ids.len() {
            for k in 1..=5 {
                let j = (i + k) % ids.len();
                yaml.push_str(&format!("  - {{from: {}, to: {}}}\n", ids[i], ids[j]));
            }
        }
        DiagramPayload::from_yaml(&yaml).unwrap()
    }

    #[test]
    fn test_incremental_nudge_reduces_anomalies_on_congested_force_directed_layout() {
        let compiled = build_graph(&dense_mesh_payload()).unwrap();
        // A dense graph is laid out layered by default now; this test exercises the
        // force-directed path (`--layout force`), where the overlapping routes arise.
        let mut decision = dispatch_for(&compiled);
        decision.framework = LayoutFramework::ForceDirected;

        // Polish is a separate, later stage that also edits routes; this test isolates the
        // review loop's own incremental nudge, so it runs with polish off.
        let mut config = LayoutConfig::default();
        config.tokens.polish_enabled = false;
        let tokens = config.tokens;

        // The raw first attempt, with no incremental nudge applied — what
        // `compute_reviewed_layout`'s pass 1 would have reported before this
        // milestone's feedback step.
        let raw_layout = compute_force_layout(&compiled, &config).unwrap();
        let raw_edge_plans = plan_all_edge_routes(&compiled, &raw_layout, decision.routing.algorithm, &tokens, 0.0);
        let (raw_w, raw_h) = estimate_canvas_bounds(&raw_layout);
        let raw_count = detect_anomalies(&compiled, &raw_layout, &raw_edge_plans, raw_w, raw_h, &tokens).len();

        let reviewed = compute_reviewed_layout(&compiled, &config, 1, &decision).unwrap();
        let nudged_count = reviewed.remaining_anomalies(&compiled, &tokens).len();

        assert!(
            nudged_count < raw_count,
            "incremental nudge should reduce anomalies on a single pass: raw {raw_count} vs nudged {nudged_count}"
        );
    }
}
