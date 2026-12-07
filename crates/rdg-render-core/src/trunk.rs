//! Bundles the arrows of a *collector*: three or more edges of one meaning (same label
//! and look) from members of one group to one node outside it — every service of a
//! domain writing one store, every tier tracing to one collector. Drawn one by one
//! they are a ribbon of parallel lines a reader cannot tell apart; drawn as a bundle
//! they are one trunk with the arrowhead and the label, and the other arrows join it
//! just outside the group's border, each at its own junction dot on a short ladder.
//!
//! Runs on the finished routes. The trunk is the member with the shortest route among
//! those leaving the group by the majority face; a member joins when its own route
//! leaves by that face too, its path is cut at the border, dropped a lane or more past
//! the border and run across to the trunk's line — as long as that run clips no node.
//! Members nearer the trunk join higher, so no ladder rung crosses another's drop.
//! Numbered edges are never bundled: each step needs its own arrow.
//!
//! The mirror image, a *fan-out* (one gateway calling every service of a domain with
//! the same protocol), bundles the same way with the roles swapped: one trunk runs
//! from the source to the group's border, and the other arrows branch off it just
//! outside the border, each starting at its own junction dot.

use rdg_layout::switches::{self, Topic};
use std::collections::HashMap;

use petgraph::stable_graph::{EdgeIndex, NodeIndex};
use rdg_graph::CompiledGraph;
use rdg_layout::{DesignTokens, LayoutResult};

use crate::routing::{EdgeRoutingPlan, Side, edge_full_path, node_obstacles, resolve_edge_layout};

type Pt = (f64, f64);

/// Fewest same-meaning arrows from one group to one node that make a bundle.
const MIN_BUNDLE: usize = 3;

/// Where segment `a→b` of an axis-aligned path leaves rect `r` (first point strictly
/// outside), as the index of the first outside point and the crossing point.
fn exit_of(path: &[Pt], r: (f64, f64, f64, f64)) -> Option<(usize, Pt, Side)> {
    let (x0, y0, x1, y1) = r;
    let inside = |p: Pt| p.0 > x0 && p.0 < x1 && p.1 > y0 && p.1 < y1;
    if !inside(path[0]) {
        return None;
    }
    for (k, w) in path.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        if inside(b) {
            continue;
        }
        // Crossing of a→b with the rect border (axis-aligned legs).
        let (cross, side) = if (a.0 - b.0).abs() < 0.5 {
            if b.1 >= y1 { ((a.0, y1), Side::Bottom) } else { ((a.0, y0), Side::Top) }
        } else if b.0 >= x1 {
            ((x1, a.1), Side::Right)
        } else {
            ((x0, a.1), Side::Left)
        };
        return Some((k + 1, cross, side));
    }
    None
}

/// Which way a bundle runs: many members of a group into one node, or one node into
/// many members of a group.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Fan {
    In,
    Out,
}

/// Joins each collector's member arrows to its trunk, fan-ins and fan-outs alike (see
/// the module docs).
/// `allowed` says which of `compiled.sets` to bundle; the collectors found among the
/// groups bundle regardless.
pub fn bundle_collectors(compiled: &CompiledGraph, layout: &LayoutResult, plans: &mut HashMap<EdgeIndex, EdgeRoutingPlan>, tokens: &DesignTokens, allowed: &dyn Fn(usize) -> bool) {
    if layout.sequence_info.is_some() {
        return;
    }
    let mut done = bundle(compiled, layout, plans, tokens, Fan::In, allowed);
    done.extend(bundle(compiled, layout, plans, tokens, Fan::Out, allowed));
    // A set that found no ladder at its listed nodes ladders at the other end.
    for k in 0..compiled.sets.len() {
        if !done.contains(&k) && allowed(k) {
            fan_at_shared(compiled, layout, plans, tokens, k);
        }
    }
}

/// Whether a rung from `a` to `b` would run within a lane of another arrow's parallel
/// leg, or within a border lane of a group border line (where it would read as part
/// of the box).
fn crowded_by(others: &[Vec<Pt>], borders: &[(bool, f64, f64, f64)], lane: f64, min_parallel: f64, a: Pt, b: Pt) -> bool {
    let vertical = (a.0 - b.0).abs() < 0.5;
    let (at, lo, hi) = if vertical { (a.0, a.1.min(b.1), a.1.max(b.1)) } else { (a.1, a.0.min(b.0), a.0.max(b.0)) };
    let by_legs = others.iter().any(|p| {
        p.windows(2).any(|w| {
            let same_way = if vertical { (w[0].0 - w[1].0).abs() < 0.5 } else { (w[0].1 - w[1].1).abs() < 0.5 };
            let (wat, wlo, whi) = if vertical { (w[0].0, w[0].1.min(w[1].1), w[0].1.max(w[1].1)) } else { (w[0].1, w[0].0.min(w[1].0), w[0].0.max(w[1].0)) };
            same_way && (wat - at).abs() < lane && hi.min(whi) - lo.max(wlo) > min_parallel
        })
    });
    by_legs || borders.iter().any(|&(v, bat, blo, bhi)| v == vertical && (bat - at).abs() < lane * 1.25 && hi.min(bhi) - lo.max(blo) > min_parallel)
}

/// The rung line for a member: of the lines within the ladder's room and the member's
/// own leg, the first not crowded by other arrows or borders that crosses the fewest
/// other arrows with its drop and rung; `None` when no line is left. Returns the
/// rung index and its drop and junction points.
#[derive(Clone, Copy)]
struct Ladder {
    clearance: f64,
    lane: f64,
    /// How far the trunk's leg runs past the face.
    room: f64,
    /// How far the member's own leg runs past the face.
    own_leg: f64,
    side: Side,
    cross: Pt,
    trunk_cross: Pt,
}

fn best_rung(from_rung: usize, l: &Ladder, others: &[Vec<Pt>], crowded: &dyn Fn(Pt, Pt) -> bool) -> Option<(usize, Pt, Pt)> {
    let (clearance, lane, side, cross, trunk_cross) = (l.clearance, l.lane, l.side, l.cross, l.trunk_cross);
    let mut best: Option<(usize, usize, Pt, Pt)> = None;
    for rung in from_rung..from_rung + 4 {
        let depth = clearance + (rung as f64) * lane;
        if depth + lane > l.room || depth > l.own_leg + 0.5 {
            break;
        }
        let (drop, junction) = match side {
            Side::Bottom => ((cross.0, cross.1 + depth), (trunk_cross.0, cross.1 + depth)),
            Side::Top => ((cross.0, cross.1 - depth), (trunk_cross.0, cross.1 - depth)),
            Side::Right => ((cross.0 + depth, cross.1), (cross.0 + depth, trunk_cross.1)),
            Side::Left => ((cross.0 - depth, cross.1), (cross.0 - depth, trunk_cross.1)),
        };
        if crowded(drop, junction) {
            continue;
        }
        let legs = [cross, drop, junction];
        let crossings: usize = others.iter().map(|p| crate::polish::crossing_points(&legs, p).len()).sum();
        if best.is_none_or(|(c, ..)| crossings < c) {
            best = Some((crossings, rung, drop, junction));
        }
        if crossings == 0 {
            break;
        }
    }
    best.map(|(_, r, d, j)| (r, d, j))
}

/// The rung for a member whose flank of the trunk another member (`prev`, its drop)
/// already joined from at the current rung: a tee into that member's rung, so the
/// members share one bus with a dot per member, not a ladder of rungs a lane apart; a
/// deeper rung of its own only when that line is taken.
fn shared_rung(rung: usize, prev: Option<Pt>, l: &Ladder, others: &[Vec<Pt>], crowded: &dyn Fn(Pt, Pt) -> bool) -> Option<(usize, Pt, Pt)> {
    let Some(p) = prev else { return best_rung(rung, l, others, crowded) };
    let tee = Ladder { trunk_cross: p, ..*l };
    best_rung(rung, &tee, others, crowded).filter(|(r, _, _)| *r == rung).or_else(|| best_rung(rung + 1, l, others, crowded))
}

/// Group border lines as `(vertical?, at, lo, hi)`.
fn border_lines(group_rects: &[Option<(f64, f64, f64, f64)>]) -> Vec<(bool, f64, f64, f64)> {
    group_rects.iter().flatten().flat_map(|&(x, y, w, h)| [(true, x, y, y + h), (true, x + w, y, y + h), (false, y, x, x + w), (false, y + h, x, x + w)]).collect()
}

/// How far a route runs straight on past `cross` (its first point outside, `path[k]`)
/// along the face's normal: the room a ladder has on that route.
fn outward_of(path: &[Pt], k: usize, cross: Pt, side: Side) -> (f64, bool) {
    let end = path[k];
    match side {
        Side::Bottom => (end.1 - cross.1, end.0 == cross.0),
        Side::Top => (cross.1 - end.1, end.0 == cross.0),
        Side::Right => (end.0 - cross.0, end.1 == cross.1),
        Side::Left => (cross.0 - end.0, end.1 == cross.1),
    }
}

/// What a moved leg must keep clear of: node boxes, and other arrows and borders
/// (through `clear`), with the margin the check uses.
struct Room<'a> {
    obstacles: &'a [(NodeIndex, crate::routing::ObstacleRect)],
    clear: &'a dyn Fn(Pt, Pt) -> bool,
    margin: f64,
    /// One lane: the step between the lines tried when the first is taken.
    lane: f64,
}

