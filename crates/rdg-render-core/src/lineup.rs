//! An arrow meets the faces it holds alone at their middles (docs sections 68 to 70).
//!
//! First, a bent arrow whose two nodes the finished drawing puts one wholly above the
//! other (or wholly beside it), with the straight parts of the faces they turn to each
//! other overlapping, becomes the straight line through the overlap, nearest the two
//! faces' middles and a pitch clear of the other ports on those faces (docs section
//! 81): compaction and the moves below make such overlaps after the routers chose the
//! bends. The same clearances keep it as keep a move, and the judge too, with the
//! bends fewer; when the line lands too far off a face's middle for the judge, the node
//! move that lines it up comes with it.
//!
//! An arrow whose every leg lies on one line between two nodes (a bus trunk included)
//! reads as a near miss when it meets a face off the face's middle: placement left the
//! two nodes a few pixels apart across the line, and the router drew the line through
//! the overlap of their faces. On the finished drawing, after every layout, router and
//! compaction choice, one of the two nodes slides across the flow onto the other's
//! middle (or the line slides onto both middles, when they already agree; or, when no
//! node can move, along a face that holds other ports too onto the middle of the face
//! it holds alone, a pitch from those ports), with every other route at the moved node
//! keeping its shape: the leg that leaves the node moves with it and the leg it turns
//! into stretches. A node joined to the moved one by
//! another straight line, or standing in the way of the move, moves with it (docs
//! section 69), so a column slides as one. A group whose box the compactor fixed grows
//! to keep its padding round a node moved past it. A move is kept only when the moved
//! boxes keep their spacing from other nodes, a grown group keeps a group's padding
//! from its neighbours, nothing comes onto a title, every route keeps its clearance
//! from the boxes, the group borders and the other routes it passes and comes onto no
//! group title's text it kept off, and the drawing counts no more of any defect the
//! review measures.
//!
//! Then a bent arrow loses a step: two bends that only shift a leg sideways between two
//! legs running on the same way, where the router stepped round a box that compaction
//! has since moved aside. One of the two legs (never an end's own) moves across onto the
//! other's line and the leg beyond it stretches; it is kept on the same terms as a
//! straight line above, with fewer bends.
//!
//! A bent arrow meets a face it holds alone where the search router put its port: the
//! router offers a face's whole port range (its middle and slots out to its ends) and
//! takes the pin that shortens the route, so an arrow coming from one side lands on the
//! near end of the range, and the corner slide (`spread::slide_corner_ends`) only brings
//! it a pitch in. Then, with no node moving, the end slides to the face's middle: the
//! leg into the face moves with it and the leg it turns from stretches, keeping its
//! direction and at least a jog (a stub, when it is the far end's own leg); a leg that
//! shrinks to nothing takes its two bends with it when the legs either side run on as
//! one line. A bus member's own drop moves, its trunk and joint stay. The same
//! clearances and the same judge keep the slide; an end more than a port pitch off
//! whose slide breaks a clearance slides as far as passes, when that leaves it within
//! half a pitch of the middle and the leg leaving the other node no longer: grown, that
//! leg only pushes its bend out along the other node, and the arrow's label toward the
//! node's name, for an end still off the middle.
//!
//! Last, the ports of a face several arrows share spread round its middle, keeping their
//! order: evenly at their present spread, or else moved along together. Each end moves
//! as above, a bent one sliding its leg, a straight line moving whole only when the face
//! at its other end lets it (a pitch clear of that face's other ports, and no further off
//! its middle when it holds the line alone; a bus's line stays), so a fan-out keeps its
//! straight arrows and no arrow gains a bend. On a side face of a node with field rows
//! (a table, a class) a port reads as naming a row, so the ports go to the nearest free
//! row middles, in order and a pitch apart, or stay when they do not fit; and a face
//! such a port holds alone has its middle on the nearest row when the face's own middle
//! falls on a divider or the title band (docs section 76). Every port stays on the
//! straight part of the face, a quarter pitch clear of a rounded corner's curve; the
//! ports of a state's face that reach far onto its curve move along together onto the
//! straight part, or as far toward it as passes, down to where the curve has turned 20
//! degrees (docs section 80). A move
//! is kept when the shared faces' ports stand nearer their middles in all, no lone face
//! moves off its middle, the judge counts no more, and in the finished drawing no label goes onto a
//! leader, comes a quarter pitch nearer a node box, another label or another line, or
//! comes nearer another line than its own.
//!
//! Then a bus's meeting point that stands less than a jog short of its trunk's turn,
//! where a member's rung leaves it on the line the trunk's turned leg runs on, moves
//! onto the turn with its members: the moves above slide a trunk's leg and only stretch
//! the leg the point sits on, which can leave the trunk arriving on one line and the
//! rung carrying on along another a few pixels over, a sideways step at the dot. The
//! rung moves across, the leg before it stretching (docs section 150); same clearances
//! and the same judge.

use std::collections::{HashMap, HashSet};

use petgraph::stable_graph::{EdgeIndex, NodeIndex};
use petgraph::visit::EdgeRef;

use rdg_graph::CompiledGraph;
use rdg_layout::switches::{self, Topic};
use rdg_layout::{DesignTokens, LayoutDirection, LayoutResult, NodeLayout, groups};

use crate::routing::{EdgeRoutingPlan, Side, edge_full_path, resolve_edge_layout};

pub(crate) type Pt = (f64, f64);
pub(crate) type Plans = HashMap<EdgeIndex, EdgeRoutingPlan>;

/// Two coordinates closer than this are one line (the routers' own tolerance).
pub(crate) const TOL: f64 = 0.5;

