//! Topology-preserving one-dimensional compaction of the routed drawing, after ELK's
//! post-layout compaction (Rueegg et al., Kiel report 1601): every node box, group
//! border, label box and route segment that lies across the axis is a rectangle; a
//! scanline finds every pair that overlaps across the axis and orders them along it;
//! longest-path placement then moves each rectangle as far up (or left) as the ones
//! before it allow, keeping between two of them the smaller of their current gap and
//! the spacing their kinds want (node to node, edge to edge, node to edge), and between
//! two groups side by side at least a group's padding, opened if they have less. Route
//! segments along the axis stretch or shrink between the rectangles they join, so no
//! crossing, bend, port or junction changes: the order of everything that overlaps
//! across the axis is the order it had. Rectangles that already overlap in both
//! directions (a label on its line, a trunk and the arrow that joins it, a stub and the
//! node it leaves) move as one, as do nodes that line up across the flow (a row stays
//! a row); a label's ownership band keeps other arrows off the label; and a group's
//! border lines move with its content, the leading border pulled to the content's
//! padding once everything else has settled. Placement is by relaxation, since a rigid
//! block can bound another from both sides.
//!
//! Four passes: along the flow toward its start, then toward its end (so a tier nothing
//! precedes does not hold the gap above it open), then across it both ways. The second
//! pass along an axis also closes what the first opened: a route segment or a node that
//! the first pass took as far as the ordering allowed, away from what it is joined to,
//! comes back to it, since in the second pass every route leg holds its ahead end to
//! moving no further than its behind end, unless the block has more legs ahead of it
//! than behind (`follow_constraints`). The review judges the result against the
//! uncompacted drawing with `badness` and keeps the better. `RDG_NO_COMPACT_PASS=1`
//! turns it off, `RDG_DEBUG_COMPACT=1` prints what moved.

use std::collections::HashMap;

use petgraph::stable_graph::{EdgeIndex, NodeIndex};

use rdg_graph::CompiledGraph;
use rdg_layout::switches::{self, Topic};
use rdg_layout::{DesignTokens, LayoutConfig, LayoutDirection, LayoutResult, groups};

use crate::routing::{EdgeRoutingPlan, edge_full_path};

type Pt = (f64, f64);
type Rect = (f64, f64, f64, f64);
type Plans = HashMap<EdgeIndex, EdgeRoutingPlan>;

/// Two coordinates closer than this are one line (the routers' own tolerance).
const TOL: f64 = 0.5;
/// Rounds of border pull-down and re-placement before the pass gives up.
const MAX_ROUNDS: usize = 64;

/// What a rectangle stands for, which decides the spacing kept between two of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Node,
    /// A group's border line or title box.
    Group,
    /// A route segment, a route point, a label or a badge.
    Edge,
    /// A label's ownership band (a lane past the gap to its own line, see
    /// `annotate`): what other arrows keep out of, and nothing else sees.
    Aura,
}

/// The spacings the compaction keeps where the drawing has more.
#[derive(Clone, Copy, Debug)]
struct Spacing {
    node_node: f64,
    edge_edge: f64,
    node_edge: f64,
    /// Between group borders, and between a border and a node outside it.
    group: f64,
    /// The least two groups side by side keep, opened if they have less.
    group_floor: f64,
    /// Two groups closer than this across the axis are ordered along it, so the pass
    /// cannot bring one alongside the other closer than `group_floor`.
    group_reach: f64,
    /// Between a group border and a route: the band the review counts as a hug.
    group_edge: f64,
}

impl Spacing {
    fn between(&self, a: Kind, b: Kind) -> f64 {
        match (a, b) {
            (Kind::Node, Kind::Node) => self.node_node,
            (Kind::Edge, Kind::Edge) => self.edge_edge,
            (Kind::Aura, _) | (_, Kind::Aura) => 0.0,
            (Kind::Node, Kind::Edge) | (Kind::Edge, Kind::Node) => self.node_edge,
            (Kind::Group, Kind::Edge) | (Kind::Edge, Kind::Group) => self.group_edge,
            (Kind::Group, _) | (_, Kind::Group) => self.group,
        }
    }
}

/// A rectangle in the compaction frame: `y` runs along the axis being compacted.
#[derive(Clone, Copy, Debug)]
struct Item {
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
    kind: Kind,
    /// The group a node is held by directly, or the group a border or title belongs
    /// to: a border keeps its padding, not the group gap, from what is inside it.
    scope: Option<usize>,
    /// The edge a segment, point, label, badge or aura belongs to.
    edge: Option<EdgeIndex>,
}

/// Whether two items keep apart at all: an aura holds off other edges' segments only.
fn constrained(a: &Item, b: &Item) -> bool {
    match (a.kind, b.kind) {
        (Kind::Aura, Kind::Edge) | (Kind::Edge, Kind::Aura) => a.edge != b.edge,
        (Kind::Aura, _) | (_, Kind::Aura) => false,
        _ => true,
    }
}

impl Item {
    fn overlaps_along(&self, o: &Item) -> bool {
        self.y0 <= o.y1 + 1e-6 && o.y0 <= self.y1 + 1e-6
    }
}

/// Union-find over items: one set is one rigid block.
struct Blocks(Vec<usize>);

impl Blocks {
    fn find(&mut self, i: usize) -> usize {
        let mut r = i;
        while self.0[r] != r {
            r = self.0[r];
        }
        let mut i = i;
        while self.0[i] != r {
            let next = self.0[i];
            self.0[i] = r;
            i = next;
        }
        r
    }
    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.0[ra.max(rb)] = ra.min(rb);
        }
    }
    /// Each item's block, once every union is in.
    fn roots(&mut self) -> Vec<usize> {
        (0..self.0.len()).map(|i| self.find(i)).collect()
    }
}

/// `b` starts at least `sep` after `a` ends.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Constraint {
    a: usize,
    b: usize,
    sep: f64,
}

/// One group's border lines in the frame.
struct Border {
    group: usize,
    top: usize,
    bottom: usize,
}

/// Ordered pairs of items that overlap across the axis, by a scanline over it, each
/// with the separation to keep: the smaller of the gap they have and the spacing
/// their kinds want (`spacing`), and at least the `floor` a pair has, opened if they
/// have less. Pairs with a floor are ordered too while they stand less than `reach`
/// apart across the axis, keeping the gap they have. Items in one block constrain
/// nothing between them.
fn scanline_constraints(items: &[Item], root: &[usize], spacing: &dyn Fn(&Item, &Item) -> f64, floor: &dyn Fn(&Item, &Item) -> f64, reach: f64) -> Vec<Constraint> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0).then(a.cmp(&b)));
    let mut active: Vec<usize> = Vec::new();
    let mut out = Vec::new();
    for &i in &order {
        active.retain(|&j| items[j].x1 + reach + 1e-6 >= items[i].x0);
        for &j in &active {
            if root[i] == root[j] || !constrained(&items[i], &items[j]) {
                continue;
            }
            let across = items[i].x0 - items[j].x1;
            if across > 1e-6 && !(across < reach && floor(&items[i], &items[j]) > 0.0) {
                continue;
            }
            let (a, b) = if items[j].y1 <= items[i].y0 + 1e-6 { (j, i) } else if items[i].y1 <= items[j].y0 + 1e-6 { (i, j) } else { continue };
            let gap = (items[b].y0 - items[a].y1).max(0.0);
            let want = spacing(&items[a], &items[b]);
            let least = if across > 1e-6 { 0.0 } else { floor(&items[a], &items[b]).min(want) };
            out.push(Constraint { a, b, sep: gap.min(want).max(least) });
        }
        active.push(i);
    }
    out
}

