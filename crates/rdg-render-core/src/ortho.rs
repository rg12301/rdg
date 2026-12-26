//! Orthogonal edge router: search-chosen faces, rip-up-and-reroute, nudged channels.
//!
//! The older planner in [`crate::routing`] commits every edge to a pair of faces up
//! front and then patches the fallout (corridor buckets, doorways, de-overlap passes).
//! Reviewing a hand-corrected real diagram showed where that goes wrong: an arrow that
//! should leave a gateway's side and drop straight into a service instead leaves the
//! bottom and doglegs, parallel arrows get stacked on the same line, and routes hug node
//! outlines instead of running down the middle of the gap.
//!
//! This router is the standard remedy (libavoid / ELK style), kept deterministic:
//!
//! 1. **Grid.** Candidate coordinates are obstacle outlines (every node inflated by a
//!    clearance, plus group title bands), the midpoints of the gaps between them, group
//!    borders, and every candidate port position. Moves run along these lines between
//!    neighbouring coordinates and never enter an obstacle.
//! 2. **Search.** Each edge is an A* search from *every* candidate port on *every* face
//!    of its source to any on its target — so the faces fall out of the search instead of
//!    being guessed. Cost = length + bends + crossings with already-routed edges + running
//!    in another edge's lane + riding a group border + reusing a taken port.
//! 3. **Rip-up and reroute.** Edges are routed shortest-first, then each is routed
//!    again with all the others in place, so early edges stop blocking better paths.
//! 4. **Nudging.** Interior segments slide to the centre of their free corridor, and
//!    segments sharing a corridor are fanned out into evenly spaced parallel lanes, in the
//!    order that avoids crossing where they peel off.
//!
//! Output is the same [`EdgeRoutingPlan`] every downstream stage (review, polish, both
//! render backends) already consumes. Edges it can't route (self-loops, a node boxed in
//! completely) are left to the caller's fallback.

use rdg_layout::switches::{self, Topic};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::ops::Range;

use petgraph::stable_graph::{EdgeIndex, NodeIndex};

use rdg_graph::CompiledGraph;
use rdg_layout::{DesignTokens, LayoutResult, NodeLayout};

use crate::routing::{EdgeRoutingPlan, Side, resolve_edge_layout};

type Pt = (f64, f64);
/// Candidate ports on one node face: fraction along it, port point, grid point.
type FacePins = HashMap<(NodeIndex, Side), Vec<(f64, Pt, Pt)>>;

// Cost weights, in px-equivalents: a bend "costs" as much as 40px of extra length, a
// crossing as much as 60px — so a route takes a modest detour to save a crossing but not
// a lap of the canvas.
// A crossing stays dearer than a bend (Purchase 1997: crossings hurt reading most,
// bends next), and both dearer than before so a route takes a modest detour, not a
// lap of the canvas, to save one.
const W_BEND: f64 = 75.0;
const W_CROSS: f64 = 100.0;

/// The weights one search uses; the constants above are the shipped values, each
/// overridable for a tuning run (see [`switches::tune`]).
#[derive(Clone, Copy)]
struct Weights {
    bend: f64,
    cross: f64,
    share: f64,
    /// Per crossing of a border of a group neither end is in.
    foreign: f64,
    crowd: f64,
    along_border: f64,
    /// On top of `along_border`, scaled by how much of the lane is missing: at the
    /// border line itself the full amount, at a lane's distance nothing.
    tight_border: f64,
    along_node: f64,
    off_centre: f64,
    /// Per px a hinted edge's long leg runs off the lane the layout left for it.
    off_lane: f64,
    excursion: f64,
}

impl Weights {
    fn load() -> Self {
        Weights {
            bend: switches::tune("W_BEND", W_BEND),
            cross: switches::tune("W_CROSS", W_CROSS),
            share: switches::tune("W_SHARE", W_SHARE),
            foreign: switches::tune("W_FOREIGN", W_FOREIGN_BORDER),
            crowd: switches::tune("W_CROWD", W_CROWD),
            along_border: switches::tune("W_ALONG_BORDER", W_ALONG_BORDER),
            tight_border: switches::tune("W_TIGHT_BORDER", W_TIGHT_BORDER),
            along_node: switches::tune("W_ALONG_NODE", W_ALONG_NODE),
            off_centre: switches::tune("W_OFF_CENTRE", W_OFF_CENTRE),
            off_lane: switches::tune("W_OFF_LANE", W_OFF_LANE),
            excursion: switches::tune("W_EXCURSION", W_EXCURSION),
        }
    }
}
/// Per px of running in the same lane as another edge. Small: the lanes are fanned
/// out afterwards (`nudge`), so sharing is a drawing problem the search need not
/// detour a canvas-width to avoid — at 1.5 px/px a 300 px shared run once cost more
/// than five bends, and routes zigzagged round the diagram to dodge each other.
const W_SHARE: f64 = 0.8;
/// Per px of running within a lane's width of a parallel route (a corridor filling up).
const W_CROWD: f64 = 0.15;
/// How close to a bend a crossing reads as part of it, in base units (`Router::near_bend`).
const NEAR_BEND: f64 = 2.5;
/// Parallel lines closer than this are drawn as one smeared line.
const SAME_LANE: f64 = 4.0;
/// Per px of running along a group's dashed border.
const W_ALONG_BORDER: f64 = 2.0;
/// Per px on top, when the route runs right on the border line (fading to nothing a
/// lane away): the arrow and the dashed border become one line (docs section 34).
const W_TIGHT_BORDER: f64 = 1.0;
/// Per px of running across the flow inside a group the source is not in (see
/// `Router::step_cost`): breaks the tie between turning before a border and after it.
const W_INSIDE_FOREIGN: f64 = 0.1;
/// Per px of running along a node's face (just outside its clearance): the line reads
/// as part of the box. A channel midline is the place for it.
const W_ALONG_NODE: f64 = 0.5;
/// A crossing within `Router::near_bend` of a bend or port of either route — where a
/// reader can't tell which line turns and which carries on.
const W_CROSS_NEAR_BEND: f64 = 180.0;
/// Each time a route crosses a border of a group one of its ends is in (it has to, at
/// least once).
const W_BORDER_CROSS: f64 = 12.0;
/// Per crossing of the border of a group both ends are in, on top of the own-border
/// price: a route that leaves its own box must come back, a loop round the outside
/// where an inside lane would do (docs section 30).
const W_EXCURSION: f64 = 300.0;
/// Extra for crossing the source's own container border in the direction away from
/// the target (see `step_cost`).
const W_BACK_EXIT: f64 = 320.0;
/// Each time a route crosses a border of a group neither of its ends is in — cutting
/// through a container it has no business in reads as if the edge touched that group,
/// so it is worth a long detour (several bends) to go round.
const W_FOREIGN_BORDER: f64 = 400.0;
/// Two edges using the same port, or ports closer than the minimum pitch.
const W_PORT_TAKEN: f64 = 400.0;
/// Per px a port sits off its face's centre: an arrow meets a face at its middle unless
/// another arrow is already there (or a bend is saved).
const W_OFF_CENTRE: f64 = 1.05;
/// Leaving / entering a node across the diagram's main flow (e.g. a side face in a
/// top-to-bottom diagram) — small, so geometry still decides. Entering costs a little
/// more than leaving: between two one-bend routes, the one whose arrowhead arrives
/// with the flow (leave the side, drop onto the top) reads better than the reverse.
/// A pin on a hook face (see `review::is_hook`): a bend's worth, so a side exit that
/// must come back to the column loses to a straight drop with a jog.
const W_HOOK: f64 = 75.0;
const W_SIDE_EXIT: f64 = 5.0;
const W_SIDE_ENTRY: f64 = 8.0;
/// Leaving a node *against* the flow (out of the top in a top-to-bottom diagram) or
/// entering against it (into the bottom): about a bend, so a crowded downstream face
/// spreads its ports before an arrow sets off upward and loops round.
const W_AGAINST_FLOW: f64 = 45.0;
/// Attaching to an icon node's bottom face, under its label.
const W_UNDER_LABEL: f64 = 700.0;
/// Per px an edge with a lane hint (`LayoutResult::lane_hints`) runs along the flow
/// more than a lane off the hinted line: the gutter a folded strip reserved for it.
const W_OFF_LANE: f64 = 0.6;
/// Rip-up-and-reroute rounds after the initial pass.
const REROUTE_ROUNDS: usize = 2;
/// Refuse (and let the caller fall back) past this many grid points.
const MAX_GRID_POINTS: usize = 1_500_000;

#[derive(Debug, Clone, Copy)]
struct Rect {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Rect {
    fn of(nl: &NodeLayout) -> Self {
        Rect { x0: nl.x, y0: nl.y, x1: nl.x + nl.width, y1: nl.y + nl.height }
    }
    fn inflate(self, d: f64) -> Self {
        Rect { x0: self.x0 - d, y0: self.y0 - d, x1: self.x1 + d, y1: self.y1 + d }
    }
    fn strictly_contains(&self, p: Pt) -> bool {
        p.0 > self.x0 + 1e-6 && p.0 < self.x1 - 1e-6 && p.1 > self.y0 + 1e-6 && p.1 < self.y1 - 1e-6
    }
}

/// Direction of travel. `Right`/`Left` are horizontal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dir {
    Right = 0,
    Down = 1,
    Left = 2,
    Up = 3,
}

impl Dir {
    const ALL: [Dir; 4] = [Dir::Right, Dir::Down, Dir::Left, Dir::Up];
    fn horizontal(self) -> bool {
        matches!(self, Dir::Right | Dir::Left)
    }
    fn opposite(self) -> Dir {
        Dir::ALL[(self as usize + 2) % 4]
    }
    fn step(self) -> (isize, isize) {
        match self {
            Dir::Right => (1, 0),
            Dir::Down => (0, 1),
            Dir::Left => (-1, 0),
            Dir::Up => (0, -1),
        }
    }
    /// Direction pointing out of `side`.
    fn out_of(side: Side) -> Dir {
        match side {
            Side::Top => Dir::Up,
            Side::Bottom => Dir::Down,
            Side::Left => Dir::Left,
            Side::Right => Dir::Right,
        }
    }
}

/// One candidate attachment: which face, where along it (fraction), and the grid point
/// just outside the node's clearance where the route proper starts/ends.
/// One grid move's cost, by term (see `Router::step_cost`).
#[derive(Debug, Default, Clone, Copy)]
struct StepCost {
    len: f64,
    bend: f64,
    share: f64,
    crowd: f64,
    cross: f64,
    border: f64,
    along_border: f64,
    along_node: f64,
}

impl StepCost {
    fn total(&self) -> f64 {
        self.len + self.bend + self.share + self.crowd + self.cross + self.border + self.along_border + self.along_node
    }

    fn add(&mut self, o: &StepCost) {
        self.len += o.len;
        self.bend += o.bend;
        self.share += o.share;
        self.crowd += o.crowd;
        self.cross += o.cross;
        self.border += o.border;
        self.along_border += o.along_border;
        self.along_node += o.along_node;
    }
}

#[derive(Debug, Clone, Copy)]
struct Pin {
    node: NodeIndex,
    side: Side,
    port: Pt,
    grid: (usize, usize),
    /// Fixed cost of using this pin (stub length, off-centre, off-flow face).
    cost: f64,
    /// Room the end keeps from a neighbouring end that also carries text
    /// (`rdg_layout::end_text_room`, docs section 117); 0 for an end with none.
    room: f64,
}

/// What the drawing puts at one grid point and on the moves from it, together because
/// pricing a move reads most of it.
#[derive(Clone, Copy)]
struct Cell {
    /// Which groups' vertical / horizontal borders pass through the point (bit per group
    /// index; groups past 63 share the last bit).
    vborder_groups: u64,
    hborder_groups: u64,
    /// Distance from the point to the nearest group vertical / horizontal border line
    /// it lies alongside, when within `border_lane` (infinite otherwise) — running
    /// parallel there reads as tracing the container, the more so the closer.
    vborder_gap: f64,
    hborder_gap: f64,
    /// Groups whose box strictly contains the point (bit per group index).
    inside_groups: u64,
    /// Groups whose box strictly contains the point *and* whose interior may not be
    /// travelled vertically / horizontally along this point's grid line: a route with
    /// no end in such a group is barred from it there (see `public corridors` in
    /// [`route_orthogonal`]).
    foreign_v: u64,
    foreign_h: u64,
    /// Point is strictly inside an obstacle.
    blocked: bool,
    /// Move from (i, j) to (i + 1, j) passes through an obstacle.
    hblock: bool,
    /// Move from (i, j) to (i, j + 1) passes through an obstacle.
    vblock: bool,
    /// Point lies alongside a node's vertical / horizontal face, within the clearance
    /// band plus a lane — running parallel there hugs the box.
    near_vnode: bool,
    near_hnode: bool,
    /// Point lies on a lane the layout reserved through a group (`LayoutResult::
    /// corridors`), running vertically / horizontally: crossing a foreign border along
    /// it is the lane's purpose, not a trespass.
    reserved_v: bool,
    reserved_h: bool,
}

impl Cell {
    /// A point with nothing at it.
    const OPEN: Cell = Cell {
        vborder_groups: 0,
        hborder_groups: 0,
        vborder_gap: f64::INFINITY,
        hborder_gap: f64::INFINITY,
        inside_groups: 0,
        foreign_v: 0,
        foreign_h: 0,
        blocked: false,
        hblock: false,
        vblock: false,
        near_vnode: false,
        near_hnode: false,
        reserved_v: false,
        reserved_h: false,
    };
}

struct Grid {
    xs: Vec<f64>,
    ys: Vec<f64>,
    /// Per grid point ([`Grid::id`]).
    cells: Vec<Cell>,
    border_lane: f64,
    /// Per vertical / horizontal line, the lines within a lane's width of it, itself
    /// included, and those within [`Router::near_bend`].
    x_lane: Vec<Range<usize>>,
    y_lane: Vec<Range<usize>>,
    x_bend: Vec<Range<usize>>,
    y_bend: Vec<Range<usize>>,
}

/// For each of the sorted lines `v`, the lines closer to it than `reach`.
fn lines_within(v: &[f64], reach: f64) -> Vec<Range<usize>> {
    (0..v.len())
        .map(|k| {
            let near = |&o: &usize| (v[o] - v[k]).abs() < reach;
            k - (0..k).rev().take_while(near).count()..k + 1 + (k + 1..v.len()).take_while(near).count()
        })
        .collect()
}

impl Grid {
    fn id(&self, i: usize, j: usize) -> usize {
        j * self.xs.len() + i
    }
    fn pt(&self, i: usize, j: usize) -> Pt {
        (self.xs[i], self.ys[j])
    }
    fn index_of(v: &[f64], x: f64) -> Option<usize> {
        let k = v.partition_point(|&a| a < x - 0.25);
        (k < v.len() && (v[k] - x).abs() <= 0.25).then_some(k)
    }
}

/// Usage left behind by routed edges, consulted by later searches.
struct Occupancy {
    /// Per grid point ([`Grid::id`]).
    uses: Vec<Uses>,
    /// Ports in use, per node face: their position along the face and their end's room.
    ports: HashMap<(NodeIndex, Side), Vec<(f64, f64)>>,
}

/// The routes at one grid point and on the moves from it; [`Router::step_cost`] reads
/// several of these per move.
#[derive(Clone, Copy, Default)]
struct Uses {
    /// Routes passing straight through horizontally / vertically (a bend counts as both).
    h_pass: u32,
    v_pass: u32,
    /// Routes using the move right / down.
    h_move: u32,
    v_move: u32,
    /// How many uses `h_move` / `v_move` count on the other lines within a lane of that
    /// move, so a move with none beside it (most) is not looked round for.
    h_near: u32,
    v_near: u32,
    /// Routes bending here, or starting/ending here (pins).
    bends: u32,
    /// How many `bends` count within [`Router::near_bend`] along either line through the
    /// point, itself included.
    bends_near: u32,
}

impl Occupancy {
    fn new(grid: &Grid) -> Self {
        Occupancy { uses: vec![Uses::default(); grid.xs.len() * grid.ys.len()], ports: HashMap::new() }
    }

    /// Ports on `pin`'s face closer than `pitch` to it (the same port counts too), or
    /// than the room two ends with text keep ([`rdg_layout::end_pitch`]).
    fn ports_near(&self, pin: &Pin, pitch: f64) -> usize {
        let at = along(pin);
        self.ports.get(&(pin.node, pin.side)).map_or(0, |v| v.iter().filter(|&&(p, room)| (p - at).abs() < rdg_layout::end_pitch(pitch, pin.room, room, v.len() + 1)).count())
    }
}

/// A pin's position along its face (x for top/bottom, y for left/right).
fn along(pin: &Pin) -> f64 {
    match pin.side {
        Side::Top | Side::Bottom => pin.port.0,
        Side::Left | Side::Right => pin.port.1,
    }
}

/// A routed edge as grid indices, pin to pin (inclusive), plus the pins used.
#[derive(Debug, Clone)]
struct Route {
    cells: Vec<(usize, usize)>,
    src: Pin,
    dst: Pin,
}