/// A route as the pass reads it: its edge's two nodes, the faces it meets them on,
/// whether each end holds a port there (a bus member's end on its trunk does not), and
/// its points.
#[derive(Clone, Debug)]
pub(crate) struct Route {
    pub(crate) edge: EdgeIndex,
    pub(crate) ends: [NodeIndex; 2],
    pub(crate) sides: [Side; 2],
    pub(crate) port: [bool; 2],
    pub(crate) pts: Vec<Pt>,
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

/// The axis a face runs along (0: a top or bottom face, along x).
fn face_axis(side: Side) -> usize {
    if matches!(side, Side::Top | Side::Bottom) { 0 } else { 1 }
}

/// End `j` of a route (0: its start).
fn end_point(pts: &[Pt], j: usize) -> Pt {
    if j == 0 { pts[0] } else { pts[pts.len() - 1] }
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

/// The part of `face_range` an arrow meets square: clear of a rounded corner's curve
/// by a quarter pitch, since an arrowhead on the curve reads as hitting the corner. A
/// table's side runs on to its last row, which on a tall card is under the port range.
pub(crate) fn straight_range(compiled: &CompiledGraph, n: NodeIndex, side: Side, nl: &NodeLayout, tokens: &DesignTokens) -> (f64, f64) {
    let (lo, mut hi) = face_range(compiled, n, side, nl, tokens);
    let nd = &compiled.graph[n];
    if rdg_layout::is_field_card(nd, tokens) && matches!(side, Side::Left | Side::Right) {
        hi = rdg_layout::field_row_middles(nd, tokens).last().map_or(hi, |m| hi.max(nl.y + m));
    }
    let r = match crate::style::outline_of(&compiled.graph[n], tokens) {
        crate::style::Outline::Pill => crate::style::pill_radius(nl),
        crate::style::Outline::Rect => tokens.node_corner_radius,
        crate::style::Outline::Bar { thick, label } => {
            let (bar, _) = rdg_layout::bar_parts(nl, thick, label);
            bar.width.min(bar.height) / 2.0
        }
        _ => 0.0,
    };
    let (start, len) = if matches!(side, Side::Top | Side::Bottom) { (nl.x, nl.width) } else { (nl.y, nl.height) };
    let clear = r + tokens.min_port_pitch() / 4.0;
    (lo.max(start + clear), hi.min(start + len - clear))
}

pub(crate) fn rect_gap(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> f64 {
    let dx = (a.0 - b.2).max(b.0 - a.2).max(0.0);
    let dy = (a.1 - b.3).max(b.1 - a.3).max(0.0);
    dx.hypot(dy)
}

fn bounds(nl: &NodeLayout) -> (f64, f64, f64, f64) {
    (nl.x, nl.y, nl.x + nl.width, nl.y + nl.height)
}

fn centre(b: (f64, f64, f64, f64)) -> Pt {
    ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0)
}

fn seg_bounds(a: Pt, b: Pt) -> (f64, f64, f64, f64) {
    (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))
}

pub(crate) fn routes_of(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans) -> Vec<Route> {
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

/// Each end's face middle ([`face_middle`]).
fn centres(compiled: &CompiledGraph, layout: &LayoutResult, r: &Route, tokens: &DesignTokens) -> [f64; 2] {
    [0, 1].map(|j| face_middle(compiled, r.edge, r.ends[j], r.sides[j], &layout.positions[&r.ends[j]], tokens))
}

/// Where edge `e`'s arrow meets face `side` of node `n` when it holds the face alone: the
/// middle of its port range, or on a table's side, when that middle is off a row's
/// middle half (on a divider or the title band), the nearest row middle. A relationship
/// end on a table's side meets the row it names ([`bound_row`]), or the title band when
/// it names none (docs section 107).
fn face_middle(compiled: &CompiledGraph, e: EdgeIndex, n: NodeIndex, side: Side, nl: &NodeLayout, tokens: &DesignTokens) -> f64 {
    let (lo, hi) = face_range(compiled, n, side, nl, tokens);
    let mid = (lo + hi) / 2.0;
    if let Some(places) = bound_places(compiled, e, n, side, nl, tokens) {
        return places[0];
    }
    let near = row_middles(compiled, n, side, nl, tokens).and_then(|rows| rows.into_iter().min_by(|a, b| (a - mid).abs().total_cmp(&(b - mid).abs())));
    near.filter(|m| (m - mid).abs() > tokens.field_row_height() / 4.0).unwrap_or(mid)
}

/// Where edge `e`'s end on side `side` of table `n` may meet it, the first preferred,
/// when the edge is a relationship and the side a table's left or right (docs section
/// 107): the middle of the row the end names ([`bound_row`]), and for the parent's key
/// the title band too (it names the table: room for a second arrow from the key); the
/// title band alone for an end that names no row.
pub(crate) fn bound_places(compiled: &CompiledGraph, e: EdgeIndex, n: NodeIndex, side: Side, nl: &NodeLayout, tokens: &DesignTokens) -> Option<Vec<f64>> {
    row_middles(compiled, n, side, nl, tokens)?;
    let band = title_band(compiled, n, side, nl, tokens);
    Some(match bound_row(compiled, e, n)? {
        Some(i) => {
            let (lo, hi) = straight_range(compiled, n, side, nl, tokens);
            let row = (nl.y + rdg_layout::field_row_middles(&compiled.graph[n], tokens)[i]).clamp(lo, hi);
            if parent_of(compiled, e) == Some(n) { vec![row, band] } else { vec![row] }
        }
        None => vec![band],
    })
}

/// Whether an end of edge `e` at `at` along side `side` of node `n` stands where it may
/// ([`bound_places`]): within a quarter row of one of its places, or anywhere when it
/// names none.
pub(crate) fn on_bound_place(compiled: &CompiledGraph, e: EdgeIndex, n: NodeIndex, side: Side, nl: &NodeLayout, at: f64, tokens: &DesignTokens) -> bool {
    bound_places(compiled, e, n, side, nl, tokens).is_none_or(|places| places.iter().any(|p| (at - p).abs() <= tokens.field_row_height() / 4.0))
}

/// The table a relationship's arrow starts at (the author's `from`).
fn parent_of(compiled: &CompiledGraph, e: EdgeIndex) -> Option<NodeIndex> {
    let (a, b) = compiled.graph.edge_endpoints(e)?;
    Some(if compiled.graph[e].reversed { b } else { a })
}

/// Where a port on a table's side meets the title band: its middle, within the face's
/// straight part.
fn title_band(compiled: &CompiledGraph, n: NodeIndex, side: Side, nl: &NodeLayout, tokens: &DesignTokens) -> f64 {
    let (lo, hi) = straight_range(compiled, n, side, nl, tokens);
    (nl.y + tokens.field_header_height() / 2.0).clamp(lo, hi)
}

/// The edge styles of an entity-relationship diagram's relationships.
const RELATIONSHIPS: [&str; 5] = ["one_to_many", "many_to_many", "one_to_one", "zero_to_many", "one_to_zero_or_one"];

/// The field row a relationship's end on node `n` names (docs section 107): at the
/// `from` table (the parent) its primary key, the first row marked `PK` (or `PRIMARY
/// KEY`), else a row named `id`; at the `to` table (the child) the foreign key named for
/// the parent, `<parent>_id` with the parent's id or label singular (`-s`, `-es`, `-ies`)
/// or ending in `_<name>`. `None` for an edge that is no relationship; `Some(None)` for
/// an end whose row nothing names (a key named for its role, such as `attending_id`).
fn bound_row(compiled: &CompiledGraph, e: EdgeIndex, n: NodeIndex) -> Option<Option<usize>> {
    let data = &compiled.graph[e];
    if !data.edge_style.as_deref().is_some_and(|s| RELATIONSHIPS.contains(&s)) {
        return None;
    }
    let from = parent_of(compiled, e)?;
    let fields = &compiled.graph[n].fields;
    let names: Vec<String> = fields
        .iter()
        .map(|f| match rdg_layout::field_row(&rdg_layout::strip_markdown_tokens(f)) {
            rdg_layout::FieldRow::Attribute { name, .. } => name.split_whitespace().next().unwrap_or("").to_ascii_lowercase(),
            rdg_layout::FieldRow::Operation(_) => String::new(),
        })
        .collect();
    if n == from {
        let pk = |f: &String| f.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w.eq_ignore_ascii_case("pk")) || f.to_ascii_uppercase().contains("PRIMARY KEY");
        return Some(fields.iter().position(pk).or_else(|| names.iter().position(|x| x == "id")));
    }
    let parent = &compiled.graph[from];
    let singulars: Vec<String> = [&parent.id, parent.label.lines().next().unwrap_or("")]
        .into_iter()
        .map(|p| p.trim().to_ascii_lowercase().replace([' ', '-'], "_"))
        .flat_map(|p| {
            let mut out = vec![p.clone()];
            out.extend(p.strip_suffix("ies").map(|s| format!("{s}y")));
            out.extend(p.strip_suffix("es").map(str::to_owned));
            out.extend(p.strip_suffix('s').map(str::to_owned));
            out
        })
        .collect();
    Some(names.iter().position(|x| x.strip_suffix("_id").is_some_and(|stem| !stem.is_empty() && singulars.iter().any(|p| p == stem || p.ends_with(&format!("_{stem}"))))))
}

/// How far, summed, the ends of straight routes between two nodes and of bent routes
/// run from the middles of the faces they hold alone: what the pass lowers.
fn misalignment(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans, tokens: &DesignTokens) -> f64 {
    let routes = routes_of(compiled, layout, plans);
    let ports = face_ports(&routes);
    let mut sum = 0.0;
    for r in &routes {
        let straight = straight_axis(&r.pts);
        if straight.is_some() && !(r.port[0] && r.port[1]) {
            continue;
        }
        let c = centres(compiled, layout, r, tokens);
        for (j, cj) in c.iter().enumerate() {
            if r.port[j] && ports.get(&(r.ends[j], r.sides[j])) == Some(&1) {
                let v = match straight {
                    Some(ax) => at(r.pts[0], ax),
                    None => at(end_point(&r.pts, j), face_axis(r.sides[j])),
                };
                sum += (v - cj).abs();
            }
        }
    }
    sum
}

/// The place of the nearly straight arrows among the counts of [`defects`].
pub(crate) const NEAR_STRAIGHT: usize = 15;

/// What the review counts against a drawing, for the no-worse test of a move.
pub(crate) fn defects(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans, tokens: &DesignTokens) -> (Vec<usize>, f64) {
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
        // A table's side whose port sits on the row its middle names is centred here
        // (saturating: the review also counts self-loops' ports, which routes leave out).
        m.off_centre_faces.saturating_sub(on_row_middles(compiled, layout, plans, tokens)),
        m.near_straight,
        anomalies,
        m.off_rows,
    ];
    (counts, m.short_stubs + m.hug_tightness)
}

/// How many table sides the review counts off-centre (no port within a pitch of the
/// face's middle) hold a port within a pitch of the row middle [`face_middle`] names.
fn on_row_middles(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans, tokens: &DesignTokens) -> usize {
    let routes = routes_of(compiled, layout, plans);
    let near = |ps: &[(f64, usize, usize)], m: f64| ps.iter().any(|p| (p.0 - m).abs() <= tokens.min_port_pitch() + 0.5);
    face_ports(&routes)
        .into_keys()
        .filter(|&(n, side)| {
            let nl = &layout.positions[&n];
            let (lo, hi) = face_range(compiled, n, side, nl, tokens);
            let ps = shared_ports(&routes, n, side);
            row_middles(compiled, n, side, nl, tokens).is_some() && !near(&ps, (lo + hi) / 2.0) && ps.iter().any(|p| near(&[*p], face_middle(compiled, routes[p.1].edge, n, side, nl, tokens)))
        })
        .count()
}