/// Each block's anchor: the least `y0` of its items, keyed by the block's root.
fn anchors(items: &[Item], root: &[usize]) -> HashMap<usize, f64> {
    let mut anchor: HashMap<usize, f64> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        let a = anchor.entry(root[i]).or_insert(f64::INFINITY);
        *a = a.min(it.y0);
    }
    anchor
}

/// Longest-path placement of the blocks: each block's anchor goes to the latest of its
/// floor and what every constraint into it demands, a block nothing precedes keeping
/// its place. Relaxation rather than a topological order, since a rigid block can
/// bound another from both sides (a column of nodes either side of a label's band);
/// such a ring is consistent, and a ring nothing precedes keeps its place as one.
/// `None` when the constraints cannot all hold (a ring that only ever grows).
fn place(items: &[Item], root: &[usize], anchor: &HashMap<usize, f64>, constraints: &[Constraint], follow: &[Constraint], floors: &HashMap<usize, f64>) -> Option<HashMap<usize, f64>> {
    // Between blocks, a constraint is a least distance between anchors.
    let edge = |c: &Constraint| (root[c.a], root[c.b], (items[c.a].y1 - anchor[&root[c.a]]) + c.sep - (items[c.b].y0 - anchor[&root[c.b]]));
    let ordering: Vec<(usize, usize, f64)> = constraints.iter().map(edge).filter(|(a, b, _)| a != b).collect();
    // What nothing is ordered before keeps its place; a leg it follows can only hold it.
    let preceded: std::collections::HashSet<usize> = ordering.iter().map(|&(_, b, _)| b).collect();
    let edges: Vec<(usize, usize, f64)> = ordering.into_iter().chain(follow.iter().map(edge).filter(|(a, b, _)| a != b)).collect();
    let floor = |r: usize| floors.get(&r).copied().unwrap_or(f64::NEG_INFINITY);
    let mut pos: HashMap<usize, f64> = anchor.iter().map(|(&r, &a)| (r, if preceded.contains(&r) { floor(r) } else { a.max(floor(r)) })).collect();
    loop {
        let mut rounds = 0;
        loop {
            let mut changed = false;
            for &(a, b, w) in &edges {
                let v = pos[&a] + w;
                if v.is_finite() && v > pos[&b] + 1e-9 {
                    pos.insert(b, v);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
            rounds += 1;
            if rounds > anchor.len() + 1 {
                return None;
            }
        }
        let stuck: Vec<usize> = pos.iter().filter(|(_, p)| !p.is_finite()).map(|(&r, _)| r).collect();
        if stuck.is_empty() {
            return Some(pos);
        }
        for r in stuck {
            pos.insert(r, anchor[&r].max(floor(r)));
        }
    }
}

/// Places the blocks, then pulls every group's top border down as far as what follows
/// it allows (its content's padding, or a track running in the padding band) and
/// places again, until no border moves. `None` when the constraints cannot all hold or
/// the borders do not settle.
fn settle(items: &[Item], root: &[usize], anchor: &HashMap<usize, f64>, constraints: &[Constraint], follow: &[Constraint], borders: &[Border]) -> Option<HashMap<usize, f64>> {
    let mut floors: HashMap<usize, f64> = HashMap::new();
    for _ in 0..MAX_ROUNDS {
        let pos = place(items, root, anchor, constraints, follow, &floors)?;
        let at = |i: usize| -> f64 { pos[&root[i]] + (items[i].y0 - anchor[&root[i]]) };
        let mut moved = false;
        for b in borders {
            let r = root[b.top];
            // Slack to the content (nodes and inner borders) only: a label or a route
            // point that slid up its leg to just under the border follows it back down
            // when the floor moves, the nodes it belongs to do not.
            let content = |i: usize| matches!(items[i].kind, Kind::Node | Kind::Group);
            let slack = constraints
                .iter()
                .filter(|c| root[c.a] == r && root[c.b] != r && content(c.b))
                .map(|c| at(c.b) - (at(c.a) + items[c.a].y1 - items[c.a].y0) - c.sep)
                .fold(f64::INFINITY, f64::min);
            if slack.is_finite() && slack > 1e-6 {
                floors.insert(r, pos[&r] + slack);
                moved = true;
            }
        }
        if !moved {
            return Some(pos);
        }
    }
    None
}

/// The frame of one pass: `swap` turns real `(x, y)` into `(across, along)`, `flip`
/// turns the along axis round so the pass moves things down (right) instead.
#[derive(Clone, Copy)]
struct Frame {
    swap: bool,
    flip: bool,
}

impl Frame {
    fn name(self) -> &'static str {
        match (self.swap, self.flip) {
            (false, false) => "up",
            (false, true) => "down",
            (true, false) => "left",
            (true, true) => "right",
        }
    }
    fn pt(self, p: Pt) -> Pt {
        let (x, y) = if self.swap { (p.1, p.0) } else { p };
        (x, if self.flip { -y } else { y })
    }
    /// A displacement along the frame's axis, applied to a real point.
    fn shift(self, p: Pt, d: f64) -> Pt {
        let d = if self.flip { -d } else { d };
        if self.swap { (p.0 + d, p.1) } else { (p.0, p.1 + d) }
    }
    /// A real rectangle as an item.
    fn item(self, (x, y, w, h): Rect, kind: Kind, scope: Option<usize>) -> Item {
        let (a, b) = (self.pt((x, y)), self.pt((x + w, y + h)));
        Item { x0: a.0.min(b.0), x1: a.0.max(b.0), y0: a.1.min(b.1), y1: a.1.max(b.1), kind, scope, edge: None }
    }
}

/// What a route's polyline segment does in the frame.
#[derive(Clone, Copy, PartialEq)]
enum Seg {
    /// Lies across the axis: a rectangle (its item), moved whole.
    Across(usize),
    /// Lies along the axis: stretches between its ends.
    Along,
    /// Neither: its bounding box is a rectangle and both ends move with it.
    Diagonal(usize),
}

/// One edge's polyline in the frame, the item every point moves with, and the index each
/// original point (ports included) was deduplicated to.
struct Route {
    edge: EdgeIndex,
    owner: Vec<usize>,
    dedup: Vec<usize>,
    pts: Vec<Pt>,
    segs: Vec<Seg>,
}

struct Builder<'a> {
    frame: Frame,
    items: Vec<Item>,
    unions: Vec<(usize, usize)>,
    extra: Vec<Constraint>,
    borders: Vec<Border>,
    node_item: HashMap<NodeIndex, usize>,
    routes: Vec<Route>,
    compiled: &'a CompiledGraph,
    layout: &'a LayoutResult,
    tokens: &'a DesignTokens,
}