/// Pushes a trunk's first bend past the face out to `needed`, so the ladder fits: the
/// bend and the leg after it move out together, when that leg stays clear of nodes
/// and other arrows and the leg beyond it still reaches past the new line. Returns
/// whether the path changed.
fn extend_trunk(path: &mut [Pt], k: usize, cross: Pt, side: Side, needed: f64, room: &Room<'_>) -> bool {
    let debug = switches::debug(Topic::Bundle);
    if k + 1 >= path.len() {
        return false;
    }
    let margin = room.margin;
    let vertical = matches!(side, Side::Top | Side::Bottom);
    let out = match side {
        Side::Bottom | Side::Right => 1.0,
        Side::Top | Side::Left => -1.0,
    };
    let (bend, next) = (path[k], path[k + 1]);
    // The leg after the bend runs along the face; the one beyond continues outward.
    let along_face = if vertical { (bend.1 - next.1).abs() < 0.5 } else { (bend.0 - next.0).abs() < 0.5 };
    if !along_face {
        return false;
    }
    // The needed line, or the next lanes out when it is taken.
    for step in 0..3 {
        let depth = needed + step as f64 * room.lane;
        let line = if vertical { cross.1 + out * depth } else { cross.0 + out * depth };
        if let Some(beyond) = path.get(k + 2) {
            let reach = if vertical { (beyond.1 - line) * out } else { (beyond.0 - line) * out };
            if reach < margin {
                if debug {
                    eprintln!("extend trunk: the leg beyond ends {reach:.0}px past the line {line:.0}");
                }
                return false;
            }
        }
        let (nb, nn) = if vertical { ((bend.0, line), (next.0, line)) } else { ((line, bend.1), (line, next.1)) };
        if let Some((n, _)) = room.obstacles.iter().find(|(_, o)| o.clips_segment(nb.0, nb.1, nn.0, nn.1, margin)) {
            if debug {
                eprintln!("extend trunk: the moved leg ({:.0},{:.0})-({:.0},{:.0}) clips node {}", nb.0, nb.1, nn.0, nn.1, n.index());
            }
            return false;
        }
        if !(room.clear)(nb, nn) {
            if debug {
                eprintln!("extend trunk: the moved leg ({:.0},{:.0})-({:.0},{:.0}) is crowded", nb.0, nb.1, nn.0, nn.1);
            }
            continue;
        }
        path[k] = nb;
        path[k + 1] = nn;
        return true;
    }
    false
}

/// A bundle's trunk and the members that joined it, as [`fold_trunk`] reads them.
struct Bus<'a> {
    e: EdgeIndex,
    fan: Fan,
    /// The trunk's route towards the shared node (reversed for a fan-out).
    path: &'a [Pt],
    /// Its first vertex outside the border.
    k: usize,
    members: &'a [EdgeIndex],
}

/// A trunk routed before its members joined it often steps across to its port just
/// past the bus: its leg past the border runs on beyond the rung line, turns
/// across, then runs in again. Drawn, the bus's spine and the trunk's step are two
/// parallel lines with a stub between them. The step is folded onto the
/// rung line: the trunk turns where the members join and runs along the spine to its
/// port's line, and a member whose piece ran down the spine past that turn now ends
/// at it. `path` runs towards the shared node (reversed for a fan-out); `k` is its
/// first vertex outside the border; `members` are the arrows that joined this trunk.
/// Returns whether the plans changed.
fn fold_trunk(compiled: &CompiledGraph, layout: &LayoutResult, plans: &mut HashMap<EdgeIndex, EdgeRoutingPlan>, tokens: &DesignTokens, bus: &Bus<'_>, others: &[Vec<Pt>], room: &Room<'_>) -> bool {
    let debug = switches::debug(Topic::Bundle);
    let &Bus { e, fan, path, k, members } = bus;
    let &[a, b, t] = &path[k..] else { return false };
    let Some((s, d, ..)) = resolve_edge_layout(compiled, layout, e) else { return false };
    let end = if fan == Fan::In { d } else { s };
    let tee_of = |p: &EdgeRoutingPlan| if fan == Fan::In { p.junction } else { p.start };
    let drop_of = |p: &EdgeRoutingPlan| if fan == Fan::In { p.waypoints.last() } else { p.waypoints.first() }.copied();
    // The leg past the border runs along one axis; the step is across it, then in.
    let horizontal = (a.1 - path[k - 1].1).abs() < 0.5 && (a.0 - path[k - 1].0).abs() >= 0.5;
    let along = |p: Pt| if horizontal { p.0 } else { p.1 };
    let across = |p: Pt| if horizontal { p.1 } else { p.0 };
    let at = |al: f64, ac: f64| if horizontal { (al, ac) } else { (ac, al) };
    if (across(b) - across(a)).abs() < 0.5 || (along(b) - along(a)).abs() >= 0.5 || (across(t) - across(b)).abs() >= 0.5 {
        return false;
    }
    // The rung line: where the members' tees sit on the trunk's leg, the farthest out.
    let out = (along(a) - along(path[k - 1])).signum();
    let line = members.iter().filter_map(|m| tee_of(&plans[m])).filter(|j| (across(*j) - across(a)).abs() < 0.5).map(|j| along(j) * out).fold(f64::NEG_INFINITY, f64::max);
    let step = along(a) * out - line;
    // Any step folds: the route keeps its length and bends, and the jog belongs where the line already turns.
    if !line.is_finite() || step <= 0.5 {
        if debug && line.is_finite() {
            eprintln!("fold trunk {}: the step at {:.0} is {step:.0} past the rung line", e.index(), along(a));
        }
        return false;
    }
    let (a2, b2) = (at(line * out, across(a)), at(line * out, across(b)));
    // Members on the trunk's leg at the rung line, with their pieces along the spine:
    // beyond the turn they end at it, before it they keep their tee, between they
    // would leave the piece hanging.
    let dir = (across(b2) - across(a2)).signum();
    let mut re_seat: Vec<EdgeIndex> = Vec::new();
    for &m in members {
        let (Some(j), Some(drop)) = (tee_of(&plans[&m]), drop_of(&plans[&m])) else { continue };
        if (j.0 - a2.0).abs() >= 0.5 || (j.1 - a2.1).abs() >= 0.5 {
            continue;
        }
        let reach = (across(drop) - across(a2)) * dir;
        if reach > 0.5 && reach + 0.5 < (across(b2) - across(a2)).abs() {
            if debug {
                eprintln!("fold trunk {}: member {}'s drop lies within the turn", e.index(), m.index());
            }
            return false;
        }
        if reach > 0.5 {
            re_seat.push(m);
        }
    }
    let pieces: Vec<Vec<Pt>> = members.iter().filter_map(|m| edge_full_path(compiled, layout, *m, &plans[m])).collect();
    let clips = |p: Pt, q: Pt| room.obstacles.iter().any(|(n, o)| *n != end && o.clips_segment(p.0, p.1, q.0, q.1, room.margin));
    if !covered(&pieces, !horizontal, a2, b2) && (clips(a2, b2) || !(room.clear)(a2, b2)) {
        if debug {
            eprintln!("fold trunk {}: the leg along the spine ({:.0},{:.0})-({:.0},{:.0}) is not free", e.index(), a2.0, a2.1, b2.0, b2.1);
        }
        return false;
    }
    let titles = crate::routing::compute_group_title_zones(compiled, layout, tokens);
    let (sx0, sx1, sy0, sy1) = (b2.0.min(t.0), b2.0.max(t.0), b2.1.min(t.1), b2.1.max(t.1));
    if clips(b2, t) || !(room.clear)(b2, t) || titles.iter().any(|z| sx1 > z.min_x && sx0 < z.max_x && sy1 > z.min_y && sy0 < z.max_y) {
        if debug {
            eprintln!("fold trunk {}: the leg in ({:.0},{:.0})-({:.0},{:.0}) is not free", e.index(), b2.0, b2.1, t.0, t.1);
        }
        return false;
    }
    let crossings = |tail: &[Pt]| others.iter().map(|o| crate::spread::crossings(tail, o)).sum::<usize>();
    if crossings(&[a2, b2, t]) > crossings(&[a, b, t]) {
        if debug {
            eprintln!("fold trunk {}: the folded step crosses more", e.index());
        }
        return false;
    }
    let mut w: Vec<Pt> = path[1..k].to_vec();
    w.extend([a2, b2]);
    if fan == Fan::Out {
        w.reverse();
    }
    plans.get_mut(&e).expect("trunk has a plan").waypoints = w;
    for m in &re_seat {
        let plan = plans.get_mut(m).expect("member has a plan");
        let drop = drop_of(plan).expect("member has a drop");
        if (drop.0 - b2.0).abs() < 0.5 && (drop.1 - b2.1).abs() < 0.5 {
            if fan == Fan::In {
                plan.waypoints.pop();
            } else {
                plan.waypoints.remove(0);
            }
        }
        if fan == Fan::In {
            plan.junction = Some(b2);
        } else {
            plan.start = Some(b2);
        }
    }
    if debug {
        eprintln!("fold trunk {}: turns at ({:.0},{:.0}) and ({:.0},{:.0}) instead of ({:.0},{:.0}); {} members re-seated", e.index(), a2.0, a2.1, b2.0, b2.1, a.0, a.1, re_seat.len());
    }
    true
}