/// Lines up arrows with the middles of the faces they hold alone (see the module doc).
/// Runs on the finished drawing; moves a node only across the flow of a layered layout.
pub fn line_up_arrows(compiled: &CompiledGraph, layout: &mut LayoutResult, plans: &mut Plans, node_spacing: f64, tokens: &DesignTokens) {
    if layout.sequence_info.is_some() || plans.is_empty() {
        return;
    }
    let start = layout.clone();
    straighten(compiled, &start, layout, plans, false, node_spacing, tokens);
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
                let Some((l2, p2)) = moved(compiled, &start, layout, plans, &routes, &ports, i, m, d, line, node_spacing, tokens) else {
                    continue;
                };
                let (after, off2) = (defects(compiled, &l2, &p2, tokens), misalignment(compiled, &l2, &p2, tokens));
                let no_worse = better(&after, off2, &score, off);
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
            let shared = shared_moves(compiled, &start, layout, plans, &routes, i, &ports, node_spacing, tokens)
                .map(|(l2, p2)| (defects(compiled, &l2, &p2, tokens), misalignment(compiled, &l2, &p2, tokens), l2, p2))
                .find(|(after, off2, ..)| better(after, *off2, &score, off));
            if let Some((after, off2, l2, p2)) = shared {
                if switches::debug(Topic::Spread) {
                    let r = &routes[i];
                    eprintln!("lineup: {} -> {} share the move", compiled.graph[r.ends[0]].id, compiled.graph[r.ends[1]].id);
                }
                *layout = l2;
                *plans = p2;
                score = after;
                off = off2;
                continue 'search;
            }
        }
        break;
    }
    // Then a bent arrow loses a step between two legs that run on the same way, now the
    // nodes stand where the moves above put them; no node moves.
    straighten(compiled, &start, layout, plans, true, node_spacing, tokens);
    let mut score = defects(compiled, layout, plans, tokens);
    let mut off = misalignment(compiled, layout, plans, tokens);
    // Then a bent arrow's end that holds its face alone slides to the face's middle: the
    // leg into the face moves with it and the leg it turns from stretches; no node moves.
    let mut tried: HashSet<(EdgeIndex, usize)> = HashSet::new();
    'bent: loop {
        let routes = routes_of(compiled, layout, plans);
        let ports = face_ports(&routes);
        for (i, r) in routes.iter().enumerate() {
            if straight_axis(&r.pts).is_some() {
                continue;
            }
            for (j, c) in centres(compiled, layout, r, tokens).into_iter().enumerate() {
                if !r.port[j] || ports.get(&(r.ends[j], r.sides[j])) != Some(&1) || !tried.insert((r.edge, j)) {
                    continue;
                }
                let d = c - at(end_point(&r.pts, j), face_axis(r.sides[j]));
                if d.abs() <= TOL {
                    continue;
                }
                // An end more than a port pitch off whose full slide breaks a clearance goes
                // as far toward the middle as passes, when that brings it within half a
                // pitch and leaves the other node's own leg no longer; a full slide the judge
                // refuses is not tried shorter.
                let pitch = tokens.min_port_pitch();
                let steps = if d.abs() > pitch { (pitch / 2.0 / TOL) as usize } else { 0 };
                for dd in (0..=steps).map(|k| d - d.signum() * k as f64 * TOL) {
                    let Ok((l2, p2)) = moved_with(compiled, &start, layout, plans, &routes, &ports, i, &[], dd, Shift::End(j), node_spacing, tokens) else {
                        continue;
                    };
                    if dd != d && routes_of(compiled, &l2, &p2).iter().any(|o| o.edge == r.edge && far_leg(&o.pts, j) > far_leg(&r.pts, j) + TOL) {
                        continue;
                    }
                    let (after, off2) = (defects(compiled, &l2, &p2, tokens), misalignment(compiled, &l2, &p2, tokens));
                    let no_worse = better(&after, off2, &score, off);
                    if switches::debug(Topic::Spread) {
                        let end = if j == 0 { "start" } else { "end" };
                        eprintln!("lineup: {} -> {} slides its {end} by {dd:.1} of {d:.1}: {}", compiled.graph[r.ends[0]].id, compiled.graph[r.ends[1]].id, if no_worse { "kept" } else { "worse" });
                    }
                    if no_worse {
                        *layout = l2;
                        *plans = p2;
                        score = after;
                        off = off2;
                        continue 'bent;
                    }
                    if dd == d {
                        break;
                    }
                }
            }
        }
        break;
    }
    // Last, the ports of a face several arrows share spread round its middle: evenly,
    // keeping their spread and order, or else moved along together; no node moves.
    let mut tried: HashSet<(NodeIndex, Side)> = HashSet::new();
    let mut lop = lopsided(compiled, layout, plans, tokens);
    let mut air = label_air(compiled, layout, plans, tokens);
    'shared: loop {
        let routes = routes_of(compiled, layout, plans);
        let ports = face_ports(&routes);
        let mut faces: Vec<(NodeIndex, Side)> = ports.iter().filter(|(k, c)| **c >= 2 && !tried.contains(*k)).map(|(k, _)| *k).collect();
        faces.sort_by_key(|&(n, side)| (n.index(), side as u8));
        for (n, side) in faces {
            tried.insert((n, side));
            let (lo, hi) = face_range(compiled, n, side, &layout.positions[&n], tokens);
            let mid = (lo + hi) / 2.0;
            let (lo, hi) = straight_range(compiled, n, side, &layout.positions[&n], tokens);
            let rows = row_middles(compiled, n, side, &layout.positions[&n], tokens);
            let ps = shared_ports(&routes, n, side);
            let (first, last) = (ps[0].0, ps[ps.len() - 1].0);
            let gap = (last - first) / (ps.len() - 1) as f64;
            let shift = mid - ps.iter().map(|p| p.0).sum::<f64>() / ps.len() as f64;
            let even: Vec<f64> = (0..ps.len()).map(|k| mid + (k as f64 - (ps.len() - 1) as f64 / 2.0) * gap).collect();
            let along: Vec<f64> = ps.iter().map(|p| p.0 + shift).collect();
            let onto = onto_straight(compiled, n, side, &layout.positions[&n], &ps, tokens);
            // A relationship's end on a table's side goes to the row it names, and nowhere
            // else (docs section 107).
            let named = rows.as_ref().and_then(|_| row_targets(compiled, &layout.positions[&n], &routes, n, side, &ps, tokens));
            let bound = named.is_some();
            let tries: Vec<(Vec<f64>, bool)> = match named {
                Some(to) => vec![(to, false)],
                None => [(even, true), (along, true)].into_iter().chain(onto.into_iter().map(|to| (to, false))).collect(),
            };
            for (to, ranged) in tries {
                // A port on a table's side names a row: it goes to the nearest free row.
                let Some(to) = (match &rows {
                    Some(_) if bound => Some(to),
                    Some(rows) => snap_to_rows(&to, rows, tokens.min_port_pitch()),
                    None => Some(to),
                }) else {
                    continue;
                };
                if to.iter().zip(&ps).all(|(t, p)| (t - p.0).abs() < TOL) || (ranged && to.iter().any(|t| *t < lo - TOL || *t > hi + TOL)) {
                    continue;
                }
                let Some((l2, p2)) = balanced(compiled, &start, layout, plans, &ps, &to, node_spacing, tokens) else {
                    continue;
                };
                let (after, off2, lop2) = (defects(compiled, &l2, &p2, tokens), misalignment(compiled, &l2, &p2, tokens), lopsided(compiled, &l2, &p2, tokens));
                let air2 = label_air(compiled, &l2, &p2, tokens);
                let no_worse = lop2 < lop - TOL && off2 <= off + 1e-6 && after.0.iter().zip(&score.0).all(|(a, b)| a <= b) && after.1 <= score.1 + 1e-6 && labels_keep(&air, &air2, tokens);
                if switches::debug(Topic::Spread) {
                    eprintln!("lineup: {}.{side:?} spreads its {} ports round its middle: {}", compiled.graph[n].id, ps.len(), if no_worse { "kept" } else { "worse" });
                }
                if no_worse {
                    *layout = l2;
                    *plans = p2;
                    score = after;
                    off = off2;
                    lop = lop2;
                    air = air2;
                    continue 'shared;
                }
            }
        }
        break;
    }
    // Then a bus's meeting point a jog short of its trunk's turn moves onto it with its
    // members; no node moves.
    let mut tried: HashSet<(EdgeIndex, usize)> = HashSet::new();
    'meet: loop {
        let score = defects(compiled, layout, plans, tokens);
        let air = label_air(compiled, layout, plans, tokens);
        let routes = routes_of(compiled, layout, plans);
        let ports = face_ports(&routes);
        for (i, r) in routes.iter().enumerate() {
            for j in 0..2 {
                if r.port[j] || !tried.insert((r.edge, j)) {
                    continue;
                }
                let Some((ax, d)) = onto_turn(&routes, i, j, tokens.polish_min_jog()) else { continue };
                let Ok((l2, p2)) = moved_with(compiled, &start, layout, plans, &routes, &ports, i, &[], d, Shift::Meet(j, ax), node_spacing, tokens) else {
                    continue;
                };
                let after = defects(compiled, &l2, &p2, tokens);
                let keeps = after.0.iter().zip(&score.0).all(|(a, b)| a <= b) && after.1 <= score.1 + 1e-6 && labels_keep(&air, &label_air(compiled, &l2, &p2, tokens), tokens);
                if switches::debug(Topic::Spread) {
                    let p = end_point(&r.pts, j);
                    eprintln!("lineup: {} -> {} meets its bus at ({:.1},{:.1}), {d:.1} short of the trunk's turn: {}", compiled.graph[r.ends[0]].id, compiled.graph[r.ends[1]].id, p.0, p.1, if keeps { "kept" } else { "worse" });
                }
                if keeps {
                    *layout = l2;
                    *plans = p2;
                    continue 'meet;
                }
            }
        }
        break;
    }
}

/// Where the meeting point at route `i`'s end `j` moves onto its host's turn (docs
/// section 150), as the axis and the distance along it: the host carries the point on a
/// leg that turns less than `jog` further on, into a leg that runs away from the side
/// the route's own leg at the point (its rung) leaves by, so the turned leg and the rung
/// would be one straight line through the point. `None` otherwise, or when another
/// member meets there from the side the host turns to (it would run over the turned leg).
fn onto_turn(routes: &[Route], i: usize, j: usize, jog: f64) -> Option<(usize, f64)> {
    let t = end_point(&routes[i].pts, j);
    // The host carries the point on a leg; a sibling member ending there carries nothing.
    let meets = |q: &Route| (0..2).filter(|&e| !q.port[e] && seg_len(end_point(&q.pts, e), t) < TOL).map(|e| if e == 0 { q.pts[1] } else { q.pts[q.pts.len() - 2] }).collect::<Vec<Pt>>();
    let host = routes.iter().enumerate().find(|&(h, q)| h != i && on_route(t, &q.pts) && meets(q).is_empty())?.1;
    let rungs: Vec<Pt> = routes.iter().flat_map(meets).collect();
    let p = &host.pts;
    for k in (0..p.len() - 1).filter(|&k| on_segment(t, p[k], p[k + 1])) {
        // The axis the host's leg runs along, and the side the route's rung leaves by.
        let ax = if (p[k].1 - p[k + 1].1).abs() < TOL { 0 } else { 1 };
        let own = if j == 0 { routes[i].pts[1] } else { routes[i].pts[routes[i].pts.len() - 2] };
        let side = at(own, 1 - ax) - at(t, 1 - ax);
        if (at(p[k], 1 - ax) - at(p[k + 1], 1 - ax)).abs() >= TOL || (at(own, ax) - at(t, ax)).abs() >= TOL || side.abs() < TOL {
            continue;
        }
        for (c, o) in [(p[k], k.checked_sub(1).map(|m| p[m])), (p[k + 1], p.get(k + 2).copied())] {
            let Some(o) = o else { continue };
            let (d, turn) = (at(c, ax) - at(t, ax), at(o, 1 - ax) - at(c, 1 - ax));
            if d.abs() < TOL || d.abs() >= jog || (at(o, ax) - at(c, ax)).abs() >= TOL || turn * side >= 0.0 {
                continue;
            }
            // No member at the point leaves it toward the turned leg's side.
            if rungs.iter().any(|q| (at(*q, ax) - at(t, ax)).abs() < TOL && (at(*q, 1 - ax) - at(t, 1 - ax)) * turn > 0.0) {
                return None;
            }
            return Some((ax, d));
        }
    }
    None
}

/// First, a bent arrow between two nodes whose facing faces now overlap (compaction or
/// an earlier move put one wholly above or beside the other) becomes the straight line
/// through the overlap ([`straight_lines`]), when no defect count rises and the labels
/// keep their air; or, when the line alone lands too far off a face's middle, together
/// with the node move that lines it up there (the moves of [`options`]). With `jogs`,
/// instead, a bent arrow loses a step between two legs that run on the same way
/// ([`Shift::Jog`]), on the same terms.
fn straighten(compiled: &CompiledGraph, start: &LayoutResult, layout: &mut LayoutResult, plans: &mut Plans, jogs: bool, node_spacing: f64, tokens: &DesignTokens) {
    let mut tried: HashSet<EdgeIndex> = HashSet::new();
    'straight: loop {
        let score = defects(compiled, layout, plans, tokens);
        let air = label_air(compiled, layout, plans, tokens);
        let keeps = |l2: &LayoutResult, p2: &Plans| {
            let after = defects(compiled, l2, p2, tokens);
            after.0[2] < score.0[2] && after.0.iter().zip(&score.0).all(|(a, b)| a <= b) && after.1 <= score.1 + 1e-6 && labels_keep(&air, &label_air(compiled, l2, p2, tokens), tokens)
        };
        let routes = routes_of(compiled, layout, plans);
        let ports = face_ports(&routes);
        for (i, r) in routes.iter().enumerate() {
            if straight_axis(&r.pts).is_some() || !tried.insert(r.edge) {
                continue;
            }
            let shifts: Vec<Shift> = if jogs {
                (1..r.pts.len().saturating_sub(2)).flat_map(|k| [Shift::Jog(k, true), Shift::Jog(k, false)]).collect()
            } else if r.port[0] && r.port[1] {
                straight_lines(compiled, layout, &routes, i, tokens).into_iter().flat_map(|(sides, ats)| ats.into_iter().map(move |at| Shift::Straight(sides, at))).collect()
            } else {
                Vec::new()
            };
            for shift in shifts {
                let Ok((l2, p2)) = moved_with(compiled, start, layout, plans, &routes, &ports, i, &[], 0.0, shift, node_spacing, tokens) else {
                    continue;
                };
                let mut kept = keeps(&l2, &p2).then_some((l2.clone(), p2.clone()));
                if kept.is_none() {
                    let routes2 = routes_of(compiled, &l2, &p2);
                    let ports2 = face_ports(&routes2);
                    let Some(i2) = routes2.iter().position(|q| q.edge == r.edge) else { continue };
                    kept = options(compiled, &l2, &routes2, i2, &ports2, tokens)
                        .into_iter()
                        .filter_map(|(m, d, line)| moved(compiled, start, &l2, &p2, &routes2, &ports2, i2, m, d, line, node_spacing, tokens))
                        .find(|(l3, p3)| keeps(l3, p3));
                }
                if switches::debug(Topic::Spread) {
                    let how = match shift {
                        Shift::Straight(_, at) => format!("straight at {at:.1}"),
                        Shift::Jog(k, later) => format!("drops the step of leg {k} ({} leg moved)", if later { "later" } else { "earlier" }),
                        Shift::Line(_) | Shift::End(_) | Shift::Meet(..) => String::new(),
                    };
                    eprintln!("lineup: {} -> {} {how}: {}", compiled.graph[r.ends[0]].id, compiled.graph[r.ends[1]].id, if kept.is_some() { "kept" } else { "worse" });
                }
                if let Some((l2, p2)) = kept {
                    *layout = l2;
                    *plans = p2;
                    // A route with another jog left gets another try.
                    tried.remove(&r.edge);
                    continue 'straight;
                }
            }
        }
        break;
    }
}