fn apply(occ: &mut Occupancy, grid: &Grid, r: &Route, delta: i32) {
    let bump = |n: &mut u32| *n = (*n as i32 + delta).max(0) as u32;
    let uses = &mut occ.uses;
    for (k, &(i, j)) in r.cells.iter().enumerate() {
        let id = grid.id(i, j);
        let prev = k.checked_sub(1).map(|p| r.cells[p]);
        let next = r.cells.get(k + 1).copied();
        let horiz_in = prev.is_some_and(|p| p.1 == j);
        let horiz_out = next.is_some_and(|n| n.1 == j);
        let vert_in = prev.is_some_and(|p| p.0 == i);
        let vert_out = next.is_some_and(|n| n.0 == i);
        if horiz_in || horiz_out {
            bump(&mut uses[id].h_pass);
        }
        let turns = (horiz_in && vert_out) || (vert_in && horiz_out);
        if turns || k == 0 || k + 1 == r.cells.len() {
            bump(&mut uses[id].bends);
            for ii in grid.x_bend[i].clone() {
                bump(&mut uses[grid.id(ii, j)].bends_near);
            }
            for jj in grid.y_bend[j].clone().filter(|&jj| jj != j) {
                bump(&mut uses[grid.id(i, jj)].bends_near);
            }
        }
        if vert_in || vert_out {
            bump(&mut uses[id].v_pass);
        }
        if let Some(n) = next {
            if n.1 == j {
                let a = i.min(n.0);
                bump(&mut uses[grid.id(a, j)].h_move);
                for jj in grid.y_lane[j].clone().filter(|&jj| jj != j) {
                    bump(&mut uses[grid.id(a, jj)].h_near);
                }
            } else {
                let b = j.min(n.1);
                bump(&mut uses[grid.id(i, b)].v_move);
                for ii in grid.x_lane[i].clone().filter(|&ii| ii != i) {
                    bump(&mut uses[grid.id(ii, b)].v_near);
                }
            }
        }
    }
    for pin in [&r.src, &r.dst] {
        let v = occ.ports.entry((pin.node, pin.side)).or_default();
        if delta > 0 {
            v.push((along(pin), pin.room));
        } else if let Some(k) = v.iter().position(|&(p, _)| (p - along(pin)).abs() < 1e-9) {
            v.remove(k);
        }
    }
}

#[derive(Copy, Clone, PartialEq)]
struct Open {
    f: f64,
    g: f64,
    state: usize,
}
impl Eq for Open {}
impl Ord for Open {
    fn cmp(&self, o: &Self) -> Ordering {
        // Min-heap on f, then g (prefer deeper), then state for determinism.
        o.f.total_cmp(&self.f).then(self.g.total_cmp(&o.g)).then(o.state.cmp(&self.state))
    }
}
impl PartialOrd for Open {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
    // The heap sifts with `<=` alone. Costs are never negative, so their bits order as
    // they do, and one wide compare replaces three unpredictable branches.
    fn le(&self, o: &Self) -> bool {
        let key = |e: &Self| (u128::from(e.f.to_bits()) << 64) | u128::from(!e.g.to_bits());
        let (a, b) = (key(self), key(o));
        (a > b) | ((a == b) & (self.state >= o.state))
    }
}

/// The open states of one search, popped in [`Open`]'s order. Most states a search opens
/// are never reached (it ends at the goal's cost first), so only those of the lowest band
/// of `f` are kept as a heap; the bands above are plain lists until their turn comes.
/// Every state of a later band has a larger `f`, so the order is one heap's exactly (and
/// no two entries are equal: a state is opened again only at a lower `g`).
#[derive(Default)]
struct OpenList {
    band: BinaryHeap<Open>,
    /// Which band is the heap; `later[k]` holds band `k` for every `k` above it.
    at: usize,
    later: Vec<Vec<Open>>,
}

impl OpenList {
    /// Cost per band, and the last one (it takes every larger cost).
    const WIDTH: f64 = 8.0;
    const LAST: usize = 4095;

    fn clear(&mut self) {
        self.band.clear();
        self.later.iter_mut().skip(self.at).for_each(Vec::clear);
        self.at = 0;
    }

    fn push(&mut self, o: Open) {
        let k = ((o.f / Self::WIDTH) as usize).min(Self::LAST);
        if k <= self.at {
            self.band.push(o);
            return;
        }
        if k >= self.later.len() {
            self.later.resize_with(k + 1, Vec::new);
        }
        self.later[k].push(o);
    }

    /// The next state; a band drops the entries that are no longer `live` when its turn
    /// comes.
    fn pop(&mut self, live: impl Fn(&Open) -> bool) -> Option<Open> {
        while self.band.is_empty() {
            if self.at + 1 >= self.later.len() {
                return None;
            }
            self.at += 1;
            self.band.extend(self.later[self.at].drain(..).filter(&live));
        }
        self.band.pop()
    }
}

/// The best way found so far into one search state (grid point and heading).
#[derive(Clone, Copy)]
struct Visit {
    best: f64,
    parent: u32,
    origin: u16,
}

/// The states of `Router::search`, kept from one search to the next: a search visits a
/// fraction of the grid, so the next one resets only the states the last one reached.
struct Visits {
    states: Vec<Visit>,
    reached: Vec<u32>,
    open: OpenList,
}

impl Visits {
    const UNSEEN: Visit = Visit { best: f64::INFINITY, parent: u32::MAX, origin: u16::MAX };

    fn new(grid: &Grid) -> Self {
        Visits { states: vec![Self::UNSEEN; grid.xs.len() * grid.ys.len() * 4], reached: Vec::new(), open: OpenList::default() }
    }

    fn reset(&mut self) {
        for s in self.reached.drain(..) {
            self.states[s as usize] = Self::UNSEEN;
        }
        self.open.clear();
    }

    fn set(&mut self, s: usize, v: Visit) {
        if self.states[s].best == f64::INFINITY {
            self.reached.push(s as u32);
        }
        self.states[s] = v;
    }
}

/// What one route must respect besides the grid: the other routes' occupancy, the
/// groups its ends are in (`src_groups` the source's alone), its own two end boxes (a
/// route leaving a face naturally runs beside its own node for a moment, which is not
/// hugging it), the flow-axis direction leading away from its target, and a lane the
/// layout reserved for it.
#[derive(Clone, Copy)]
struct Constraints<'a> {
    occ: &'a Occupancy,
    own_groups: u64,
    src_groups: u64,
    /// Groups both ends are in: a route that crosses one of their borders must cross
    /// back, an excursion out of its own box.
    both_groups: u64,
    own: &'a [Rect],
    away: Option<Dir>,
    lane: Option<f64>,
    /// The target's face where arrivals join: a captioned marker's entry face (top, or
    /// left across the flow) takes arrows half a pitch apart, as a decision's entry
    /// vertex does (docs section 112).
    join: Option<Side>,
}

struct Router<'a> {
    grid: Grid,
    tokens: &'a DesignTokens,
    clearance: f64,
    /// How far out of its face a pin's grid point stands (`clearance` plus the grid
    /// offset): two faces closer than twice this have no pins for each other.
    grid_clearance: f64,
    /// Minimum distance between two ports on one face.
    pitch: f64,
    /// How far from a node's face the along-node band reaches (see `Cell::near_vnode`).
    node_zone: f64,
    w: Weights,
}

impl Router<'_> {
    /// Cost per px of running parallel to routes on other grid lines within a lane
    /// width: lines under [`SAME_LANE`] apart read as one line, so they cost like sharing
    /// it outright; further ones cost the lighter crowding rate.
    fn crowding(&self, i: usize, j: usize, ni: usize, nj: usize, horizontal: bool, occ: &Occupancy) -> f64 {
        let g = &self.grid;
        let rate = |d: f64, k: u32| k as f64 * if d < SAME_LANE { self.w.share } else { self.w.crowd };
        let mut c = 0.0;
        if horizontal {
            let a = i.min(ni);
            if occ.uses[g.id(a, j)].h_near > 0 {
                let near = &g.y_lane[j];
                for jj in (near.start..j).rev().chain(j + 1..near.end) {
                    c += rate((g.ys[jj] - g.ys[j]).abs(), occ.uses[g.id(a, jj)].h_move);
                }
            }
        } else {
            let b = j.min(nj);
            if occ.uses[g.id(i, b)].v_near > 0 {
                let near = &g.x_lane[i];
                for ii in (near.start..i).rev().chain(i + 1..near.end) {
                    c += rate((g.xs[ii] - g.xs[i]).abs(), occ.uses[g.id(ii, b)].v_move);
                }
            }
        }
        c
    }

    /// How close to a bend or port a crossing must be to read as part of it.
    fn near_bend(&self) -> f64 {
        self.tokens.px(NEAR_BEND)
    }

    /// Cost of one grid move from `from` heading `d` to `to` heading `nd`, split
    /// into the terms the search weighs: the length itself, a bend, sharing or crowding
    /// other routes' lanes, crossing them (worse at a bend), crossing group borders
    /// (far worse for a group neither end is in), and running along a border or a
    /// node's face. `beside_own` says whether a point sits beside one of the route's
    /// own end nodes, where running along the face is just leaving it.
    fn step_cost(&self, from: (usize, usize), to: (usize, usize), d: Dir, nd: Dir, c: &Constraints) -> StepCost {
        let ((i, j), (ni, nj)) = (from, to);
        let Constraints { occ, own_groups, src_groups, both_groups, own, away, lane, .. } = *c;
        let g = &self.grid;
        let beside_own = |i: usize, j: usize| {
            let (x, y) = g.pt(i, j);
            own.iter().any(|r| x >= r.x0 - self.node_zone && x <= r.x1 + self.node_zone && y >= r.y0 - self.node_zone && y <= r.y1 + self.node_zone)
        };
        let nid = g.id(ni, nj);
        let here = g.id(i, j);
        let len = (g.xs[ni] - g.xs[i]).abs() + (g.ys[nj] - g.ys[j]).abs();
        let mut c = StepCost { len, ..StepCost::default() };
        if nd != d {
            c.bend = self.w.bend;
        }
        let shared = if nd.horizontal() { occ.uses[g.id(i.min(ni), j)].h_move } else { occ.uses[g.id(i, j.min(nj))].v_move };
        c.share = self.w.share * len * shared as f64;
        // Crowding: parallel routes on nearby grid lines within one lane width.
        c.crowd = len * self.crowding(i, j, ni, nj, nd.horizontal(), occ);
        // Crossing: another route passes perpendicular through the point we reach.
        let perp = if nd.horizontal() { occ.uses[nid].v_pass } else { occ.uses[nid].h_pass };
        if perp > 0 {
            c.cross = self.w.cross * perp as f64;
            // …worse when it lands right at a bend or port (theirs), or just after our own bend.
            if occ.uses[nid].bends_near > 0 || (nd != d && len < self.near_bend()) {
                c.cross += W_CROSS_NEAR_BEND;
            }
        }
        // Turning on top of another route that passes straight through here.
        if nd != d && occ.uses[here].h_pass + occ.uses[here].v_pass > 0 {
            c.cross += W_CROSS_NEAR_BEND;
        }
        let (at, next) = (&g.cells[here], &g.cells[nid]);
        let (border_groups, border_gap, near_node) = if nd.horizontal() {
            (next.vborder_groups, next.hborder_gap.max(at.hborder_gap), next.near_hnode && at.near_hnode)
        } else {
            (next.hborder_groups, next.vborder_gap.max(at.vborder_gap), next.near_vnode && at.near_vnode)
        };
        if border_groups != 0 {
            // Crossing a foreign border along a lane the layout reserved for exactly
            // that costs what an own border does.
            let reserved = if nd.horizontal() { next.reserved_h && at.reserved_h } else { next.reserved_v && at.reserved_v };
            c.border = if border_groups & !own_groups != 0 && !reserved { self.w.foreign } else { W_BORDER_CROSS };
            // Leaving a container the source is in by the side facing away from the
            // target — out through the top when the target is below — is a detour a
            // reader never expects: the arrow should leave toward where it goes.
            if border_groups & src_groups != 0 && away == Some(nd) {
                c.border += W_BACK_EXIT;
            }
            // Out of a box both ends are in: the route must come back through the
            // same border, a loop round the outside where an inside lane would do.
            if border_groups & both_groups != 0 {
                c.border += self.w.excursion;
            }
        }
        if border_gap < g.border_lane {
            c.along_border = (self.w.along_border + self.w.tight_border * (1.0 - border_gap / g.border_lane)) * len;
        }
        // Running across the flow inside a group the source is not in: an arrow into a
        // group should do its sideways travel before the border and drop in straight,
        // not wander inside the box — a tie-breaker, not a detour maker.
        if nd.horizontal() && next.inside_groups & !src_groups != 0 {
            c.along_border += W_INSIDE_FOREIGN * len;
        }
        if near_node && !(beside_own(i, j) && beside_own(ni, nj)) {
            c.along_node = self.w.along_node * len;
        }
        // A hinted edge runs its long leg where the layout left room for it.
        if let Some(x) = lane {
            if !nd.horizontal() && (g.xs[i] - x).abs() > self.tokens.channel_pitch().max(10.0) {
                c.along_node += self.w.off_lane * len;
            }
        }
        c
    }

    /// The cost terms of a whole route, for `RDG_DEBUG_ORTHO=costs`: the pins' own
    /// costs plus every move's breakdown, summed.
    fn explain(&self, r: &Route, c: &Constraints) -> (StepCost, usize) {
        let mut total = StepCost::default();
        let mut d = Dir::out_of(r.src.side);
        let mut bends = 0;
        for w in r.cells.windows(2) {
            let ((i, j), (ni, nj)) = (w[0], w[1]);
            let nd = if ni != i { if ni > i { Dir::Right } else { Dir::Left } } else if nj > j { Dir::Down } else { Dir::Up };
            let step = self.step_cost((i, j), (ni, nj), d, nd, c);
            if nd != d {
                bends += 1;
            }
            total.add(&step);
            d = nd;
        }
        (total, bends)
    }

    /// A* from any `srcs` pin to any `dsts` pin. `None` when unreachable. `strict`:
    /// containers neither end is in are obstacles except along their public corridors
    /// (`Cell::foreign_v` / `foreign_h`).
    fn search(&self, srcs: &[Pin], dsts: &[Pin], c: &Constraints, strict: bool, visits: &mut Visits) -> Option<Route> {
        let Constraints { occ, own_groups, .. } = *c;
        let g = &self.grid;
        // Without a goal the heuristic is infinite everywhere, and the heap's depth
        // tie-break then pops the worst path first and re-improves every state for hours.
        if srcs.is_empty() || dsts.is_empty() {
            return None;
        }
        let (nx, ny) = (g.xs.len(), g.ys.len());
        visits.reset();
        let goals: Vec<Pt> = dsts.iter().map(|p| g.pt(p.grid.0, p.grid.1)).collect();
        let h = |i: usize, j: usize| {
            let (x, y) = g.pt(i, j);
            goals.iter().map(|&(gx, gy)| (x - gx).abs() + (y - gy).abs()).fold(f64::INFINITY, f64::min)
        };
        let state = |i: usize, j: usize, d: Dir| (g.id(i, j)) * 4 + d as usize;

        if switches::debug_is(Topic::Ortho, "pins") {
            eprintln!("search node {} -> {}", srcs.first().map_or(0, |p| p.node.index()), dsts.first().map_or(0, |p| p.node.index()));
            for p in srcs {
                eprintln!("  src pin {:?} port=({:.0},{:.0}) cost={:.1} taken={}", p.side, p.port.0, p.port.1, p.cost, occ.ports_near(p, self.pitch));
            }
            for p in dsts {
                eprintln!("  dst pin {:?} port=({:.0},{:.0}) cost={:.1} taken={}", p.side, p.port.0, p.port.1, p.cost, occ.ports_near(p, self.pitch));
            }
        }
        for (k, p) in srcs.iter().enumerate() {
            let d = Dir::out_of(p.side);
            let taken = occ.ports_near(p, self.pitch) as f64 * W_PORT_TAKEN;
            let s = state(p.grid.0, p.grid.1, d);
            let cost = p.cost + taken;
            if cost < visits.states[s].best {
                visits.set(s, Visit { best: cost, parent: u32::MAX, origin: k as u16 });
                visits.open.push(Open { f: cost + h(p.grid.0, p.grid.1), g: cost, state: s });
            }
        }

        let mut done: Option<(f64, usize, usize)> = None; // (total, state, dst pin)
        while let Some(Open { f, g: gc, state: s }) = visits.open.pop(|o| o.g <= visits.states[o.state].best + 1e-9) {
            let Visit { best, origin, .. } = visits.states[s];
            if gc > best + 1e-9 {
                continue;
            }
            if done.is_some_and(|(t, _, _)| f >= t - 1e-9) {
                break;
            }
            let cell = s / 4;
            let d = Dir::ALL[s % 4];
            let (i, j) = (cell % nx, cell / nx);
            let here = cell;

            // At a target's pin the distance left is 0, so `f` is `g`; anywhere else the
            // pins need no look.
            for (k, p) in dsts.iter().enumerate().filter(|(_, p)| f == gc && p.grid == (i, j)) {
                let inward = Dir::out_of(p.side).opposite();
                if d == inward.opposite() {
                    continue;
                }
                let pitch = if c.join == Some(p.side) { self.pitch / 2.0 } else { self.pitch };
                let taken = occ.ports_near(p, pitch) as f64 * W_PORT_TAKEN;
                let total = gc + p.cost + taken + if d != inward { W_BEND } else { 0.0 };
                if done.is_none_or(|(t, _, _)| total < t - 1e-9) {
                    done = Some((total, s, k));
                }
            }

            for nd in Dir::ALL {
                if nd == d.opposite() {
                    continue;
                }
                let (di, dj) = nd.step();
                let (ni, nj) = (i as isize + di, j as isize + dj);
                if ni < 0 || nj < 0 || ni as usize >= nx || nj as usize >= ny {
                    continue;
                }
                let (ni, nj) = (ni as usize, nj as usize);
                let nid = g.id(ni, nj);
                let (at, next) = (&g.cells[here], &g.cells[nid]);
                if next.blocked {
                    continue;
                }
                let blocked = if nd.horizontal() { g.cells[g.id(i.min(ni), j)].hblock } else { g.cells[g.id(i, j.min(nj))].vblock };
                if blocked {
                    continue;
                }
                if strict {
                    let inside = if nd.horizontal() { at.foreign_h | next.foreign_h } else { at.foreign_v | next.foreign_v };
                    let reserved = if nd.horizontal() { at.reserved_h && next.reserved_h } else { at.reserved_v && next.reserved_v };
                    if inside & !own_groups != 0 && !reserved {
                        continue;
                    }
                }
                let ns = state(ni, nj, nd);
                // The other cost terms only add (no weight is negative), so a move whose
                // length and bend alone do not improve the state needs no full pricing.
                let len = (g.xs[ni] - g.xs[i]).abs() + (g.ys[nj] - g.ys[j]).abs();
                if gc + (len + if nd != d { self.w.bend } else { 0.0 }) >= visits.states[ns].best - 1e-9 {
                    continue;
                }
                let ng = gc + self.step_cost((i, j), (ni, nj), d, nd, c).total();
                if ng < visits.states[ns].best - 1e-9 {
                    visits.set(ns, Visit { best: ng, parent: s as u32, origin });
                    visits.open.push(Open { f: ng + h(ni, nj), g: ng, state: ns });
                }
            }
        }

        let (_, end, k) = done?;
        let mut cells = Vec::new();
        let mut s = end;
        loop {
            let cell = s / 4;
            cells.push((cell % nx, cell / nx));
            let parent = visits.states[s].parent;
            if parent == u32::MAX {
                break;
            }
            s = parent as usize;
        }
        cells.reverse();
        cells.dedup();
        let src = srcs[visits.states[end].origin as usize];
        Some(Route { cells, src, dst: dsts[k] })
    }
}