/// Ladders an explicit set at its shared node: the arrow leaves (or reaches) that node
/// as one line and branches a clearance out, one rung per listed node — the fallback
/// when the listed nodes stand apart or leave their box by different faces.
fn fan_at_shared(compiled: &CompiledGraph, layout: &LayoutResult, plans: &mut HashMap<EdgeIndex, EdgeRoutingPlan>, tokens: &DesignTokens, k: usize) {
    let mp = crate::spread::min_parallel(tokens);
    let info = &compiled.sets[k];
    let Some(nl) = layout.positions.get(&info.shared) else { return };
    let rect = (nl.x - 1.0, nl.y - 1.0, nl.x + nl.width + 1.0, nl.y + nl.height + 1.0);
    let clearance = tokens.stub_clearance();
    let lane = tokens.channel_pitch().max(10.0);
    let debug = switches::debug(Topic::Bundle);
    let name = |n: NodeIndex| compiled.graph[n].id.clone();
    let mut ids: Vec<EdgeIndex> = plans.keys().copied().collect();
    ids.sort_by_key(|e| e.index());
    let members: Vec<EdgeIndex> = ids.iter().copied().filter(|e| compiled.graph[*e].set == Some(k) && plans[e].junction.is_none() && plans[e].start.is_none()).collect();
    if members.len() < 2 {
        return;
    }
    let others: Vec<Vec<Pt>> = ids.iter().filter(|e| !members.contains(e)).filter_map(|e| edge_full_path(compiled, layout, *e, &plans[e])).collect();
    let borders = border_lines(&rdg_layout::groups::group_rects(compiled, layout, tokens));
    let obstacles = node_obstacles(layout);
    // Routes read from the shared node outward.
    let mut exits: Vec<(EdgeIndex, Vec<Pt>, usize, Pt, Side)> = Vec::new();
    for &e in &members {
        let Some(mut path) = edge_full_path(compiled, layout, e, &plans[&e]) else { continue };
        if info.fan_in {
            path.reverse();
        }
        if let Some((kk, cross, side)) = exit_of(&path, rect) {
            exits.push((e, path, kk, cross, side));
        }
    }
    let mut by_side: HashMap<u8, usize> = HashMap::new();
    for ex in &exits {
        *by_side.entry(ex.4 as u8).or_default() += 1;
    }
    let Some(face) = by_side.iter().max_by_key(|(s, n)| (**n, std::cmp::Reverse(**s))).map(|(s, _)| *s) else { return };
    let same: Vec<&(EdgeIndex, Vec<Pt>, usize, Pt, Side)> = exits.iter().filter(|ex| ex.4 as u8 == face).collect();
    if same.len() < 2 {
        if debug {
            eprintln!("fan at {}: members leave by different faces ({} on the majority face)", name(info.shared), same.len());
        }
        return;
    }
    let len = |p: &[Pt]| p.windows(2).map(|w| (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs()).sum::<f64>();
    let trunk = same.iter().min_by(|a, b| len(&a.1).total_cmp(&len(&b.1)).then(a.0.index().cmp(&b.0.index()))).expect("members");
    let (trunk_e, trunk_k, trunk_cross, side) = (trunk.0, trunk.2, trunk.3, trunk.4);
    let mut trunk_path = trunk.1.clone();
    let needed = clearance + (same.len() as f64) * lane;
    let mut outward = outward_of(&trunk_path, trunk_k, trunk_cross, side);
    if outward.1 && outward.0 < needed {
        let clear = |a: Pt, b: Pt| !crowded_by(&others, &borders, lane, mp, a, b);
        if extend_trunk(&mut trunk_path, trunk_k, trunk_cross, side, needed, &Room { obstacles: &obstacles, clear: &clear, margin: tokens.px(0.5), lane }) {
            outward = outward_of(&trunk_path, trunk_k, trunk_cross, side);
            let mut w: Vec<Pt> = trunk_path[1..trunk_path.len() - 1].to_vec();
            if info.fan_in {
                w.reverse();
            }
            plans.get_mut(&trunk_e).expect("trunk has a plan").waypoints = w;
        }
    }
    if !outward.1 || outward.0 < clearance + lane {
        if debug {
            eprintln!("fan at {}: trunk's leg past the face is not straight or too short ({:.0})", name(info.shared), outward.0);
        }
        return;
    }
    let vertical = matches!(side, Side::Top | Side::Bottom);
    let along = |p: Pt| if vertical { p.0 } else { p.1 };
    let trunk_along = along(trunk_cross);
    let mut joiners: Vec<&(EdgeIndex, Vec<Pt>, usize, Pt, Side)> = same.iter().copied().filter(|ex| ex.0 != trunk_e).collect();
    joiners.sort_by(|a, b| (along(a.3) - trunk_along).abs().total_cmp(&(along(b.3) - trunk_along).abs()).then(a.0.index().cmp(&b.0.index())));
    let mut rung = 0usize;
    let mut last: [Option<Pt>; 2] = [None, None];
    let room = Room { obstacles: &obstacles, clear: &|a: Pt, b: Pt| !crowded_by(&others, &borders, lane, mp, a, b), margin: tokens.px(0.5), lane };
    for ex in joiners {
        let (e, kk, cross) = (ex.0, ex.2, ex.3);
        let mut path = ex.1.clone();
        let mut own = outward_of(&path, kk, cross, side);
        if !own.1 {
            continue;
        }
        // A member whose leg ends before the next rung has it pushed out that far first.
        // (Pushing it out as far as the trunk allows, so every rung is open, measured
        // four more crossings on the fixtures.)
        let want = (clearance + (rung as f64 + 1.0) * lane).min(outward.0 - lane);
        if own.0 + 0.5 < want && extend_trunk(&mut path, kk, cross, side, want, &room) {
            own = outward_of(&path, kk, cross, side);
        }
        let crowded = |a: Pt, b: Pt| crowded_by(&others, &borders, lane, mp, a, b);
        let flank = usize::from(along(cross) < trunk_along);
        let found = shared_rung(rung, last[flank], &Ladder { clearance, lane, room: outward.0, own_leg: own.0, side, cross, trunk_cross }, &others, &crowded);
        let Some((r, drop, junction)) = found else {
            if debug {
                eprintln!("fan at {}: no rung line left from rung {rung} (trunk leg {:.0}, member leg {:.0})", name(info.shared), outward.0, own.0);
            }
            break;
        };
        if r != rung {
            last = [None, None];
        }
        rung = r;
        let m = tokens.px(0.5);
        if obstacles.iter().filter(|(n, _)| *n != info.shared).any(|(_, o)| o.clips_segment(drop.0, drop.1, junction.0, junction.1, m)) {
            continue;
        }
        // The member's route past the rung: from just outside the face on to its end.
        let rest: Vec<Pt> = path[kk..path.len() - 1].to_vec();
        let _ = &own;
        let plan = plans.get_mut(&e).expect("member has a plan");
        if info.fan_in {
            // The arrow runs member -> shared: turned back, it ends on the trunk.
            let mut w = rest;
            w.reverse();
            w.push(drop);
            plan.waypoints = w;
            plan.junction = Some(junction);
        } else {
            let mut w = vec![drop];
            w.extend(rest);
            plan.waypoints = w;
            plan.start = Some(junction);
        }
        last[flank] = Some(drop);
        if debug {
            let (s, t) = compiled.graph.edge_endpoints(e).expect("edge");
            eprintln!("fan {} -> {}: branches at {}'s face at ({:.0},{:.0}) rung {rung}", name(s), name(t), name(info.shared), junction.0, junction.1);
        }
    }
}

fn bundle(compiled: &CompiledGraph, layout: &LayoutResult, plans: &mut HashMap<EdgeIndex, EdgeRoutingPlan>, tokens: &DesignTokens, fan: Fan, allowed: &dyn Fn(usize) -> bool) -> std::collections::HashSet<usize> {
    let mp = crate::spread::min_parallel(tokens);
    let mut done = std::collections::HashSet::new();
    let group_rects = rdg_layout::groups::group_rects(compiled, layout, tokens);
    // Every group a node is in, innermost first.
    let mut chains: HashMap<NodeIndex, Vec<usize>> = HashMap::new();
    for (g, members) in compiled.group_nodes.iter().enumerate() {
        let chain: Vec<usize> = std::iter::successors(Some(g), |&p| compiled.group_tree.parent[p]).collect();
        for &n in members {
            chains.insert(n, chain.clone());
        }
    }
    // The outermost group of `s` that does not hold `t`: the border the bundle leaves by.
    let boundary = |s: NodeIndex, t: NodeIndex| -> Option<usize> {
        let in_t = chains.get(&t).cloned().unwrap_or_default();
        chains.get(&s)?.iter().rev().find(|g| !in_t.contains(g)).copied()
    };
    // Collector sets: (the shared node, what bounds the members, meaning) -> member
    // edges. Fan-in: members are sources; fan-out: members are targets. The bound is a
    // group the members share — or, for an arrow written with several nodes at one
    // end, the set itself (`(true, set)`): those bundle whatever their size, style,
    // ports or numbering, from the box round their members.
    let mut sets: HashMap<(NodeIndex, (bool, usize), String), Vec<EdgeIndex>> = HashMap::new();
    let mut edge_ids: Vec<EdgeIndex> = plans.keys().copied().collect();
    edge_ids.sort_by_key(|e| e.index());
    for &e in &edge_ids {
        let Some((s, t, _, _)) = resolve_edge_layout(compiled, layout, e) else { continue };
        let d = &compiled.graph[e];
        if s == t || plans[&e].junction.is_some() || plans[&e].start.is_some() {
            continue;
        }
        if let Some(k) = d.set {
            let info = &compiled.sets[k];
            if (fan == Fan::In) == info.fan_in && allowed(k) {
                sets.entry((info.shared, (true, k), String::new())).or_default().push(e);
            }
            continue;
        }
        if d.step.is_some() || d.source_port.is_some() || d.target_port.is_some() {
            continue;
        }
        let (member, shared) = match fan {
            Fan::In => (s, t),
            Fan::Out => (t, s),
        };
        let Some(g) = boundary(member, shared) else { continue };
        let t = shared;
        let meaning = format!(
            "{}|{}|{}|{}|{}",
            d.label.as_deref().map(str::trim).unwrap_or(""),
            d.edge_style.as_deref().unwrap_or(""),
            d.line_style.as_deref().unwrap_or(""),
            d.color.as_deref().unwrap_or(""),
            d.head.as_deref().unwrap_or("")
        );
        sets.entry((t, (false, g), meaning)).or_default().push(e);
    }
    let mut keys: Vec<&(NodeIndex, (bool, usize), String)> = sets.keys().collect();
    keys.sort_by(|a, b| a.0.index().cmp(&b.0.index()).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let obstacles = node_obstacles(layout);
    let clearance = tokens.stub_clearance();
    let lane = tokens.channel_pitch().max(10.0);
    for key in keys {
        let members = &sets[key];
        let explicit = key.1.0;
        if members.len() < if explicit { 2 } else { MIN_BUNDLE } {
            continue;
        }
        let rect = if explicit {
            // The innermost group every listed node is in and the other end is not —
            // the ladder then forms a clearance outside its border, as for a group's
            // own bundle; or, with no such group, the box round the listed nodes, a
            // hair past their faces so each member's port lies inside it.
            let info = &compiled.sets[key.1.1];
            let in_shared = chains.get(&info.shared).cloned().unwrap_or_default();
            let common = info.members.first().and_then(|m| chains.get(m)).and_then(|chain| {
                chain.iter().find(|g| !in_shared.contains(g) && info.members.iter().all(|m| chains.get(m).is_some_and(|c| c.contains(g)))).copied()
            });
            match common.and_then(|g| group_rects[g]) {
                Some((gx, gy, gw, gh)) => (gx, gy, gx + gw, gy + gh),
                None => {
                    let mut r: Option<(f64, f64, f64, f64)> = None;
                    for n in &info.members {
                        let Some(nl) = layout.positions.get(n) else { continue };
                        let e = r.get_or_insert((nl.x, nl.y, nl.x + nl.width, nl.y + nl.height));
                        *e = (e.0.min(nl.x), e.1.min(nl.y), e.2.max(nl.x + nl.width), e.3.max(nl.y + nl.height));
                    }
                    let Some((x0, y0, x1, y1)) = r else { continue };
                    (x0 - 1.0, y0 - 1.0, x1 + 1.0, y1 + 1.0)
                }
            }
        } else {
            let Some((gx, gy, gw, gh)) = group_rects[key.1.1] else { continue };
            (gx, gy, gx + gw, gy + gh)
        };
        // Each member's route and where it leaves the group — for a fan-out, where it
        // enters, which is where the reversed route leaves; everything below works on
        // the route in that direction and is turned back at the end.
        // Every other arrow's route, as it stands: a rung keeps a lane from their legs.
        let mut others: Vec<Vec<Pt>> = Vec::new();
        let mut other_ids: Vec<EdgeIndex> = plans.keys().copied().filter(|e| !members.contains(e)).collect();
        other_ids.sort_by_key(|e| e.index());
        for e in other_ids {
            if let Some(p) = edge_full_path(compiled, layout, e, &plans[&e]) {
                others.push(p);
            }
        }
        let borders = border_lines(&group_rects);
        let crowded = |a: Pt, b: Pt| crowded_by(&others, &borders, lane, mp, a, b);
        let mut exits: Vec<(EdgeIndex, Vec<Pt>, usize, Pt, Side)> = Vec::new();
        for &e in members {
            let Some(mut path) = edge_full_path(compiled, layout, e, &plans[&e]) else { continue };
            if fan == Fan::Out {
                path.reverse();
            }
            if let Some((k, cross, side)) = exit_of(&path, rect) {
                exits.push((e, path, k, cross, side));
            }
        }
        let debug = switches::debug(Topic::Bundle);
        let name = |n: NodeIndex| compiled.graph[n].id.clone();
        if exits.len() < if explicit { 2 } else { MIN_BUNDLE } {
            if debug {
                eprintln!("bundle at {}: only {} of {} members leave the box ({:.0},{:.0})-({:.0},{:.0})", name(key.0), exits.len(), members.len(), rect.0, rect.1, rect.2, rect.3);
            }
            continue;
        }
        // The majority face, then the trunk: the shortest route leaving by it.
        let mut by_side: HashMap<u8, usize> = HashMap::new();
        for ex in &exits {
            *by_side.entry(ex.4 as u8).or_default() += 1;
        }
        let face = *by_side.iter().max_by_key(|(s, n)| (**n, std::cmp::Reverse(**s))).map(|(s, _)| s).expect("at least one exit");
        let same: Vec<&(EdgeIndex, Vec<Pt>, usize, Pt, Side)> = exits.iter().filter(|ex| ex.4 as u8 == face).collect();
        if same.len() < if explicit { 2 } else { MIN_BUNDLE } {
            if debug {
                eprintln!("bundle at {}: members leave by different faces ({} on the majority face)", name(key.0), same.len());
            }
            continue;
        }
        let len = |p: &[Pt]| p.windows(2).map(|w| (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs()).sum::<f64>();
        let trunk = same.iter().min_by(|a, b| len(&a.1).total_cmp(&len(&b.1)).then(a.0.index().cmp(&b.0.index()))).expect("members");
        let (trunk_e, trunk_k, trunk_cross, side) = (trunk.0, trunk.2, trunk.3, trunk.4);
        let mut trunk_path = trunk.1.clone();
        // The trunk's first leg outside must run straight away from the border, long
        // enough for the ladder; its line is where the members join. A trunk that
        // turns too early is pushed out when the room is there.
        let needed = clearance + (same.len() as f64) * lane;
        let mut outward = outward_of(&trunk_path, trunk_k, trunk_cross, side);
        if outward.1 && outward.0 < needed {
            let clear = |a: Pt, b: Pt| !crowded(a, b);
            if extend_trunk(&mut trunk_path, trunk_k, trunk_cross, side, needed, &Room { obstacles: &obstacles, clear: &clear, margin: tokens.px(0.5), lane }) {
                outward = outward_of(&trunk_path, trunk_k, trunk_cross, side);
                let mut w: Vec<Pt> = trunk_path[1..trunk_path.len() - 1].to_vec();
                if fan == Fan::Out {
                    w.reverse();
                }
                plans.get_mut(&trunk_e).expect("trunk has a plan").waypoints = w;
            }
        }
        if !outward.1 || outward.0 < clearance + lane {
            if debug {
                eprintln!("bundle at {}: trunk {}'s leg past the border is not straight or too short ({:.0})", name(key.0), name(compiled.graph.edge_endpoints(trunk_e).expect("edge").0), outward.0);
            }
            continue;
        }
        // Along the border: the coordinate that varies between members; across it: the
        // outward one.
        let vertical = matches!(side, Side::Top | Side::Bottom);
        let along = |p: Pt| if vertical { p.0 } else { p.1 };
        let trunk_along = along(trunk_cross);
        // Members nearer the trunk join first (closest to the border).
        let mut joiners: Vec<&(EdgeIndex, Vec<Pt>, usize, Pt, Side)> = same.iter().copied().filter(|ex| ex.0 != trunk_e).collect();
        joiners.sort_by(|a, b| (along(a.3) - trunk_along).abs().total_cmp(&(along(b.3) - trunk_along).abs()).then(a.0.index().cmp(&b.0.index())));
        let mut rung = 0usize;
        // The last joiner's drop on either flank of the trunk: the next on that flank
        // tees into its rung, so the members share one bus instead of a ladder.
        let mut last: [Option<Pt>; 2] = [None, None];
        let mut joined: Vec<EdgeIndex> = Vec::new();
        for ex in joiners {
            let (e, path, k, cross, _) = (ex.0, &ex.1, ex.2, ex.3, ex.4);
            // The member must leave straight across the border too.
            let prev = path[k - 1];
            if (vertical && (prev.0 - cross.0).abs() > 0.5) || (!vertical && (prev.1 - cross.1).abs() > 0.5) {
                if debug {
                    eprintln!("bundle at {}: member {:?} does not cross the border straight", name(key.0), compiled.graph.edge_endpoints(e).map(|(a, b)| (name(a), name(b))));
                }
                continue;
            }
            // The first rung line clear of other arrows' legs; the ladder stops where
            // the trunk's leg ends, and a member whose own leg ends before the rung
            // cannot join there.
            let mut path = path.clone();
            let mut own_leg = outward_of(&path, k, cross, side).0;
            let room = Room { obstacles: &obstacles, clear: &|a: Pt, b: Pt| !crowded(a, b), margin: tokens.px(0.5), lane };
            let want = (clearance + (rung as f64 + 1.0) * lane).min(outward.0 - lane);
            if own_leg + 0.5 < want && extend_trunk(&mut path, k, cross, side, want, &room) {
                own_leg = outward_of(&path, k, cross, side).0;
            }
            let flank = usize::from(along(cross) < trunk_along);
            // The comb later drops the member straight from its own face: a member
            // that left by a side face and crosses the border elsewhere needs its
            // rung line clear along that piece too, from the face's middle port.
            let own_face = resolve_edge_layout(compiled, layout, e).map(|(ms, mt, msl, mtl)| {
                let (mn, mnl) = if fan == Fan::In { (ms, msl) } else { (mt, mtl) };
                let (lo, hi) = crate::ortho::port_range(&crate::style::outline_of(&compiled.graph[mn], tokens), side, mnl);
                along(crate::routing::port_point(mnl, side, (lo + hi) / 2.0))
            });
            let from_own_face = |a: Pt, b: Pt| {
                crowded(a, b)
                    || own_face.is_some_and(|c| {
                        let a2 = if vertical { (c, a.1) } else { (a.0, c) };
                        (c - along(cross)).abs() > 0.5 && crowded(a2, b)
                    })
            };
            let found = shared_rung(rung, last[flank], &Ladder { clearance, lane, room: outward.0, own_leg, side, cross, trunk_cross }, &others, &from_own_face);
            let Some((r, drop, junction)) = found else {
                if debug {
                    eprintln!("bundle at {}: no rung line left from rung {rung} (trunk leg {:.0}, member leg {own_leg:.0})", name(key.0), outward.0);
                }
                break;
            };
            if r != rung {
                last = [None, None];
            }
            rung = r;
            // The rung must clip no node — other than the set's own members, which it
            // runs a clearance from by design (their obstacle boxes carry that clearance).
            let m = tokens.px(0.5);
            let own = |n: &NodeIndex| explicit && compiled.sets[key.1.1].members.contains(n);
            if let Some((n, _)) = obstacles.iter().filter(|(n, _)| !own(n)).find(|(_, o)| o.clips_segment(drop.0, drop.1, junction.0, junction.1, m) || o.clips_segment(cross.0, cross.1, drop.0, drop.1, m)) {
                if debug {
                    let nl = &layout.positions[n];
                    eprintln!("bundle at {}: rung for {:?} at ({:.0},{:.0})-({:.0},{:.0}) clips {} at ({:.0},{:.0}) {:.0}x{:.0}; box ({:.0},{:.0})-({:.0},{:.0})", name(key.0), compiled.graph.edge_endpoints(e).map(|(a, b)| (name(a), name(b))), drop.0, drop.1, junction.0, junction.1, name(*n), nl.x, nl.y, nl.width, nl.height, rect.0, rect.1, rect.2, rect.3);
                }
                continue;
            }
            let plan = plans.get_mut(&e).expect("member has a plan");
            let mut waypoints: Vec<Pt> = path[1..k].to_vec();
            waypoints.push(drop);
            match fan {
                Fan::In => {
                    plan.waypoints = waypoints;
                    plan.junction = Some(junction);
                }
                Fan::Out => {
                    // Back in the arrow's own direction: from the junction, along the
                    // rung, through the border, on to the member.
                    waypoints.reverse();
                    plan.waypoints = waypoints;
                    plan.start = Some(junction);
                }
            }
            last[flank] = Some(drop);
            joined.push(e);
            if explicit {
                done.insert(key.1.1);
            }
            if switches::debug(Topic::Bundle) {
                let name = |n: NodeIndex| compiled.graph[n].id.clone();
                let (s, t) = compiled.graph.edge_endpoints(e).expect("edge");
                let (ts, _) = compiled.graph.edge_endpoints(trunk_e).expect("edge");
                eprintln!("bundle {} -> {}: joins {}'s trunk at ({:.0},{:.0}) rung {}", name(s), name(t), name(ts), junction.0, junction.1, rung);
            }
        }
        if !joined.is_empty() {
            let clear = |a: Pt, b: Pt| !crowded(a, b);
            fold_trunk(compiled, layout, plans, tokens, &Bus { e: trunk_e, fan, path: &trunk_path, k: trunk_k, members: &joined }, &others, &Room { obstacles: &obstacles, clear: &clear, margin: tokens.px(0.5), lane });
        }
    }
    done
}


/// Each bundled member's tail — from its junction on the bus to its own end — becomes
/// a straight drop from the bus into the face that looks at it, on a free port, when
/// the drop and the bus piece to it clip no node or title and the tail crosses no more
/// arrows than it did. A member keeps its routed tail otherwise: one that went round
/// a neighbour into a side face stays as it was.
pub fn comb(compiled: &CompiledGraph, layout: &LayoutResult, plans: &mut HashMap<EdgeIndex, EdgeRoutingPlan>, tokens: &DesignTokens) {
    let obstacles = node_obstacles(layout);
    let titles: Vec<(f64, f64, f64, f64)> = crate::routing::compute_group_title_zones(compiled, layout, tokens).iter().map(|t| (t.min_x, t.min_y, t.max_x, t.max_y)).collect();
    let clearance = tokens.stub_clearance();
    let lane = tokens.channel_pitch().max(10.0);
    let mp = crate::spread::min_parallel(tokens);
    let m = tokens.px(0.5);
    let debug = switches::debug(Topic::Bundle);
    let name = |n: NodeIndex| compiled.graph[n].id.clone();
    let mut ids: Vec<EdgeIndex> = plans.keys().copied().filter(|e| plans[e].start.is_some() || plans[e].junction.is_some()).collect();
    ids.sort_by_key(|e| e.index());
    for e in ids {
        let out = plans[&e].start.is_some();
        let Some((s, d, _, _)) = resolve_edge_layout(compiled, layout, e) else { continue };
        let end = if out { d } else { s };
        let nl = &layout.positions[&end];
        // The tail from the bus: the junction, the member's drop off it, on to its port.
        let Some(mut tail) = edge_full_path(compiled, layout, e, &plans[&e]) else { continue };
        if !out {
            tail.reverse();
        }
        let Some(&junction) = tail.first() else { continue };
        let Some(&next) = tail.iter().find(|p| (p.0 - junction.0).abs() > 0.5 || (p.1 - junction.1).abs() > 0.5) else { continue };
        // Already a straight drop from the bus.
        if tail.len() == 2 {
            continue;
        }
        // The bus runs across the flow: the first leg off the junction lies along it.
        let bus_horizontal = (next.1 - junction.1).abs() < 0.5;
        if !bus_horizontal && (next.0 - junction.0).abs() >= 0.5 {
            continue;
        }
        let face = if bus_horizontal {
            if nl.y >= junction.1 { Side::Top } else if nl.y + nl.height <= junction.1 { Side::Bottom } else { continue }
        } else if nl.x >= junction.0 {
            Side::Left
        } else if nl.x + nl.width <= junction.0 {
            Side::Right
        } else {
            continue;
        };
        let outline = crate::style::outline_of(&compiled.graph[end], tokens);
        let (lo, hi) = crate::ortho::port_range(&outline, face, nl);
        let face_len = if bus_horizontal { nl.width } else { nl.height };
        let pitch = crate::spread::face_pitch(&outline, lane);
        // Ports already on that face, by other arrows.
        let taken: Vec<f64> = plans
            .iter()
            .filter(|(o, _)| **o != e)
            .filter_map(|(o, p)| {
                let (os, od, snl, dnl) = resolve_edge_layout(compiled, layout, *o)?;
                if od == end && p.dst_side == face && p.junction.is_none() {
                    Some(crate::routing::port_point(dnl, face, p.entry_port))
                } else if os == end && p.src_side == face && p.start.is_none() {
                    Some(crate::routing::port_point(snl, face, p.exit_port))
                } else {
                    None
                }
            })
            .map(|p| if bus_horizontal { p.0 } else { p.1 })
            .collect();
        let others: Vec<Vec<Pt>> = plans.iter().filter(|(o, _)| **o != e).filter_map(|(o, p)| edge_full_path(compiled, layout, *o, p)).collect();
        // Lines of other bundles: the bus piece may share its line with its own bundle's
        // pieces, which lie on it by design, but not run beside or along theirs.
        let set = compiled.graph[e].set;
        let foreign: Vec<Vec<Pt>> = plans.iter().filter(|(o, _)| **o != e && compiled.graph[**o].set != set).filter_map(|(o, p)| edge_full_path(compiled, layout, *o, p)).collect();
        // A tail is judged as the review judges a drawing: its crossings, bends and
        // length at the review's weights. A drop that crosses one more arrow than the
        // routed tail but spares it two bends round a neighbour reads better.
        let tail_cost = |t: &[Pt]| {
            let crossings: usize = others.iter().map(|o| crate::spread::crossings(t, o)).sum();
            let len: f64 = t.windows(2).map(|w| (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs()).sum();
            (crossings, crate::review::W_CROSSING * crossings as f64 + crate::review::W_BEND * t.len().saturating_sub(2) as f64 + crate::review::W_LEN * len)
        };
        let (old_crossings, old_cost) = tail_cost(&tail);
        // Candidate ports: the face's middle first, then outward a pitch at a time, the
        // side nearer the junction first.
        let mid = (lo + hi) / 2.0;
        let along_j = if bus_horizontal { junction.0 } else { junction.1 };
        let towards = if along_j >= (if bus_horizontal { nl.x } else { nl.y }) + face_len * mid { 1.0 } else { -1.0 };
        let mut fracs = vec![mid];
        for k in 1.. {
            let step = k as f64 * pitch / face_len;
            let (a, b) = (mid + towards * step, mid - towards * step);
            let mut any = false;
            for f in [a, b] {
                if f >= lo - 1e-9 && f <= hi + 1e-9 {
                    fracs.push(f);
                    any = true;
                }
            }
            if !any {
                break;
            }
        }
        // On a face too narrow for the ladder's second step, a port a pitch beside
        // one already taken: where the port rule itself puts a second arrow.
        let face_start = if bus_horizontal { nl.x } else { nl.y };
        let mut beside: Vec<f64> = taken
            .iter()
            .flat_map(|t| [(t + pitch - face_start) / face_len, (t - pitch - face_start) / face_len])
            .filter(|f| *f >= lo - 1e-9 && *f <= hi + 1e-9 && fracs.iter().all(|g| (g - f).abs() > 1e-6))
            .collect();
        beside.sort_by(|a, b| (a - mid).abs().total_cmp(&(b - mid).abs()).then((towards * (b - mid)).total_cmp(&(towards * (a - mid)))));
        beside.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        fracs.extend(beside);
        let clips = |a: Pt, b: Pt| {
            obstacles.iter().any(|(n, o)| *n != end && o.clips_segment(a.0, a.1, b.0, b.1, m))
                || titles.iter().any(|&(x0, y0, x1, y1)| {
                    let (sx0, sx1, sy0, sy1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
                    sx1 > x0 && sx0 < x1 && sy1 > y0 && sy0 < y1
                })
        };
        // Where other members tee into this one's bus piece (at its drop, by
        // `shared_rung`): the drop may move out past a tee, never back before it nor
        // to the junction's other side. Signed along the piece: positive is outward.
        let along_of = |p: Pt| if bus_horizontal { p.0 } else { p.1 };
        let across_of = |p: Pt| if bus_horizontal { p.1 } else { p.0 };
        let outward = (along_of(next) - along_j).signum();
        let reach = plans
            .iter()
            .filter(|(o, _)| **o != e)
            .filter_map(|(_, p)| p.start.or(p.junction))
            .filter(|t| (across_of(*t) - across_of(junction)).abs() < 0.5)
            .map(|t| (along_of(t) - along_j) * outward)
            .filter(|d| *d > 0.5 && *d <= (along_of(next) - along_j).abs() + 0.5)
            .fold(0.0, f64::max);
        // The tees at the drop move with it (below), so the pieces keep abutting; the
        // drop then stops short of the teeing members' own drops.
        let near_next = |p: Pt| (p.0 - next.0).abs() < 0.5 && (p.1 - next.1).abs() < 0.5;
        let limit = plans
            .iter()
            .filter(|(o, _)| **o != e)
            .filter_map(|(_, p)| {
                let own_drop = if p.start.is_some_and(near_next) { p.waypoints.first() } else if p.junction.is_some_and(near_next) { p.waypoints.last() } else { None };
                own_drop.map(|d| (along_of(*d) - along_j) * outward)
            })
            .fold(f64::INFINITY, f64::min);
        // Sibling stubs into the same face keep the face's pitch, the spacing the port
        // rule gives them; every other line keeps a lane off the drop.
        let face_lo = if bus_horizontal { nl.x } else { nl.y };
        let face_at = across_of(crate::routing::port_point(nl, face, mid));
        let on_face = |p: Pt| (across_of(p) - face_at).abs() < 0.5 && along_of(p) >= face_lo - 0.5 && along_of(p) <= face_lo + face_len + 0.5;
        let (mut stubs, mut rest): (Vec<Vec<Pt>>, Vec<Vec<Pt>>) = (Vec::new(), Vec::new());
        for o in &others {
            match o.as_slice() {
                [a, b, ..] if on_face(*a) => {
                    stubs.push(vec![*a, *b]);
                    rest.push(o[1..].to_vec());
                }
                [.., a, b] if on_face(*b) => {
                    stubs.push(vec![*a, *b]);
                    rest.push(o[..o.len() - 1].to_vec());
                }
                _ => rest.push(o.clone()),
            }
        }
        let mut chosen: Option<(f64, Pt, Pt)> = None;
        let mut why = [0usize; 5];
        for f in fracs {
            let port = crate::routing::port_point(nl, face, f);
            let drop = if bus_horizontal { (port.0, junction.1) } else { (junction.0, port.1) };
            let along = if bus_horizontal { port.0 } else { port.1 };
            if (if bus_horizontal { drop.1 - port.1 } else { drop.0 - port.0 }).abs() < clearance {
                why[0] += 1;
                continue;
            }
            if (reach > 0.0 && (along - along_j) * outward + 0.5 < reach) || (along - along_j) * outward > limit + 0.5 {
                why[1] += 1;
                continue;
            }
            if taken.iter().any(|&t| (t - along).abs() < pitch - 0.5) {
                why[2] += 1;
                continue;
            }
            if clips(drop, port) || clips(junction, drop) {
                why[3] += 1;
                continue;
            }
            if crowded_by(&rest, &[], lane, mp, drop, port) || crowded_by(&stubs, &[], pitch - 0.5, mp, drop, port) || crowded_by(&foreign, &[], lane, mp, junction, drop) {
                why[4] += 1;
                continue;
            }
            // The bus piece to the drop retraces a line already there: the member
            // starts at the drop instead. A line that only ends at the drop (another
            // member's tee into this one's rung) is not that: it needs the piece kept.
            let start = if covered(&others, bus_horizontal, junction, drop) { None } else { Some(junction) };
            let new_tail: Vec<Pt> = match start {
                Some(j) => vec![j, drop, port],
                None => vec![drop, port],
            };
            let (crossings, cost) = tail_cost(&new_tail);
            if cost > old_cost + 1e-6 {
                if debug {
                    eprintln!("comb {} -> {}: a drop at {:.0} crosses {crossings} ({cost:.0}), the tail {old_crossings} ({old_cost:.0})", name(s), name(d), along);
                }
                continue;
            }
            chosen = Some((f, drop, if start.is_some() { junction } else { drop }));
            break;
        }
        let Some((f, drop, at)) = chosen else {
            if debug {
                eprintln!("comb {} -> {}: no drop into {}'s {face:?} (too close {}, before a tee {}, port taken {}, clips {}, crowded {})", name(s), name(d), name(end), why[0], why[1], why[2], why[3], why[4]);
            }
            continue;
        };
        // The tees at the old drop sit exactly on the new one: the members' pieces
        // abut at the drop rather than one running along the other, and a drop
        // recomputed from its port fraction that differs from the stored junction by
        // less than a pixel would read as two points to the compaction's scanline.
        for t in plans.values_mut().flat_map(|p| p.start.iter_mut().chain(p.junction.iter_mut())).filter(|t| near_next(**t)) {
            *t = drop;
        }
        let plan = plans.get_mut(&e).expect("member has a plan");
        let from_junction = (at.0 - drop.0).abs() >= 0.5 || (at.1 - drop.1).abs() >= 0.5;
        let waypoints = if from_junction { vec![drop] } else { Vec::new() };
        if out {
            plan.start = Some(at);
            plan.waypoints = waypoints;
            plan.dst_side = face;
            plan.entry_port = f;
        } else {
            plan.junction = Some(at);
            plan.waypoints = waypoints.into_iter().rev().collect();
            plan.src_side = face;
            plan.exit_port = f;
        }
        if debug {
            eprintln!("comb {} -> {}: drops straight from ({:.0},{:.0}) into {}'s {face:?} at {:.2}, {}", name(s), name(d), drop.0, drop.1, name(end), f, if from_junction { "with its bus piece" } else { "the bus piece drawn already" });
        }
    }
}

/// Whether one of `others` has a segment along the bus line (across the flow when
/// `bus_horizontal`) that holds the whole piece from `a` to `b`.
fn covered(others: &[Vec<Pt>], bus_horizontal: bool, a: Pt, b: Pt) -> bool {
    let across = |p: Pt| if bus_horizontal { p.1 } else { p.0 };
    let along = |p: Pt| if bus_horizontal { p.0 } else { p.1 };
    others.iter().any(|o| {
        o.windows(2).any(|w| {
            let same = (across(w[0]) - across(w[1])).abs() < 0.5 && (across(w[0]) - across(a)).abs() < 0.5;
            let (lo, hi) = (along(w[0]).min(along(w[1])), along(w[0]).max(along(w[1])));
            same && along(a).min(along(b)) >= lo - 0.5 && along(a).max(along(b)) <= hi + 0.5
        })
    })
}

/// Arc length along `path` to a point on it — inside a segment, or at a vertex that is
/// not an end of the path; `None` off the line.
pub fn arc_on_path(path: &[Pt], p: Pt) -> Option<f64> {
    let near = |q: Pt| (q.0 - p.0).abs() < 0.5 && (q.1 - p.1).abs() < 0.5;
    let mut s = 0.0;
    for (k, w) in path.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let on_x = (a.0 - b.0).abs() < 0.5 && (a.0 - p.0).abs() < 0.5 && p.1 >= a.1.min(b.1) - 0.5 && p.1 <= a.1.max(b.1) + 0.5;
        let on_y = (a.1 - b.1).abs() < 0.5 && (a.1 - p.1).abs() < 0.5 && p.0 >= a.0.min(b.0) - 0.5 && p.0 <= a.0.max(b.0) + 0.5;
        let inside = (!near(a) && !near(b)) || (near(a) && k > 0) || (near(b) && k + 2 < path.len());
        if (on_x || on_y) && inside {
            return Some(s + (p.0 - a.0).hypot(p.1 - a.1));
        }
        s += (b.0 - a.0).hypot(b.1 - a.1);
    }
    None
}

/// The part of `path` between arc lengths `from` and `to`.
pub fn sub_path(path: &[Pt], from: f64, to: f64) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::new();
    let mut s = 0.0;
    for w in path.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        let at = |d: f64| {
            let t = (d / len).clamp(0.0, 1.0);
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        };
        if len > 0.0 && s + len > from && s < to {
            if out.is_empty() {
                out.push(at(from - s));
            }
            out.push(at(to - s));
        }
        s += len;
    }
    out.dedup_by(|p, q| (p.0 - q.0).abs() < 0.5 && (p.1 - q.1).abs() < 0.5);
    out
}

/// One stroke of an edge's line (docs section 62): the stretch between arc lengths
/// `from` and `to` along its path, `heavy` where its bundle shares it; `dash_from`
/// when a dash must start at `from`, `dash_to` when one must end at `to`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub from: f64,
    pub to: f64,
    pub heavy: bool,
    pub dash_from: bool,
    pub dash_to: bool,
}

/// Each edge's line cut into strokes, so no stretch is drawn twice: thin where it is
/// its own, heavy where its bundle shares it — from its source to the farthest point
/// a member branches off at, and from the nearest point a member joins at to its
/// target (docs section 58); a member's run past another's join is shared too. A
/// member's point on the line is where its curve meets it ([`merge`]), else its tee.
/// The heavy stretch is cut at every such point and a dash of it starts at each join
/// and ends at each branch, so a joining member's last dash runs on into a dash of the
/// heavy line and a branching member's first dash leaves the end of one; a line that
/// ends by joining another, or where a member joins it, ends on a whole dash. `ends` gives the length of an edge's arrowhead at
/// its start and its end: the heavy stroke stops short of one and a thin stroke under
/// the head ends on a dash at the tip.
pub fn strokes(
    paths: &[(EdgeIndex, &[Pt])],
    plans: &HashMap<EdgeIndex, EdgeRoutingPlan>,
    merges: &HashMap<EdgeIndex, (Option<Merge>, Option<Merge>)>,
    ends: impl Fn(EdgeIndex) -> (f64, f64),
) -> HashMap<EdgeIndex, Vec<Stroke>> {
    let mut out = HashMap::new();
    for &(e, path) in paths {
        let total: f64 = path.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
        let (mut branches, mut joins): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
        for (o, p) in plans.iter().filter(|(o, _)| **o != e) {
            let (ms, me) = merges.get(o).copied().unwrap_or((None, None));
            if let Some(s) = p.start.and_then(|t| arc_on_path(path, t)) {
                branches.push(ms.and_then(|m| arc_on_path(path, m.from)).unwrap_or(s));
            }
            if let Some(s) = p.junction.and_then(|t| arc_on_path(path, t)) {
                joins.push(me.and_then(|m| arc_on_path(path, m.to)).unwrap_or(s));
            }
        }
        let branch_end = branches.iter().copied().reduce(f64::max);
        let join_start = joins.iter().copied().reduce(f64::min);
        let mut cuts: Vec<f64> = branches.iter().chain(&joins).copied().filter(|&s| s > 0.5 && s < total - 0.5).collect();
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        cuts.insert(0, 0.0);
        cuts.push(total);
        let at = |list: &[f64], s: f64| list.iter().any(|a| (a - s).abs() < 0.5);
        let member_end = plans.get(&e).is_some_and(|p| p.junction.is_some());
        let mut strokes: Vec<Stroke> = cuts
            .windows(2)
            .map(|w| {
                let (from, to) = (w[0], w[1]);
                let heavy = branch_end.is_some_and(|x| to <= x + 0.5) || join_start.is_some_and(|x| from >= x - 0.5);
                let dash_from = at(&joins, from);
                let dash_to = at(&branches, to) || (!heavy && at(&joins, to)) || (to >= total - 0.5 && member_end);
                Stroke { from, to, heavy, dash_from, dash_to }
            })
            .collect();
        let (tail, head) = ends(e);
        if let Some(last) = strokes.last_mut().filter(|s| s.heavy && head > 0.0) {
            if last.to - last.from > head + 0.5 {
                last.to = total - head;
                last.dash_to = false;
                strokes.push(Stroke { from: total - head, to: total, heavy: false, dash_from: false, dash_to: true });
            } else {
                *last = Stroke { heavy: false, dash_to: true, ..*last };
            }
        }
        if let Some(first) = strokes.first_mut().filter(|s| s.heavy && tail > 0.0) {
            if first.to - first.from > tail + 0.5 {
                first.from = tail;
                first.dash_from = false;
                strokes.insert(0, Stroke { from: 0.0, to: tail, heavy: false, dash_from: false, dash_to: false });
            } else {
                first.heavy = false;
            }
        }
        out.insert(e, strokes);
    }
    out
}

/// The largest bend a member's join takes: the largest fillet a corner takes.
pub const MERGE_RADIUS: f64 = 14.0;

/// The fillet a corner between legs of `len1` and `len2` takes: it scales with the
/// shorter leg — a flat 8 px reads as wiry on a large, sweeping diagram, so long runs
/// curve with up to [`MERGE_RADIUS`], short legs get a proportionally tighter one
/// (down to 4 px) rather than one that swallows the whole leg.
pub fn fillet(len1: f64, len2: f64) -> f64 {
    (len1.min(len2) * 0.28).clamp(4.0, MERGE_RADIUS).min(len1 / 2.0).min(len2 / 2.0)
}

/// How a member's line meets the line it joins (docs section 60): it leaves its own
/// leg at `from`, bends through the tee, and runs on to `to` on the joined line,
/// tangent to the flow — downstream when the member ends there, upstream (the line
/// comes to it) when the member starts there. The bend's radius is the smaller of
/// [`MERGE_RADIUS`], half the member's leg and the room along the joined line to its
/// next corner. `None` where there is no room, or the member meets the line head on:
/// the dot stays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Merge {
    pub from: Pt,
    pub tee: Pt,
    pub to: Pt,
}