/// The faces route `i`'s two nodes turn to each other, when one stands wholly above the
/// other (or wholly beside it) and the straight parts of those faces overlap, and where
/// a straight line between them may run, best first: on the overlap nearest the two
/// faces' middles, then its ends and a pitch off each port the faces hold, every one a
/// pitch clear of those ports. Never into a captioned node's bottom (under its caption)
/// and never against a port the author named.
fn straight_lines(compiled: &CompiledGraph, layout: &LayoutResult, routes: &[Route], i: usize, tokens: &DesignTokens) -> Option<([Side; 2], Vec<f64>)> {
    let r = &routes[i];
    let [s, d] = r.ends;
    let (a, b) = (bounds(&layout.positions[&s]), bounds(&layout.positions[&d]));
    let sides = if a.3 < b.1 {
        [Side::Bottom, Side::Top]
    } else if b.3 < a.1 {
        [Side::Top, Side::Bottom]
    } else if a.2 < b.0 {
        [Side::Right, Side::Left]
    } else if b.2 < a.0 {
        [Side::Left, Side::Right]
    } else {
        return None;
    };
    let data = &compiled.graph[r.edge];
    let named = |port: &Option<String>, side: Side| port.as_deref().and_then(Side::parse).is_none_or(|p| p == side);
    let captioned = matches!(crate::style::outline_of(&compiled.graph[d], tokens), crate::style::Outline::Captioned { .. });
    if !named(&data.source_port, sides[0]) || !named(&data.target_port, sides[1]) || (sides[1] == Side::Bottom && captioned) {
        return None;
    }
    let ranges = [0, 1].map(|j| straight_range(compiled, r.ends[j], sides[j], &layout.positions[&r.ends[j]], tokens));
    let (lo, hi) = (ranges[0].0.max(ranges[1].0), ranges[0].1.min(ranges[1].1));
    if hi < lo {
        return None;
    }
    let pitch = tokens.min_port_pitch();
    let ax = face_axis(sides[0]);
    let others: Vec<f64> = routes
        .iter()
        .enumerate()
        .filter(|(q, _)| *q != i)
        .flat_map(|(_, q)| (0..2).filter(move |&e| q.port[e] && (0..2).any(|j| q.ends[e] == r.ends[j] && q.sides[e] == sides[j])).map(move |e| at(end_point(&q.pts, e), ax)))
        .collect();
    let middles = [0, 1].map(|j| face_middle(compiled, r.edge, r.ends[j], sides[j], &layout.positions[&r.ends[j]], tokens));
    let aim = ((middles[0] + middles[1]) / 2.0).clamp(lo, hi);
    let mut ats: Vec<f64> = [aim, middles[0].clamp(lo, hi), middles[1].clamp(lo, hi), lo, hi].into_iter().chain(others.iter().flat_map(|o| [o - pitch, o + pitch])).filter(|x| (lo - 1e-6..=hi + 1e-6).contains(x)).collect();
    ats.retain(|x| others.iter().all(|o| (x - o).abs() >= pitch - 1e-6));
    ats.sort_by(|x, y| (x - aim).abs().total_cmp(&(y - aim).abs()));
    ats.dedup_by(|x, y| (*x - *y).abs() < TOL);
    (!ats.is_empty()).then_some((sides, ats))
}

/// Where the drawing's edge labels would go: how many stand off their line on a leader,
/// and how near each comes to a node box, to another label, to its own line and to the
/// nearest other line.
pub(crate) fn label_air(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans, tokens: &DesignTokens) -> Air {
    // As the finished drawing will have them: its corner ends slid and its boxes on
    // whole pixels, which can send a label to another spot.
    let (mut layout, mut plans) = (layout.clone(), plans.clone());
    crate::spread::slide_corner_ends(compiled, &layout, &mut plans, tokens, false);
    crate::polish::snap_to_pixels(compiled, &mut layout, &mut plans, tokens);
    let ann = crate::annotate::place_edge_annotations(compiled, &layout, &plans, tokens, crate::annotate::Seat::Judged);
    let routes = routes_of(compiled, &layout, &plans);
    let ext = |(x, y, w, h): (f64, f64, f64, f64)| (x, y, x + w, y + h);
    let gaps = ann
        .all_labels()
        .map(|(key, spot)| {
            let r = ext(spot.rect());
            let node = layout.positions.values().map(|nl| rect_gap(r, bounds(nl))).fold(f64::INFINITY, f64::min);
            let label = ann.all_labels().filter(|(o, _)| *o != key).map(|(_, o)| rect_gap(r, ext(o.rect()))).fold(f64::INFINITY, f64::min);
            let line = |own: bool| routes.iter().filter(|q| (q.edge == key.0) == own).flat_map(|q| q.pts.windows(2)).map(|w| rect_gap(r, seg_bounds(w[0], w[1]))).fold(f64::INFINITY, f64::min);
            (key, [node, label, line(true), line(false)])
        })
        .collect();
    (ann.labels.values().filter(|l| l.leader).count() + ann.floating.len(), gaps)
}

/// Per drawing, the labels on a leader or floating; per label, its gaps to the nearest
/// node box, other label, its own line and other line ([`label_air`]).
pub(crate) type Air = (usize, HashMap<(EdgeIndex, Option<crate::annotate::End>), [f64; 4]>);

/// Whether the labels of `after` keep what those of `before` had: no more on a leader or
/// floating; none more than a quarter pitch nearer a node box, another label or another
/// line than it was, or than a stub's clearance; and none nearer another line than its
/// own that was not so already, since a reader could not tell which line it names.
pub(crate) fn labels_keep(before: &Air, after: &Air, tokens: &DesignTokens) -> bool {
    // A label moves a little whenever its line does: only a quarter pitch nearer counts.
    let (room, slack) = (tokens.stub_clearance(), tokens.min_port_pitch() / 4.0);
    let keeps = |a: &[f64; 4], b: &[f64; 4]| [0, 1, 3].iter().all(|&k| a[k] >= b[k].min(room) - slack) && (a[3] >= a[2] || b[3] < b[2]);
    after.0 <= before.0 && after.1.iter().all(|(e, a)| before.1.get(e).is_none_or(|b| keeps(a, b)))
}

/// The middles of the field rows on face `side` of node `n` within its straight part, in
/// drawing coordinates: a port on a table's or class's side reads as naming a row, so it
/// sits on one, never on a divider or the title band. `None` for a face with no rows.
fn row_middles(compiled: &CompiledGraph, n: NodeIndex, side: Side, nl: &NodeLayout, tokens: &DesignTokens) -> Option<Vec<f64>> {
    let nd = &compiled.graph[n];
    if !rdg_layout::is_field_card(nd, tokens) || !matches!(side, Side::Left | Side::Right) {
        return None;
    }
    let (lo, hi) = straight_range(compiled, n, side, nl, tokens);
    Some(rdg_layout::field_row_middles(nd, tokens).into_iter().map(|m| nl.y + m).filter(|m| *m >= lo - TOL && *m <= hi + TOL).collect())
}

/// The row middles `rows` (ascending) nearest, summed, to the targets `to` (ascending):
/// one port a row, in order and at least `pitch` apart; `None` when they do not fit.
fn snap_to_rows(to: &[f64], rows: &[f64], pitch: f64) -> Option<Vec<f64>> {
    // best[r]: the targets placed so far with the last on row r, at their least summed
    // distance.
    let mut best: Vec<Option<(f64, Vec<f64>)>> = Vec::new();
    for (k, t) in to.iter().enumerate() {
        best = rows
            .iter()
            .map(|&m| {
                let before = if k == 0 { Some((0.0, Vec::new())) } else { rows.iter().zip(&best).filter(|(q, _)| m - **q >= pitch - 1e-6).filter_map(|(_, b)| b.clone()).min_by(|a, b| a.0.total_cmp(&b.0)) };
                before.map(|(c, mut at)| {
                    at.push(m);
                    (c + (t - m).abs(), at)
                })
            })
            .collect();
    }
    best.into_iter().flatten().min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, at)| at)
}

/// Where the ports `ps` (ascending) of face `side` of table `n` go when a relationship's
/// end is among them (docs section 107): each such end to the row it names, or the
/// title band ([`face_middle`]), any other port staying; ends naming one place fan
/// across it, centred, half a pitch apart or closer to stay within a row. The ports
/// stay where they are when the places run against their order (the arrows would
/// cross). `None` when no relationship's end is among them.
fn row_targets(compiled: &CompiledGraph, nl: &NodeLayout, routes: &[Route], n: NodeIndex, side: Side, ps: &[(f64, usize, usize)], tokens: &DesignTokens) -> Option<Vec<f64>> {
    let named: Vec<bool> = ps.iter().map(|p| bound_row(compiled, routes[p.1].edge, n).is_some()).collect();
    if !named.contains(&true) {
        return None;
    }
    let mut at: Vec<f64> = ps.iter().zip(&named).map(|(p, b)| if *b { face_middle(compiled, routes[p.1].edge, n, side, nl, tokens) } else { p.0 }).collect();
    if at.windows(2).any(|w| w[1] < w[0] - TOL) {
        return Some(ps.iter().map(|p| p.0).collect());
    }
    // Two ends naming the face's first place: the first meets the title band when it may
    // (a parent's key) and the band is a pitch clear of that place.
    let band = title_band(compiled, n, side, nl, tokens);
    let may = |k: usize| bound_places(compiled, routes[ps[k].1].edge, n, side, nl, tokens).is_some_and(|p| p.len() > 1);
    if at.len() >= 2 && (at[1] - at[0]).abs() < TOL && at[0] - band >= tokens.min_port_pitch() - TOL && may(0) {
        at[0] = band;
    }
    let mut out = at.clone();
    let mut k = 0;
    while k < at.len() {
        let g = at[k..].iter().take_while(|t| (*t - at[k]).abs() < TOL).count();
        let gap = if g > 1 { (tokens.min_port_pitch() / 2.0).min((tokens.field_row_height() - 2.0) / (g - 1) as f64) } else { 0.0 };
        for (q, o) in out[k..k + g].iter_mut().enumerate() {
            *o = at[k] + (q as f64 - (g - 1) as f64 / 2.0) * gap;
        }
        k += g;
    }
    Some(out)
}