impl<'a> Builder<'a> {
    fn push(&mut self, item: Item) -> usize {
        self.items.push(item);
        self.items.len() - 1
    }

    /// Every node box; along the flow, nodes that line up across it (a tier's row)
    /// stay lined up. Across the flow nothing ties a column together but the straight
    /// arrows that make one, which are rigid with their nodes anyway.
    fn nodes(&mut self, keep_rows: bool) {
        let layout = self.layout;
        let mut ids: Vec<NodeIndex> = layout.positions.keys().copied().collect();
        ids.sort();
        for n in ids {
            let nl = &layout.positions[&n];
            let scope = self.compiled.group_nodes.iter().position(|g| g.contains(&n));
            // Wider across the axis by the margin a route must keep off a box (see
            // `routing::first_clipping_segment`), so a leg that runs just past a
            // node's side stays ordered against it.
            let it = self.frame.item((nl.x, nl.y, nl.width, nl.height), Kind::Node, scope);
            let i = self.push(Item { x0: it.x0 - crate::routing::clip_margin(self.tokens), x1: it.x1 + crate::routing::clip_margin(self.tokens), ..it });
            self.node_item.insert(n, i);
        }
        if !keep_rows {
            return;
        }
        // One row: each box's centre line lies within the other's extent (marks of
        // captioned nodes line up by their centres; a tall card merely touching the
        // next tier's top is not in its row).
        let centred = |a: &Item, b: &Item| (a.y0 + a.y1) / 2.0 >= b.y0 && (a.y0 + a.y1) / 2.0 <= b.y1;
        for i in 0..self.items.len() {
            for j in i + 1..self.items.len() {
                if centred(&self.items[i], &self.items[j]) && centred(&self.items[j], &self.items[i]) {
                    self.unions.push((i, j));
                }
            }
        }
    }

    /// Each group's two border lines across the axis and its title box, with the
    /// padding its content keeps from them and, across the flow, its least width.
    fn groups(&mut self, rects: &[Option<Rect>], min_extent: &dyn Fn(usize) -> f64) {
        let mut lines: Vec<Option<(usize, usize)>> = vec![None; rects.len()];
        for g in self.compiled.group_tree.outer_first().into_iter().rev() {
            let Some(r) = rects[g] else { continue };
            let it = self.frame.item(r, Kind::Group, Some(g));
            let top = self.push(Item { y1: it.y0, ..it });
            let bottom = self.push(Item { y0: it.y1, ..it });
            let title = self.push(self.frame.item(groups::group_title_rect(&self.compiled.groups[g], r, self.tokens, self.layout.group_title_wrapped.contains(&g)), Kind::Group, Some(g)));
            // The title sits on the group's leading border in real coordinates: the
            // frame-top line, or the frame-bottom one when the frame is flipped.
            let on = if self.frame.flip { bottom } else { top };
            self.unions.push((on, title));
            self.extra.push(Constraint { a: top, b: bottom, sep: min_extent(g) });
            let mut content = Vec::new();
            for n in &self.compiled.group_nodes[g] {
                if let Some(&i) = self.node_item.get(n) {
                    content.push((i, i));
                }
            }
            for c in self.compiled.group_tree.children(g) {
                if let Some((t, b)) = lines[c] {
                    content.push((t, b));
                }
            }
            let (c0, c1) = content.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &(t, b)| (lo.min(self.items[t].y0), hi.max(self.items[b].y1)));
            let (pad_top, pad_bottom) = (c0 - it.y0, it.y1 - c1);
            for &(t, b) in &content {
                self.extra.push(Constraint { a: top, b: t, sep: pad_top });
                self.extra.push(Constraint { a: b, b: bottom, sep: pad_bottom });
            }
            self.borders.push(Border { group: g, top, bottom });
            lines[g] = Some((top, bottom));
        }
    }

    fn routes(&mut self, plans: &Plans) {
        let mut ids: Vec<EdgeIndex> = plans.keys().copied().collect();
        ids.sort_by_key(|e| e.index());
        for e in ids {
            let plan = &plans[&e];
            let Some(path) = edge_full_path(self.compiled, self.layout, e, plan) else { continue };
            let path: Vec<Pt> = path.into_iter().map(|p| self.frame.pt(p)).collect();
            let mut pts: Vec<Pt> = Vec::with_capacity(path.len());
            let mut dedup = Vec::with_capacity(path.len());
            for &p in &path {
                if !pts.last().is_some_and(|&q: &Pt| (p.0 - q.0).abs() < 1e-6 && (p.1 - q.1).abs() < 1e-6) {
                    pts.push(p);
                }
                dedup.push(pts.len() - 1);
            }
            let mut segs: Vec<Seg> = Vec::with_capacity(pts.len());
            for w in pts.windows(2) {
                let (a, b) = (w[0], w[1]);
                let seg = if (a.1 - b.1).abs() < TOL {
                    match segs.last() {
                        Some(&Seg::Across(i)) => {
                            self.items[i].x0 = self.items[i].x0.min(a.0.min(b.0));
                            self.items[i].x1 = self.items[i].x1.max(a.0.max(b.0));
                            Seg::Across(i)
                        }
                        _ => Seg::Across(self.push(Item { x0: a.0.min(b.0), x1: a.0.max(b.0), y0: a.1, y1: a.1, kind: Kind::Edge, scope: None, edge: Some(e) })),
                    }
                } else if (a.0 - b.0).abs() < TOL {
                    Seg::Along
                } else {
                    Seg::Diagonal(self.push(Item { x0: a.0.min(b.0), x1: a.0.max(b.0), y0: a.1.min(b.1), y1: a.1.max(b.1), kind: Kind::Edge, scope: None, edge: Some(e) }))
                };
                segs.push(seg);
            }
            let (src, dst) = self.compiled.graph.edge_endpoints(e).expect("a routed edge has ends");
            let (src, dst) = if self.compiled.graph[e].reversed { (dst, src) } else { (src, dst) };
            let last = pts.len() - 1;
            let mut owner = Vec::with_capacity(pts.len());
            for (j, &pt) in pts.iter().enumerate() {
                let before = j.checked_sub(1).map(|k| segs[k]);
                let after = segs.get(j).copied();
                let port = (j == 0 && plan.start.is_none()).then_some(src).or((j == last && plan.junction.is_none()).then_some(dst));
                let rect = [before, after].into_iter().flatten().find_map(|s| match s {
                    Seg::Across(i) => Some(i),
                    _ => None,
                });
                let diag = [before, after].into_iter().flatten().find_map(|s| match s {
                    Seg::Diagonal(i) => Some(i),
                    _ => None,
                });
                let node = port.and_then(|n| self.node_item.get(&n).copied());
                let own = match (node, rect, diag) {
                    (Some(n), r, d) => {
                        for i in [r, d].into_iter().flatten() {
                            self.unions.push((n, i));
                        }
                        n
                    }
                    (None, Some(r), d) => {
                        if let Some(d) = d {
                            self.unions.push((r, d));
                        }
                        r
                    }
                    (None, None, Some(d)) => d,
                    (None, None, None) => self.push(Item { x0: pt.0, x1: pt.0, y0: pt.1, y1: pt.1, kind: Kind::Edge, scope: None, edge: Some(e) }),
                };
                owner.push(own);
            }
            // A diagonal's two ends move with it.
            for (j, s) in segs.iter().enumerate() {
                if let Seg::Diagonal(d) = *s {
                    self.unions.push((d, owner[j]));
                    self.unions.push((d, owner[j + 1]));
                }
            }
            // The step between two runs of one route keeps its length down to the
            // shortest leg that still reads as a bend rather than a jog.
            for w in segs.windows(3) {
                if let [Seg::Across(a), Seg::Along, Seg::Across(b)] = *w {
                    let (lo, hi) = if self.items[a].y0 <= self.items[b].y0 { (a, b) } else { (b, a) };
                    let gap = self.items[hi].y0 - self.items[lo].y1;
                    self.extra.push(Constraint { a: lo, b: hi, sep: gap.min(self.tokens.polish_min_jog().ceil() + 0.5) });
                }
            }
            self.routes.push(Route { edge: e, owner, dedup, pts, segs });
        }
    }

    /// Labels and badges hold their room. A label's room is its ownership band too (no
    /// other arrow within a lane of it past its own line, see `annotate`), since it is
    /// placed afresh after the pass; one beside a segment across the axis moves with
    /// it, one beside a stretching segment stays between that segment's ends. The room
    /// is a label's seat beside its line, whatever seat the drawing gives it: the seat
    /// moves no box (docs section 59).
    fn annotations(&mut self, plans: &Plans, lane: f64) {
        let ann = crate::annotate::place_edge_annotations(self.compiled, self.layout, plans, self.tokens, crate::annotate::Seat::Beside);
        // A label's anchor is on its line (a label on a leader stands off every line and
        // is placed afresh); its band is a lane past the gap to its own line, or a lane
        // for one on a leader. A badge sits beside its line and holds its box alone.
        let mut labelled: Vec<(EdgeIndex, Rect, Option<Pt>, f64)> = ann
            .all_labels()
            .map(|((e, _), s)| {
                let (x, y, w, h) = s.rect();
                let own = if s.leader { 0.0 } else { (x - s.anchor.0).max(s.anchor.0 - x - w).max(0.0).hypot((y - s.anchor.1).max(s.anchor.1 - y - h).max(0.0)) };
                (e, (x, y, w, h), (!s.leader).then_some(s.anchor), (own + lane).ceil() + 0.5)
            })
            .collect();
        type Size = fn(&str, &DesignTokens) -> (f64, f64);
        for (badges, size) in [(&ann.badges, crate::annotate::badge_size as Size), (&ann.end_badges, crate::annotate::end_badge_size as Size)] {
            for (&e, &c) in badges {
                let (w, h) = size(self.compiled.graph[e].step.as_deref().unwrap_or_default(), self.tokens);
                labelled.push((e, (c.0 - w / 2.0, c.1 - h / 2.0, w, h), Some(c), 0.0));
            }
        }
        labelled.sort_by(|a, b| a.0.index().cmp(&b.0.index()).then(a.1.0.total_cmp(&b.1.0)).then(a.1.1.total_cmp(&b.1.1)));
        for (e, rect, at, band) in labelled {
            let i = self.push(Item { edge: Some(e), ..self.frame.item(rect, Kind::Edge, None) });
            // The band is what a stretching segment keeps between its ends, so the
            // label still fits the straight stretch it was given.
            let mut held = i;
            if band > 0.0 {
                let (x, y, w, h) = rect;
                held = self.push(Item { edge: Some(e), ..self.frame.item((x - band, y - band, w + 2.0 * band, h + 2.0 * band), Kind::Aura, None) });
                self.unions.push((i, held));
            }
            let (Some(at), Some(route)) = (at, self.routes.iter().find(|r| r.edge == e)) else { continue };
            let at = self.frame.pt(at);
            let nearest = route.segs.iter().enumerate().map(|(k, s)| (dist_to_segment(at, route.pts[k], route.pts[k + 1]), k, *s)).min_by(|a, b| a.0.total_cmp(&b.0));
            match nearest {
                Some((_, _, Seg::Across(seg))) => self.unions.push((i, seg)),
                Some((_, k, Seg::Along)) => {
                    let (a, b) = (route.owner[k], route.owner[k + 1]);
                    let (lo, hi) = if self.items[a].y0 <= self.items[b].y0 { (a, b) } else { (b, a) };
                    for (p, q) in [(lo, held), (held, hi)] {
                        let gap = self.items[q].y0 - self.items[p].y1;
                        self.extra.push(Constraint { a: p, b: q, sep: gap.min(0.0) });
                    }
                }
                _ => {}
            }
        }
    }
}