pub fn merge<'a>(member: &[Pt], at_end: bool, joined: impl IntoIterator<Item = &'a [Pt]>) -> Option<Merge> {
    let n = member.len();
    if n < 2 {
        return None;
    }
    let (tee, next) = if at_end { (member[n - 1], member[n - 2]) } else { (member[0], member[1]) };
    let own_len = (next.0 - tee.0).hypot(next.1 - tee.1);
    if own_len < 1.0 {
        return None;
    }
    let own = ((next.0 - tee.0) / own_len, (next.1 - tee.1) / own_len);
    let (ext, room) = joined.into_iter().find_map(|p| along(p, tee, at_end))?;
    // Head on: the run along the joined line would double back over the member's leg.
    if own.0 * ext.0 + own.1 * ext.1 > 0.5 {
        return None;
    }
    let r = MERGE_RADIUS.min(own_len / 2.0).min(room);
    if r < 1.0 {
        return None;
    }
    let on_own = (tee.0 + own.0 * r, tee.1 + own.1 * r);
    let on_line = (tee.0 + ext.0 * r, tee.1 + ext.1 * r);
    Some(if at_end { Merge { from: on_own, tee, to: on_line } } else { Merge { from: on_line, tee, to: on_own } })
}

/// The direction along `path` away from a tee on it — downstream, or upstream when
/// `!downstream` — and the room to the next corner that way, short of that corner's
/// own fillet (the line has left the leg by then). A tee at a corner takes the leg on
/// that side.
fn along(path: &[Pt], tee: Pt, downstream: bool) -> Option<(Pt, f64)> {
    let near = |q: Pt| (q.0 - tee.0).abs() < 0.5 && (q.1 - tee.1).abs() < 0.5;
    let seg_len = |k: usize| (path[k + 1].0 - path[k].0).hypot(path[k + 1].1 - path[k].1);
    // The fillet at the far end of leg `k` in the direction travelled: none at an end.
    let far_fillet = |k: usize| -> f64 {
        if downstream {
            if k + 2 < path.len() { fillet(seg_len(k), seg_len(k + 1)) } else { 0.0 }
        } else if k > 0 {
            fillet(seg_len(k - 1), seg_len(k))
        } else {
            0.0
        }
    };
    for (k, w) in path.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        if len < 0.5 {
            continue;
        }
        let dir = ((b.0 - a.0) / len, (b.1 - a.1) / len);
        let on = (a.0 - b.0).abs() < 0.5 && (a.0 - tee.0).abs() < 0.5 && tee.1 >= a.1.min(b.1) - 0.5 && tee.1 <= a.1.max(b.1) + 0.5
            || (a.1 - b.1).abs() < 0.5 && (a.1 - tee.1).abs() < 0.5 && tee.0 >= a.0.min(b.0) - 0.5 && tee.0 <= a.0.max(b.0) + 0.5;
        if !on {
            continue;
        }
        // A tee on a vertex: downstream takes the leg leaving it, upstream the leg
        // reaching it; the path's own ends have no leg on the far side.
        if near(a) {
            if downstream {
                return Some((dir, len - far_fillet(k)));
            }
            if k == 0 {
                return None;
            }
            continue;
        }
        if near(b) {
            if !downstream {
                return Some(((-dir.0, -dir.1), len - far_fillet(k)));
            }
            if k + 2 == path.len() {
                return None;
            }
            continue;
        }
        let room = if downstream { (b.0 - tee.0).hypot(b.1 - tee.1) } else { (tee.0 - a.0).hypot(tee.1 - a.1) } - far_fillet(k);
        return Some((if downstream { dir } else { (-dir.0, -dir.1) }, room));
    }
    None
}