/// Candidate pins on every face of `nl`, keeping `pitch` between neighbouring ports.
/// `align` holds coordinates worth offering as a port (e.g. the other endpoint's centre,
/// for a straight line) when they fall on the face.
/// Where along a face a port may sit, as fractions of the box's side: near the middle
/// of a curved face (an arrow far off-centre meets an ellipse or diamond at a glancing
/// angle), on a cylinder's straight body (below its top cap, above its bottom curve),
/// and across the *mark* of a captioned node — the logo or tile, not the caption under
/// it — so the midpoint of that range is the mark's centre, never the caption's.
pub(crate) fn port_range(outline: &crate::style::Outline, side: Side, nl: &NodeLayout) -> (f64, f64) {
    let horizontal_face = matches!(side, Side::Top | Side::Bottom);
    match *outline {
        // A decision's arrows meet it at its four corners, the flowchart convention —
        // anywhere else on the bounding box lands on a slanted edge.
        crate::style::Outline::Diamond => (0.5, 0.5),
        crate::style::Outline::Ellipse => (0.3, 0.7),
        crate::style::Outline::Cylinder { cap } if !horizontal_face => {
            (((2.0 * cap + 6.0) / nl.height).max(0.15), (1.0 - (cap + 6.0) / nl.height).min(0.85))
        }
        crate::style::Outline::Captioned { mark, shape } => {
            let r = mark / 2.0;
            // A square mark's face is straight to its corners; a circle's curve only
            // meets an arrow squarely near its middle.
            let spread = if shape == crate::style::MarkShape::Square { 0.8 } else { 0.6 };
            match side {
                Side::Left | Side::Right => (((r - spread * r) / nl.height).max(0.02), ((r + spread * r) / nl.height).min(0.95)),
                Side::Top => {
                    let half = (spread * r / nl.width).min(0.4);
                    (0.5 - half, 0.5 + half)
                }
                Side::Bottom => (0.35, 0.65),
            }
        }
        // A bar spans the nodes it meets (docs section 115): its whole straight face, not
        // the box beyond it that holds its label (docs section 116).
        crate::style::Outline::Bar { thick, label } => {
            let (bar, _) = rdg_layout::bar_parts(nl, thick, label);
            let ((start, len), (b0, blen)) = if horizontal_face { ((nl.x, nl.width), (bar.x, bar.width)) } else { ((nl.y, nl.height), (bar.y, bar.height)) };
            let (off, end) = ((b0 - start) / len, bar.width.min(bar.height) / 2.0 / len);
            (off + end, off + blen / len - end)
        }
        _ => (0.12, 0.88),
    }
}