fn dist_to_segment(p: Pt, a: Pt, b: Pt) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// The legs that keep a block from moving away from what it is joined to, for the
/// second pass along an axis: a route leg between two blocks holds its ahead end
/// (the one further along the pass) to moving no further than its behind end, with the
/// gap it has now as the separation, so a leg shrinks in the pass but never grows. A
/// block with more legs ahead of it than behind is held by none of them: moving it as
/// far as the ordering allows shortens more than it lengthens (Rueegg's edge-aware
/// lock, turned round). The first pass runs without these, since there a chain held at
/// its far end would then hold every tier before it.
fn follow_constraints(items: &[Item], root: &[usize], routes: &[Route]) -> Vec<Constraint> {
    // Each block's legs to other blocks: ahead of it, behind it.
    let mut pull: HashMap<usize, (usize, usize)> = HashMap::new();
    let legs: Vec<(usize, usize)> = routes
        .iter()
        .flat_map(|route| {
            route.pts.windows(2).enumerate().filter_map(|(j, w)| {
                let (a, b) = (route.owner[j], route.owner[j + 1]);
                (root[a] != root[b] && (w[0].1 - w[1].1).abs() >= TOL).then(|| if w[0].1 > w[1].1 { (a, b) } else { (b, a) })
            })
        })
        .collect();
    for &(behind, ahead) in &legs {
        pull.entry(root[behind]).or_default().0 += 1;
        pull.entry(root[ahead]).or_default().1 += 1;
    }
    legs.into_iter()
        .filter(|&(_, ahead)| {
            let (ahead_legs, behind_legs) = pull[&root[ahead]];
            ahead_legs <= behind_legs
        })
        .map(|(behind, ahead)| Constraint { a: behind, b: ahead, sep: items[ahead].y0 - items[behind].y1 })
        .collect()
}