/// The ports on face `side` of node `n`, in order along the face: where each sits along
/// it, its route and the route's end.
fn shared_ports(routes: &[Route], n: NodeIndex, side: Side) -> Vec<(f64, usize, usize)> {
    let mut out: Vec<(f64, usize, usize)> = Vec::new();
    for (i, r) in routes.iter().enumerate() {
        for j in 0..2 {
            if r.port[j] && r.ends[j] == n && r.sides[j] == side {
                out.push((at(end_point(&r.pts, j), face_axis(side)), i, j));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The curve of a pill's corner turned this far from the face reads as the face: an
/// arrow meeting it there stands within this of square (docs section 80).
const SQUARE_DEG: f64 = 20.0;

/// Whether an arrow end at `at` along a pill's face meets its curve more than
/// [`SQUARE_DEG`] off square (`SpacingMetrics::slanted_ends`).
pub(crate) fn off_square(compiled: &CompiledGraph, n: NodeIndex, side: Side, nl: &NodeLayout, at: f64, tokens: &DesignTokens) -> bool {
    if !matches!(crate::style::outline_of(&compiled.graph[n], tokens), crate::style::Outline::Pill) {
        return false;
    }
    let (start, len) = if matches!(side, Side::Top | Side::Bottom) { (nl.x, nl.width) } else { (nl.y, nl.height) };
    let r = crate::style::pill_radius(nl).min(len / 2.0);
    let over = (start + r - at).max(at - (start + len - r));
    over > r * SQUARE_DEG.to_radians().sin() + TOL
}

/// For a pill face whose ports `ps` (ascending) reach so far onto its rounded ends that
/// an arrow meets the curve more than [`SQUARE_DEG`] off square: the ports moved along
/// together, keeping their pitch, onto the face's straight part (centred on it when
/// they span more than it does), then each shorter move, half a pixel at a time, down to
/// the one that leaves the farthest end where the curve has turned [`SQUARE_DEG`]. The
/// judge keeps the longest that passes. A face's lone port is the corner slide's.
fn onto_straight(compiled: &CompiledGraph, n: NodeIndex, side: Side, nl: &NodeLayout, ps: &[(f64, usize, usize)], tokens: &DesignTokens) -> Vec<Vec<f64>> {
    if !matches!(crate::style::outline_of(&compiled.graph[n], tokens), crate::style::Outline::Pill) {
        return Vec::new();
    }
    let (start, len) = if matches!(side, Side::Top | Side::Bottom) { (nl.x, nl.width) } else { (nl.y, nl.height) };
    let r = crate::style::pill_radius(nl).min(len / 2.0);
    let (s_lo, s_hi) = (start + r, start + len - r);
    let (first, last) = (ps[0].0, ps[ps.len() - 1].0);
    // How far the farthest end stands onto a curve, with the ports moved by `d`.
    let over = |d: f64| (s_lo - first - d).max(last + d - s_hi).max(0.0);
    let square = r * SQUARE_DEG.to_radians().sin();
    if over(0.0) <= square + TOL {
        return Vec::new();
    }
    let full = if last - first <= s_hi - s_lo {
        if first < s_lo { s_lo - first } else { s_hi - last }
    } else {
        (s_lo + s_hi - first - last) / 2.0
    };
    let floor = over(full).max(square);
    (0..)
        .map(|k| full - full.signum() * k as f64 * TOL)
        .take_while(|d| d * full > 0.0 && over(*d) <= floor + 1e-9)
        .map(|d| ps.iter().map(|p| p.0 + d).collect())
        .collect()
}

/// How far, summed over the faces several ports share, the middle of each face's ports
/// stands off the face's middle, or on a table's side, each port off its row.
fn lopsided(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans, tokens: &DesignTokens) -> f64 {
    let routes = routes_of(compiled, layout, plans);
    face_ports(&routes)
        .into_iter()
        .filter(|(_, c)| *c >= 2)
        .map(|((n, side), _)| {
            let nl = &layout.positions[&n];
            let (lo, hi) = face_range(compiled, n, side, nl, tokens);
            let ps = shared_ports(&routes, n, side);
            // A table's side: how far its ports stand off the rows they name, or name
            // none, off the rows nearest an even spread round the face's middle.
            let mid = (lo + hi) / 2.0;
            let gap = (ps[ps.len() - 1].0 - ps[0].0) / (ps.len() - 1) as f64;
            let even: Vec<f64> = (0..ps.len()).map(|k| mid + (k as f64 - (ps.len() - 1) as f64 / 2.0) * gap).collect();
            let on_rows = row_middles(compiled, n, side, nl, tokens)
                .and_then(|rows| row_targets(compiled, nl, &routes, n, side, &ps, tokens).or_else(|| snap_to_rows(&even, &rows, tokens.min_port_pitch())));
            match on_rows {
                Some(to) => ps.iter().zip(&to).map(|(p, t)| (p.0 - t).abs()).sum(),
                None => (ps.iter().map(|p| p.0).sum::<f64>() / ps.len() as f64 - mid).abs(),
            }
        })
        .sum()
}

/// The drawing with the ports `ps` of one face moved along it to `to`, each by the move
/// of section 70 (a bent end) or 71 (a straight line, whose far face has to take it),
/// the ports moving outward first so none passes another; `None` when one is refused.
/// A straight arrow from a bus stays.
#[allow(clippy::too_many_arguments)]
fn balanced(compiled: &CompiledGraph, start: &LayoutResult, layout: &LayoutResult, plans: &Plans, ps: &[(f64, usize, usize)], to: &[f64], node_spacing: f64, tokens: &DesignTokens) -> Option<(LayoutResult, Plans)> {
    let first = routes_of(compiled, layout, plans);
    let mut order: Vec<usize> = (0..ps.len()).filter(|&k| (to[k] - ps[k].0).abs() >= TOL).collect();
    order.sort_by(|&a, &b| {
        let (da, db) = (to[a] - ps[a].0, to[b] - ps[b].0);
        (da > 0.0).cmp(&(db > 0.0)).then(if da > 0.0 { ps[b].0.total_cmp(&ps[a].0) } else { ps[a].0.total_cmp(&ps[b].0) })
    });
    let (mut l, mut p) = (layout.clone(), plans.clone());
    for k in order {
        let (from, i0, j) = ps[k];
        let routes = routes_of(compiled, &l, &p);
        let ports = face_ports(&routes);
        let i = routes.iter().position(|r| r.edge == first[i0].edge)?;
        let r = &routes[i];
        let shift = match straight_axis(&r.pts) {
            Some(_) if !(r.port[0] && r.port[1]) => return None,
            Some(_) => {
                // The far end, when it holds its face alone, comes no further off its middle.
                let o = 1 - j;
                let mid = centres(compiled, &l, r, tokens)[o];
                if ports.get(&(r.ends[o], r.sides[o])) == Some(&1) && (to[k] - mid).abs() > (from - mid).abs() + TOL {
                    // Under a pixel off its row it stays, and the table's other ports may move.
                    if (to[k] - from).abs() < 1.0 && row_middles(compiled, r.ends[j], r.sides[j], &l.positions[&r.ends[j]], tokens).is_some() {
                        continue;
                    }
                    return None;
                }
                Shift::Line(to[k])
            }
            None => Shift::End(j),
        };
        (l, p) = moved_with(compiled, start, &l, &p, &routes, &ports, i, &[], to[k] - from, shift, node_spacing, tokens).ok()?;
    }
    Some((l, p))
}

/// Length of the leg leaving the end of `pts` other than `j`.
fn far_leg(pts: &[Pt], j: usize) -> f64 {
    let n = pts.len();
    if j == 1 { seg_len(pts[0], pts[1]) } else { seg_len(pts[n - 1], pts[n - 2]) }
}

/// Whether a move's drawing, with `after` defects and `off` misalignment, lowers the
/// misalignment of the drawing it replaces (`score`, `was`) and counts no more of any
/// defect.
fn better(after: &(Vec<usize>, f64), off: f64, score: &(Vec<usize>, f64), was: f64) -> bool {
    off < was - TOL && after.0.iter().zip(&score.0).all(|(a, b)| a <= b) && after.1 <= score.1 + 1e-6
}

/// The moves that would line up route `i` (straight, both ends on node faces), best
/// first: which end's node moves (`0` source, `1` target), by how much across the line,
/// and where the line then runs. An end lines up when it holds its face alone; an end
/// whose face holds other ports keeps its port where it is on the face, but for the
/// last move, in which no node moves and the line slides along that face.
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
    // Last, with no node moving, the line slides onto the middle of the face it holds
    // alone when the face at its other end, which holds other ports too, reaches there.
    let slide = (0..2).find(|&j| alone[j] && !alone[1 - j]).map(|j| (j, 0.0, centre[j]));
    out.into_iter().map(|(m, d, to, _)| (m, d, to)).chain(slide).collect()
}

/// The drawings in which the two nodes of straight route `i`, each holding its face alone
/// and their middles under half a tile apart, each move part of the way, a pixel at a
/// time, onto one middle: tried when neither can go the whole way (docs section 424).
#[allow(clippy::too_many_arguments)]
fn shared_moves<'a>(
    compiled: &'a CompiledGraph,
    start: &'a LayoutResult,
    layout: &'a LayoutResult,
    plans: &'a Plans,
    routes: &'a [Route],
    i: usize,
    ports: &'a HashMap<(NodeIndex, Side), usize>,
    node_spacing: f64,
    tokens: &'a DesignTokens,
) -> impl Iterator<Item = (LayoutResult, Plans)> + 'a {
    let r = &routes[i];
    let c = centres(compiled, layout, r, tokens);
    let d = c[1] - c[0];
    let whole = [0, 1].iter().all(|&j| r.port[j] && ports.get(&(r.ends[j], r.sides[j])) == Some(&1));
    let across = match (straight_axis(&r.pts), &layout.layered) {
        (Some(ax), Some(dir)) => (ax == 0) == (*dir == LayoutDirection::TopToBottom),
        (ax, None) => ax.is_some(),
        _ => false,
    };
    let steps = if whole && across && d.abs() < tokens.tile_size / 2.0 { d.abs().ceil() as usize } else { 0 };
    (1..steps).filter_map(move |k| {
        let part = k as f64 * d.signum();
        let (l, p) = moved(compiled, start, layout, plans, routes, ports, i, 0, part, c[0] + part, node_spacing, tokens)?;
        let then = routes_of(compiled, &l, &p);
        let i = then.iter().position(|q| q.edge == r.edge)?;
        moved(compiled, start, &l, &p, &then, &face_ports(&then), i, 1, part - d, c[0] + part, node_spacing, tokens)
    })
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

/// The route through `pts` with end `j` slid `d` along axis `ax` (its face): the leg into
/// the face moves with the end and the leg it turns from stretches ([`move_end`]), the
/// far end's own leg keeping a stub's length. A stretched leg that shrinks to nothing
/// takes its two bends with it when the legs either side then run on as one line.
fn slid(pts: &[Pt], j: usize, ax: usize, d: f64, stub: f64, jog: f64) -> Option<Vec<Pt>> {
    let n = pts.len();
    let far = |p: &[Pt]| if j == 0 { seg_len(p[p.len() - 2], p[p.len() - 1]) } else { seg_len(p[0], p[1]) };
    let mut out = pts.to_vec();
    if move_end(&mut out, j, ax, d, stub, jog).is_some() {
        return (far(&out) >= far(pts).min(stub) - 1e-6).then_some(out);
    }
    // Else the stretched leg may have shrunk to nothing: `run` points stand on the leg
    // into the face, the stretched leg's far point comes after them.
    let idx = |k: usize| if j == 0 { k } else { n - 1 - k };
    let end = at(pts[idx(0)], ax);
    let run = (1..n).take_while(|&k| (at(pts[idx(k)], ax) - end).abs() < TOL).count();
    if run == 0 || run + 2 >= n || (at(pts[idx(run + 1)], ax) - (at(pts[idx(run)], ax) + d)).abs() >= TOL {
        return None;
    }
    // The leg before it and the moved leg run on one way across the axis.
    let (before, moved) = (at(pts[idx(run + 1)], 1 - ax) - at(pts[idx(run + 2)], 1 - ax), at(pts[idx(run - 1)], 1 - ax) - at(pts[idx(run)], 1 - ax));
    if before * moved <= 0.0 {
        return None;
    }
    let line = at(pts[idx(run + 1)], ax);
    let mut out: Vec<Pt> = (0..n).filter(|&k| k != idx(run) && k != idx(run + 1)).map(|k| pts[k]).collect();
    let m = out.len();
    for k in 0..run {
        let p = &mut out[if j == 0 { k } else { m - 1 - k }];
        set(p, ax, line);
    }
    Some(out)
}

/// The route through `pts` without the step that leg `k` makes between legs `k - 1` and
/// `k + 1` when they run on the same way: the later of the two (`later`) or the earlier
/// moves across onto the other's line, the step and its two bends go, and the leg beyond
/// the moved one stretches, keeping its direction and at least a jog (a stub, when it is
/// an end's own leg). `None` when the legs run opposite ways (a U, not a step) or the
/// leg that would move is an end's own leg: the ends stay where they are.
fn unjogged(pts: &[Pt], k: usize, later: bool, stub: f64, jog: f64) -> Option<Vec<Pt>> {
    let n = pts.len();
    if k < 1 || k + 2 >= n {
        return None;
    }
    // The axis the step runs along, which the parallel legs cross.
    let ax = if (pts[k].1 - pts[k + 1].1).abs() < TOL { 0 } else { 1 };
    let way = |a: usize| at(pts[a + 1], 1 - ax) - at(pts[a], 1 - ax);
    if way(k - 1) * way(k + 1) <= 0.0 {
        return None;
    }
    // The moved leg's two points and the line they move to.
    let (moved, line) = if later { ([k + 1, k + 2], at(pts[k], ax)) } else { ([k - 1, k], at(pts[k + 1], ax)) };
    if moved[0] == 0 || moved[1] == n - 1 {
        return None;
    }
    // The leg beyond the moved one, which stretches.
    let beyond = if later { k + 2 } else { k - 2 };
    let mut out = pts.to_vec();
    for m in moved {
        set(&mut out[m], ax, line);
    }
    let along = |p: &[Pt]| at(p[beyond + 1], ax) - at(p[beyond], ax);
    let (before, after) = (along(pts), along(&out));
    let floor = if beyond == 0 || beyond + 2 == n { stub } else { jog };
    if after * before <= 0.0 || after.abs() < before.abs().min(floor) - 1e-6 {
        return None;
    }
    // The step's two ends now stand on one point between two legs on one line.
    out.drain(k..k + 2);
    Some(out)
}

fn seg_len(a: Pt, b: Pt) -> f64 {
    (a.0 - b.0).abs() + (a.1 - b.1).abs()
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

/// Whether `t` lies on the segment from `a` to `b`.
fn on_segment(t: Pt, a: Pt, b: Pt) -> bool {
    let (x0, y0, x1, y1) = seg_bounds(a, b);
    t.0 >= x0 - TOL && t.0 <= x1 + TOL && t.1 >= y0 - TOL && t.1 <= y1 + TOL
}

/// Whether `t` lies on the route through `pts`.
pub(crate) fn on_route(t: Pt, pts: &[Pt]) -> bool {
    pts.windows(2).any(|w| on_segment(t, w[0], w[1]))
}

/// The segment of `pts` that `t` lies on, preferring one whose two ends moved alike
/// between `pts` and `new` (a junction at a corner goes with the leg that moved whole).
fn host_segment(t: Pt, pts: &[Pt], new: &[Pt]) -> Option<usize> {
    let on = |k: usize| on_segment(t, pts[k], pts[k + 1]);
    let whole = |k: usize| {
        let (a, b) = ((new[k].0 - pts[k].0, new[k].1 - pts[k].1), (new[k + 1].0 - pts[k + 1].0, new[k + 1].1 - pts[k + 1].1));
        (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
    };
    let segs: Vec<usize> = (0..pts.len() - 1).filter(|&k| on(k)).collect();
    segs.iter().copied().find(|&k| whole(k)).or(segs.first().copied())
}

/// The drawing with node `routes[i].ends[m]` moved `d` across route `i`'s line and the
/// line at `line`, when the move keeps every clearance (see the module doc); `start` is
/// the drawing before the pass, whose group boxes grown groups are measured from. A straight
/// line from a moving node that cannot follow the move on its own takes its far node
/// along, so a column joined by straight lines slides as one.
#[allow(clippy::too_many_arguments)]
fn moved(
    compiled: &CompiledGraph,
    start: &LayoutResult,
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
    let anchor = routes[i].ends[1 - m];
    let mut moving = vec![routes[i].ends[m]];
    loop {
        match moved_with(compiled, start, layout, plans, routes, ports, i, &moving, d, Shift::Line(line), node_spacing, tokens) {
            Ok(out) => return Some(out),
            Err(Some(n)) if n != anchor && !moving.contains(&n) && moving.len() < MAX_COLUMN => moving.push(n),
            Err(_) => return None,
        }
    }
}

/// The most nodes a column move takes along.
const MAX_COLUMN: usize = 6;

/// How route `i` changes in a move.
#[derive(Clone, Copy)]
enum Shift {
    /// The straight route runs at this coordinate across its line, its `moving` nodes
    /// moved.
    Line(f64),
    /// End `j` of the bent route slides along its face, no node moving.
    End(usize),
    /// The bent route becomes the straight line between these faces of its two nodes,
    /// at this coordinate along them, no node moving.
    Straight([Side; 2], f64),
    /// The bent route's leg `k` stops being a step between two legs that run on the
    /// same way: the later of them (`true`) or the earlier moves onto the other's line
    /// ([`unjogged`]), no node moving.
    Jog(usize, bool),
    /// The meeting point at the bent route's end `j` (a bus point, not a port) moves
    /// along axis `ax`, every member end there with it ([`onto_turn`]), no node moving.
    Meet(usize, usize),
}

/// [`moved`] for a given set of moving nodes, or one bent route's end slid along its
/// face ([`Shift::End`]); `Err(Some(n))` when a straight line from a moving node to `n`
/// cannot follow the move unless `n` moves too.
#[allow(clippy::too_many_arguments)]
fn moved_with(
    compiled: &CompiledGraph,
    start: &LayoutResult,
    layout: &LayoutResult,
    plans: &Plans,
    routes: &[Route],
    ports: &HashMap<(NodeIndex, Side), usize>,
    i: usize,
    moving: &[NodeIndex],
    d: f64,
    shift: Shift,
    node_spacing: f64,
    tokens: &DesignTokens,
) -> Result<(LayoutResult, Plans), Option<NodeIndex>> {
    let ax = match shift {
        Shift::Line(_) => straight_axis(&routes[i].pts).ok_or(None)?,
        Shift::End(j) => face_axis(routes[i].sides[j]),
        Shift::Straight(sides, _) => face_axis(sides[0]),
        // No node moves and no end slides: the axis is not read.
        Shift::Jog(..) => 0,
        Shift::Meet(_, ax) => ax,
    };
    let (stub, jog) = (tokens.stub_clearance(), tokens.polish_min_jog());
    let shifts = d.abs() >= TOL && !moving.is_empty();
    let mut l2 = layout.clone();
    if shifts {
        for &x in moving {
            // A loop on the node has a shape of its own the pass does not move.
            if compiled.graph.edges(x).any(|e| e.source() == e.target()) {
                return Err(None);
            }
            let nl = l2.positions.get_mut(&x).ok_or(None)?;
            if ax == 0 {
                nl.x += d;
            } else {
                nl.y += d;
            }
        }
    }
    let mut pts: Vec<Vec<Pt>> = routes.iter().map(|r| r.pts.clone()).collect();
    let mut sides: Vec<[Side; 2]> = routes.iter().map(|r| r.sides).collect();
    let mut changed = vec![false; routes.len()];
    match shift {
        Shift::Line(line) => {
            // The line runs inside both faces' port ranges.
            for j in 0..2 {
                let n = routes[i].ends[j];
                let (lo, hi) = face_range(compiled, n, routes[i].sides[j], &l2.positions[&n], tokens);
                if line < lo - TOL || line > hi + TOL {
                    return Err(None);
                }
            }
            // An end that slides along its face keeps a pitch (or the gap it had, if
            // less) from the face's other ports.
            let was = at(routes[i].pts[0], ax);
            for (j, &n) in routes[i].ends.iter().enumerate() {
                let now = line - if moving.contains(&n) { d } else { 0.0 };
                let crowds = |q: &Route| {
                    (0..2).any(|e| q.port[e] && q.ends[e] == n && q.sides[e] == routes[i].sides[j] && {
                        let c = at(end_point(&q.pts, e), ax);
                        (now - c).abs() < (was - c).abs().min(tokens.min_port_pitch()) - 1e-6
                    })
                };
                if (now - was).abs() >= TOL && routes.iter().enumerate().any(|(q, x)| q != i && crowds(x)) {
                    return Err(None);
                }
            }
            for p in &mut pts[i] {
                set(p, ax, line);
            }
        }
        Shift::End(j) => pts[i] = slid(&routes[i].pts, j, ax, d, stub, jog).ok_or(None)?,
        Shift::Jog(k, later) => pts[i] = unjogged(&routes[i].pts, k, later, stub, jog).ok_or(None)?,
        Shift::Meet(j, _) => {
            let t = end_point(&routes[i].pts, j);
            for (k, r) in routes.iter().enumerate() {
                for e in (0..2).filter(|&e| !r.port[e] && seg_len(end_point(&r.pts, e), t) < TOL) {
                    move_end(&mut pts[k], e, ax, d, stub, jog).ok_or(None)?;
                    changed[k] = true;
                }
            }
        }
        Shift::Straight(faces, line) => {
            sides[i] = faces;
            pts[i] = [0, 1]
                .map(|j| {
                    let nl = &l2.positions[&routes[i].ends[j]];
                    let mut p = crate::routing::port_point(nl, faces[j], 0.5);
                    set(&mut p, ax, line);
                    p
                })
                .to_vec();
        }
    }
    changed[i] = true;
    if shifts {
        for (k, r) in routes.iter().enumerate() {
            if k == i {
                continue;
            }
            // A route between two moving nodes moves whole.
            if r.port[0] && r.port[1] && moving.contains(&r.ends[0]) && moving.contains(&r.ends[1]) {
                for p in &mut pts[k] {
                    let v = at(*p, ax) + d;
                    set(p, ax, v);
                }
                changed[k] = true;
                continue;
            }
            for j in 0..2 {
                if !(r.port[j] && moving.contains(&r.ends[j])) {
                    continue;
                }
                // Another straight line from the node across the move goes with it whole
                // when its far end holds its face alone, the face still takes it, and
                // the line comes no further off that face's middle; otherwise its far
                // node has to move too.
                if straight_axis(&r.pts) == Some(ax) {
                    let o = 1 - j;
                    if !r.port[o] {
                        return Err(None);
                    }
                    let (lo, hi) = face_range(compiled, r.ends[o], r.sides[o], &l2.positions[&r.ends[o]], tokens);
                    let (from, to) = (at(r.pts[0], ax), at(r.pts[0], ax) + d);
                    let mid = face_middle(compiled, r.edge, r.ends[o], r.sides[o], &l2.positions[&r.ends[o]], tokens);
                    if ports.get(&(r.ends[o], r.sides[o])) != Some(&1) || to < lo - TOL || to > hi + TOL || (to - mid).abs() > (from - mid).abs() + TOL {
                        return Err(Some(r.ends[o]));
                    }
                    for p in &mut pts[k] {
                        set(p, ax, to);
                    }
                    changed[k] = true;
                    continue;
                }
                if move_end(&mut pts[k], j, ax, d, stub, jog).is_none() {
                    return Err(None);
                }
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
                // The end's index before and after the move (a route that lost a step has
                // fewer points).
                let (end, now) = if j == 0 { (0, 0) } else { (r.pts.len() - 1, pts[k].len() - 1) };
                let t = r.pts[end];
                if (pts[k][now].0 - t.0).abs() > 1e-9 || (pts[k][now].1 - t.1).abs() > 1e-9 {
                    continue;
                }
                // The host is the line the end sits on: a sibling member ending at the same
                // point carries nothing, and taking it would leave this end behind while
                // the trunk moves (two dots, docs section 82).
                let rides = |h: usize| on_route(t, &routes[h].pts) && !(0..2).any(|e| !routes[h].port[e] && seg_len(end_point(&routes[h].pts, e), t) < TOL);
                let Some(h) = (0..routes.len()).find(|&h| h != k && changed[h] && rides(h)) else { continue };
                // A route that merged two bends away no longer has the leg the end sat on.
                if pts[h].len() != routes[h].pts.len() {
                    return Err(None);
                }
                let Some(seg) = host_segment(t, &routes[h].pts, &pts[h]) else { return Err(None) };
                let Some(t2) = follow(t, &routes[h].pts, &pts[h], seg) else { return Err(None) };
                let delta = (t2.0 - t.0, t2.1 - t.1);
                if delta.0.abs() < 1e-9 && delta.1.abs() < 1e-9 {
                    continue;
                }
                if at(delta, 1 - ax).abs() > 1e-9 {
                    return Err(None);
                }
                if move_end(&mut pts[k], j, ax, at(delta, ax), stub, jog).is_none() {
                    return Err(None);
                }
                changed[k] = true;
                more = true;
            }
        }
        if !more {
            break;
        }
    }
    if shifts {
        let fed: Vec<(NodeIndex, NodeIndex)> = routes.iter().flat_map(|r| (0..2).filter(|&j| r.port[j] && r.sides[j] == Side::Top).map(|j| (r.ends[j], r.ends[1 - j]))).collect();
        grow_groups(compiled, start, &mut l2, &fed, tokens);
        box_fits(compiled, layout, &l2, moving, ax, d, node_spacing, tokens)?;
    }
    // Every route keeps its clearance from the boxes it passes (its own ends' aside).
    for (k, r) in routes.iter().enumerate() {
        if !changed[k] && !shifts {
            continue;
        }
        for (n, nl) in &l2.positions {
            if r.ends.contains(n) || (!changed[k] && !moving.contains(n)) {
                continue;
            }
            let gap = |ps: &[Pt], b: (f64, f64, f64, f64)| ps.windows(2).map(|w| rect_gap(seg_bounds(w[0], w[1]), b)).fold(f64::INFINITY, f64::min);
            let (before, after) = (gap(&r.pts, bounds(&layout.positions[n])), gap(&pts[k], bounds(nl)));
            if after < before.min(stub) - 1e-6 {
                return Err(None);
            }
        }
    }
    // And from the other routes, unless the two meet at a node.
    let pitch = tokens.min_port_pitch();
    let apart = |a: &[Pt], b: &[Pt]| a.windows(2).flat_map(|v| b.windows(2).map(move |w| rect_gap(seg_bounds(v[0], v[1]), seg_bounds(w[0], w[1])))).fold(f64::INFINITY, f64::min);
    for (k, r) in routes.iter().enumerate().filter(|(k, _)| changed[*k]) {
        for (q, o) in routes.iter().enumerate() {
            if q == k || r.ends.iter().any(|n| o.ends.contains(n)) {
                continue;
            }
            if apart(&pts[k], &pts[q]) < apart(&r.pts, &o.pts).min(pitch) - 1e-6 {
                return Err(None);
            }
        }
    }
    // And runs along no group border closer than the review's hug band, or than it did.
    let (g1, g2) = (groups::group_rects(compiled, layout, tokens), groups::group_rects(compiled, &l2, tokens));
    let band = crate::review::hug_band(tokens);
    for (k, r) in routes.iter().enumerate().filter(|(k, _)| changed[*k]) {
        if g1.iter().zip(&g2).any(|(a, b)| a.zip(*b).is_some_and(|(a, b)| border_gap(&pts[k], b) < border_gap(&r.pts, a).min(band) - 1e-6)) {
            return Err(None);
        }
    }
    // And comes onto no group title it kept off.
    let (z1, z2) = (title_texts(compiled, layout, tokens), title_texts(compiled, &l2, tokens));
    let crosses = |ps: &[Pt], z: &Option<(f64, f64, f64, f64)>| z.is_some_and(|z| crosses(ps, z));
    for (k, r) in routes.iter().enumerate().filter(|(k, _)| changed[*k]) {
        if z1.iter().zip(&z2).any(|(a, b)| crosses(&pts[k], b) && !crosses(&r.pts, a)) {
            return Err(None);
        }
    }
    let mut p2 = plans.clone();
    for (k, r) in routes.iter().enumerate() {
        if !changed[k] {
            continue;
        }
        let plan = p2.get_mut(&r.edge).ok_or(None)?;
        let ps = &pts[k];
        let frac = |n: NodeIndex, side: Side, q: Pt| {
            let nl = &l2.positions[&n];
            match side {
                Side::Top | Side::Bottom => (q.0 - nl.x) / nl.width,
                Side::Left | Side::Right => (q.1 - nl.y) / nl.height,
            }
        };
        [plan.src_side, plan.dst_side] = sides[k];
        if r.port[0] {
            plan.exit_port = frac(r.ends[0], sides[k][0], ps[0]);
        } else {
            plan.start = Some(ps[0]);
        }
        if r.port[1] {
            plan.entry_port = frac(r.ends[1], sides[k][1], ps[ps.len() - 1]);
        } else {
            plan.junction = Some(ps[ps.len() - 1]);
        }
        plan.waypoints = ps[1..ps.len() - 1].to_vec();
    }
    Ok((l2, p2))
}

/// Whether a leg of `pts` comes into the box `z` (`(x0, y0, x1, y1)`).
pub(crate) fn crosses(pts: &[Pt], z: (f64, f64, f64, f64)) -> bool {
    pts.windows(2).map(|w| seg_bounds(w[0], w[1])).any(|b| b.0 < z.2 && b.2 > z.0 && b.1 < z.3 && b.3 > z.1)
}

/// How near a leg of `pts` running along a border of the group box `(x, y, w, h)`, and
/// beside it for more than a point, comes to that border.
pub(crate) fn border_gap(pts: &[Pt], (x, y, w, h): (f64, f64, f64, f64)) -> f64 {
    let lines = [(1, y, x, x + w), (1, y + h, x, x + w), (0, x, y, y + h), (0, x + w, y, y + h)];
    let mut gap = f64::INFINITY;
    for s in pts.windows(2) {
        for &(ax, c, lo, hi) in &lines {
            // A leg along the border holds coordinate `ax` and runs along the other.
            let (a, b) = (at(s[0], 1 - ax), at(s[1], 1 - ax));
            if (at(s[0], ax) - at(s[1], ax)).abs() < TOL && a.max(b).min(hi) - a.min(b).max(lo) > TOL {
                gap = gap.min((at(s[0], ax) - c).abs());
            }
        }
    }
    gap
}

/// Each group's title text as the renderer draws it (its icon first, when it has one),
/// widened all round by the air an arrow keeps from a node's caption (docs section 421):
/// what a moved route keeps off. The router's title zone
/// (`routing::compute_group_title_zones`) reaches further, which would refuse lines that
/// clear the text.
pub(crate) fn title_texts(compiled: &CompiledGraph, layout: &LayoutResult, tokens: &DesignTokens) -> Vec<Option<(f64, f64, f64, f64)>> {
    let ((ix, iy), air, lh) = (groups::group_title_inset(tokens), crate::routing::caption_clearance(tokens), tokens.line_height(tokens.group_title_font_size));
    groups::group_rects(compiled, layout, tokens)
        .into_iter()
        .enumerate()
        .map(|(g, r)| {
            let (x, y, _, _) = r?;
            let (group, wrapped) = (&compiled.groups[g], layout.group_title_wrapped.contains(&g));
            let lines = groups::group_title_lines(group, tokens, wrapped).len() as f64;
            Some((x + ix - air, y + iy - air, x + ix + groups::title_text_width(group, tokens, wrapped) + air, y + iy + lines * lh + air))
        })
        .collect()
}

/// Sets each fixed group box (the compactor's) to its box in `before` (the drawing
/// before the pass), widened by as much as a moved node or a widened inner group now
/// reaches past its padding, so the group keeps its padding round its content and gives
/// back what an earlier move took; a box that follows its content needs nothing. The
/// room the layout left for the title (`group_title_shift`) is kept only left of a node
/// an arrow from outside the group enters over its top face, past the title (`fed`: each
/// top-face port's node and the arrow's other end).
pub(crate) fn grow_groups(compiled: &CompiledGraph, before: &LayoutResult, after: &mut LayoutResult, fed: &[(NodeIndex, NodeIndex)], tokens: &DesignTokens) {
    let Some(mut fixed) = after.fixed_group_rects.clone() else { return };
    let rects = groups::group_rects(compiled, before, tokens);
    let ext = |r: (f64, f64, f64, f64)| (r.0, r.1, r.0 + r.2, r.1 + r.3);
    for g in compiled.group_tree.outer_first().into_iter().rev() {
        let Some(r1) = rects[g].map(ext) else { continue };
        // The content's reach before and after, and the padding in from the border.
        let mut hull = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut now = hull;
        let (mut fed_hull, mut fed_now) = (f64::INFINITY, f64::INFINITY);
        let add = |h: &mut (f64, f64, f64, f64), b: (f64, f64, f64, f64)| *h = (h.0.min(b.0), h.1.min(b.1), h.2.max(b.2), h.3.max(b.3));
        for n in &compiled.group_nodes[g] {
            if let (Some(a), Some(b)) = (before.positions.get(n), after.positions.get(n)) {
                add(&mut hull, bounds(a));
                add(&mut now, bounds(b));
                if fed.iter().any(|&(m, o)| m == *n && !compiled.group_of(o).is_some_and(|h| compiled.group_tree.contains(g, h))) {
                    (fed_hull, fed_now) = (fed_hull.min(a.x), fed_now.min(b.x));
                }
            }
        }
        for c in compiled.group_tree.children(g) {
            if let (Some(a), Some(b)) = (rects[c].map(ext), fixed[c].map(ext)) {
                add(&mut hull, a);
                add(&mut now, b);
            }
        }
        let gp = groups::group_padding(tokens, &compiled.groups[g], hull.2 - hull.0, hull.3 - hull.1, before.group_title_wrapped.contains(&g));
        let shift = before.group_title_shift.get(&g).copied().unwrap_or(0.0);
        let inner = (hull.0.min(r1.0 + gp.left), hull.1.min(r1.1 + gp.top), hull.2.max(r1.2 - gp.right), hull.3.max(r1.3 - gp.bottom));
        let left = (now.0 - inner.0).min(fed_now - fed_hull.min(r1.0 + gp.left + shift));
        let grown = (r1.0 + left.min(0.0), r1.1 + (now.1 - inner.1).min(0.0), r1.2 + (now.2 - inner.2).max(0.0), r1.3 + (now.3 - inner.3).max(0.0));
        fixed[g] = Some((grown.0, grown.1, grown.2 - grown.0, grown.3 - grown.1));
    }
    after.fixed_group_rects = Some(fixed);
}

/// Whether the `moving` nodes, moved from their places in `before` to their places in
/// `after`, keep the node spacing (or the gap they had, if less) from every other node,
/// keep a group's padding from groups they are not in, and come onto no title they were
/// not already on. A group whose border follows its content grows with a node moved
/// past its padding when its new border keeps a group's padding (or the gap it had, if
/// less) from the groups it does not nest with and the nodes outside it, and no node
/// comes onto its title; a group of fixed size keeps the node within its padding (or as
/// far as its content already reaches).
#[allow(clippy::too_many_arguments)]
pub(crate) fn box_fits(compiled: &CompiledGraph, before: &LayoutResult, after: &LayoutResult, moving: &[NodeIndex], ax: usize, d: f64, node_spacing: f64, tokens: &DesignTokens) -> Result<(), Option<NodeIndex>> {
    let rects = groups::group_rects(compiled, before, tokens);
    let rects2 = groups::group_rects(compiled, after, tokens);
    let rect = |r: &Option<(f64, f64, f64, f64)>| r.map(|(x, y, w, h)| (x, y, x + w, y + h));
    let within = |g: usize, n: NodeIndex| compiled.group_of(n).is_some_and(|h| compiled.group_tree.contains(g, h));
    let pad = tokens.group_pad();
    for &x in moving {
        let (old, new) = (bounds(&before.positions[&x]), bounds(&after.positions[&x]));
        for (n, nl) in &after.positions {
            if !moving.contains(n) && rect_gap(new, bounds(nl)) < rect_gap(old, bounds(&before.positions[n])).min(node_spacing) - 1e-6 {
                // A node ahead of the move is pushed along.
                let ahead = (at(centre(bounds(nl)), ax) - at(centre(old), ax)) * d > 0.0;
                return Err(ahead.then_some(*n));
            }
        }
        for (g, r) in rects.iter().enumerate() {
            let (Some(r1), Some(r2)) = (rect(r), rect(&rects2[g])) else { continue };
            if !within(g, x) && rect_gap(new, r2) < rect_gap(old, r1).min(pad) - 1e-6 {
                return Err(None);
            }
        }
    }
    for g in 0..rects.len() {
        let (Some(r1), Some(r2)) = (rect(&rects[g]), rect(&rects2[g])) else { continue };
        if (0..4).all(|k| ([r1.0, r1.1, r1.2, r1.3][k] - [r2.0, r2.1, r2.2, r2.3][k]).abs() < 1e-6) {
            continue;
        }
        for h in 0..rects.len() {
            let (Some(h1), Some(h2)) = (rect(&rects[h]), rect(&rects2[h])) else { continue };
            if !compiled.group_tree.contains(g, h) && !compiled.group_tree.contains(h, g) && rect_gap(r2, h2) < rect_gap(r1, h1).min(pad) - 1e-6 {
                return Err(None);
            }
        }
        for (n, nl) in &after.positions {
            if !within(g, *n) && rect_gap(r2, bounds(nl)) < rect_gap(r1, bounds(&before.positions[n])).min(pad) - 1e-6 {
                return Err(None);
            }
        }
    }
    let overlaps = |b: (f64, f64, f64, f64), z: &crate::routing::GroupTitleZone| b.0 < z.max_x && b.2 > z.min_x && b.1 < z.max_y && b.3 > z.min_y;
    let (z1, z2) = (crate::routing::compute_group_title_zones(compiled, before, tokens), crate::routing::compute_group_title_zones(compiled, after, tokens));
    let ok = after.positions.iter().all(|(n, nl)| z1.iter().zip(&z2).all(|(a, b)| !overlaps(bounds(nl), b) || overlaps(bounds(&before.positions[n]), a)));
    if !ok {
        return Err(None);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fan-out from `s` below to `a` and `b` beside each other's column on the left:
    /// the trunk to `b` rises from `s`'s top at x=1290 and turns left at y=177; `a`'s
    /// branch starts on that leg 7 px short of the turn and rises at x=1283. The trunk
    /// and the branch must leave the dot on one line (docs section 150).
    #[test]
    fn a_bus_point_a_jog_short_of_the_trunks_turn_moves_onto_it() {
        let payload = rdg_schema::DiagramPayload::from_yaml("nodes: [{id: s}, {id: a}, {id: b}]\nedges: [{from: s, to: [a, b]}]\n").unwrap();
        let compiled = rdg_graph::build_graph(&payload).unwrap();
        let mut positions = HashMap::new();
        for (id, x, y, w) in [("s", 1250.0, 466.0, 80.0), ("a", 1105.0, 57.0, 120.0), ("b", 1105.0, 147.0, 120.0)] {
            positions.insert(compiled.node_map[id], NodeLayout { x, y, width: w, height: 60.0 });
        }
        let mut layout = LayoutResult { positions, layered: Some(LayoutDirection::TopToBottom), ..Default::default() };
        let edge = |to: &str| compiled.graph.edge_indices().find(|&e| compiled.graph[compiled.graph.edge_endpoints(e).unwrap().1].id == to).unwrap();
        let (branch, trunk) = (edge("a"), edge("b"));
        let plan = |waypoints: Vec<Pt>, start: Option<Pt>| EdgeRoutingPlan { src_side: Side::Top, dst_side: Side::Right, exit_port: 0.5, entry_port: 0.5, channel_y: 0.0, corridor_x: 0.0, waypoints, corridor_bucket_size: 1, searched: true, junction: None, start };
        let mut plans: Plans = [(trunk, plan(vec![(1290.0, 177.0)], None)), (branch, plan(vec![(1283.0, 87.0)], Some((1283.0, 177.0))))].into_iter().collect();
        line_up_arrows(&compiled, &mut layout, &mut plans, 40.0, &DesignTokens::default());
        let trunk_path = edge_full_path(&compiled, &layout, trunk, &plans[&trunk]).unwrap();
        let branch_path = edge_full_path(&compiled, &layout, branch, &plans[&branch]).unwrap();
        // The trunk's last vertical leg before the dot, and the branch's first leg from it.
        let rise = trunk_path.windows(2).find(|w| (w[0].0 - w[1].0).abs() < 0.5).expect("the trunk rises");
        assert_eq!(branch_path[0], (rise[1].0, rise[1].1), "the dot stands off the trunk's turn: trunk {trunk_path:?}, branch {branch_path:?}");
        assert_eq!(branch_path[1].0, rise[0].0, "the branch rises off the trunk's line: trunk {trunk_path:?}, branch {branch_path:?}");
    }
}