fn face_fracs(len: f64, pitch: f64, align: &[f64], start: f64, (lo, hi): (f64, f64)) -> Vec<f64> {
    let n = (((hi - lo) * len / pitch).floor() as usize).clamp(0, 6);
    // The face's middle first — of the allowed range, which for a captioned node is the
    // mark's middle, not the box's.
    let mut out = vec![(lo + hi) / 2.0];
    if n >= 2 {
        for k in 0..=n {
            out.push(lo + (hi - lo) * k as f64 / n as f64);
        }
    }
    // A single-point face (a diamond's corner) takes no alignment ports.
    if hi > lo {
        for &a in align {
            let f = (a - start) / len;
            if (lo - 0.03..=hi + 0.03).contains(&f) {
                out.push(f);
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() * len < 1.0);
    out
}

/// Routes every edge it can. Returns plans keyed by edge; edges missing from the result
/// (self-loops, unreachable, oversize grid) should go to a fallback router.
pub fn route_orthogonal(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    tokens: &DesignTokens,
) -> HashMap<EdgeIndex, EdgeRoutingPlan> {
    route_orthogonal_with(compiled, layout, tokens, &HashMap::new(), 0.0)
}

/// Routes every edge not in `fixed` around the `fixed` plans: their lines and ports are
/// in the search's occupancy from the start, so a searched route crosses them only at
/// a price and never takes their port — the structural router's plans stand, the few it
/// could not place are threaded around them.
///
/// `grid_offset` (px) moves the grid's lines: the obstacle outlines and the pins stand
/// that much further from (or nearer to) every node than the stub clearance. The
/// search is a heuristic whose result swings with where its lines fall (a pixel moves
/// a twentieth of the crossings over the fixtures, docs section 17), so the dispatcher
/// routes a pixel either way as well and judges the three. The stubs, the simplify
/// pass and the nudge keep the real clearance whatever the offset.
pub fn route_orthogonal_with(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    tokens: &DesignTokens,
    fixed: &HashMap<EdgeIndex, EdgeRoutingPlan>,
    grid_offset: f64,
) -> HashMap<EdgeIndex, EdgeRoutingPlan> {
    let clearance = tokens.stub_clearance();
    let grid_clearance = clearance + grid_offset;
    let pitch = tokens.min_port_pitch().max(tokens.px(2.0));
    let tb = !layout.positions.is_empty() && is_top_to_bottom(compiled, layout);

    // --- Edges to route --------------------------------------------------------
    let mut todo: Vec<(EdgeIndex, NodeIndex, NodeIndex)> = Vec::new();
    for e in compiled.graph.edge_indices() {
        if let Some((s, d, _, _)) = resolve_edge_layout(compiled, layout, e) {
            if s != d && !fixed.contains_key(&e) {
                todo.push((e, s, d));
            }
        }
    }
    if todo.is_empty() {
        return HashMap::new();
    }
    // The fixed plans' lines, as drawn, in a fixed order.
    let mut fixed_paths: Vec<(EdgeIndex, Vec<Pt>)> = fixed
        .iter()
        .filter_map(|(&e, p)| crate::routing::edge_full_path(compiled, layout, e, p).map(|pts| (e, pts)))
        .collect();
    fixed_paths.sort_by_key(|(e, _)| e.index());

    // --- Obstacles -----------------------------------------------------------------
    let mut node_ids: Vec<NodeIndex> = layout.positions.keys().copied().collect();
    node_ids.sort();
    let mut obstacles: Vec<Rect> = node_ids.iter().map(|n| Rect::of(&layout.positions[n]).inflate(grid_clearance)).collect();
    for tz in crate::routing::compute_group_title_zones(compiled, layout, tokens) {
        obstacles.push(Rect { x0: tz.min_x, y0: tz.min_y, x1: tz.max_x, y1: tz.max_y - tokens.px(0.5) });
    }
    let (group_ids, groups): (Vec<usize>, Vec<Rect>) = rdg_layout::groups::group_rects(compiled, layout, tokens)
        .into_iter()
        .enumerate()
        .filter_map(|(g, r)| r.map(|(x, y, w, h)| (g, Rect { x0: x, y0: y, x1: x + w, y1: y + h })))
        .unzip();
    let group_bit = |g: usize| 1u64 << g.min(63);
    // Every group a node is in, outermost included — the borders its edges may cross freely.
    let mut node_groups: HashMap<NodeIndex, u64> = HashMap::new();
    for (g, members) in compiled.group_nodes.iter().enumerate() {
        let mask = std::iter::successors(Some(g), |&p| compiled.group_tree.parent[p]).fold(0u64, |m, a| m | group_bit(a));
        for &n in members {
            *node_groups.entry(n).or_default() |= mask;
        }
    }

    // --- Candidate pins per node face -------------------------------------------------
    // Alignment hints: for each node, the centres of the nodes it connects to.
    let mut align_x: HashMap<NodeIndex, Vec<f64>> = HashMap::new();
    let mut align_y: HashMap<NodeIndex, Vec<f64>> = HashMap::new();
    for &(_, s, d) in &todo {
        let (a, b) = (&layout.positions[&s], &layout.positions[&d]);
        for (n, o) in [(s, b), (d, a)] {
            align_x.entry(n).or_default().push(o.x + o.width / 2.0);
            align_y.entry(n).or_default().push(o.y + o.height / 2.0);
        }
        // Where the two boxes' spans overlap, the middle of that overlap is a port both
        // faces can use — a dead-straight arrow instead of a jog between two nearly
        // aligned ports.
        let (ox0, ox1) = (a.x.max(b.x), (a.x + a.width).min(b.x + b.width));
        if ox1 > ox0 {
            for n in [s, d] {
                align_x.entry(n).or_default().push((ox0 + ox1) / 2.0);
            }
        }
        let (oy0, oy1) = (a.y.max(b.y), (a.y + a.height).min(b.y + b.height));
        if oy1 > oy0 {
            for n in [s, d] {
                align_y.entry(n).or_default().push((oy0 + oy1) / 2.0);
            }
        }
    }
    // A relationship's end on a table's side meets the row it names (docs section 107).
    for &(e, s, d) in &todo {
        for n in [s, d] {
            align_y.entry(n).or_default().extend(crate::lineup::bound_places(compiled, e, n, Side::Left, &layout.positions[&n], tokens).unwrap_or_default());
        }
    }
    let mut face_pts: FacePins = HashMap::new();
    let mut xs: Vec<f64> = Vec::new();
    let mut ys: Vec<f64> = Vec::new();
    for &n in &node_ids {
        let nl = &layout.positions[&n];
        let r = Rect::of(nl);
        let ax = align_x.get(&n).map_or(&[][..], |v| v.as_slice());
        let ay = align_y.get(&n).map_or(&[][..], |v| v.as_slice());
        for side in [Side::Top, Side::Bottom, Side::Left, Side::Right] {
            let horizontal_face = matches!(side, Side::Top | Side::Bottom);
            // Where along this face a port may sit: near the middle of a curved face (an
            // arrow far off-centre meets an ellipse or diamond at a glancing angle), and on
            // a cylinder's straight body — below its top cap, above its bottom curve.
            let outline = crate::style::outline_of(&compiled.graph[n], tokens);
            let range = port_range(&outline, side, nl);
            // A small mark (a tile, a logo) still takes three ports across a face.
            let face_pitch = match outline {
                crate::style::Outline::Captioned { mark, .. } => pitch.min(crate::style::mark_pitch(mark)),
                _ => pitch,
            };
            let fracs = if horizontal_face {
                face_fracs(nl.width, face_pitch, ax, nl.x, range)
            } else {
                face_fracs(nl.height, face_pitch, ay, nl.y, range)
            };
            let mut v = Vec::new();
            for f in fracs {
                let (port, gp) = match side {
                    Side::Top => ((r.x0 + nl.width * f, r.y0), (r.x0 + nl.width * f, r.y0 - grid_clearance)),
                    Side::Bottom => ((r.x0 + nl.width * f, r.y1), (r.x0 + nl.width * f, r.y1 + grid_clearance)),
                    Side::Left => ((r.x0, r.y0 + nl.height * f), (r.x0 - grid_clearance, r.y0 + nl.height * f)),
                    Side::Right => ((r.x1, r.y0 + nl.height * f), (r.x1 + grid_clearance, r.y0 + nl.height * f)),
                };
                // A pin inside some other obstacle (a neighbour too close) is unusable.
                if let Some(o) = obstacles.iter().find(|o| o.strictly_contains(gp)) {
                    if switches::debug_is(Topic::Ortho, "pins") {
                        eprintln!("drop pin {} {side:?} f={f:.2} gp=({:.0},{:.0}) inside ({:.0},{:.0})-({:.0},{:.0})", compiled.graph[n].id, gp.0, gp.1, o.x0, o.y0, o.x1, o.y1);
                    }
                    continue;
                }
                v.push((f, port, gp));
            }
            face_pts.insert((n, side), v);
        }
    }
    // Ports a pixel or two apart on different nodes would give two stubs on grid lines
    // that close — drawn, one thick smeared line the search can't see as shared. Merge
    // along-face coordinates within `SNAP` into one line (moving a port ≤ SNAP/2 px is
    // invisible), so the router charges for — and avoids — actually sharing it.
    const SNAP: f64 = 3.0;
    let snap_table = |vals: Vec<f64>| -> Vec<(f64, f64)> {
        let mut v = vals;
        v.sort_by(f64::total_cmp);
        let mut out: Vec<(f64, f64)> = Vec::new();
        let mut k = 0;
        while k < v.len() {
            let mut e = k;
            while e + 1 < v.len() && v[e + 1] - v[k] <= SNAP {
                e += 1;
            }
            let rep = v[k..=e].iter().sum::<f64>() / (e - k + 1) as f64;
            for &x in &v[k..=e] {
                out.push((x, rep));
            }
            k = e + 1;
        }
        out
    };
    let lookup = |t: &[(f64, f64)], x: f64| t.iter().find(|(a, _)| (a - x).abs() < 1e-9).map_or(x, |&(_, r)| r);
    let along_x = snap_table(face_pts.iter().filter(|((_, s), _)| matches!(s, Side::Top | Side::Bottom)).flat_map(|(_, v)| v.iter().map(|p| p.2.0)).collect());
    let along_y = snap_table(face_pts.iter().filter(|((_, s), _)| matches!(s, Side::Left | Side::Right)).flat_map(|(_, v)| v.iter().map(|p| p.2.1)).collect());
    for ((n, side), v) in face_pts.iter_mut() {
        let nl = &layout.positions[n];
        for (f, port, gp) in v.iter_mut() {
            if matches!(side, Side::Top | Side::Bottom) {
                gp.0 = lookup(&along_x, gp.0);
                port.0 = gp.0;
                *f = (gp.0 - nl.x) / nl.width;
            } else {
                gp.1 = lookup(&along_y, gp.1);
                port.1 = gp.1;
                *f = (gp.1 - nl.y) / nl.height;
            }
            xs.push(gp.0);
            ys.push(gp.1);
        }
    }

    // --- Grid coordinates -------------------------------------------------------------
    for o in &obstacles {
        xs.extend([o.x0, o.x1]);
        ys.extend([o.y0, o.y1]);
    }
    for gr in &groups {
        xs.extend([gr.x0, gr.x1]);
        ys.extend([gr.y0, gr.y1]);
    }
    // Lanes the layout reserved through groups are grid lines in their own right.
    let reserved: Vec<(Pt, Pt)> = layout.corridors.iter().map(|&(x0, y0, x1, y1)| ((x0, y0), (x1, y1))).collect();
    for (a, b) in &reserved {
        if (a.0 - b.0).abs() < 0.5 {
            xs.push(a.0);
        } else {
            ys.push(a.1);
        }
    }
    // The gutter of a folded strip is a grid line, so the continuation can run on it.
    xs.extend(layout.lane_hints.values().copied());
    // So are the lines of the plans that stand: the search must see exactly where they run.
    for (_, pts) in &fixed_paths {
        for p in pts {
            xs.push(p.0);
            ys.push(p.1);
        }
    }
    let (min_x, max_x) = xs.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    let (min_y, max_y) = ys.iter().fold((f64::MAX, f64::MIN), |(a, b), &y| (a.min(y), b.max(y)));
    // The outermost lines keep a stub clearance and a lane from every face, so a route
    // taking one round the drawing enters its node with a full stub, not a hook.
    let outer = tokens.stub_clearance() + tokens.channel_pitch();
    xs.extend([min_x - outer, max_x + outer]);
    ys.extend([min_y - outer, max_y + outer]);
    // Pin coordinates must survive exactly (they are where arrows attach).
    let pin_xs: Vec<f64> = face_pts.values().flat_map(|v| v.iter().map(|p| p.2.0)).collect();
    let pin_ys: Vec<f64> = face_pts.values().flat_map(|v| v.iter().map(|p| p.2.1)).collect();
    // The outermost lines bound a corridor along the drawing's edge the same way.
    // A corridor beside a group border narrower than this has no middle worth a grid
    // line; a wider one gets one, so a route can keep off both of its sides.
    let corridor_min = tokens.px(2.5);
    let border_xs: Vec<f64> = groups.iter().flat_map(|g| [g.x0, g.x1]).chain([min_x - outer, max_x + outer]).collect();
    let border_ys: Vec<f64> = groups.iter().flat_map(|g| [g.y0, g.y1]).chain([min_y - outer, max_y + outer]).collect();
    let with_midpoints = |mut v: Vec<f64>, pins: &[f64], borders: &[f64]| {
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        // A wide gap gets its middle line; so does the corridor between two borders (a
        // nested box and its parent's side), however narrow, if it has room for a line
        // off both of them at all.
        let on_border = |x: f64| borders.iter().any(|b| (b - x).abs() < 0.5);
        let mids: Vec<f64> = v
            .windows(2)
            .filter(|w| w[1] - w[0] > 2.0 * grid_clearance || (w[1] - w[0] >= corridor_min && on_border(w[0]) && on_border(w[1])))
            .map(|w| (w[0] + w[1]) / 2.0)
            .collect();
        v.extend(mids);
        v.sort_by(f64::total_cmp);
        // Lines a few px apart would let two routes run visibly on top of each other
        // while the search sees separate lanes; collapse each such cluster to one line —
        // a pin's exact coordinate when the cluster has one, else its middle.
        let mut out: Vec<f64> = Vec::with_capacity(v.len());
        let mut k = 0;
        while k < v.len() {
            let mut e = k;
            while e + 1 < v.len() && v[e + 1] - v[k] <= 4.0 {
                e += 1;
            }
            let cluster = &v[k..=e];
            let pinned: Vec<f64> = cluster.iter().copied().filter(|c| pins.iter().any(|p| (p - c).abs() < 0.25)).collect();
            if pinned.is_empty() {
                out.push((cluster[0] + cluster[cluster.len() - 1]) / 2.0);
            } else {
                out.extend(pinned);
            }
            k = e + 1;
        }
        out.dedup_by(|a, b| (*a - *b).abs() < 0.25);
        out
    };
    let xs = with_midpoints(xs, &pin_xs, &border_xs);
    let ys = with_midpoints(ys, &pin_ys, &border_ys);
    if xs.len() * ys.len() > MAX_GRID_POINTS {
        return HashMap::new();
    }

    let (nx, ny) = (xs.len(), ys.len());
    let mut cells = vec![Cell::OPEN; nx * ny];
    let border_lane = tokens.channel_pitch().max(10.0) * switches::tune("BORDER_LANES", 1.25);
    // Public corridors: a container an edge has no end in is an obstacle, except along
    // a grid line that runs clear through it — a lane's width inside its borders and
    // clear of every member box (plus clearance) and every inner container (plus a
    // border lane). Crossing there is still charged as a foreign border crossing, but
    // it is the only way through; anything else goes round.
    let ancestors = |g: usize| std::iter::successors(Some(g), |&p| compiled.group_tree.parent[p]);
    let (v_corridor, h_corridor): (Vec<Vec<bool>>, Vec<Vec<bool>>) = group_ids
        .iter()
        .zip(&groups)
        .map(|(&gi, g)| {
            let bit = group_bit(gi);
            let mut blockers: Vec<Rect> = node_ids
                .iter()
                .filter(|n| node_groups.get(n).copied().unwrap_or(0) & bit != 0)
                .map(|n| Rect::of(&layout.positions[n]).inflate(grid_clearance))
                .collect();
            blockers.extend(group_ids.iter().zip(&groups).filter(|&(&gj, _)| gj != gi && ancestors(gj).any(|a| a == gi)).map(|(_, r)| r.inflate(border_lane)));
            let v = xs.iter().map(|&x| x > g.x0 + border_lane && x < g.x1 - border_lane && !blockers.iter().any(|b| x > b.x0 && x < b.x1)).collect();
            let h = ys.iter().map(|&y| y > g.y0 + border_lane && y < g.y1 - border_lane && !blockers.iter().any(|b| y > b.y0 && y < b.y1)).collect();
            (v, h)
        })
        .unzip();
    // Under a group's title (its own box, at the top-left inside the border) a line
    // runs along the title text as well as the border: that strip is a hug too.
    let title_strips: Vec<Rect> = crate::routing::compute_group_title_zones(compiled, layout, tokens)
        .iter()
        .map(|tz| Rect { x0: tz.min_x, y0: tz.min_y, x1: tz.max_x, y1: tz.max_y + tokens.channel_pitch() * 0.75 })
        .collect();

    let node_zone = grid_clearance + tokens.channel_pitch() * switches::tune("NODE_ZONE", 0.5);
    let node_rects: Vec<Rect> = node_ids.iter().map(|n| Rect::of(&layout.positions[n])).collect();
    // Each row looks only at the boxes it comes near (a pixel more than any test below
    // reaches), not at every box of the drawing.
    let level = |rects: &[Rect], y: f64, reach: f64| -> Vec<Rect> { rects.iter().filter(|r| y >= r.y0 - reach && y <= r.y1 + reach).copied().collect() };
    for j in 0..ny {
        let y = ys[j];
        let row_obstacles = level(&obstacles, y, 1.0);
        let below = if j + 1 < ny { level(&obstacles, (y + ys[j + 1]) / 2.0, 1.0) } else { Vec::new() };
        let row_nodes = level(&node_rects, y, node_zone + 1.0);
        let row_titles = level(&title_strips, y, 1.0);
        let row_groups: Vec<(usize, u64, Rect)> =
            groups.iter().enumerate().filter(|(_, g)| y >= g.y0 - border_lane - 1.0 && y <= g.y1 + border_lane + 1.0).map(|(k, g)| (k, group_bit(group_ids[k]), *g)).collect();
        for i in 0..nx {
            let cell = &mut cells[j * nx + i];
            let p = (xs[i], ys[j]);
            cell.blocked = row_obstacles.iter().any(|o| o.strictly_contains(p));
            if i + 1 < nx {
                let m = ((xs[i] + xs[i + 1]) / 2.0, ys[j]);
                cell.hblock = row_obstacles.iter().any(|o| o.strictly_contains(m));
            }
            if j + 1 < ny {
                let m = (xs[i], (ys[j] + ys[j + 1]) / 2.0);
                cell.vblock = below.iter().any(|o| o.strictly_contains(m));
            }
            for &(k, bit, g) in &row_groups {
                if ((p.0 - g.x0).abs() < 0.5 || (p.0 - g.x1).abs() < 0.5) && p.1 >= g.y0 && p.1 <= g.y1 {
                    cell.vborder_groups |= bit;
                }
                if ((p.1 - g.y0).abs() < 0.5 || (p.1 - g.y1).abs() < 0.5) && p.0 >= g.x0 && p.0 <= g.x1 {
                    cell.hborder_groups |= bit;
                }
                if p.0 > g.x0 + 0.5 && p.0 < g.x1 - 0.5 && p.1 > g.y0 + 0.5 && p.1 < g.y1 - 0.5 {
                    cell.inside_groups |= bit;
                    if !v_corridor[k][i] {
                        cell.foreign_v |= bit;
                    }
                    if !h_corridor[k][j] {
                        cell.foreign_h |= bit;
                    }
                }
            }
            for (a, b) in &reserved {
                if (a.0 - b.0).abs() < 0.5 {
                    if (p.0 - a.0).abs() <= 4.0 && p.1 >= a.1.min(b.1) && p.1 <= a.1.max(b.1) {
                        cell.reserved_v = true;
                    }
                } else if (p.1 - a.1).abs() <= 4.0 && p.0 >= a.0.min(b.0) && p.0 <= a.0.max(b.0) {
                    cell.reserved_h = true;
                }
            }
            cell.near_vnode = row_nodes.iter().any(|r| {
                ((p.0 < r.x0 && p.0 >= r.x0 - node_zone) || (p.0 > r.x1 && p.0 <= r.x1 + node_zone)) && p.1 >= r.y0 && p.1 <= r.y1
            });
            cell.near_hnode = row_nodes.iter().any(|r| {
                ((p.1 < r.y0 && p.1 >= r.y0 - node_zone) || (p.1 > r.y1 && p.1 <= r.y1 + node_zone)) && p.0 >= r.x0 && p.0 <= r.x1
            });
            let gap = |d: f64| if d < border_lane { d } else { f64::INFINITY };
            cell.vborder_gap = row_groups.iter().filter(|(_, _, g)| p.1 >= g.y0 && p.1 <= g.y1).map(|(_, _, g)| gap((p.0 - g.x0).abs().min((p.0 - g.x1).abs()))).fold(f64::INFINITY, f64::min);
            cell.hborder_gap = row_groups.iter().filter(|(_, _, g)| p.0 >= g.x0 && p.0 <= g.x1).map(|(_, _, g)| gap((p.1 - g.y0).abs().min((p.1 - g.y1).abs()))).fold(f64::INFINITY, f64::min);
            // Under a title the line runs through text: as bad as on the border.
            if row_titles.iter().any(|t| p.0 >= t.x0 && p.0 <= t.x1 && p.1 >= t.y0 && p.1 <= t.y1) {
                cell.hborder_gap = 0.0;
            }
        }
    }
    let (near_bend, lane) = (tokens.px(NEAR_BEND), tokens.channel_pitch().max(10.0));
    let (x_lane, y_lane, x_bend, y_bend) = (lines_within(&xs, lane), lines_within(&ys, lane), lines_within(&xs, near_bend), lines_within(&ys, near_bend));
    let grid = Grid { xs, ys, cells, border_lane, x_lane, y_lane, x_bend, y_bend };
    let router = Router { grid, tokens, clearance, grid_clearance, pitch, node_zone, w: Weights::load() };

    // The icon's span on each face (the box of a captioned node is as wide as its
    // caption), for the hook test below.
    let spans = |n: NodeIndex| {
        let nl = &layout.positions[&n];
        let outline = crate::style::outline_of(&compiled.graph[n], tokens);
        let (x0, x1) = port_range(&outline, Side::Top, nl);
        let (y0, y1) = port_range(&outline, Side::Left, nl);
        ((nl.x + nl.width * x0, nl.x + nl.width * x1), (nl.y + nl.height * y0, nl.y + nl.height * y1))
    };
    // `rooms`: the end's text room on a top or bottom face, and on a side.
    let pins_for = |n: NodeIndex, other: NodeIndex, exit: bool, port: Option<Side>, rooms: (f64, f64)| -> Vec<Pin> {
        let nl = &layout.positions[&n];
        let (nx, ny) = spans(n);
        let (ox, oy) = spans(other);
        // From this node's icon centre to the other end's, and how close two centres
        // may be before the boxes count as stacked (or side by side).
        let (dx, dy) = ((ox.0 + ox.1 - nx.0 - nx.1) / 2.0, (oy.0 + oy.1 - ny.0 - ny.1) / 2.0);
        let reach = ((nx.1 - nx.0 + ox.1 - ox.0) / 2.0 + clearance, (ny.1 - ny.0 + oy.1 - oy.0) / 2.0 + clearance);
        // A back edge loops up a side by convention.
        let back = if tb { if exit { dy < -reach.1 } else { dy > reach.1 } } else if exit { dx < -reach.0 } else { dx > reach.0 };
        let mut out = Vec::new();
        for side in [Side::Top, Side::Bottom, Side::Left, Side::Right] {
            // Under a marker's caption only an arrow leaving along the flow (docs section
            // 112), unless the edge names that face.
            if port != Some(side) && !crate::routing::caption_end_ok(compiled, layout, tokens, n, side, exit, other) {
                continue;
            }
            let lateral = if tb { matches!(side, Side::Left | Side::Right) } else { matches!(side, Side::Top | Side::Bottom) };
            // A side face of a stacked pair (or a top/bottom face of a pair side by
            // side): the arrow leaves and must come back to the column, a hook that
            // reads as a detour even at one bend.
            let hook = if crate::review::is_hook(side, (dx, dy), reach) && !(back && lateral) { switches::tune("W_HOOK", W_HOOK) } else { 0.0 };
            let face_len = if matches!(side, Side::Top | Side::Bottom) { nl.width } else { nl.height };
            let off_flow = match (tb, side) {
                (true, Side::Left | Side::Right) | (false, Side::Top | Side::Bottom) => {
                    if exit { W_SIDE_EXIT } else { W_SIDE_ENTRY }
                }
                (true, Side::Top) | (false, Side::Left) if exit => W_AGAINST_FLOW,
                (true, Side::Bottom) | (false, Side::Right) if !exit => W_AGAINST_FLOW,
                _ => 0.0,
            };
            // A captioned node's bottom face is under its caption: a last resort for a logo
            // node; for a flowchart marker (a short caption, and the way the flow runs) worth
            // one bend at most.
            let outline = crate::style::outline_of(&compiled.graph[n], tokens);
            let (lo, hi) = port_range(&outline, side, nl);
            let mid = (lo + hi) / 2.0;
            // The bottom face of a captioned node is under its caption. Leaving there (the
            // arrow starts just below the text, the way an icon-and-label unit is drawn)
            // costs a bend; arriving there means the arrowhead points at the text — a last
            // resort for a logo, two bends for a tile.
            let under_label = match (side, outline, compiled.graph[n].shape.as_deref()) {
                (Side::Bottom, crate::style::Outline::Captioned { .. }, Some("icon")) if !exit => W_UNDER_LABEL,
                (Side::Bottom, crate::style::Outline::Captioned { .. }, Some("tile")) if !exit => 2.0 * W_BEND,
                (Side::Bottom, crate::style::Outline::Captioned { .. }, _) => switches::tune("W_CAPTION_EXIT", W_BEND),
                _ => 0.0,
            };
            for &(frac, port, gp) in face_pts.get(&(n, side)).map_or(&[][..], |v| v.as_slice()) {
                let (Some(i), Some(j)) = (Grid::index_of(&router.grid.xs, gp.0), Grid::index_of(&router.grid.ys, gp.1)) else {
                    continue;
                };
                out.push(Pin {
                    node: n,
                    side,
                    port,
                    grid: (i, j),
                    cost: clearance + router.w.off_centre * (frac - mid).abs() * face_len + off_flow + under_label + hook,
                    room: if matches!(side, Side::Top | Side::Bottom) { rooms.0 } else { rooms.1 },
                });
            }
        }
        out
    };

    // --- Route: initial pass shortest-first, then rip-up-and-reroute -----------------------
    let centre = |n: NodeIndex| {
        let nl = &layout.positions[&n];
        (nl.x + nl.width / 2.0, nl.y + nl.height / 2.0)
    };
    todo.sort_by(|a, b| {
        let da = { let (p, q) = (centre(a.1), centre(a.2)); (p.0 - q.0).abs() + (p.1 - q.1).abs() };
        let db = { let (p, q) = (centre(b.1), centre(b.2)); (p.0 - q.0).abs() + (p.1 - q.1).abs() };
        da.total_cmp(&db).then(a.0.cmp(&b.0))
    });
    let mut occ = Occupancy::new(&router.grid);
    // Seed the occupancy with the plans that stand: every cell their lines pass, their
    // bends, and the ports they hold.
    let nearest = |v: &[f64], x: f64| -> Option<usize> {
        let k = v.partition_point(|&a| a < x);
        [k.checked_sub(1), Some(k)].into_iter().flatten().filter(|&i| i < v.len()).min_by(|&a, &b| (v[a] - x).abs().total_cmp(&(v[b] - x).abs())).filter(|&i| (v[i] - x).abs() <= 4.0)
    };
    for (e, pts) in &fixed_paths {
        let plan = &fixed[e];
        let Some((s, d, _, _)) = resolve_edge_layout(compiled, layout, *e) else { continue };
        let mut cells: Vec<(usize, usize)> = Vec::new();
        let mut ok = true;
        for w in pts.windows(2) {
            let (Some(i0), Some(j0), Some(i1), Some(j1)) = (nearest(&router.grid.xs, w[0].0), nearest(&router.grid.ys, w[0].1), nearest(&router.grid.xs, w[1].0), nearest(&router.grid.ys, w[1].1)) else {
                ok = false;
                break;
            };
            if i0 != i1 && j0 != j1 {
                ok = false;
                break;
            }
            if cells.is_empty() {
                cells.push((i0, j0));
            }
            if i0 == i1 {
                let (a, b) = (j0.min(j1), j0.max(j1));
                let steps: Vec<usize> = if j1 >= j0 { (a..=b).collect() } else { (a..=b).rev().collect() };
                cells.extend(steps.into_iter().skip(1).map(|j| (i0, j)));
            } else {
                let (a, b) = (i0.min(i1), i0.max(i1));
                let steps: Vec<usize> = if i1 >= i0 { (a..=b).collect() } else { (a..=b).rev().collect() };
                cells.extend(steps.into_iter().skip(1).map(|i| (i, j0)));
            }
        }
        if !ok || cells.len() < 2 {
            continue;
        }
        let src = Pin { node: s, side: plan.src_side, port: pts[0], grid: cells[0], cost: 0.0, room: rdg_layout::end_text_room(compiled, *e, s, matches!(plan.src_side, Side::Top | Side::Bottom), tokens) };
        let dst = Pin { node: d, side: plan.dst_side, port: pts[pts.len() - 1], grid: cells[cells.len() - 1], cost: 0.0, room: rdg_layout::end_text_room(compiled, *e, d, matches!(plan.dst_side, Side::Top | Side::Bottom), tokens) };
        apply(&mut occ, &router.grid, &Route { cells, src, dst }, 1);
    }
    let mut routes: HashMap<EdgeIndex, Route> = HashMap::new();
    let mut visits = Visits::new(&router.grid);
    for round in 0..=REROUTE_ROUNDS {
        for &(e, s, d) in &todo {
            if round > 0 {
                if let Some(old) = routes.get(&e) {
                    apply(&mut occ, &router.grid, old, -1);
                }
            }
            // An explicit `source_port`/`target_port` restricts that end to one face.
            let only = |pins: Vec<Pin>, side: Option<Side>| -> Vec<Pin> {
                let kept: Vec<Pin> = pins.iter().copied().filter(|p| side.is_none_or(|sd| p.side == sd)).collect();
                if kept.is_empty() { pins } else { kept }
            };
            let data = &compiled.graph[e];
            // A relationship's end on a table's side takes the row it names, or a top or
            // bottom face (docs section 107).
            let named = |pins: Vec<Pin>| -> Vec<Pin> {
                pins.into_iter()
                    .filter(|p| crate::lineup::on_bound_place(compiled, e, p.node, p.side, &layout.positions[&p.node], p.port.1, tokens))
                    .collect()
            };
            let (src_port, dst_port) = (data.source_port.as_deref().and_then(Side::parse), data.target_port.as_deref().and_then(Side::parse));
            let rooms = |n: NodeIndex| (rdg_layout::end_text_room(compiled, e, n, true, tokens), rdg_layout::end_text_room(compiled, e, n, false, tokens));
            let src_pins = only(named(pins_for(s, d, true, src_port, rooms(s))), src_port);
            let dst_pins = only(named(pins_for(d, s, false, dst_port, rooms(d))), dst_port);
            let own_groups = node_groups.get(&s).copied().unwrap_or(0) | node_groups.get(&d).copied().unwrap_or(0);
            let own = [Rect::of(&layout.positions[&s]), Rect::of(&layout.positions[&d])];
            let src_groups = node_groups.get(&s).copied().unwrap_or(0);
            let both_groups = src_groups & node_groups.get(&d).copied().unwrap_or(0);
            // The flow-axis direction that leads away from the target, if the ends are
            // on different tiers.
            let away = {
                let (a, b) = (&layout.positions[&s], &layout.positions[&d]);
                if !tb {
                    if b.x >= a.x + a.width { Some(Dir::Left) } else if b.x + b.width <= a.x { Some(Dir::Right) } else { None }
                } else if b.y >= a.y + a.height {
                    Some(Dir::Up)
                } else if b.y + b.height <= a.y {
                    Some(Dir::Down)
                } else {
                    None
                }
            };
            // Foreign containers are obstacles first; only an edge that cannot be routed
            // at all without entering one gets the search that merely charges for it.
            let lane = layout.lane_hints.get(&e).copied();
            let join = crate::routing::captioned_marker(compiled, tokens, d).then_some(if tb { Side::Top } else { Side::Left });
            let c = Constraints { occ: &occ, own_groups, src_groups, both_groups, own: &own, away, lane, join };
            let found = router.search(&src_pins, &dst_pins, &c, true, &mut visits).or_else(|| {
                if switches::debug(Topic::Ortho) {
                    eprintln!("ortho {} -> {}: no route clear of foreign containers, relaxing", compiled.graph[s].id, compiled.graph[d].id);
                }
                router.search(&src_pins, &dst_pins, &c, false, &mut visits)
            });
            if let Some(r) = found {
                if round == REROUTE_ROUNDS && switches::debug_is(Topic::Ortho, "costs") {
                    let (c, bends) = router.explain(&r, &c);
                    let pts: Vec<String> = r.cells.iter().map(|&(i, j)| { let (x, y) = router.grid.pt(i, j); format!("({x:.0},{y:.0})") }).collect();
                    // Ports within a pitch of this route's own, the route itself not yet applied.
                    let taken = (occ.ports_near(&r.src, router.pitch), occ.ports_near(&r.dst, router.pitch));
                    eprintln!(
                        "cost {} -> {}: pins {:.0}+{:.0} taken {}+{} len {:.0} bends {bends}={:.0} share {:.0} crowd {:.0} cross {:.0} border {:.0} along_border {:.0} along_node {:.0} | {}",
                        compiled.graph[s].id, compiled.graph[d].id, r.src.cost, r.dst.cost, taken.0, taken.1, c.len, c.bend, c.share, c.crowd, c.cross, c.border, c.along_border, c.along_node, pts.join("")
                    );
                }
                apply(&mut occ, &router.grid, &r, 1);
                routes.insert(e, r);
            } else if let Some(old) = routes.get(&e) {
                apply(&mut occ, &router.grid, old, 1);
            }
        }
    }

    // --- Polylines, nudged ---------------------------------------------------------------
    let mut paths: Vec<(EdgeIndex, Vec<Pt>, Pin, Pin)> = Vec::new();
    for &(e, s, d) in &todo {
        let Some(r) = routes.get(&e) else {
            if switches::debug(Topic::Ortho) {
                eprintln!("ortho {} -> {}: no route (fallback router)", compiled.graph[s].id, compiled.graph[d].id);
            }
            continue;
        };
        let mut pts: Vec<Pt> = vec![r.src.port];
        pts.extend(r.cells.iter().map(|&(i, j)| router.grid.pt(i, j)));
        pts.push(r.dst.port);
        paths.push((e, simplify(pts), r.src, r.dst));
    }
    for (_, pts, src, dst) in &mut paths {
        stand_off_faces(pts, src.side, dst.side, router.clearance);
    }
    // Lanes may run closer to a node than a route's search clearance: that clearance
    // keeps stubs readable, but a nudged lane only needs to stay visibly off the box.
    let lane_margin = tokens.channel_pitch().max(10.0);
    let mut nudge_obstacles: Vec<Rect> =
        node_ids.iter().map(|n| Rect::of(&layout.positions[n]).inflate(lane_margin)).collect();
    nudge_obstacles.extend_from_slice(&obstacles[node_ids.len()..]);
    let borders: Vec<(Pt, Pt)> = groups
        .iter()
        .flat_map(|g| {
            let (a, b, c, d) = ((g.x0, g.y0), (g.x1, g.y0), (g.x1, g.y1), (g.x0, g.y1));
            [(a, b), (b, c), (d, c), (a, d)]
        })
        .collect();
    remove_jogs(&mut paths, &nudge_obstacles, &borders, compiled, layout, tokens, pitch, router.grid.border_lane);
    let debug = switches::debug(Topic::Ortho);
    let before: Vec<Vec<Pt>> = if debug { paths.iter().map(|p| p.1.clone()).collect() } else { Vec::new() };
    nudge(&mut paths, &nudge_obstacles, &borders, &groups, &router, pitch);
    simplify_routes(&mut paths, &nudge_obstacles, &borders, &router, compiled, layout);
    if debug {
        for ((e, after, _, _), b) in paths.iter().zip(&before) {
            let (s, d) = compiled.graph.edge_endpoints(*e).unwrap();
            eprintln!("ortho {} -> {}\n  routed {:?}\n  nudged {:?}", compiled.graph[s].id, compiled.graph[d].id, b, after);
        }
    }

    let mut out = HashMap::new();
    for (e, pts, src, dst) in paths {
        let waypoints: Vec<Pt> = pts[1..pts.len() - 1].to_vec();
        let channel_y = waypoints.first().map_or((src.port.1 + dst.port.1) / 2.0, |p| p.1);
        let corridor_x = waypoints.first().map_or((src.port.0 + dst.port.0) / 2.0, |p| p.0);
        out.insert(
            e,
            EdgeRoutingPlan {
                src_side: src.side,
                dst_side: dst.side,
                exit_port: face_frac(&layout.positions[&src.node], src.side, pts[0]),
                entry_port: face_frac(&layout.positions[&dst.node], dst.side, pts[pts.len() - 1]),
                channel_y,
                corridor_x,
                waypoints,
                corridor_bucket_size: 1,
                searched: true,
                junction: None,
                start: None,
            },
        );
    }
    out
}

/// Whether the layout mostly flows downward (more edges go down than sideways).
pub(crate) fn is_top_to_bottom(compiled: &CompiledGraph, layout: &LayoutResult) -> bool {
    let (mut down, mut side) = (0, 0);
    for e in compiled.graph.edge_indices() {
        if let Some((_, _, a, b)) = resolve_edge_layout(compiled, layout, e) {
            let dy = ((b.y + b.height / 2.0) - (a.y + a.height / 2.0)).abs();
            let dx = ((b.x + b.width / 2.0) - (a.x + a.width / 2.0)).abs();
            if dy >= dx { down += 1 } else { side += 1 }
        }
    }
    down >= side
}

/// Makes sure a route leaves and enters by a stub standing off the face: a first or
/// last leg running *along* the face it starts on (the search can reach the port
/// along the face's own grid line) is lifted a clearance off it, so the arrow meets
/// the box squarely.
fn stand_off_faces(pts: &mut Vec<Pt>, src: Side, dst: Side, clearance: f64) {
    let along_face = |a: Pt, b: Pt, side: Side| match side {
        Side::Top | Side::Bottom => (a.1 - b.1).abs() < 0.01 && (a.0 - b.0).abs() > 0.01,
        Side::Left | Side::Right => (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() > 0.01,
    };
    let n = pts.len();
    if n >= 3 && along_face(pts[0], pts[1], src) {
        let (p0, p2) = (pts[0], pts[2]);
        let (vertical_face, sign) = match src {
            Side::Top => (true, -1.0),
            Side::Bottom => (true, 1.0),
            Side::Left => (false, -1.0),
            Side::Right => (false, 1.0),
        };
        let reach = if vertical_face { (p2.1 - p0.1) * sign } else { (p2.0 - p0.0) * sign };
        if reach >= clearance {
            let at = if vertical_face { p0.1 + sign * clearance } else { p0.0 + sign * clearance };
            let lifted = if vertical_face { (pts[1].0, at) } else { (at, pts[1].1) };
            let stub = if vertical_face { (p0.0, at) } else { (at, p0.1) };
            pts[1] = lifted;
            pts.insert(1, stub);
        }
    }
    let n = pts.len();
    if n >= 3 && along_face(pts[n - 2], pts[n - 1], dst) {
        let (p0, p2) = (pts[n - 1], pts[n - 3]);
        let (vertical_face, sign) = match dst {
            Side::Top => (true, -1.0),
            Side::Bottom => (true, 1.0),
            Side::Left => (false, -1.0),
            Side::Right => (false, 1.0),
        };
        let reach = if vertical_face { (p2.1 - p0.1) * sign } else { (p2.0 - p0.0) * sign };
        if reach >= clearance {
            let at = if vertical_face { p0.1 + sign * clearance } else { p0.0 + sign * clearance };
            let lifted = if vertical_face { (pts[n - 2].0, at) } else { (at, pts[n - 2].1) };
            let stub = if vertical_face { (p0.0, at) } else { (at, p0.1) };
            pts[n - 2] = lifted;
            pts.insert(n - 1, stub);
        }
    }
}

/// Drops collinear interior points and zero-length segments.
fn simplify(pts: Vec<Pt>) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::with_capacity(pts.len());
    for p in pts {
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

/// Replaces every route by the simplest alternative between its two ports — a straight
/// line, an L, a Z (the middle leg on any grid line) or a U — whenever that alternative
/// is clear of nodes, does not lie in another route's lane, crosses no more routes and
/// no more group borders than the route it replaces. The search weighs a dozen things
/// per grid step and the lane nudge moves legs afterwards, so a four-bend route often
/// sits where a two-bend one would do; a reader judges the final line by its bends.
fn simplify_routes(paths: &mut [(EdgeIndex, Vec<Pt>, Pin, Pin)], obstacles: &[Rect], borders: &[(Pt, Pt)], router: &Router, compiled: &CompiledGraph, layout: &LayoutResult) {
    // `skip_a` / `skip_b`: leave that much of the leg untested at its start / end — a
    // port leg begins on its own node's face, inside the node's inflated obstacle.
    let clear = |a: Pt, b: Pt, skip_a: f64, skip_b: f64| {
        let len = (a.0 - b.0).abs() + (a.1 - b.1).abs();
        if len <= skip_a + skip_b {
            return true;
        }
        let n = ((len - skip_a - skip_b) / 6.0).ceil().clamp(2.0, 400.0) as usize;
        // Only the few boxes the leg's own extent meets can hold a point of it.
        let (x0, x1, y0, y1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
        !obstacles.iter().filter(|o| o.x0 < x1 && o.x1 > x0 && o.y0 < y1 && o.y1 > y0).any(|o| {
            (0..=n).any(|k| {
                let t = (skip_a + (len - skip_a - skip_b) * k as f64 / n as f64) / len;
                o.strictly_contains((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t))
            })
        })
    };
    let border_crossings = |pts: &[Pt]| -> usize {
        let mut n = 0;
        for w in pts.windows(2) {
            for &(a, b) in borders {
                n += crate::polish::crossing_points(&[w[0], w[1]], &[a, b]).len();
            }
        }
        n
    };
    // How far the legs run along borders within a lane of them (the grid has a line
    // on every border, so a fewer-bends candidate may lie right on one): the length,
    // not the count, so a brush with a border's end cannot become a run along it.
    let border_hugs = |pts: &[Pt]| -> f64 {
        let mut n = 0.0;
        for w in pts.windows(2) {
            let horiz = (w[0].1 - w[1].1).abs() < 0.01;
            let (at, lo, hi) = if horiz { (w[0].1, w[0].0.min(w[1].0), w[0].0.max(w[1].0)) } else { (w[0].0, w[0].1.min(w[1].1), w[0].1.max(w[1].1)) };
            for &(a, b) in borders {
                if ((a.1 - b.1).abs() < 0.01) != horiz {
                    continue;
                }
                let (bat, blo, bhi) = if horiz { (a.1, a.0.min(b.0), a.0.max(b.0)) } else { (a.0, a.1.min(b.1), a.1.max(b.1)) };
                if (bat - at).abs() < router.grid.border_lane {
                    n += (hi.min(bhi) - lo.max(blo)).max(0.0);
                }
            }
        }
        n
    };
    // Two collinear legs closer than a lane, overlapping along their length.
    let shares_lane = |pts: &[Pt], others: &[&Vec<Pt>]| -> bool {
        for w in pts.windows(2) {
            let horiz = (w[0].1 - w[1].1).abs() < 0.01;
            let (at, lo, hi) = if horiz { (w[0].1, w[0].0.min(w[1].0), w[0].0.max(w[1].0)) } else { (w[0].0, w[0].1.min(w[1].1), w[0].1.max(w[1].1)) };
            for o in others {
                for v in o.windows(2) {
                    if ((v[0].1 - v[1].1).abs() < 0.01) != horiz {
                        continue;
                    }
                    let (oat, olo, ohi) = if horiz { (v[0].1, v[0].0.min(v[1].0), v[0].0.max(v[1].0)) } else { (v[0].0, v[0].1.min(v[1].1), v[0].1.max(v[1].1)) };
                    if (oat - at).abs() < SAME_LANE && hi.min(ohi) - lo.max(olo) > 2.0 {
                        return true;
                    }
                }
            }
        }
        false
    };
    let leg_ok = |a: Pt, b: Pt, d: Dir| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.abs() + dy.abs();
        if len < router.clearance - 0.5 {
            return false;
        }
        match d {
            Dir::Right => dy.abs() < 0.01 && dx > 0.0,
            Dir::Left => dy.abs() < 0.01 && dx < 0.0,
            Dir::Down => dx.abs() < 0.01 && dy > 0.0,
            Dir::Up => dx.abs() < 0.01 && dy < 0.0,
        }
    };
    let bends_of = |pts: &[Pt]| pts.len().saturating_sub(2);
    let xs = &router.grid.xs;
    let ys = &router.grid.ys;

    for pi in 0..paths.len() {
        let (p0, pn) = (paths[pi].1[0], *paths[pi].1.last().expect("a route has two ends"));
        let (out_dir, in_dir) = (Dir::out_of(paths[pi].2.side), Dir::out_of(paths[pi].3.side).opposite());
        let cur_bends = bends_of(&paths[pi].1);
        if cur_bends < 1 {
            continue;
        }
        let others: Vec<&Vec<Pt>> = paths.iter().enumerate().filter(|(qi, _)| *qi != pi).map(|(_, q)| &q.1).collect();
        // Crossings, and crossings within a few px of a bend or an end of either route
        // (where a reader cannot tell which line turns): neither may grow.
        let crossings_with = |pts: &[Pt]| -> (usize, usize) {
            let (mut all, mut near) = (0, 0);
            for o in &others {
                for x in crate::polish::crossing_points(pts, o) {
                    all += 1;
                    if pts.iter().chain(o.iter()).any(|c| (c.0 - x.0).abs() + (c.1 - x.1).abs() < router.near_bend()) {
                        near += 1;
                    }
                }
            }
            (all, near)
        };
        let (cur_cross, cur_near) = crossings_with(&paths[pi].1);
        let cur_border = border_crossings(&paths[pi].1);
        let cur_hugs = border_hugs(&paths[pi].1);
        let cur_len: f64 = paths[pi].1.windows(2).map(|w| (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs()).sum();

        let sides = (paths[pi].2.side, paths[pi].3.side);
        // A route's points and the faces its two ends leave and enter.
        type Candidate = (Vec<Pt>, (Side, Side));
        let mut candidates: Vec<Candidate> = Vec::new();
        // Straight.
        candidates.push((vec![p0, pn], sides));
        // A face's port range in absolute coordinates along it.
        let range = |node: NodeIndex, side: Side| -> (f64, f64) {
            let nl = &layout.positions[&node];
            let outline = crate::style::outline_of(&compiled.graph[node], router.tokens);
            let (lo, hi) = port_range(&outline, side, nl);
            if matches!(side, Side::Top | Side::Bottom) { (nl.x + lo * nl.width, nl.x + hi * nl.width) } else { (nl.y + lo * nl.height, nl.y + hi * nl.height) }
        };
        let along_face = |side: Side, p: Pt| if matches!(side, Side::Top | Side::Bottom) { p.0 } else { p.1 };
        // The pitch this route's end keeps from another on its face: the room two ends
        // with text keep (docs section 117), counting the face's ends only then.
        let pair_pitch = |node: NodeIndex, side: Side, a: f64, b: f64| {
            if a == 0.0 || b == 0.0 {
                return router.pitch;
            }
            let ends = 1 + paths.iter().enumerate().filter(|(qi, _)| *qi != pi).flat_map(|(_, (_, _, qs, qd))| [qs, qd]).filter(|pp| pp.node == node && pp.side == side).count();
            rdg_layout::end_pitch(router.pitch, a, b, ends)
        };
        // Whether another route holds a port within a pitch of `at` on this face.
        let taken = |node: NodeIndex, side: Side, at: f64, room: f64| {
            paths.iter().enumerate().any(|(qi, (_, q, qs, qd))| {
                qi != pi && [(qs, q[0]), (qd, q[q.len() - 1])].iter().any(|(pp, qport)| pp.node == node && pp.side == side && (along_face(side, *qport) - at).abs() < pair_pitch(node, side, room, pp.room))
            })
        };
        // Straight on a line both faces can hold, the two ports slid to it: a Z
        // between two nearly aligned ports is a jog the reader sees, where both
        // faces had a port in reach of one line. The line is the ports' middle,
        // within both faces' port ranges, a pitch clear of the faces' other ports.
        if out_dir == in_dir && !matches!(paths[pi].2.side, Side::Top | Side::Bottom) == !matches!(paths[pi].3.side, Side::Top | Side::Bottom) {
            let (rs, rd) = (range(paths[pi].2.node, paths[pi].2.side), range(paths[pi].3.node, paths[pi].3.side));
            let (lo, hi) = (rs.0.max(rd.0), rs.1.min(rd.1));
            let vertical = matches!(paths[pi].2.side, Side::Top | Side::Bottom);
            let along = |p: Pt| if vertical { p.0 } else { p.1 };
            if hi > lo + 1.0 && rs.1 > rs.0 + 1e-6 && rd.1 > rd.0 + 1e-6 && (along(p0) - along(pn)).abs() > 0.5 {
                // The ports' middle first, then the line through either port (one end
                // stays where the face's other ports let it), the shared range's ends
                // and a pitch off each port the two faces already hold, nearest the
                // middle first.
                let mid = ((along(p0) + along(pn)) / 2.0).clamp(lo, hi);
                let mut ats: Vec<f64> = [mid, along(p0), along(pn), lo, hi].into_iter().filter(|x| (lo..=hi).contains(x)).collect();
                for (qi, (_, q, qs, qd)) in paths.iter().enumerate() {
                    if qi == pi {
                        continue;
                    }
                    for (pp, qport) in [(qs, q[0]), (qd, q[q.len() - 1])] {
                        if let Some(pin) = [&paths[pi].2, &paths[pi].3].into_iter().find(|pin| pp.node == pin.node && pp.side == pin.side) {
                            let pitch = pair_pitch(pin.node, pin.side, pin.room, pp.room);
                            ats.extend([along(qport) - pitch, along(qport) + pitch].into_iter().filter(|x| (lo..=hi).contains(x)));
                        }
                    }
                }
                ats.sort_by(|a, b| (a - mid).abs().total_cmp(&(b - mid).abs()));
                // A port that stays where it is takes nothing.
                let stays = |pin: &Pin, at: f64| (along(pin.port) - at).abs() < 0.01;
                if let Some(at) = ats.into_iter().find(|&at| [&paths[pi].2, &paths[pi].3].iter().all(|pin| stays(pin, at) || !taken(pin.node, pin.side, at, pin.room))) {
                    let (a, b) = if vertical { ((at, p0.1), (at, pn.1)) } else { ((p0.0, at), (pn.0, at)) };
                    candidates.push((vec![a, b], sides));
                }
            }
        }
        // Straight between the faces two nodes turn to each other, whichever faces the
        // search took: one above the other (or side by side) with port ranges that
        // overlap, the line runs through the overlap. The search prices two ports off
        // their faces' middles above a bend, but a reader sees the bends. The line is the
        // overlap's middle, else a pitch clear of the faces' other ports, nearest the
        // middle first; never under a caption, never between faces too close for the
        // search to have pins there, never against a port the author named.
        let (sn, dn) = (paths[pi].2.node, paths[pi].3.node);
        let (ra, rb) = (Rect::of(&layout.positions[&sn]), Rect::of(&layout.positions[&dn]));
        let reach = 2.0 * router.grid_clearance;
        let facing = if rb.y0 - ra.y1 >= reach {
            Some((Side::Bottom, Side::Top))
        } else if ra.y0 - rb.y1 >= reach {
            Some((Side::Top, Side::Bottom))
        } else if rb.x0 - ra.x1 >= reach {
            Some((Side::Right, Side::Left))
        } else if ra.x0 - rb.x1 >= reach {
            Some((Side::Left, Side::Right))
        } else {
            None
        };
        let under_caption = |node: NodeIndex, side: Side| side == Side::Bottom && matches!(crate::style::outline_of(&compiled.graph[node], router.tokens), crate::style::Outline::Captioned { .. });
        let data = &compiled.graph[paths[pi].0];
        let named = |port: &Option<String>, side: Side| port.as_deref().and_then(Side::parse).is_none_or(|p| p == side);
        if let Some((fs, fd)) = facing.filter(|&f| f != sides && !under_caption(sn, f.0) && !under_caption(dn, f.1) && named(&data.source_port, f.0) && named(&data.target_port, f.1)) {
            let (rs, rd) = (range(sn, fs), range(dn, fd));
            let (lo, hi) = (rs.0.max(rd.0), rs.1.min(rd.1));
            if hi > lo + 1.0 {
                let mid = (lo + hi) / 2.0;
                let mut ats = vec![mid, lo, hi];
                for (qi, (_, q, qs, qd)) in paths.iter().enumerate() {
                    for (pp, qport) in [(qs, q[0]), (qd, q[q.len() - 1])] {
                        if qi != pi && [(sn, fs), (dn, fd)].contains(&(pp.node, pp.side)) {
                            let room = if (pp.node, pp.side) == (sn, fs) { paths[pi].2.room } else { paths[pi].3.room };
                            let pitch = pair_pitch(pp.node, pp.side, room, pp.room);
                            ats.extend([along_face(fs, qport) - pitch, along_face(fs, qport) + pitch].into_iter().filter(|x| (lo..=hi).contains(x)));
                        }
                    }
                }
                ats.sort_by(|a, b| (a - mid).abs().total_cmp(&(b - mid).abs()));
                if let Some(at) = ats.into_iter().find(|&at| !taken(sn, fs, at, paths[pi].2.room) && !taken(dn, fd, at, paths[pi].3.room)) {
                    let end = |r: &Rect, side: Side| match side {
                        Side::Top => (at, r.y0),
                        Side::Bottom => (at, r.y1),
                        Side::Left => (r.x0, at),
                        Side::Right => (r.x1, at),
                    };
                    candidates.push((vec![end(&ra, fs), end(&rb, fd)], (fs, fd)));
                }
            }
        }
        // L: one corner.
        candidates.push((vec![p0, (p0.0, pn.1), pn], sides));
        candidates.push((vec![p0, (pn.0, p0.1), pn], sides));
        // Z / U: the middle leg on a grid line (faces parallel). Three bends: the two
        // middle legs on grid lines (faces at right angles, or a detour round a box) —
        // only grid lines near the route's own extent, and only for a route with more
        // bends than that.
        let horizontal_out = matches!(out_dir, Dir::Left | Dir::Right);
        let horizontal_in = matches!(in_dir, Dir::Left | Dir::Right);
        let (lo_x, hi_x) = (p0.0.min(pn.0) - 220.0, p0.0.max(pn.0) + 220.0);
        let (lo_y, hi_y) = (p0.1.min(pn.1) - 220.0, p0.1.max(pn.1) + 220.0);
        let near_xs: Vec<f64> = xs.iter().copied().filter(|x| (lo_x..=hi_x).contains(x)).collect();
        let near_ys: Vec<f64> = ys.iter().copied().filter(|y| (lo_y..=hi_y).contains(y)).collect();
        if horizontal_out == horizontal_in {
            if horizontal_out {
                for &x in &near_xs {
                    candidates.push((vec![p0, (x, p0.1), (x, pn.1), pn], sides));
                }
            } else {
                for &y in &near_ys {
                    candidates.push((vec![p0, (p0.0, y), (pn.0, y), pn], sides));
                }
            }
        }
        if cur_bends >= 4 {
            if horizontal_out {
                for &x in &near_xs {
                    for &y in &near_ys {
                        candidates.push((vec![p0, (x, p0.1), (x, y), (pn.0, y), pn], sides));
                    }
                }
            } else {
                for &y in &near_ys {
                    for &x in &near_xs {
                        candidates.push((vec![p0, (p0.0, y), (x, y), (x, pn.1), pn], sides));
                    }
                }
            }
        }
        // Stairs: two interior legs running the same way, joined by a sideways step
        // too long for a jog. Both legs on the earlier line, then both on the later.
        let pts = &paths[pi].1;
        for k in 2..pts.len().saturating_sub(3) {
            let (a, b, c, d) = (pts[k - 1], pts[k], pts[k + 1], pts[k + 2]);
            let step_horizontal = (b.1 - c.1).abs() < 0.01;
            let same_way = if step_horizontal { (b.1 - a.1) * (d.1 - c.1) > 0.0 } else { (b.0 - a.0) * (d.0 - c.0) > 0.0 };
            if !same_way {
                continue;
            }
            for (from, to) in [(k + 1, b), (k - 1, c)] {
                let mut cand = pts.clone();
                for q in &mut cand[from..from + 2] {
                    if step_horizontal { q.0 = to.0 } else { q.1 = to.1 }
                }
                candidates.push((cand, sides));
            }
        }
        // A relationship's end on a table's side stays on the row it names (docs section 107).
        let e = paths[pi].0;
        candidates.retain(|(cand, (cs, cd))| {
            [(sn, *cs, cand[0]), (dn, *cd, cand[cand.len() - 1])].into_iter().all(|(n, side, p)| crate::lineup::on_bound_place(compiled, e, n, side, &layout.positions[&n], p.1, router.tokens))
        });
        let mut best: Option<(usize, usize, f64, Candidate)> = None;
        // Why candidates were dropped: bends, legs, jog, blocked, lane, crossings, length, hugs.
        let mut rejected = [0usize; 8];
        let n_cand = candidates.len();
        for (cand, (cs, cd)) in candidates {
            let cand = simplify(cand);
            let (out_dir, in_dir) = (Dir::out_of(cs), Dir::out_of(cd).opposite());
            if cand.len() < 2 {
                continue;
            }
            let b = bends_of(&cand);
            if b >= cur_bends {
                rejected[0] += 1;
                continue;
            }
            if !leg_ok(cand[0], cand[1], out_dir) || !leg_ok(cand[cand.len() - 1], cand[cand.len() - 2], in_dir.opposite()) {
                rejected[1] += 1;
                continue;
            }
            // Interior legs must be at least a stub long (a tiny step is a jog).
            if cand.windows(2).skip(1).take(cand.len().saturating_sub(3)).any(|w| (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs() < router.clearance) {
                rejected[2] += 1;
                continue;
            }
            let stub = router.clearance;
            let last = cand.len() - 2;
            if !cand.windows(2).enumerate().all(|(k, w)| clear(w[0], w[1], if k == 0 { stub } else { 0.0 }, if k == last { stub } else { 0.0 })) {
                rejected[3] += 1;
                continue;
            }
            if shares_lane(&cand, &others) {
                rejected[4] += 1;
                continue;
            }
            let (c, near) = crossings_with(&cand);
            if c > cur_cross || near > cur_near || border_crossings(&cand) > cur_border {
                rejected[5] += 1;
                continue;
            }
            let len: f64 = cand.windows(2).map(|w| (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs()).sum();
            if len > cur_len * 1.15 + 40.0 {
                rejected[6] += 1;
                continue;
            }
            if border_hugs(&cand) > cur_hugs + 0.5 {
                rejected[7] += 1;
                continue;
            }
            let key = (b, c, len);
            if best.as_ref().is_none_or(|(bb, bc, bl, _)| (key.0, key.1) < (*bb, *bc) || ((key.0, key.1) == (*bb, *bc) && key.2 < *bl - 1e-6)) {
                best = Some((b, c, len, (cand, (cs, cd))));
            }
        }
        if switches::debug(Topic::Ortho) {
            let (s, d) = compiled.graph.edge_endpoints(paths[pi].0).expect("a routed edge is in the graph");
            eprintln!("simplify {} -> {}: {cur_bends} bends, {n_cand} candidates, rejected [bends,legs,jog,blocked,lane,cross,len,hugs]={rejected:?}, kept={}", compiled.graph[s].id, compiled.graph[d].id, best.as_ref().map_or("none".to_string(), |(b, _, _, _)| b.to_string()));
        }
        if let Some((_, _, _, (cand, (cs, cd)))) = best {
            paths[pi].2.side = cs;
            paths[pi].3.side = cd;
            paths[pi].2.port = cand[0];
            paths[pi].3.port = cand[cand.len() - 1];
            paths[pi].1 = cand;
        }
    }
}

/// One interior segment of a routed path that may slide perpendicular to itself.
struct Seg {
    path: usize,
    /// Index of the segment's first point in the path (segment is `k..=k+1`).
    k: usize,
    horizontal: bool,
    /// Fixed coordinate (y for horizontal) and span along the other axis.
    at: f64,
    lo: f64,
    hi: f64,
    /// Free range for `at`.
    min: f64,
    max: f64,
}

/// Slides interior segments to the middle of their free corridor, and fans segments that
/// share a corridor out into evenly spaced lanes. First and last segments (the stubs
/// into ports) are left alone; only segments whose both ends are bends move.
fn nudge(paths: &mut [(EdgeIndex, Vec<Pt>, Pin, Pin)], obstacles: &[Rect], borders: &[(Pt, Pt)], groups: &[Rect], router: &Router, pitch: f64) {
    let lane = router.tokens.channel_pitch().max(8.0);
    let min_leg = router.clearance * 0.6;
    for horizontal in [true, false] {
        let mut segs: Vec<Seg> = Vec::new();
        for (pi, (_, pts, _, _)) in paths.iter().enumerate() {
            if pts.len() < 4 {
                continue;
            }
            for k in 1..pts.len() - 2 {
                let (a, b) = (pts[k], pts[k + 1]);
                let is_h = (a.1 - b.1).abs() < 0.01;
                if is_h != horizontal {
                    continue;
                }
                let (at, lo, hi) = if horizontal { (a.1, a.0.min(b.0), a.0.max(b.0)) } else { (a.0, a.1.min(b.1), a.1.max(b.1)) };
                // Free range: nearest obstacle on each side across the segment's span.
                let (mut min, mut max) = (f64::NEG_INFINITY, f64::INFINITY);
                for o in obstacles {
                    let (s0, s1, c0, c1) = if horizontal { (o.x0, o.x1, o.y0, o.y1) } else { (o.y0, o.y1, o.x0, o.x1) };
                    if s1 < lo - 0.01 || s0 > hi + 0.01 {
                        continue;
                    }
                    if c1 <= at + 0.01 {
                        min = min.max(c1);
                    } else if c0 >= at - 0.01 {
                        max = max.min(c0);
                    }
                }
                // Don't fold the neighbouring legs: stay short of their far ends.
                // A leg ending at a port keeps its full stub length.
                let last = pts.len() - 1;
                for far_i in [k - 1, k + 2] {
                    let far = pts[far_i];
                    let leg = if far_i == 0 || far_i == last { router.clearance } else { min_leg };
                    let f = if horizontal { far.1 } else { far.0 };
                    if f < at {
                        min = min.max(f + leg);
                    } else {
                        max = max.min(f - leg);
                    }
                }
                if min > max {
                    continue;
                }
                // Obstacles and legs are hard limits; stubs and borders below are lanes
                // to keep off, which a narrow corridor may not have room for.
                let (hard_min, hard_max) = (min, max);
                // Other paths' fixed segments (port stubs) on this axis are lanes too.
                for (qi, (_, qpts, _, _)) in paths.iter().enumerate() {
                    if qi == pi || qpts.len() < 2 {
                        continue;
                    }
                    let last = qpts.len() - 2;
                    for fk in [0, last] {
                        if (1..qpts.len() - 2).contains(&fk) {
                            continue;
                        }
                        let (c, d) = (qpts[fk], qpts[fk + 1]);
                        if ((c.1 - d.1).abs() < 0.01) != horizontal {
                            continue;
                        }
                        let (fat, flo, fhi) = if horizontal { (c.1, c.0.min(d.0), c.0.max(d.0)) } else { (c.0, c.1.min(d.1), c.1.max(d.1)) };
                        if fhi < lo + 0.5 || flo > hi - 0.5 {
                            continue;
                        }
                        if fat <= at {
                            min = min.max(fat + lane);
                        } else {
                            max = max.min(fat - lane);
                        }
                    }
                }
                // Group borders parallel to this segment are lanes to keep off, too —
                // every one the span overlaps, however far: a segment centred in a wide
                // free space must not land on a border that was out of sight.
                let mut beside: Vec<f64> = Vec::new();
                for &(c, d) in borders {
                    if ((c.1 - d.1).abs() < 0.01) != horizontal {
                        continue;
                    }
                    let (fat, flo, fhi) = if horizontal { (c.1, c.0.min(d.0), c.0.max(d.0)) } else { (c.0, c.1.min(d.1), c.1.max(d.1)) };
                    if fhi < lo + 0.5 || flo > hi - 0.5 {
                        continue;
                    }
                    beside.push(fat);
                    // A border right under the segment counts as lying on the side with
                    // less room, so the segment backs off into the room.
                    let on_left = if (fat - at).abs() < 0.5 { at - hard_min <= hard_max - at } else { fat < at };
                    if on_left {
                        min = min.max(fat + lane);
                    } else {
                        max = max.min(fat - lane);
                    }
                }
                // Open space on one side: a leg within a lane of the other side's limit
                // backs off to it, and no further.
                if !min.is_finite() && max.is_finite() && at > max {
                    min = max;
                }
                if !max.is_finite() && min.is_finite() && at < min {
                    max = min;
                }
                if !min.is_finite() || !max.is_finite() {
                    continue;
                }
                if min > max {
                    // No lane clear of both sides. A leg squeezed inside a group
                    // between its border and the leg's own stub reads as part of the
                    // box: it steps out to the lane outside that border when the room
                    // is there and the step enters no other group. Otherwise the
                    // middle of the corridor, the same distance from each side, rather
                    // than wherever the search left it — which was on one of the
                    // borders as often as not.
                    let mid_pt = |x: f64| if horizontal { ((lo + hi) / 2.0, x) } else { (x, (lo + hi) / 2.0) };
                    let in_groups = |x: f64| -> Vec<usize> { groups.iter().enumerate().filter(|(_, g)| g.strictly_contains(mid_pt(x))).map(|(i, _)| i).collect() };
                    let now = in_groups(at);
                    let far = beside
                        .iter()
                        .copied()
                        .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
                        .map(|fat| if fat < at { fat - lane } else { fat + lane })
                        .filter(|&x| x >= hard_min && x <= hard_max && !beside.iter().any(|b| (b - x).abs() < lane - 0.5))
                        .filter(|&x| {
                            let then = in_groups(x);
                            then.len() < now.len() && then.iter().all(|g| now.contains(g))
                        });
                    let mid = far.unwrap_or_else(|| ((min + max) / 2.0).clamp(hard_min, hard_max));
                    (min, max) = (mid, mid);
                }
                segs.push(Seg { path: pi, k, horizontal, at, lo, hi, min, max });
            }
        }
        if segs.is_empty() {
            continue;
        }
        // Group segments that overlap along the axis and share free space.
        let n = segs.len();
        let mut comp: Vec<usize> = (0..n).collect();
        fn find(c: &mut [usize], x: usize) -> usize {
            let mut r = x;
            while c[r] != r {
                r = c[r];
            }
            let mut y = x;
            while c[y] != r {
                let nxt = c[y];
                c[y] = r;
                y = nxt;
            }
            r
        }
        for a in 0..n {
            for b in a + 1..n {
                let (s, t) = (&segs[a], &segs[b]);
                let overlap = s.lo.max(t.lo) < s.hi.min(t.hi) - 1.0;
                let shared_space = s.min.max(t.min) < s.max.min(t.max);
                if overlap && shared_space && (s.at - t.at).abs() < (s.max - s.min).max(t.max - t.min) {
                    let (ra, rb) = (find(&mut comp, a), find(&mut comp, b));
                    comp[ra.max(rb)] = ra.min(rb);
                }
            }
        }
        let mut members: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in 0..n {
            let r = find(&mut comp, i);
            members.entry(r).or_default().push(i);
        }
        let mut keys: Vec<usize> = members.keys().copied().collect();
        keys.sort_unstable();
        let mut new_at: Vec<f64> = segs.iter().map(|s| s.at).collect();
        for key in keys {
            let mut m = members[&key].clone();
            // Start from the router's order, then swap neighbours whenever the other
            // order makes their legs cross less where they join/leave the bundle.
            m.sort_by(|&a, &b| segs[a].at.total_cmp(&segs[b].at).then(segs[a].path.cmp(&segs[b].path)));
            let lane_gap = lane.max(pitch);
            for _ in 0..m.len() {
                let mut swapped = false;
                for k in 0..m.len().saturating_sub(1) {
                    let (a, b) = (m[k], m[k + 1]);
                    let mid = (segs[a].at + segs[b].at) / 2.0;
                    let keep = pair_crossings(&segs[a], &segs[b], paths, mid - lane_gap / 2.0, mid + lane_gap / 2.0);
                    let swap = pair_crossings(&segs[b], &segs[a], paths, mid - lane_gap / 2.0, mid + lane_gap / 2.0);
                    if swap < keep {
                        m.swap(k, k + 1);
                        swapped = true;
                    }
                }
                if !swapped {
                    break;
                }
            }
            let lo = m.iter().map(|&i| segs[i].min).fold(f64::NEG_INFINITY, f64::max);
            let hi = m.iter().map(|&i| segs[i].max).fold(f64::INFINITY, f64::min);
            let count = m.len() as f64;
            if hi > lo {
                let spacing = ((hi - lo) / (count + 1.0)).min(lane.max(pitch));
                let mid = (lo + hi) / 2.0;
                for (r, &i) in m.iter().enumerate() {
                    let target = mid + (r as f64 - (count - 1.0) / 2.0) * spacing;
                    new_at[i] = target.clamp(segs[i].min, segs[i].max);
                }
            } else {
                // No common free space: centre each in its own range only if alone.
                if m.len() == 1 {
                    let s = &segs[m[0]];
                    new_at[m[0]] = (s.min + s.max) / 2.0;
                }
            }
        }
        for (i, s) in segs.iter().enumerate() {
            let v = (new_at[i] * 2.0).round() / 2.0;
            let pts = &mut paths[s.path].1;
            if s.horizontal {
                pts[s.k].1 = v;
                pts[s.k + 1].1 = v;
            } else {
                pts[s.k].0 = v;
                pts[s.k + 1].0 = v;
            }
        }
    }
}

/// Crossings between two bundled segments' local geometry (the segment plus the legs
/// joining it at each end) when `first` sits at lane `at_first` and `second` at
/// `at_second`.
fn pair_crossings(first: &Seg, second: &Seg, paths: &[(EdgeIndex, Vec<Pt>, Pin, Pin)], at_first: f64, at_second: f64) -> usize {
    let local = |s: &Seg, at: f64| -> Vec<Pt> {
        let pts = &paths[s.path].1;
        let mut v = vec![pts[s.k - 1], pts[s.k], pts[s.k + 1], pts[s.k + 2]];
        if s.horizontal {
            v[1].1 = at;
            v[2].1 = at;
        } else {
            v[1].0 = at;
            v[2].0 = at;
        }
        v
    };
    let (pa, pb) = (local(first, at_first), local(second, at_second));
    let mut n = 0;
    for wa in pa.windows(2) {
        for wb in pb.windows(2) {
            if segments_touch(wa[0], wa[1], wb[0], wb[1]) {
                n += 1;
            }
        }
    }
    n
}

/// Whether two axis-aligned segments intersect or overlap (touching counts).
fn segments_touch(a0: Pt, a1: Pt, b0: Pt, b1: Pt) -> bool {
    let (ax0, ax1) = (a0.0.min(a1.0), a0.0.max(a1.0));
    let (ay0, ay1) = (a0.1.min(a1.1), a0.1.max(a1.1));
    let (bx0, bx1) = (b0.0.min(b1.0), b0.0.max(b1.0));
    let (by0, by1) = (b0.1.min(b1.1), b0.1.max(b1.1));
    ax0 <= bx1 + 0.01 && bx0 <= ax1 + 0.01 && ay0 <= by1 + 0.01 && by0 <= ay1 + 0.01
}

/// Fraction along `side` of `nl` at which point `p` sits.
fn face_frac(nl: &NodeLayout, side: Side, p: Pt) -> f64 {
    match side {
        Side::Top | Side::Bottom => (p.0 - nl.x) / nl.width,
        Side::Left | Side::Right => (p.1 - nl.y) / nl.height,
    }
}

/// The stretch of face `side`, in page coordinates, a port may slide along to take out
/// a jog: a logo's drawn square (smaller than its halo) or a tile's top edge, widened to
/// the search's own pins, so the end keeps meeting the mark and not the caption under
/// it; 80 % of any other face. A tile's side end is lifted onto the tile on the finished
/// drawing instead (`spread::slide_off_badges`), so that no layout bet turns on it.
fn slide_range(compiled: &CompiledGraph, n: NodeIndex, side: Side, nl: &NodeLayout, tokens: &DesignTokens) -> (f64, f64) {
    let (start, len) = if matches!(side, Side::Top | Side::Bottom) { (nl.x, nl.width) } else { (nl.y, nl.height) };
    let nd = &compiled.graph[n];
    match crate::style::drawn_mark(nd, nl, tokens) {
        Some((x, y, size)) if side == Side::Top || (side != Side::Bottom && nd.shape.as_deref() != Some("tile")) => {
            let at = if side == Side::Top { x } else { y };
            let (lo, hi) = port_range(&crate::style::outline_of(nd, tokens), side, nl);
            ((start + lo * len).min(at), (start + hi * len).max(at + size))
        }
        _ => (start + 0.1 * len, start + 0.9 * len),
    }
}

/// Removes jogs — interior segments shorter than `min_jog`, i.e. two parallel legs a few
/// pixels apart joined by a stub — by moving one leg onto the other's line: an interior
/// leg only where the new line is clear of obstacles and hugs no group border the old
/// one did not (within `border_lane`), a port leg only by sliding its port along the
/// face (kept inside it, `pitch` clear of the face's other ports, and on the row a
/// relationship's end names, docs section 107).
#[allow(clippy::too_many_arguments)]
fn remove_jogs(paths: &mut [(EdgeIndex, Vec<Pt>, Pin, Pin)], obstacles: &[Rect], borders: &[(Pt, Pt)], compiled: &CompiledGraph, layout: &LayoutResult, tokens: &DesignTokens, pitch: f64, border_lane: f64) {
    let min_jog = tokens.polish_min_jog();
    let clear = |a: Pt, b: Pt| {
        let n = 8;
        (0..=n).all(|k| {
            let t = k as f64 / n as f64;
            let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            !obstacles.iter().any(|o| o.strictly_contains(p))
        })
    };
    // Borders a leg runs along within the lane.
    let hugs = |a: Pt, b: Pt| -> usize {
        let horiz = (a.1 - b.1).abs() < 0.01;
        let (at, lo, hi) = if horiz { (a.1, a.0.min(b.0), a.0.max(b.0)) } else { (a.0, a.1.min(b.1), a.1.max(b.1)) };
        borders
            .iter()
            .filter(|(c, d)| ((c.1 - d.1).abs() < 0.01) == horiz)
            .filter(|(c, d)| {
                let (bat, blo, bhi) = if horiz { (c.1, c.0.min(d.0), c.0.max(d.0)) } else { (c.0, c.1.min(d.1), c.1.max(d.1)) };
                (bat - at).abs() < border_lane && hi.min(bhi) - lo.max(blo) > 0.5
            })
            .count()
    };
    for pi in 0..paths.len() {
        for _ in 0..8 {
            let pts = paths[pi].1.clone();
            let n = pts.len();
            if n < 4 {
                break;
            }
            let Some(k) = (1..n - 2).find(|&k| {
                let (a, b) = (pts[k], pts[k + 1]);
                ((a.0 - b.0).abs() + (a.1 - b.1).abs()) < min_jog
            }) else {
                break;
            };
            // Legs: segment k-1 (pts[k-1]..pts[k]) and k+1 (pts[k+1]..pts[k+2]).
            let jog_horizontal = (pts[k].1 - pts[k + 1].1).abs() < 0.01;
            let coord = |p: Pt| if jog_horizontal { p.0 } else { p.1 };
            let set = |p: &mut Pt, v: f64| if jog_horizontal { p.0 = v } else { p.1 = v };
            let mut done = false;
            // Try moving the later leg onto the earlier one's line, then the reverse.
            for (leg_start, target) in [(k + 1, coord(pts[k])), (k - 1, coord(pts[k + 1]))] {
                let mut cand = pts.clone();
                set(&mut cand[leg_start], target);
                set(&mut cand[leg_start + 1], target);
                let is_port_leg = leg_start == 0 || leg_start + 1 == n - 1;
                if is_port_leg {
                    let (pin, port) = if leg_start == 0 { (&paths[pi].2, cand[0]) } else { (&paths[pi].3, cand[n - 1]) };
                    let nl = &layout.positions[&pin.node];
                    let (lo, hi) = slide_range(compiled, pin.node, pin.side, nl, tokens);
                    if target < lo - 1e-6 || target > hi + 1e-6 || !crate::lineup::on_bound_place(compiled, paths[pi].0, pin.node, pin.side, nl, port.1, tokens) {
                        continue;
                    }
                    let ends = if pin.room > 0.0 { 1 + paths.iter().enumerate().filter(|(qi, _)| *qi != pi).flat_map(|(_, (_, _, s, d))| [s, d]).filter(|pp| pp.node == pin.node && pp.side == pin.side).count() } else { 0 };
                    let taken = paths.iter().enumerate().any(|(qi, (_, q, s, d))| {
                        qi != pi
                            && [(s, q[0]), (d, q[q.len() - 1])].iter().any(|(pp, qport)| {
                                pp.node == pin.node && pp.side == pin.side && (coord(*qport) - target).abs() < rdg_layout::end_pitch(pitch, pin.room, pp.room, ends)
                            })
                    });
                    if taken {
                        continue;
                    }
                } else if !clear(cand[leg_start], cand[leg_start + 1]) || hugs(cand[leg_start], cand[leg_start + 1]) > hugs(pts[leg_start], pts[leg_start + 1]) {
                    continue;
                }
                paths[pi].1 = simplify(cand);
                done = true;
                break;
            }
            if !done {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_banded_open_list_pops_in_one_heaps_order() {
        // A search's shape: each pop opens a few states, most further on, some at the
        // popped cost or a rounding under it, many tied on `f`, some past the last band.
        let (mut heap, mut open) = (BinaryHeap::new(), OpenList::default());
        let mut seed = 7u64;
        let mut random = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let mut state = 0;
        for round in 0..2 {
            let mut at = 300.0;
            for _ in 0..3000 {
                for _ in 0..random(4) {
                    let f = at + [0.0, -1e-10, 0.5, 7.5, 60.0, 900.0, 40_000.0][random(7) as usize];
                    let o = Open { f, g: random(50) as f64, state };
                    state += 1;
                    heap.push(o);
                    open.push(o);
                }
                let (a, b) = (heap.pop(), open.pop(|_| true));
                assert!(a == b, "{:?} against {:?}", a.map(|o| (o.f, o.g, o.state)), b.map(|o| (o.f, o.g, o.state)));
                at = a.map_or(at, |o| o.f);
            }
            // The next search starts from an empty list, whatever the last one left.
            assert!(round == 1 || !heap.is_empty());
            heap.clear();
            open.clear();
            assert!(open.pop(|_| true).is_none());
            open.clear();
        }
    }
    use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};

    fn layout_of(nodes: &[(&str, f64, f64)], edges: &[(&str, &str)]) -> (CompiledGraph, LayoutResult) {
        let compiled = rdg_graph::build_graph(&DiagramPayload {
            nodes: nodes.iter().map(|(id, _, _)| NodeDef { id: (*id).into(), label: (*id).into(), ..Default::default() }).collect(),
            edges: edges.iter().map(|(a, b)| EdgeDef { from: (*a).into(), to: (*b).into(), ..Default::default() }).collect(),
            ..Default::default()
        })
        .unwrap();
        let mut positions = HashMap::new();
        for (id, x, y) in nodes {
            positions.insert(compiled.node_map[*id], NodeLayout { x: *x, y: *y, width: 120.0, height: 60.0 });
        }
        (compiled, LayoutResult { positions, ..Default::default() })
    }

    #[test]
    fn stacked_nodes_get_a_straight_line() {
        let (c, l) = layout_of(&[("a", 100.0, 100.0), ("b", 100.0, 300.0)], &[("a", "b")]);
        let plans = route_orthogonal(&c, &l, &DesignTokens::default());
        let p = plans.values().next().unwrap();
        assert_eq!((p.src_side, p.dst_side), (Side::Bottom, Side::Top));
        assert!(p.waypoints.is_empty(), "{p:?}");
    }

    #[test]
    fn a_route_round_nothing_is_simplified_to_its_fewest_bends() {
        // Three nodes in a column, nothing in the way: a -> c must be straight, and a
        // detour handed to the simplifier (as the search might leave after rip-up)
        // collapses to the straight line too.
        let (c, l) = layout_of(&[("a", 100.0, 100.0), ("c", 100.0, 500.0)], &[("a", "c")]);
        let tokens = DesignTokens::default();
        let plans = route_orthogonal(&c, &l, &tokens);
        assert!(plans.values().next().unwrap().waypoints.is_empty());
        let (e, s, d) = (c.edge_order[0], c.node_map["a"], c.node_map["c"]);
        let src = Pin { node: s, side: Side::Bottom, port: (160.0, 160.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let dst = Pin { node: d, side: Side::Top, port: (160.0, 500.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let detour = vec![(160.0, 160.0), (160.0, 250.0), (260.0, 250.0), (260.0, 400.0), (160.0, 400.0), (160.0, 500.0)];
        let mut paths = vec![(e, detour, src, dst)];
        let obstacles: Vec<Rect> = l.positions.values().map(|nl| Rect::of(nl).inflate(18.0)).collect();
        let grid = Grid {
            xs: vec![60.0, 160.0, 260.0],
            ys: vec![100.0, 160.0, 250.0, 330.0, 400.0, 500.0],
            cells: vec![Cell::OPEN; 18],
            border_lane: 20.0,
            x_lane: Vec::new(),
            y_lane: Vec::new(),
            x_bend: Vec::new(),
            y_bend: Vec::new(),
        };
        let router = Router { grid, tokens: &tokens, clearance: tokens.stub_clearance(), grid_clearance: tokens.stub_clearance(), pitch: 16.0, node_zone: 20.0, w: Weights::load() };
        simplify_routes(&mut paths, &obstacles, &[], &router, &c, &l);
        assert_eq!(paths[0].1, vec![(160.0, 160.0), (160.0, 500.0)], "{:?}", paths[0].1);
    }

    /// A grid with nothing on it, for passes that only read the router's tokens.
    fn bare_router(tokens: &DesignTokens) -> Router<'_> {
        let n = 4;
        let grid = Grid {
            xs: vec![0.0, 100.0],
            ys: vec![0.0, 600.0],
            cells: vec![Cell::OPEN; n],
            border_lane: 20.0,
            x_lane: Vec::new(),
            y_lane: Vec::new(),
            x_bend: Vec::new(),
            y_bend: Vec::new(),
        };
        Router { grid, tokens, clearance: tokens.stub_clearance(), grid_clearance: tokens.stub_clearance(), pitch: 16.0, node_zone: 20.0, w: Weights::load() }
    }

    #[test]
    fn a_leg_on_a_border_with_a_title_beside_it_backs_off_into_the_open() {
        // a -> c leaves and enters by the left faces; its long leg lies on a group's
        // left border (x = 56) with the group's title strip right behind it and nothing
        // to its left. It moves a lane out, not onto the title.
        let (c, l) = layout_of(&[("a", 100.0, 100.0), ("c", 100.0, 500.0)], &[("a", "c")]);
        let tokens = DesignTokens::default();
        let (e, s, d) = (c.edge_order[0], c.node_map["a"], c.node_map["c"]);
        let src = Pin { node: s, side: Side::Left, port: (100.0, 121.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let dst = Pin { node: d, side: Side::Left, port: (100.0, 480.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let mut paths = vec![(e, vec![(100.0, 121.0), (56.0, 121.0), (56.0, 480.0), (100.0, 480.0)], src, dst)];
        let mut obstacles: Vec<Rect> = l.positions.values().map(|nl| Rect::of(nl).inflate(18.0)).collect();
        obstacles.push(Rect { x0: 56.0, y0: 300.0, x1: 130.0, y1: 320.0 });
        let borders = [((56.0, 300.0), (56.0, 600.0))];
        nudge(&mut paths, &obstacles, &borders, &[], &bare_router(&tokens), 16.0);
        let lane = tokens.channel_pitch();
        assert_eq!((paths[0].1[1].0, paths[0].1[2].0), (56.0 - lane, 56.0 - lane), "{:?}", paths[0].1);
    }

    #[test]
    fn a_z_between_two_faces_that_share_a_column_becomes_a_straight_line() {
        // a's bottom and c's top overlap from x=32 to 108; the Z's two ports, at 50
        // and 90, slide to their middle, 70, and the line between them is straight.
        let (c, l) = layout_of(&[("a", 0.0, 0.0), ("c", 20.0, 200.0)], &[("a", "c")]);
        let tokens = DesignTokens::default();
        let (e, s, d) = (c.edge_order[0], c.node_map["a"], c.node_map["c"]);
        let src = Pin { node: s, side: Side::Bottom, port: (50.0, 60.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let dst = Pin { node: d, side: Side::Top, port: (90.0, 200.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let mut paths = vec![(e, vec![(50.0, 60.0), (50.0, 130.0), (90.0, 130.0), (90.0, 200.0)], src, dst)];
        simplify_routes(&mut paths, &[], &[], &bare_router(&tokens), &c, &l);
        assert_eq!(paths[0].1, vec![(70.0, 60.0), (70.0, 200.0)]);
        assert_eq!((paths[0].2.port, paths[0].3.port), ((70.0, 60.0), (70.0, 200.0)));
    }

    #[test]
    fn a_z_whose_middle_is_taken_straightens_through_the_free_port() {
        // a's bottom already holds another port at x=40, a pitch (16) from the Z's
        // exit at 56; the ports' middle (50) is within that pitch, but c's top face is
        // free, so the line runs through a's port and c's slides to it.
        let (c, l) = layout_of(&[("a", 0.0, 0.0), ("b", 300.0, 0.0), ("c", 0.0, 200.0)], &[("a", "c"), ("a", "b")]);
        let tokens = DesignTokens::default();
        let (e, s, d) = (c.edge_order[0], c.node_map["a"], c.node_map["c"]);
        let src = Pin { node: s, side: Side::Bottom, port: (56.0, 60.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let dst = Pin { node: d, side: Side::Top, port: (44.0, 200.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let other = Pin { node: s, side: Side::Bottom, port: (40.0, 60.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let other_dst = Pin { node: c.node_map["b"], side: Side::Left, port: (300.0, 30.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let mut paths = vec![
            (e, vec![(56.0, 60.0), (56.0, 130.0), (44.0, 130.0), (44.0, 200.0)], src, dst),
            (c.edge_order[1], vec![(40.0, 60.0), (40.0, 90.0), (280.0, 90.0), (280.0, 30.0), (300.0, 30.0)], other, other_dst),
        ];
        simplify_routes(&mut paths, &[], &[], &bare_router(&tokens), &c, &l);
        assert_eq!(paths[0].1, vec![(56.0, 60.0), (56.0, 200.0)], "{:?}", paths[0].1);
    }

    #[test]
    fn a_jog_is_not_removed_onto_a_border() {
        // An 8px jog between two interior legs at x=90 and x=98, a border at x=70:
        // the later leg moved onto 90 would run 20px from the border, so the earlier
        // leg moves onto 98 instead.
        let (c, l) = layout_of(&[("a", 0.0, -60.0), ("c", 150.0, 200.0)], &[("a", "c")]);
        let (e, s, d) = (c.edge_order[0], c.node_map["a"], c.node_map["c"]);
        let src = Pin { node: s, side: Side::Bottom, port: (50.0, 0.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let dst = Pin { node: d, side: Side::Left, port: (150.0, 200.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let mut paths = vec![(e, vec![(50.0, 0.0), (50.0, 60.0), (90.0, 60.0), (90.0, 100.0), (98.0, 100.0), (98.0, 200.0), (150.0, 200.0)], src, dst)];
        let borders = [((70.0, 0.0), (70.0, 300.0))];
        remove_jogs(&mut paths, &[], &borders, &c, &l, &DesignTokens::default(), 16.0, 22.5);
        assert_eq!(paths[0].1, vec![(50.0, 0.0), (50.0, 60.0), (98.0, 60.0), (98.0, 200.0), (150.0, 200.0)]);
    }

    #[test]
    fn a_jog_is_not_removed_onto_the_gap_under_a_logo() {
        // An arrow with a 15px jog into the logo b, drawn at y 108..156 over its name:
        // straight at y=165 it would end under the logo, so it runs straight at y=150.
        let (mut c, mut l) = layout_of(&[("a", 0.0, 135.0), ("b", 300.0, 100.0)], &[("a", "b")]);
        let (e, s, d) = (c.edge_order[0], c.node_map["a"], c.node_map["b"]);
        c.graph[d].shape = Some("icon".into());
        l.positions.insert(d, NodeLayout { x: 300.0, y: 100.0, width: 80.0, height: 100.0 });
        let src = Pin { node: s, side: Side::Right, port: (120.0, 165.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let dst = Pin { node: d, side: Side::Left, port: (300.0, 150.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let mut paths = vec![(e, vec![(120.0, 165.0), (210.0, 165.0), (210.0, 150.0), (300.0, 150.0)], src, dst)];
        remove_jogs(&mut paths, &[], &[], &c, &l, &DesignTokens::default(), 16.0, 22.5);
        assert_eq!(paths[0].1, vec![(120.0, 150.0), (300.0, 150.0)]);
    }

    #[test]
    fn a_stair_takes_one_of_its_lines() {
        // a -> c runs down at x=90, steps 60px left at y=150, and runs on down at
        // x=30: too long for a jog, so the step stays unless both legs can share a
        // line. A box at x=20..40, y=140..250 blocks the later line (and the step's
        // own row); the earlier one is clear, so the route runs down at x=90 and
        // turns at y=300 instead.
        let (c, l) = layout_of(&[("a", 0.0, -60.0), ("c", -100.0, 400.0)], &[("a", "c")]);
        let tokens = DesignTokens::default();
        let (e, s, d) = (c.edge_order[0], c.node_map["a"], c.node_map["c"]);
        let src = Pin { node: s, side: Side::Bottom, port: (90.0, 0.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let dst = Pin { node: d, side: Side::Top, port: (-50.0, 400.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let stair = vec![(90.0, 0.0), (90.0, 60.0), (90.0, 150.0), (30.0, 150.0), (30.0, 300.0), (-50.0, 300.0), (-50.0, 400.0)];
        let mut paths = vec![(e, simplify(stair), src, dst)];
        let obstacles = [Rect { x0: 20.0, y0: 140.0, x1: 40.0, y1: 250.0 }];
        simplify_routes(&mut paths, &obstacles, &[], &bare_router(&tokens), &c, &l);
        assert_eq!(paths[0].1, vec![(90.0, 0.0), (90.0, 300.0), (-50.0, 300.0), (-50.0, 400.0)], "{:?}", paths[0].1);
    }

    #[test]
    fn a_leg_squeezed_between_a_groups_border_and_its_stub_steps_outside() {
        // a -> c leaves `a`'s left face inside a group whose left border (x = 70) is
        // 30px from the face: no lane fits between the stub and the border, so the
        // leg takes the lane outside the border instead of the corridor's middle.
        let (c, l) = layout_of(&[("a", 100.0, 100.0), ("c", 100.0, 500.0)], &[("a", "c")]);
        let tokens = DesignTokens::default();
        let (e, s, d) = (c.edge_order[0], c.node_map["a"], c.node_map["c"]);
        let src = Pin { node: s, side: Side::Left, port: (100.0, 121.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let dst = Pin { node: d, side: Side::Left, port: (100.0, 480.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let mut paths = vec![(e, vec![(100.0, 121.0), (74.0, 121.0), (74.0, 480.0), (100.0, 480.0)], src, dst)];
        let obstacles: Vec<Rect> = l.positions.values().map(|nl| Rect::of(nl).inflate(18.0)).collect();
        let group = Rect { x0: 70.0, y0: 50.0, x1: 400.0, y1: 600.0 };
        let borders = [((70.0, 50.0), (70.0, 600.0))];
        nudge(&mut paths, &obstacles, &borders, &[group], &bare_router(&tokens), 16.0);
        let lane = tokens.channel_pitch();
        assert_eq!((paths[0].1[1].0, paths[0].1[2].0), (70.0 - lane, 70.0 - lane), "{:?}", paths[0].1);
    }

    #[test]
    fn a_leg_in_a_corridor_too_narrow_for_lanes_sits_in_its_middle() {
        // Two borders 24px apart, the leg 8px from one of them: no spot is a full lane
        // off both, so it takes the middle, 12px off each.
        let (c, l) = layout_of(&[("a", 100.0, 100.0), ("c", 100.0, 500.0)], &[("a", "c")]);
        let tokens = DesignTokens::default();
        let (e, s, d) = (c.edge_order[0], c.node_map["a"], c.node_map["c"]);
        let src = Pin { node: s, side: Side::Left, port: (100.0, 121.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let dst = Pin { node: d, side: Side::Left, port: (100.0, 480.0), grid: (0, 0), cost: 0.0, room: 0.0 };
        let mut paths = vec![(e, vec![(100.0, 121.0), (60.0, 121.0), (60.0, 480.0), (100.0, 480.0)], src, dst)];
        let obstacles: Vec<Rect> = l.positions.values().map(|nl| Rect::of(nl).inflate(18.0)).collect();
        let borders = [((52.0, 0.0), (52.0, 600.0)), ((76.0, 0.0), (76.0, 600.0))];
        nudge(&mut paths, &obstacles, &borders, &[], &bare_router(&tokens), 16.0);
        assert_eq!((paths[0].1[1].0, paths[0].1[2].0), (64.0, 64.0), "{:?}", paths[0].1);
    }

    #[test]
    fn offset_target_takes_one_bend_from_the_side() {
        // Target well below-left (further down than across, so the diagram reads
        // top-to-bottom): leave the side, drop straight in — one bend.
        let (c, l) = layout_of(&[("a", 500.0, 100.0), ("b", 100.0, 700.0)], &[("a", "b")]);
        let plans = route_orthogonal(&c, &l, &DesignTokens::default());
        let p = plans.values().next().unwrap();
        assert_eq!(p.waypoints.len(), 1, "{p:?}");
        assert_eq!(p.dst_side, Side::Top);
    }

    #[test]
    fn routes_around_a_blocking_node() {
        let (c, l) = layout_of(&[("a", 100.0, 100.0), ("m", 100.0, 250.0), ("b", 100.0, 400.0)], &[("a", "b")]);
        let plans = route_orthogonal(&c, &l, &DesignTokens::default());
        let e = c.graph.edge_indices().next().unwrap();
        let p = &plans[&e];
        let m = &l.positions[&c.node_map["m"]];
        let src = crate::routing::port_point(&l.positions[&c.node_map["a"]], p.src_side, p.exit_port);
        let dst = crate::routing::port_point(&l.positions[&c.node_map["b"]], p.dst_side, p.entry_port);
        let mut pts = vec![src];
        pts.extend(&p.waypoints);
        pts.push(dst);
        for w in pts.windows(2) {
            let mid = ((w[0].0 + w[1].0) / 2.0, (w[0].1 + w[1].1) / 2.0);
            assert!(!Rect::of(m).strictly_contains(mid), "segment through blocker: {pts:?}");
        }
    }

    #[test]
    fn a_grid_offset_inflates_the_obstacles_the_search_keeps_clear_of() {
        // a and b side by side with a 60 px gap: a pin on a's right face stands the
        // clearance (24 px) out, 36 px short of b, outside b's inflated box, so the
        // arrow runs straight across. With the grid 16 px further out the pin sits
        // inside b's box and is dropped, and the search takes another face.
        let (c, l) = layout_of(&[("a", 100.0, 100.0), ("b", 280.0, 100.0)], &[("a", "b")]);
        let tokens = DesignTokens::default();
        assert!((tokens.stub_clearance() - 24.0).abs() < 1e-9);
        let side = |offset: f64| route_orthogonal_with(&c, &l, &tokens, &HashMap::new(), offset).values().next().unwrap().src_side;
        assert_eq!(side(0.0), Side::Right);
        assert_ne!(side(16.0), Side::Right);
    }

    #[test]
    fn explicit_port_sides_are_honoured() {
        let compiled = rdg_graph::build_graph(&DiagramPayload {
            nodes: ["a", "b"].iter().map(|id| NodeDef { id: (*id).into(), label: (*id).into(), ..Default::default() }).collect(),
            edges: vec![EdgeDef {
                from: "a".into(),
                to: "b".into(),
                source_port: Some("right".into()),
                target_port: Some("right".into()),
                ..Default::default()
            }],
            ..Default::default()
        })
        .unwrap();
        let mut positions = HashMap::new();
        positions.insert(compiled.node_map["a"], NodeLayout { x: 100.0, y: 100.0, width: 120.0, height: 60.0 });
        positions.insert(compiled.node_map["b"], NodeLayout { x: 100.0, y: 300.0, width: 120.0, height: 60.0 });
        let plans = route_orthogonal(&compiled, &LayoutResult { positions, ..Default::default() }, &DesignTokens::default());
        let p = plans.values().next().unwrap();
        assert_eq!((p.src_side, p.dst_side), (Side::Right, Side::Right));
    }

    #[test]
    fn two_parallel_edges_do_not_share_a_lane() {
        let (c, l) = layout_of(
            &[("a", 100.0, 100.0), ("b", 260.0, 100.0), ("c", 100.0, 400.0), ("d", 260.0, 400.0)],
            &[("a", "d"), ("b", "c")],
        );
        let plans = route_orthogonal(&c, &l, &DesignTokens::default());
        let hs: Vec<f64> = plans.values().filter_map(|p| p.waypoints.first().map(|w| w.1)).collect();
        if hs.len() == 2 {
            assert!((hs[0] - hs[1]).abs() > 1.0, "{plans:?}");
        }
    }

    // The search drops a move that its length and bends alone already lose with, and the heap
    // orders costs by their bits: both are right only while no weight is negative (docs
    // section 504).
    #[test]
    fn no_router_weight_is_negative() {
        let w = Weights::load();
        let all = [w.bend, w.cross, w.share, w.foreign, w.crowd, w.along_border, w.tight_border, w.along_node, w.off_centre, w.off_lane, w.excursion];
        assert!(all.iter().all(|v| *v >= 0.0), "{all:?}");
    }
}