/// One pass along one axis (`frame`). `None` leaves the drawing as it is.
fn pass(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans, config: &LayoutConfig, spacing: &Spacing, frame: Frame) -> Option<(LayoutResult, Plans)> {
    let tokens = &config.tokens;
    let swap = frame.swap;
    let rects = groups::group_rects(compiled, layout, tokens);
    let mut b = Builder { frame, items: Vec::new(), unions: Vec::new(), extra: Vec::new(), borders: Vec::new(), node_item: HashMap::new(), routes: Vec::new(), compiled, layout, tokens };
    b.nodes(swap == (layout.layered == Some(LayoutDirection::LeftToRight)));
    // Across the flow a group keeps the width its title and tier need; along it, nothing.
    let min_extent = |g: usize| if swap { groups::group_min_width(&compiled.groups[g], tokens, layout.group_title_wrapped.contains(&g)).max(layout.group_widths.get(&g).copied().unwrap_or(0.0)) } else { 0.0 };
    b.groups(&rects, &min_extent);
    b.routes(plans);
    b.annotations(plans, spacing.edge_edge);
    let Builder { items, unions, extra, borders, node_item, routes, .. } = b;

    let mut blocks = Blocks((0..items.len()).collect());
    for (i, j) in unions {
        blocks.union(i, j);
    }
    // What overlaps in both directions cannot be ordered: it moves as one.
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| items[a].x0.total_cmp(&items[b].x0));
    let mut active: Vec<usize> = Vec::new();
    for &i in &order {
        active.retain(|&j| items[j].x1 + 1e-6 >= items[i].x0);
        for &j in &active {
            // An aura another arrow already runs through holds nothing: the label
            // floats as it is, and tying the two would only chain blocks into cycles.
            if items[i].overlaps_along(&items[j]) && items[i].kind != Kind::Aura && items[j].kind != Kind::Aura {
                blocks.union(i, j);
            }
        }
        active.push(i);
    }
    // A border keeps its padding (an explicit constraint) from what is inside it. A node
    // is inside its own group and those around it, not inside a group nested beside it.
    let tree = &compiled.group_tree;
    let holds = |a: &Item, b: &Item| a.kind == Kind::Group && matches!((a.scope, b.scope), (Some(g), Some(h)) if tree.contains(g, h));
    let related = |a: &Item, b: &Item| holds(a, b) || holds(b, a);
    let between = |a: &Item, b: &Item| if (a.kind == Kind::Group || b.kind == Kind::Group) && related(a, b) { 0.0 } else { spacing.between(a.kind, b.kind) };
    let root = blocks.roots();
    // Two groups side by side keep at least the floor whatever they had: a pass along
    // the flow may slide a group alongside another (diagonal to it, so not ordered),
    // and the pass across then opens the gap between them; the passes across come
    // last, so they do not bring two groups alongside closer than that (`group_reach`).
    let floor = |a: &Item, b: &Item| if a.kind == Kind::Group && b.kind == Kind::Group && !related(a, b) { spacing.group_floor } else { 0.0 };
    let mut constraints = scanline_constraints(&items, &root, &between, &floor, spacing.group_reach);
    constraints.extend(extra);
    // An arrow leaving a marker's caption face goes on down (docs section 112): along real y,
    // its target's middle stays below the source's box, where it is now.
    if !swap {
        for e in plans.iter().filter(|(_, p)| p.start.is_none() && p.src_side == crate::routing::Side::Bottom).map(|(e, _)| e) {
            let Some((s, d, sl, dl)) = crate::routing::resolve_edge_layout(compiled, layout, *e) else { continue };
            if !crate::routing::captioned_marker(compiled, tokens, s) || s == d || dl.y + dl.height / 2.0 < sl.y + sl.height + TOL {
                continue;
            }
            let (si, di) = (node_item[&s], node_item[&d]);
            let sep = TOL - dl.height / 2.0;
            constraints.push(if frame.flip { Constraint { a: di, b: si, sep } } else { Constraint { a: si, b: di, sep } });
        }
    }
    let follow = if frame.flip { follow_constraints(&items, &root, &routes) } else { Vec::new() };
    let anchor = anchors(&items, &root);
    let Some(pos) = settle(&items, &root, &anchor, &constraints, &follow, &borders) else {
        if switches::debug(Topic::Compact) {
            eprintln!("compact {}: the constraints cannot all hold, nothing moved", frame.name());
        }
        return None;
    };
    let shift = |i: usize| -> f64 { pos[&root[i]] - anchor[&root[i]] };

    let mut out = layout.clone();
    for (n, &i) in &node_item {
        let nl = out.positions.get_mut(n).expect("every item came from a laid-out node");
        (nl.x, nl.y) = frame.shift((nl.x, nl.y), shift(i));
    }
    let mut fixed = rects.clone();
    for border in &borders {
        let (x, y, w, h) = rects[border.group].expect("a border came from a group with a box");
        // Each border line's new place, back in real coordinates.
        let line = |i: usize| if frame.flip { -(items[i].y0 + shift(i)) } else { items[i].y0 + shift(i) };
        let (a, b) = (line(border.top), line(border.bottom));
        let (lo, hi) = (a.min(b), a.max(b));
        fixed[border.group] = Some(if swap { (lo, y, hi - lo, h) } else { (x, lo, w, hi - lo) });
    }
    out.fixed_group_rects = Some(fixed);
    let mut out_plans = plans.clone();
    for route in &routes {
        let plan = out_plans.get_mut(&route.edge).expect("the route came from this plan");
        let plan_start_absent = plan.start.is_none();
        // The plan's points in path order: a start (or the source port, not stored),
        // the waypoints, a junction (or the target port).
        let points = plan.start.iter_mut().chain(plan.waypoints.iter_mut()).chain(plan.junction.iter_mut());
        for (k, p) in points.enumerate() {
            *p = frame.shift(*p, shift(route.owner[route.dedup[k + usize::from(plan_start_absent)]]));
        }
    }
    if switches::debug(Topic::Compact) {
        let nodes_moved = node_item.values().filter(|&&i| shift(i).abs() > 1e-6).count();
        let total: f64 = node_item.values().map(|&i| -shift(i)).sum();
        eprintln!("compact {}: {} items in {} blocks, {} constraints; {nodes_moved} nodes moved, {total:.0}px in all", frame.name(), items.len(), pos.len(), constraints.len());
    }
    Some((out, out_plans))
}