/// A dash pattern scaled with the stroke, so a heavier line keeps the same rhythm.
pub fn scale_dash(dash: &str, k: f64) -> String {
    dash.split_whitespace().map(|d| d.parse::<f64>().map_or_else(|_| d.to_string(), |v| format!("{:.1}", v * k))).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fan_out_layout(blocker: bool) -> (CompiledGraph, LayoutResult, HashMap<EdgeIndex, EdgeRoutingPlan>) {
        use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};
        let mut nodes = vec!["s", "a", "b", "c"];
        if blocker {
            nodes.push("x");
        }
        let compiled = rdg_graph::build_graph(&DiagramPayload {
            nodes: nodes.iter().map(|id| NodeDef { id: (*id).into(), label: (*id).into(), ..Default::default() }).collect(),
            edges: ["a", "b", "c"].iter().map(|t| EdgeDef { from: "s".into(), to: (*t).into(), ..Default::default() }).collect(),
            ..Default::default()
        })
        .unwrap();
        let mut positions = HashMap::new();
        // `s` above a row `a b c`; `x`, when present, sits in `a`'s column between them.
        for (id, x, y) in [("s", 200.0, 0.0), ("a", 0.0, 200.0), ("b", 200.0, 200.0), ("c", 400.0, 200.0), ("x", 0.0, 100.0)] {
            if let Some(&n) = compiled.node_map.get(id) {
                positions.insert(n, rdg_layout::NodeLayout { x, y, width: 120.0, height: 60.0 });
            }
        }
        let layout = LayoutResult { positions, layered: Some(rdg_layout::LayoutDirection::TopToBottom), ..Default::default() };
        let plan = |dst_side: Side, entry_port: f64, start: Option<Pt>, waypoints: Vec<Pt>| EdgeRoutingPlan {
            src_side: Side::Bottom,
            dst_side,
            exit_port: 0.5,
            entry_port,
            channel_y: 100.0,
            corridor_x: 260.0,
            waypoints,
            corridor_bucket_size: 1,
            searched: true,
            junction: None,
            start,
        };
        let mut plans = HashMap::new();
        for e in compiled.graph.edge_indices() {
            let (_, t) = compiled.graph.edge_endpoints(e).unwrap();
            let p = match compiled.graph[t].id.as_str() {
                // The trunk: straight down into `b`.
                "b" => plan(Side::Top, 0.5, None, Vec::new()),
                // A member off the bus at y=100 that went round into `a`'s right face.
                "a" => plan(Side::Right, 0.5, Some((260.0, 100.0)), vec![(160.0, 100.0), (160.0, 230.0)]),
                // A member already dropping straight into `c`.
                _ => plan(Side::Top, 0.5, Some((260.0, 100.0)), vec![(460.0, 100.0)]),
            };
            plans.insert(e, p);
        }
        (compiled, layout, plans)
    }

    fn plan_to<'a>(compiled: &CompiledGraph, plans: &'a HashMap<EdgeIndex, EdgeRoutingPlan>, to: &str) -> &'a EdgeRoutingPlan {
        let e = compiled.graph.edge_indices().find(|&e| compiled.graph[compiled.graph.edge_endpoints(e).unwrap().1].id == to).unwrap();
        &plans[&e]
    }

    #[test]
    fn a_members_tail_round_into_a_side_face_becomes_a_straight_drop_from_the_bus() {
        let (compiled, layout, mut plans) = fan_out_layout(false);
        comb(&compiled, &layout, &mut plans, &DesignTokens::default());
        let a = plan_to(&compiled, &plans, "a");
        assert_eq!((a.dst_side, a.entry_port, a.start, a.waypoints.clone()), (Side::Top, 0.5, Some((260.0, 100.0)), vec![(60.0, 100.0)]));
    }

    #[test]
    fn a_member_whose_drop_would_clip_a_node_keeps_its_tail() {
        let (compiled, layout, mut plans) = fan_out_layout(true);
        let before = plan_to(&compiled, &plans, "a").waypoints.clone();
        comb(&compiled, &layout, &mut plans, &DesignTokens::default());
        let a = plan_to(&compiled, &plans, "a");
        assert_eq!((a.dst_side, a.waypoints.clone()), (Side::Right, before));
    }

    #[test]
    fn a_member_tees_into_the_previous_members_rung_on_its_flank() {
        let l = Ladder { clearance: 20.0, lane: 10.0, room: 100.0, own_leg: 100.0, side: Side::Bottom, cross: (100.0, 0.0), trunk_cross: (300.0, 0.0) };
        let clear = |_: Pt, _: Pt| false;
        // First on its flank: a rung to the trunk's line.
        assert_eq!(shared_rung(0, None, &l, &[], &clear), Some((0, (100.0, 20.0), (300.0, 20.0))));
        // After another member dropped at x=200 on the same rung: a tee into its drop.
        assert_eq!(shared_rung(0, Some((200.0, 20.0)), &l, &[], &clear), Some((0, (100.0, 20.0), (200.0, 20.0))));
    }

    /// `s` at the top with a trunk straight down to `d`; a horizontal bus at y=100 off
    /// the trunk at (260,100). `nodes` places the other nodes; `plans` gives each its
    /// member plan from `s`.
    fn bus_layout(nodes: &[(&str, f64, f64)], plans: &[(&str, Side, Option<Pt>, Vec<Pt>)]) -> (CompiledGraph, LayoutResult, HashMap<EdgeIndex, EdgeRoutingPlan>) {
        use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};
        let ids: Vec<&str> = ["s", "d"].into_iter().chain(nodes.iter().map(|n| n.0)).collect();
        let compiled = rdg_graph::build_graph(&DiagramPayload {
            nodes: ids.iter().map(|id| NodeDef { id: (*id).into(), label: (*id).into(), ..Default::default() }).collect(),
            edges: ids[1..].iter().map(|t| EdgeDef { from: "s".into(), to: (*t).into(), ..Default::default() }).collect(),
            ..Default::default()
        })
        .unwrap();
        let mut positions = HashMap::new();
        for (id, x, y) in [("s", 200.0, 0.0), ("d", 200.0, 400.0)].into_iter().chain(nodes.iter().copied()) {
            positions.insert(compiled.node_map[id], rdg_layout::NodeLayout { x, y, width: 120.0, height: 60.0 });
        }
        let layout = LayoutResult { positions, layered: Some(rdg_layout::LayoutDirection::TopToBottom), ..Default::default() };
        let mut out = HashMap::new();
        for e in compiled.graph.edge_indices() {
            let (_, t) = compiled.graph.edge_endpoints(e).unwrap();
            let id = compiled.graph[t].id.as_str();
            let (dst_side, start, waypoints) = plans.iter().find(|p| p.0 == id).map_or((Side::Top, None, Vec::new()), |p| (p.1, p.2, p.3.clone()));
            out.insert(e, EdgeRoutingPlan { src_side: Side::Bottom, dst_side, exit_port: 0.5, entry_port: 0.5, channel_y: 100.0, corridor_x: 260.0, waypoints, corridor_bucket_size: 1, searched: true, junction: None, start });
        }
        (compiled, layout, out)
    }

    #[test]
    fn a_drop_never_moves_to_the_junctions_other_side_past_a_tee() {
        // `c` stands right of the trunk, but its tail went left off the junction and
        // round into its left face; `a` tees into that tail's drop at (240,100). A
        // drop into `c`'s top would leave the tee on a piece nobody draws.
        let (compiled, layout, mut plans) = bus_layout(
            &[("a", 0.0, 200.0), ("c", 400.0, 200.0)],
            &[("c", Side::Left, Some((260.0, 100.0)), vec![(240.0, 100.0), (240.0, 230.0)]), ("a", Side::Top, Some((240.0, 100.0)), vec![(60.0, 100.0)])],
        );
        comb(&compiled, &layout, &mut plans, &DesignTokens::default());
        let c = plan_to(&compiled, &plans, "c");
        assert_eq!((c.dst_side, c.waypoints.clone()), (Side::Left, vec![(240.0, 100.0), (240.0, 230.0)]));
        assert_eq!(plan_to(&compiled, &plans, "a").start, Some((240.0, 100.0)));
    }

    #[test]
    fn the_tees_at_a_drop_move_with_it() {
        // `a`'s tail went round into its right face, dropping at x=160; `x` further
        // left tees into that drop. The comb drops `a` straight from the bus at x=60,
        // and `x`'s tee follows, so the two pieces still abut.
        let (compiled, layout, mut plans) = bus_layout(
            &[("a", 0.0, 200.0), ("x", -200.0, 200.0)],
            &[("a", Side::Right, Some((260.0, 100.0)), vec![(160.0, 100.0), (160.0, 230.0)]), ("x", Side::Top, Some((160.0, 100.0)), vec![(-140.0, 100.0)])],
        );
        comb(&compiled, &layout, &mut plans, &DesignTokens::default());
        let a = plan_to(&compiled, &plans, "a");
        assert_eq!((a.dst_side, a.start, a.waypoints.clone()), (Side::Top, Some((260.0, 100.0)), vec![(60.0, 100.0)]));
        assert_eq!(plan_to(&compiled, &plans, "x").start, Some((60.0, 100.0)));
    }

    #[test]
    fn a_drop_stops_short_of_a_teeing_members_own_drop() {
        // As above, but the teeing member `x` drops at x=100, nearer the junction than
        // any port on `a`'s top: `a` keeps its tail rather than overrun `x`'s drop.
        let (compiled, layout, mut plans) = bus_layout(
            &[("a", 0.0, 200.0), ("x", 40.0, 300.0)],
            &[("a", Side::Right, Some((260.0, 100.0)), vec![(160.0, 100.0), (160.0, 230.0)]), ("x", Side::Top, Some((160.0, 100.0)), vec![(100.0, 100.0)])],
        );
        comb(&compiled, &layout, &mut plans, &DesignTokens::default());
        assert_eq!(plan_to(&compiled, &plans, "a").dst_side, Side::Right);
        assert_eq!(plan_to(&compiled, &plans, "x").start, Some((160.0, 100.0)));
    }

    #[test]
    fn exit_of_finds_the_border_crossing_of_a_vertical_leg() {
        let r = (0.0, 0.0, 100.0, 100.0);
        let path = vec![(50.0, 50.0), (50.0, 150.0), (80.0, 150.0)];
        let (k, cross, side) = exit_of(&path, r).unwrap();
        assert_eq!((k, cross, side), (1, (50.0, 100.0), Side::Bottom));
        assert!(exit_of(&[(150.0, 50.0), (150.0, 160.0)], r).is_none());
    }

    #[test]
    fn a_line_that_only_ends_at_the_drop_does_not_cover_the_bus_piece() {
        // Another member's tee into this member's rung ends at its drop (200, 20).
        let tee = vec![vec![(100.0, 20.0), (200.0, 20.0)]];
        assert!(!covered(&tee, true, (300.0, 20.0), (200.0, 20.0)));
        // A member further along the bus runs past the drop: the piece is drawn already.
        let past = vec![vec![(300.0, 20.0), (100.0, 20.0), (100.0, 80.0)]];
        assert!(covered(&past, true, (300.0, 20.0), (200.0, 20.0)));
    }

    #[test]
    fn a_trunk_is_heavy_from_the_first_join_and_drawn_once() {
        // Trunk a: (0,0) right to (100,0), down to (100,80), an arrowhead of 7 at the
        // end. Member b joins it at (40,0) and curves on to (54,0); member c ends at a
        // dot at (100,30).
        let plan = |junction: Option<Pt>| EdgeRoutingPlan { src_side: Side::Right, dst_side: Side::Top, exit_port: 0.5, entry_port: 0.5, channel_y: 0.0, corridor_x: 0.0, waypoints: vec![], corridor_bucket_size: 1, searched: true, junction, start: None };
        let (a, b, c) = (EdgeIndex::new(0), EdgeIndex::new(1), EdgeIndex::new(2));
        let plans: HashMap<EdgeIndex, EdgeRoutingPlan> = [(a, plan(None)), (b, plan(Some((40.0, 0.0)))), (c, plan(Some((100.0, 30.0))))].into_iter().collect();
        let merges: HashMap<EdgeIndex, (Option<Merge>, Option<Merge>)> = [(b, (None, Some(Merge { from: (40.0, -14.0), tee: (40.0, 0.0), to: (54.0, 0.0) })))].into_iter().collect();
        let trunk: Vec<Pt> = vec![(0.0, 0.0), (100.0, 0.0), (100.0, 80.0)];
        let b_path: Vec<Pt> = vec![(40.0, -50.0), (40.0, 0.0)];
        let s = strokes(&[(a, trunk.as_slice()), (b, b_path.as_slice())], &plans, &merges, |e| (0.0, if e == a { 7.0 } else { 0.0 }));
        let st = |from: f64, to: f64, heavy: bool, dash_from: bool, dash_to: bool| Stroke { from, to, heavy, dash_from, dash_to };
        // Thin to where b lands, ending on a dash there; heavy from it, a dash starting
        // at each landing; thin again under the head, ending on a dash at the tip.
        assert_eq!(s[&a], vec![st(0.0, 54.0, false, false, true), st(54.0, 130.0, true, true, false), st(130.0, 173.0, true, true, false), st(173.0, 180.0, false, false, true)]);
        // b is all its own and ends by joining: on a whole dash.
        assert_eq!(s[&b], vec![st(0.0, 50.0, false, false, true)]);
        assert_eq!(sub_path(&trunk, 20.0, 150.0), vec![(20.0, 0.0), (100.0, 0.0), (100.0, 50.0)]);
    }

    #[test]
    fn a_trunks_step_three_lanes_past_the_rung_line_folds_onto_it() {
        use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};
        let compiled = rdg_graph::build_graph(&DiagramPayload {
            nodes: ["s", "m", "d"].iter().map(|id| NodeDef { id: (*id).into(), label: (*id).into(), ..Default::default() }).collect(),
            edges: ["s", "m"].iter().map(|f| EdgeDef { from: (*f).into(), to: "d".into(), ..Default::default() }).collect(),
            ..Default::default()
        })
        .unwrap();
        let mut positions = HashMap::new();
        for (id, x, y) in [("s", -120.0, 70.0), ("m", 110.0, -100.0), ("d", 400.0, 270.0)] {
            positions.insert(compiled.node_map[id], rdg_layout::NodeLayout { x, y, width: 120.0, height: 60.0 });
        }
        let layout = LayoutResult { positions, layered: Some(rdg_layout::LayoutDirection::LeftToRight), ..Default::default() };
        let edge = |from: &str| compiled.graph.edge_indices().find(|&e| compiled.graph[compiled.graph.edge_endpoints(e).unwrap().0].id == from).unwrap();
        let (trunk, member) = (edge("s"), edge("m"));
        let plan = |src_side: Side, dst_side: Side, waypoints: Vec<Pt>, junction: Option<Pt>| EdgeRoutingPlan { src_side, dst_side, exit_port: 0.5, entry_port: 0.5, channel_y: 0.0, corridor_x: 0.0, waypoints, corridor_bucket_size: 1, searched: true, junction, start: None };
        // The trunk runs right on y=100 to x=200, steps down to y=300 and runs into `d`;
        // `m` drops into it at x=170, three lanes of 10 short of the step.
        let mut plans: HashMap<EdgeIndex, EdgeRoutingPlan> = [(trunk, plan(Side::Right, Side::Left, vec![(200.0, 100.0), (200.0, 300.0)], None)), (member, plan(Side::Bottom, Side::Left, vec![(170.0, 40.0)], Some((170.0, 100.0))))].into_iter().collect();
        let path: Vec<Pt> = vec![(0.0, 100.0), (200.0, 100.0), (200.0, 300.0), (400.0, 300.0)];
        let clear = |_: Pt, _: Pt| true;
        let tokens = DesignTokens::default();
        let bus = Bus { e: trunk, fan: Fan::In, path: &path, k: 1, members: &[member] };
        assert!(fold_trunk(&compiled, &layout, &mut plans, &tokens, &bus, &[], &Room { obstacles: &[], clear: &clear, margin: 0.5, lane: 10.0 }));
        assert_eq!(plans[&trunk].waypoints, vec![(170.0, 100.0), (170.0, 300.0)]);
    }

    #[test]
    fn a_member_bends_into_the_line_it_joins() {
        // The joined line runs down x=100 from (100,0) to (100,200), then right.
        let line: Vec<Pt> = vec![(100.0, 0.0), (100.0, 200.0), (300.0, 200.0)];
        // A member from the left ending on it: bends downstream, 14 px each way.
        let m = merge(&[(0.0, 50.0), (100.0, 50.0)], true, [line.as_slice()]).unwrap();
        assert_eq!(m, Merge { from: (86.0, 50.0), tee: (100.0, 50.0), to: (100.0, 64.0) });
        // Ending 20 px above the corner: the room to the corner, short of its 14 px
        // fillet, caps the bend at 6.
        let m = merge(&[(0.0, 180.0), (100.0, 180.0)], true, [line.as_slice()]).unwrap();
        assert_eq!(m.to, (100.0, 186.0));
        // Ending on the corner itself: the bend takes the leg leaving it, rightward.
        let m = merge(&[(0.0, 200.0), (100.0, 200.0)], true, [line.as_slice()]).unwrap();
        assert_eq!(m, Merge { from: (86.0, 200.0), tee: (100.0, 200.0), to: (114.0, 200.0) });
        // Meeting the line head on (from below, flow going down): no bend, the dot stays.
        assert!(merge(&[(100.0, 120.0), (100.0, 50.0)], true, [line.as_slice()]).is_none());
        // Starting on the line and leaving right: the bend comes from upstream.
        let m = merge(&[(100.0, 50.0), (200.0, 50.0)], false, [line.as_slice()]).unwrap();
        assert_eq!(m, Merge { from: (100.0, 36.0), tee: (100.0, 50.0), to: (114.0, 50.0) });
        // Starting at the line's own start: nothing upstream.
        assert!(merge(&[(100.0, 0.0), (200.0, 0.0)], false, [line.as_slice()]).is_none());
        assert_eq!(scale_dash("6 4", 1.5), "9.0 6.0");
    }
}