/// Compacts the routed drawing along the flow axis (toward its start, then toward its
/// end, so a tier nothing precedes does not hold the gap above it open and what the
/// first pass pulled away from its neighbours comes back to them), then across it the
/// same way; `None` when nothing could be done (a sequence diagram, no routes).
pub fn compact(compiled: &CompiledGraph, layout: &LayoutResult, plans: &Plans, config: &LayoutConfig) -> Option<(LayoutResult, Plans)> {
    if layout.sequence_info.is_some() || plans.is_empty() {
        return None;
    }
    let tokens = &config.tokens;
    let lr = layout.layered == Some(LayoutDirection::LeftToRight);
    // Half a pixel over the whole pixel above each spacing, so the snap to whole pixels
    // after the pass cannot round a gap under the measure it was kept for (a leg
    // pulled to 22.5 px from a border snapped to 22 and read as a hug).
    let safe = |v: f64| v.ceil() + 0.5;
    let base = Spacing {
        node_node: 0.0,
        edge_edge: safe(tokens.channel_pitch()),
        node_edge: safe(tokens.stub_clearance()),
        group: 0.0,
        group_floor: safe(tokens.group_pad()),
        group_reach: 0.0,
        group_edge: safe(crate::review::hug_band(tokens)),
    };
    // Along the flow a rank gap floors at the layout's own minimum; across it, siblings
    // keep the node spacing the layout gave them.
    let along = Spacing { node_node: safe(tokens.min_rank_gap()), group: safe(if lr { config.group_gap_x } else { config.group_gap_y }), ..base };
    let across = Spacing { node_node: safe(f64::from(config.node_spacing)), group: safe(if lr { config.group_gap_y } else { config.group_gap_x }), group_reach: base.group_floor, ..base };
    let mut done: Option<(LayoutResult, Plans)> = None;
    for (spacing, swap, flip) in [(&along, lr, false), (&along, lr, true), (&across, !lr, false), (&across, !lr, true)] {
        let (l, p) = done.as_ref().map_or((layout, plans), |(l, p)| (l, p));
        if let Some(next) = pass(compiled, l, p, config, spacing, Frame { swap, flip }) {
            done = Some(next);
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routing::Side;
    use rdg_layout::NodeLayout;
    use rdg_schema::{DiagramPayload, EdgeDef, GroupDef, NodeDef};

    fn item(x0: f64, x1: f64, y0: f64, y1: f64, kind: Kind) -> Item {
        Item { x0, x1, y0, y1, kind, scope: None, edge: None }
    }

    const SPACING: Spacing = Spacing { node_node: 40.0, edge_edge: 18.0, node_edge: 24.0, group: 64.0, group_floor: 0.0, group_reach: 0.0, group_edge: 22.0 };

    fn between(a: &Item, b: &Item) -> f64 {
        SPACING.between(a.kind, b.kind)
    }

    #[test]
    fn scanline_orders_only_what_overlaps_across_and_keeps_the_smaller_of_gap_and_spacing() {
        // A node, a segment 10px under it (closer than the spacing), a node 100px
        // under that, and a node off to the side that overlaps nothing.
        let items = vec![
            item(0.0, 100.0, 0.0, 50.0, Kind::Node),
            item(20.0, 200.0, 60.0, 60.0, Kind::Edge),
            item(0.0, 100.0, 160.0, 210.0, Kind::Node),
            item(300.0, 400.0, 0.0, 50.0, Kind::Node),
        ];
        let root = Blocks((0..items.len()).collect()).roots();
        let mut c = scanline_constraints(&items, &root, &between, &|_, _| 0.0, 0.0);
        c.sort_by_key(|c| (c.a, c.b));
        assert_eq!(
            c,
            vec![
                Constraint { a: 0, b: 1, sep: 10.0 },
                Constraint { a: 0, b: 2, sep: 40.0 },
                Constraint { a: 1, b: 2, sep: 24.0 },
            ]
        );
    }

    #[test]
    fn placement_moves_each_block_as_far_up_as_its_predecessors_allow() {
        let items = vec![
            item(0.0, 100.0, 0.0, 50.0, Kind::Node),
            item(20.0, 200.0, 100.0, 100.0, Kind::Edge),
            item(0.0, 100.0, 300.0, 350.0, Kind::Node),
        ];
        let root = Blocks((0..items.len()).collect()).roots();
        let c = scanline_constraints(&items, &root, &between, &|_, _| 0.0, 0.0);
        let anchor = anchors(&items, &root);
        let pos = place(&items, &root, &anchor, &c, &[], &HashMap::new()).expect("no cycle");
        // The segment comes to a node-edge spacing under the first node, the second
        // node to a node-edge spacing under the segment (its node-node spacing from
        // the first node, 40, is slacker than that chain, 48).
        assert_eq!(pos[&0], 0.0);
        assert_eq!(pos[&1], 74.0);
        assert_eq!(pos[&2], 98.0);
    }

    #[test]
    fn a_rigid_block_moves_as_one_and_a_floor_holds_it() {
        let items = vec![
            item(0.0, 100.0, 0.0, 50.0, Kind::Node),
            item(0.0, 100.0, 200.0, 250.0, Kind::Node),
            item(100.0, 160.0, 210.0, 210.0, Kind::Edge), // a stub off the second node's side
        ];
        let mut blocks = Blocks((0..items.len()).collect());
        blocks.union(1, 2);
        let root = blocks.roots();
        let c = scanline_constraints(&items, &root, &between, &|_, _| 0.0, 0.0);
        let anchor = anchors(&items, &root);
        let pos = place(&items, &root, &anchor, &c, &[], &HashMap::new()).expect("no cycle");
        assert_eq!(pos[&1], 90.0, "the node comes to the node-node spacing");
        let floored = place(&items, &root, &anchor, &c, &[], &HashMap::from([(1, 150.0)])).expect("no cycle");
        assert_eq!(floored[&1], 150.0);
    }

    #[test]
    fn a_consistent_ring_keeps_its_place_and_an_impossible_one_is_refused() {
        // A column rigid either side of a label's band: the band is bounded both ways
        // by the one block, nothing precedes the pair, and both stay where they are.
        let items = vec![
            item(0.0, 100.0, 0.0, 50.0, Kind::Node),
            item(0.0, 100.0, 200.0, 250.0, Kind::Node),
            item(20.0, 80.0, 90.0, 130.0, Kind::Aura),
        ];
        let mut blocks = Blocks((0..items.len()).collect());
        blocks.union(0, 1);
        let root = blocks.roots();
        let c = vec![Constraint { a: 0, b: 2, sep: 0.0 }, Constraint { a: 2, b: 1, sep: 0.0 }];
        let anchor = anchors(&items, &root);
        let pos = place(&items, &root, &anchor, &c, &[], &HashMap::new()).expect("consistent");
        assert_eq!((pos[&0], pos[&2]), (0.0, 90.0));
        // Each of two blocks demanded under the other: no placement holds.
        let items = vec![item(0.0, 100.0, 0.0, 50.0, Kind::Node), item(0.0, 100.0, 100.0, 150.0, Kind::Node)];
        let root = Blocks((0..items.len()).collect()).roots();
        let c = vec![Constraint { a: 0, b: 1, sep: 0.0 }, Constraint { a: 1, b: 0, sep: 0.0 }];
        let anchor = anchors(&items, &root);
        assert!(place(&items, &root, &anchor, &c, &[], &HashMap::new()).is_none());
    }

    #[test]
    fn a_group_border_is_pulled_down_to_its_content() {
        // A group's top line, its node and bottom line, and beside the group a wall
        // that keeps its place with a rock under it that the node is rigid with.
        let mut items = vec![
            item(0.0, 300.0, 0.0, 0.0, Kind::Group),
            item(100.0, 200.0, 200.0, 250.0, Kind::Node),
            item(0.0, 300.0, 300.0, 300.0, Kind::Group),
            item(400.0, 500.0, 0.0, 50.0, Kind::Node),
            item(400.0, 500.0, 100.0, 150.0, Kind::Node),
        ];
        for (i, scope) in [(0, 0), (1, 0), (2, 0)] {
            items[i].scope = Some(scope);
        }
        let mut blocks = Blocks((0..items.len()).collect());
        blocks.union(1, 4);
        let root = blocks.roots();
        let tree = rdg_schema::DiagramPayload { groups: vec![rdg_schema::GroupDef::default()], ..Default::default() }.group_tree();
        let between = |a: &Item, b: &Item| if matches!((a.scope, b.scope), (Some(g), Some(h)) if tree.contains(g, h)) { 0.0 } else { between(a, b) };
        let mut c = scanline_constraints(&items, &root, &between, &|_, _| 0.0, 0.0);
        c.push(Constraint { a: 0, b: 1, sep: 40.0 });
        c.push(Constraint { a: 1, b: 2, sep: 50.0 });
        let borders = vec![Border { group: 0, top: 0, bottom: 2 }];
        let anchor = anchors(&items, &root);
        let pos = settle(&items, &root, &anchor, &c, &[], &borders).expect("settles");
        let at = |i: usize| pos[&root[i]] + items[i].y0 - anchor[&root[i]];
        // The rock comes to 90 under the wall and holds the node at 190; the top border
        // follows the node down to its padding instead of staying at 0; the bottom
        // line closes up to the node.
        assert_eq!((at(3), at(4), at(1)), (0.0, 90.0, 190.0));
        assert_eq!(at(0), 150.0);
        assert_eq!(at(2), 290.0);
    }

    #[test]
    fn a_label_under_the_border_does_not_hold_it_up() {
        // As above, with an arrow's label inside the group above its node: the label
        // slid up to the border in the placement; the border still follows the node,
        // and the label comes back down with it.
        let mut items = vec![
            item(0.0, 300.0, 0.0, 0.0, Kind::Group),
            item(100.0, 200.0, 200.0, 250.0, Kind::Node),
            item(0.0, 300.0, 300.0, 300.0, Kind::Group),
            item(400.0, 500.0, 0.0, 50.0, Kind::Node),
            item(400.0, 500.0, 100.0, 150.0, Kind::Node),
            item(120.0, 180.0, 60.0, 75.0, Kind::Edge),
        ];
        for (i, scope) in [(0, 0), (1, 0), (2, 0)] {
            items[i].scope = Some(scope);
        }
        let mut blocks = Blocks((0..items.len()).collect());
        blocks.union(1, 4);
        let root = blocks.roots();
        let c = vec![
            Constraint { a: 3, b: 4, sep: 40.0 },
            Constraint { a: 0, b: 1, sep: 40.0 },
            Constraint { a: 0, b: 5, sep: 20.0 },
            Constraint { a: 5, b: 1, sep: 5.0 },
            Constraint { a: 1, b: 2, sep: 50.0 },
        ];
        let borders = vec![Border { group: 0, top: 0, bottom: 2 }];
        let anchor = anchors(&items, &root);
        let pos = settle(&items, &root, &anchor, &c, &[], &borders).expect("settles");
        let at = |i: usize| pos[&root[i]] + items[i].y0 - anchor[&root[i]];
        assert_eq!(at(1), 190.0);
        assert_eq!(at(0), 150.0, "the border follows the node, not the label");
        assert_eq!(at(5), 170.0, "the label follows the border down");
    }

    #[test]
    fn a_loop_pulled_away_from_its_row_in_the_first_pass_comes_back_to_it_in_the_second() {
        // A wall (a group's top border) over a row of three nodes; an arrow from the
        // first to the second loops over them (its segment across the axis is above
        // the row); a third node of the row has its own column above it that the wall
        // does not span, holding the row where it is.
        let mut items = vec![
            item(0.0, 310.0, 0.0, 0.0, Kind::Group),
            item(50.0, 250.0, 150.0, 150.0, Kind::Edge),
            item(0.0, 100.0, 300.0, 350.0, Kind::Node),
            item(200.0, 300.0, 300.0, 350.0, Kind::Node),
            item(320.0, 400.0, 300.0, 350.0, Kind::Node),
            item(320.0, 400.0, 220.0, 270.0, Kind::Node),
        ];
        items[1].edge = Some(EdgeIndex::new(0));
        let mut blocks = Blocks((0..items.len()).collect());
        blocks.union(2, 3);
        blocks.union(3, 4);
        let root = blocks.roots();
        let route = Route { edge: EdgeIndex::new(0), owner: vec![2, 1, 1, 3], dedup: Vec::new(), pts: vec![(50.0, 300.0), (50.0, 150.0), (250.0, 150.0), (250.0, 300.0)], segs: Vec::new() };
        // The first pass, toward the top: the wall holds the loop a band off itself,
        // the column holds the row where it is, and the loop's legs grow from 150 to 278.
        let c = scanline_constraints(&items, &root, &between, &|_, _| 0.0, 0.0);
        let anchor = anchors(&items, &root);
        let pos = place(&items, &root, &anchor, &c, &[], &HashMap::new()).expect("no cycle");
        assert_eq!((pos[&1], pos[&2]), (22.0, 300.0));
        // The second pass, toward the bottom, in its own frame: the loop follows the
        // row it is joined to down to the node-edge spacing, and the row stays.
        let flipped: Vec<Item> = items.iter().map(|it| Item { y0: -it.y1, y1: -it.y0, ..*it }).collect();
        let route = Route { pts: route.pts.iter().map(|p| (p.0, -p.1)).collect(), ..route };
        let c = scanline_constraints(&flipped, &root, &between, &|_, _| 0.0, 0.0);
        let follow = follow_constraints(&flipped, &root, &[route]);
        assert_eq!(follow.len(), 2, "{follow:?}");
        let anchor = anchors(&flipped, &root);
        let pos = place(&flipped, &root, &anchor, &c, &follow, &HashMap::new()).expect("no cycle");
        assert_eq!((pos[&1], pos[&2]), (-276.0, -350.0));
    }

    #[test]
    fn a_node_with_room_under_it_does_not_leave_the_node_it_hangs_from_in_the_second_pass() {
        // In the frame of the pass toward the bottom (y negated): a row of two nodes,
        // the second held at its spacing over a node of its own column; under the
        // first hangs a node by one arrow, with a group's bottom border far below it.
        let items = vec![
            item(0.0, 100.0, -50.0, 0.0, Kind::Node),
            item(150.0, 250.0, -50.0, 0.0, Kind::Node),
            item(150.0, 250.0, -140.0, -90.0, Kind::Node),
            item(0.0, 100.0, -150.0, -100.0, Kind::Node),
            item(0.0, 100.0, -400.0, -400.0, Kind::Group),
        ];
        let mut blocks = Blocks((0..items.len()).collect());
        blocks.union(0, 1);
        let root = blocks.roots();
        let route = Route { edge: EdgeIndex::new(0), owner: vec![0, 3], dedup: Vec::new(), pts: vec![(50.0, -50.0), (50.0, -100.0)], segs: Vec::new() };
        let c = scanline_constraints(&items, &root, &between, &|_, _| 0.0, 0.0);
        let anchor = anchors(&items, &root);
        // The ordering alone takes the hanging node down to the border and stretches
        // the arrow from 50 to 236; its leg holds it where the row stays.
        let without = place(&items, &root, &anchor, &c, &[], &HashMap::new()).expect("no cycle");
        assert_eq!((without[&3], without[&0]), (-336.0, -50.0));
        let follow = follow_constraints(&items, &root, &[route]);
        assert_eq!(follow, vec![Constraint { a: 0, b: 3, sep: -150.0 }]);
        let pos = place(&items, &root, &anchor, &c, &follow, &HashMap::new()).expect("no cycle");
        assert_eq!((pos[&3], pos[&0]), (-150.0, -50.0));
    }

    /// Two nested containers of services over a row of stores, with labels and a
    /// back edge: the whole pipeline up to the point the review runs the pass.
    fn routed_platform() -> (CompiledGraph, LayoutConfig, LayoutResult, Plans) {
        let node = |id: &str| NodeDef { id: id.into(), label: id.to_uppercase(), ..Default::default() };
        let edge = |a: &str, b: &str, label: Option<&str>| EdgeDef { from: a.into(), to: b.into(), label: label.map(String::from), ..Default::default() };
        let group = |id: &str, nodes: &[&str], parent: Option<&str>| GroupDef { id: id.into(), label: format!("The {id} tier"), nodes: nodes.iter().map(|n| (*n).into()).collect(), parent: parent.map(String::from), ..Default::default() };
        let payload = DiagramPayload {
            nodes: ["gw", "api", "worker", "search", "pg", "redis", "bus"].into_iter().map(node).collect(),
            edges: vec![
                edge("gw", "api", Some("REST")),
                edge("gw", "search", None),
                edge("api", "pg", Some("sql")),
                edge("api", "redis", None),
                edge("worker", "pg", None),
                edge("worker", "bus", Some("events")),
                edge("bus", "api", Some("retry")),
                edge("search", "pg", None),
            ],
            groups: vec![group("platform", &["gw"], None), group("services", &["api", "worker", "search"], Some("platform")), group("stores", &["pg", "redis", "bus"], None)],
            ..Default::default()
        };
        let compiled = rdg_graph::build_graph(&payload).expect("a valid diagram");
        let config = LayoutConfig::default();
        let layout = rdg_layout::compute_layout(&compiled, &config).expect("a layout");
        let plans = crate::routing::plan_all_edge_routes(&compiled, &layout, rdg_dispatch::RoutingAlgorithm::VisibilityGraphAStar, &config.tokens, 0.0);
        (compiled, config, layout, plans)
    }

    #[test]
    fn the_pass_keeps_every_measure_but_length_and_canvas_and_shrinks_both() {
        let (compiled, config, layout, plans) = routed_platform();
        let (l2, p2) = compact(&compiled, &layout, &plans, &config).expect("compacts");
        let (before, after) = (crate::review::spacing_metrics(&compiled, &layout, &plans, &config.tokens), crate::review::spacing_metrics(&compiled, &l2, &p2, &config.tokens));
        let shape = |m: &crate::review::SpacingMetrics| (m.crossings, m.crossings_near_bend, m.bends, m.max_bends, m.micro_jogs, m.foreign_crossings, m.broken_ladders, m.close_parallels, m.border_hugs, m.detours, m.sibling_pairs, m.unaligned_siblings);
        assert_eq!(shape(&before), shape(&after));
        assert!(after.total_len < before.total_len, "{} against {}", after.total_len, before.total_len);
        let (w1, h1) = crate::review::estimate_canvas_bounds(&layout);
        let (w2, h2) = crate::review::estimate_canvas_bounds(&l2);
        assert!(h2 < h1 && w2 <= w1, "{w1}x{h1} to {w2}x{h2}");
        assert!(crate::review::detect_anomalies(&compiled, &l2, &p2, w2, h2, &config.tokens).is_empty());
        // Every group's box still stands its padding off its content, nodes and
        // inner groups alike, and the row of stores is still a row.
        let rects = groups::group_rects(&compiled, &l2, &config.tokens);
        for g in 0..compiled.groups.len() {
            let (x, y, w, h) = rects[g].expect("every group has nodes");
            for n in &compiled.group_nodes[g] {
                let nl = &l2.positions[n];
                assert!(nl.x >= x + 16.0 && nl.y >= y + 16.0 && nl.x + nl.width <= x + w - 16.0 && nl.y + nl.height <= y + h - 16.0, "{g}: {nl:?} in {:?}", rects[g]);
            }
            for c in compiled.group_tree.children(g) {
                let (cx, cy, cw, ch) = rects[c].expect("every group has nodes");
                assert!(cx >= x && cy >= y + 16.0 && cx + cw <= x + w && cy + ch <= y + h);
            }
        }
        let tops: Vec<f64> = compiled.group_nodes[2].iter().map(|n| l2.positions[n].y).collect();
        assert!(tops.iter().all(|&t| (t - tops[0]).abs() < 1e-6), "{tops:?}");
    }

    #[test]
    fn a_node_keeps_the_group_gap_from_a_group_nested_beside_it() {
        // A node in the outer group stands over the inner one, and its arrow leaves by its
        // side: no stub or label under it holds the border off.
        let node = |id: &str| NodeDef { id: id.into(), label: id.into(), ..Default::default() };
        let group = |id: &str, nodes: &[&str], parent: Option<&str>| GroupDef { id: id.into(), label: id.into(), nodes: nodes.iter().map(|n| (*n).into()).collect(), parent: parent.map(String::from), ..Default::default() };
        let payload = DiagramPayload {
            nodes: ["dns", "db", "api"].into_iter().map(node).collect(),
            edges: vec![EdgeDef { from: "dns".into(), to: "api".into(), ..Default::default() }],
            groups: vec![group("cloud", &["dns"], None), group("region", &["db", "api"], Some("cloud"))],
            ..Default::default()
        };
        let compiled = rdg_graph::build_graph(&payload).expect("a valid diagram");
        let config = LayoutConfig::default();
        let at = |id: &str, x: f64, y: f64| (compiled.node_map[id], NodeLayout { x, y, width: 120.0, height: 60.0 });
        let positions = HashMap::from([at("dns", 0.0, 0.0), at("db", 0.0, 400.0), at("api", 200.0, 400.0)]);
        let layout = LayoutResult { positions, layered: Some(LayoutDirection::TopToBottom), ..Default::default() };
        let plan = EdgeRoutingPlan { src_side: Side::Right, dst_side: Side::Top, exit_port: 0.5, entry_port: 0.5, channel_y: 0.0, corridor_x: 0.0, waypoints: vec![(260.0, 30.0)], corridor_bucket_size: 1, searched: true, junction: None, start: None };
        let (l2, _) = compact(&compiled, &layout, &HashMap::from([(EdgeIndex::new(0), plan)]), &config).expect("compacts");
        let dns = &l2.positions[&compiled.node_map["dns"]];
        let (_, top, _, _) = groups::group_rects(&compiled, &l2, &config.tokens)[1].expect("the region has nodes");
        let gap = top - dns.y - dns.height;
        assert!(gap >= config.group_gap_y, "{gap} px between the node and the border");
    }

    #[test]
    fn nothing_routed_is_nothing_to_compact() {
        let (compiled, config, layout, _) = routed_platform();
        assert!(compact(&compiled, &layout, &HashMap::new(), &config).is_none());
    }
}
