//! Compound layout for diagrams with visual groups (containers/swimlanes), nested to any
//! depth, flowing top-to-bottom or left-to-right.
//!
//! Groups are laid out inside-out. A group's content — its own nodes plus the boxes of
//! the groups nested in it (its *items*; an inner group counts as one item, wired to
//! whatever its nodes are wired to) — is layered along the flow like a small diagram of
//! its own, then padded into a box no narrower than its title.
//!
//! The top level — outermost groups, plus a borderless one-node unit for every
//! ungrouped node — is stacked in tiers by the flow between them, the way a person
//! arranges tiers: a group sits one tier below whatever feeds it, groups that call each
//! other both ways share a tier, a cycle through three or more drops its lightest link
//! and ranks as a chain (a pipeline with a feedback arrow), and a group that only
//! sends is pulled down to just above what it calls. Within a tier every unit slides
//! across the flow toward the nodes its edges connect to, and inside every group each
//! item slides toward its own neighbours, so arrows between tiers run short and
//! straight.
//!
//! One exception to the inside-out order: a child group that is a chain (three or
//! more items, one per layer) and sits alone in a layer narrower than a third of its
//! container's widest layer is laid out again as one layer across the flow, so a
//! column of three does not leave the room beside it empty (docs section 20).
//!
//! Everything is computed in a *flow frame* — `main` along the flow, `cross` across it —
//! so one implementation serves both directions: left-to-right is the same layout
//! transposed (a group's title row stays on top either way, see [`Frame::pad`]).

use crate::switches::{self, Topic};
use anyhow::Result;
use petgraph::stable_graph::NodeIndex;
use petgraph::visit::{EdgeRef, IntoEdgeReferences};
use std::collections::{HashMap, HashSet};

use rdg_graph::CompiledGraph;

use crate::groups::{Padding, group_min_width, group_padding, group_title_lines, title_clear_x};
use crate::sugiyama::order_through;
use crate::{LayoutConfig, LayoutDirection, LayoutResult, NodeLayout};

/// A tier may grow to this multiple of the widest single unit before the next unit
/// wraps onto a tier of its own (see also [`ROW_AREA_FACTOR`]).
const ROW_WIDTH_SLACK: f64 = 2.0;
/// A tier may also grow to the square root of this multiple of all units' area — a
/// landscape canvas (about 3:2) rather than a tall stack of one group per tier.
const ROW_AREA_FACTOR: f64 = 2.5;
/// Up to this many edges from one group to a sibling group (both fed by the same unit)
/// is a link drawn across the tier they share, not a reason to stack them.
const SIBLING_LINK_MAX: usize = 2;
/// A group whose items have no edges between them lays them out in a grid (rows of
/// about the square root of their count, landscape) from this many items up, instead of
/// one long row that would widen every tier.
const GRID_FROM: usize = 5;
/// Placement sweeps (units, then items within groups) — enough for positions to settle.
const SWEEPS: usize = 4;
use crate::fold::{FOLD_ASPECT, FOLD_MIN_TIERS};
/// A gap widened for crossing edge labels grows to at most this many group gaps.
const MAX_LABEL_GAP_FACTOR: f64 = 5.0;
/// A unit wired to units on at least this many tiers, that only answers its feeders
/// (a stores group every tier writes, an observability box every tier traces to), is
/// a *side column* beside those tiers rather than a tier of its own below them all —
/// else every arrow into it runs the height of the drawing round the outside.
const SIDE_MIN_RANKS: usize = 3;
/// …as long as it is not most of the drawing (a side column of the main body is not a
/// side column).
const SIDE_MAX_AREA: f64 = 0.35;

/// The author's layout hints for one set of items (see `DiagramPayload::same_rank`,
/// `NodeDef::rank`, `GroupDef::rank`).
#[derive(Debug, Default)]
struct RankHints {
    /// Pinned rank per item, by index.
    pinned: Vec<Option<usize>>,
    /// Lists of item indices that share a rank.
    same: Vec<Vec<usize>>,
    /// Per item, whether something outside the scope feeds it that nothing in the
    /// scope feeds back: the member a reader arrives at first. Empty = none.
    upstream: Vec<bool>,
    /// Per item, those outside feeders: two groups fed by one of them are siblings.
    fed_by: Vec<Vec<NodeIndex>>,
}

/// Something placed inside a group, or at the top level: a node, or an inner group's box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Item {
    Node(NodeIndex),
    Group(usize),
}

/// Maps real `(x, y)` / `(width, height)` pairs to flow-frame `(cross, main)` pairs —
/// and back, since it's the same swap.
#[derive(Debug, Clone, Copy)]
struct Frame {
    lr: bool,
}

impl Frame {
    fn swap(self, (a, b): (f64, f64)) -> (f64, f64) {
        if self.lr { (b, a) } else { (a, b) }
    }

    /// Real padding per frame side: `[cross before, cross after, main before, main after]`.
    /// The title row is always on top: across the flow when it runs left-to-right.
    fn pad(self, p: Padding) -> [f64; 4] {
        if self.lr { [p.top, p.bottom, p.left, p.right] } else { [p.left, p.right, p.top, p.bottom] }
    }
}

/// A long edge's reserved place in one layer it passes through: a zero-width dummy
/// that takes part in the ordering, so the layer's items are arranged around the edge
/// instead of across it, and the gutter it lands in is widened for it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Corridor {
    /// The edge's two items in this group (any rank order).
    a: Item,
    b: Item,
    /// The dummy sits before this many of the layer's items (0 = before the first,
    /// `len` = after the last).
    before: usize,
}

/// Where a corridor's gutter lies across the flow, given the layer's boxes in order
/// (`spans`): the middle of the gap it sits in, or just outside the row's ends.
fn corridor_x(spans: &[(f64, f64)], before: usize) -> f64 {
    match (before, spans.len()) {
        (_, 0) => 0.0,
        (0, _) => spans[0].0 - 1.0,
        (b, n) if b >= n => spans[n - 1].1 + 1.0,
        (b, _) => (spans[b - 1].1 + spans[b].0) / 2.0,
    }
}

/// A group's laid-out content and the box around it, in frame coordinates.
#[derive(Debug, Clone)]
struct Block {
    /// Outer size `(cross, main)`.
    size: (f64, f64),
    /// Where the content starts, relative to the box corner.
    inset: (f64, f64),
    /// Content extent `(cross, main)`.
    content: (f64, f64),
    /// Items per layer along the flow, each ordered across it.
    layers: Vec<Vec<Item>>,
    /// Item corners relative to the content origin.
    pos: HashMap<Item, (f64, f64)>,
    /// Extra left padding (part of `inset.0`) that keeps nodes fed from above clear
    /// of the title — reported to the renderer as `LayoutResult::group_title_shift`.
    title_shift: f64,
    /// Per layer, the long edges reserved a place through it (see [`Corridor`]).
    corridors: Vec<Vec<Corridor>>,
}

/// The layout under construction; every coordinate is in the flow frame.
struct Compound<'a> {
    compiled: &'a CompiledGraph,
    config: &'a LayoutConfig,
    /// Two containers fed from outside their scope were set side by side (set while
    /// arranging, behind a shared borrow).
    outside_siblings: std::cell::Cell<bool>,
    frame: Frame,
    node_size: HashMap<NodeIndex, (f64, f64)>,
    /// Laid-out groups; `None` for a group with nothing inside.
    blocks: Vec<Option<Block>>,
    /// Group holding each node directly.
    node_group: HashMap<NodeIndex, usize>,
    /// Corner of each top-level unit.
    top_pos: HashMap<Item, (f64, f64)>,
    /// Tier of each top-level unit, once the tiers are known (side columns have none).
    unit_row: HashMap<Item, usize>,
    /// Groups laid out as a portrait grid (side columns): a stack rather than a row.
    portrait: HashSet<usize>,
    /// Per group, the edges that want a lane straight through it this sweep, with the
    /// cross coordinate each wants (see `pass_through` in [`layout_compound_with`]).
    pass_requests: HashMap<usize, Vec<(NodeIndex, NodeIndex, f64)>>,
    /// Per group, the lanes opened for those edges: `(cross, main0, main1)` in frame
    /// coordinates (see [`Compound::open_pass_through`]).
    corridor_lines: HashMap<usize, Vec<(f64, f64, f64)>>,
    /// Groups laid out as one layer across the flow: a chain in a tier far narrower
    /// than the widest tier of its container (see `layout_group`).
    flat: HashSet<usize>,
    /// Groups whose title is split on demand (see `layout_group`).
    wrapped: HashSet<usize>,
    /// The last pass: an item nearly on a partner's line slides onto it (see
    /// [`snap_to_lines`]).
    snap: bool,
}

impl Compound<'_> {
    fn block(&self, g: usize) -> &Block {
        self.blocks[g].as_ref().expect("a group holding an item has a block")
    }

    fn size(&self, it: Item) -> (f64, f64) {
        match it {
            Item::Node(n) => self.node_size[&n],
            Item::Group(g) => self.block(g).size,
        }
    }

    fn container(&self, it: Item) -> Option<usize> {
        match it {
            Item::Node(n) => self.node_group.get(&n).copied(),
            Item::Group(g) => self.compiled.group_tree.parent[g],
        }
    }

    /// The item directly inside `scope` (the top level when `None`) that holds node `n`,
    /// or `None` when `n` is outside `scope`.
    fn item_in(&self, scope: Option<usize>, n: NodeIndex) -> Option<Item> {
        let mut it = Item::Node(n);
        loop {
            match self.container(it) {
                c if c == scope => return Some(it),
                Some(p) => it = Item::Group(p),
                None => return None,
            }
        }
    }

    /// The item directly inside `scope` that holds the node or group with this id.
    fn item_for_id(&self, scope: Option<usize>, id: &str) -> Option<Item> {
        if let Some(&n) = self.compiled.node_map.get(id) {
            return self.item_in(scope, n);
        }
        let g = self.compiled.groups.iter().position(|g| g.id == id)?;
        let mut it = Item::Group(g);
        loop {
            match self.container(it) {
                c if c == scope => return Some(it),
                Some(p) => it = Item::Group(p),
                None => return None,
            }
        }
    }

    /// The author's rank hints for `items` (inside `scope`): pinned ranks per item and
    /// the `same_rank` lists resolved to item indices.
    fn hints(&self, scope: Option<usize>, items: &[Item], index: &HashMap<Item, usize>) -> RankHints {
        let pinned = items
            .iter()
            .map(|it| match *it {
                Item::Node(n) => self.compiled.graph[n].rank.map(|r| r as usize),
                Item::Group(g) => self.compiled.groups[g].rank.map(|r| r as usize),
            })
            .collect();
        let same = self
            .compiled
            .same_rank
            .iter()
            .map(|ids| {
                let mut set: Vec<usize> = ids.iter().filter_map(|id| self.item_for_id(scope, id)).filter_map(|it| index.get(&it).copied()).collect();
                set.sort_unstable();
                set.dedup();
                set
            })
            .filter(|s| s.len() > 1)
            .collect();
        RankHints { pinned, same, upstream: Vec::new(), fed_by: Vec::new() }
    }

    fn corner(&self, it: Item) -> (f64, f64) {
        match self.container(it) {
            None => self.top_pos[&it],
            Some(g) => {
                let (o, b) = (self.corner(Item::Group(g)), self.block(g));
                let p = b.pos[&it];
                (o.0 + b.inset.0 + p.0, o.1 + b.inset.1 + p.1)
            }
        }
    }

    /// Whether node `n` can leave group `g`'s box straight along the flow — toward later
    /// layers when `onward`, earlier ones otherwise — i.e. sits on the box's exit layer
    /// at every level of nesting between it and `g`. Otherwise the arrow has to leave
    /// the box sideways and run down a gutter beside it.
    fn exits_straight(&self, g: usize, n: NodeIndex, onward: bool) -> bool {
        let mut it = Item::Node(n);
        loop {
            let Some(h) = self.container(it) else { return true };
            let layers = &self.block(h).layers;
            let edge = if onward { layers.last() } else { layers.first() };
            if !edge.is_some_and(|l| l.contains(&it)) {
                return false;
            }
            if h == g {
                return true;
            }
            it = Item::Group(h);
        }
    }

    /// How many nodes an item's arrows reach downstream, outside it.
    fn downstream(&self, it: Item) -> usize {
        let inside = |n: NodeIndex| match it {
            Item::Node(m) => n == m,
            Item::Group(g) => self.compiled.nodes_within(g).contains(&n),
        };
        let mut seen: HashSet<NodeIndex> = HashSet::new();
        let mut todo: Vec<NodeIndex> = self.compiled.graph.node_indices().filter(|&n| inside(n)).collect();
        while let Some(n) = todo.pop() {
            for m in self.compiled.graph.neighbors_directed(n, petgraph::Direction::Outgoing) {
                if !inside(m) && seen.insert(m) {
                    todo.push(m);
                }
            }
        }
        seen.len()
    }

    fn center(&self, n: NodeIndex) -> (f64, f64) {
        let (c, s) = (self.corner(Item::Node(n)), self.node_size[&n]);
        (c.0 + s.0 / 2.0, c.1 + s.1 / 2.0)
    }

    /// A node with one wire sits where that wire's other end puts it: its line neither
    /// holds an item nor draws one (see [`snap_to_lines`]).
    fn follower(&self, n: NodeIndex) -> bool {
        self.compiled.graph.neighbors_undirected(n).count() == 1
    }

    /// Where group `g`'s content starts.
    fn origin(&self, g: usize) -> (f64, f64) {
        let (o, b) = (self.corner(Item::Group(g)), self.block(g));
        (o.0 + b.inset.0, o.1 + b.inset.1)
    }

    /// Room a labelled edge needs *across* the flow, between two boxes side by side: the
    /// label's width top-to-bottom (it sits beside a vertical leg), its height left-to-right.
    fn label_across(&self, label: &str) -> f64 {
        let (w, h) = label_box(label, &self.config.tokens);
        if self.frame.lr { h } else { w }
    }

    /// Room a labelled edge needs *along* the flow, between two consecutive ranks:
    /// nothing top-to-bottom (labels sit beside the vertical leg), the label's width
    /// left-to-right (it sits above the horizontal leg crossing the gap).
    fn label_along(&self, label: &str) -> f64 {
        if self.frame.lr { label_box(label, &self.config.tokens).0 } else { 0.0 }
    }

    /// A label's own size plus a stub at each end and a little air.
    fn label_room(&self) -> f64 {
        2.0 * self.config.tokens.stub_clearance() + self.config.tokens.px(1.0)
    }

    /// Lays group `g`'s items out in layers along the flow and wraps them in its box.
    fn layout_group(&mut self, g: usize) {
        let mut items: Vec<Item> = self.compiled.group_nodes[g].iter().map(|&n| Item::Node(n)).collect();
        items.extend(self.compiled.group_tree.children(g).filter(|&c| self.blocks[c].is_some()).map(Item::Group));
        if items.is_empty() {
            return;
        }
        let (mut layers, mut pos, mut content, mut corridors) = self.arrange(g, &items);
        // A layer that is one chain group (every layer of its own one item, three or
        // more), narrower across the flow than a third of the group's widest layer,
        // leaves the room beside it empty: the chain is laid across instead.
        {
            let extent = |layer: &[Item]| layer.iter().map(|it| pos[it].0 + self.size(*it).0).fold(f64::NEG_INFINITY, f64::max) - layer.iter().map(|it| pos[it].0).fold(f64::INFINITY, f64::min);
            let widest = layers.iter().map(|l| extent(l)).fold(0.0, f64::max);
            let chains: Vec<usize> = layers
                .iter()
                .filter(|l| l.len() == 1 && extent(l) * 3.0 < widest)
                .filter_map(|l| match l[0] {
                    Item::Group(c) if !self.flat.contains(&c) && self.block(c).layers.len() >= 3 && self.block(c).layers.iter().all(|x| x.len() == 1) => Some(c),
                    _ => None,
                })
                .collect();
            if !chains.is_empty() {
                for c in chains {
                    self.flat.insert(c);
                    self.layout_group(c);
                }
                (layers, pos, content, corridors) = self.arrange(g, &items);
            }
        }
        let (w, h) = self.frame.swap(content);
        let group = &self.compiled.groups[g];
        let tokens = &self.config.tokens;
        // Top-to-bottom, an arrow dropping in from above onto a node in the top layer
        // must not cross the title: the content is shifted right until every such
        // node has an entry port past the title's end (real width is the cross axis
        // top-to-bottom; left-to-right arrows arrive from the side, under the title).
        // The shift for a title on one line or split onto two (the left padding is
        // the same either way); a split that saves at least a stub is taken.
        let mut title_shift = 0.0_f64;
        if !self.frame.lr {
            let left = self.frame.pad(group_padding(tokens, group, w, h, false))[0];
            let fed = layers.first().map_or(Vec::new(), |top| self.fed_items(g, top));
            let shift_for = |wrapped: bool| {
                let clear = title_clear_x(group, tokens, wrapped);
                fed.iter().map(|&it| clear - (left + pos[&it].0 + self.size(it).0 / 2.0 + self.title_reach(it))).fold(0.0, f64::max).round()
            };
            title_shift = shift_for(false);
            if title_shift > 0.0 && !self.wrapped.contains(&g) && group.label.trim().chars().count() >= 20 && group_title_lines(group, tokens, true).len() == 2 {
                let split = shift_for(true);
                if split + tokens.stub_clearance() <= title_shift {
                    self.wrapped.insert(g);
                    title_shift = split;
                }
            }
        }
        let wrapped = self.wrapped.contains(&g);
        let pad = self.frame.pad(group_padding(tokens, group, w, h, wrapped));
        let mut inset = (pad[0], pad[2]);
        let mut size = (content.0 + pad[0] + pad[1], content.1 + pad[2] + pad[3]);
        if !self.frame.lr {
            inset.0 += title_shift;
            size.0 += title_shift;
        }
        // At least as wide as the title, widened evenly so the content stays centred.
        let min_w = group_min_width(group, tokens, wrapped);
        let (width, start) = if self.frame.lr { (&mut size.1, &mut inset.1) } else { (&mut size.0, &mut inset.0) };
        if *width < min_w {
            *start += (min_w - *width) / 2.0;
            *width = min_w;
        }
        self.blocks[g] = Some(Block { size, inset, content, layers, pos, title_shift, corridors });
    }

    /// The `top` items of group `g` an edge enters from upstream: from outside the
    /// group, with nothing in the group sending back to where it came from (a group
    /// called both ways shares its tier and is entered from the side).
    /// How far right of an item's centre an arrow from above may still enter it: the
    /// far end of a tile's or logo's mark, the far port of a card (ports span the
    /// middle 84 % of a face), an inner group's middle. An arrow need only find one
    /// port past the title, not the whole face: the routers keep off the title text.
    /// (Demanding the whole face put 100-240 px of empty space left of the content
    /// under every long title.)
    fn title_reach(&self, it: Item) -> f64 {
        let reach = match it {
            Item::Node(n) => match crate::caption_mark(&self.compiled.graph[n], &self.config.tokens) {
                Some(mark) => mark / 2.0 - self.config.tokens.px(1.0),
                None => self.size(it).0 * 0.38,
            },
            Item::Group(_) => 0.0,
        };
        // Wide titles: the whole face past the title (the reach turns into a demand).
        if self.config.tight_titles { reach } else { -reach - 2.0 * self.config.tokens.px(1.0) }
    }

    fn fed_items(&self, g: usize, top: &[Item]) -> Vec<Item> {
        let within = |n: NodeIndex| self.item_in(Some(g), n).is_some();
        // The smallest scope holding both the group and `n`, and `n`'s item there.
        let source_item = |n: NodeIndex| {
            let mut scope = self.compiled.group_tree.parent[g];
            loop {
                if let Some(it) = self.item_in(scope, n) {
                    return (scope, it);
                }
                scope = scope.and_then(|s| self.compiled.group_tree.parent[s]);
            }
        };
        let mut fed: Vec<Item> = Vec::new();
        for e in self.compiled.graph.edge_references() {
            let (a, b) = (e.source(), e.target());
            if within(a) {
                continue;
            }
            let Some(it) = self.item_in(Some(g), b).filter(|it| top.contains(it)) else { continue };
            let (scope, from) = source_item(a);
            let answered = self.compiled.graph.edge_references().any(|r| within(r.source()) && !within(r.target()) && self.item_in(scope, r.target()) == Some(from));
            if !answered && !fed.contains(&it) {
                fed.push(it);
            }
        }
        fed
    }

    /// Layered arrangement of `items` inside group `g`: ranks by the edges between them,
    /// median ordering, each layer centred across the flow, gaps sized for the edges
    /// (and, left-to-right, their labels) crossing them.
    #[allow(clippy::type_complexity)]
    fn arrange(&self, g: usize, items: &[Item]) -> (Vec<Vec<Item>>, HashMap<Item, (f64, f64)>, (f64, f64), Vec<Vec<Corridor>>) {
        let index: HashMap<Item, usize> = items.iter().enumerate().map(|(i, &it)| (it, i)).collect();
        let mut edges: Vec<(Item, Item)> = Vec::new();
        let mut rank_edges: Vec<(Item, Item)> = Vec::new();
        let mut labels: Vec<(Item, Item, &str)> = Vec::new();
        // Members of a fan arrow turn onto a ladder rung whatever their ends line up.
        let mut ladders: std::collections::HashSet<(Item, Item)> = std::collections::HashSet::new();
        for e in self.compiled.graph.edge_references() {
            let (Some(a), Some(b)) = (self.item_in(Some(g), e.source()), self.item_in(Some(g), e.target())) else {
                continue;
            };
            if a != b {
                edges.push((a, b));
                if e.weight().set.is_some() {
                    ladders.insert((a, b));
                }
                if e.weight().constraint {
                    rank_edges.push((a, b));
                }
                if let Some(l) = e.weight().label.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
                    labels.push((a, b, l));
                }
            }
        }
        let is_group: Vec<bool> = items.iter().map(|it| matches!(it, Item::Group(_))).collect();
        let mut hints = self.hints(Some(g), items, &index);
        let fed_by: Vec<Vec<NodeIndex>> = items
            .iter()
            .map(|&it| {
                self.compiled
                    .graph
                    .edge_references()
                    .filter(|e| {
                        e.weight().constraint
                            && self.item_in(Some(g), e.target()) == Some(it)
                            && self.item_in(Some(g), e.source()).is_none()
                            && !self.compiled.graph.edge_references().any(|r| r.target() == e.source() && self.item_in(Some(g), r.source()).is_some())
                    })
                    .map(|e| e.source())
                    .collect()
            })
            .collect();
        hints.upstream = fed_by.iter().map(|f| !f.is_empty()).collect();
        if self.config.outside_siblings {
            hints.fed_by = fed_by;
        }
        let (mut rank, outside) = unit_ranks(items.len(), &rank_edges.iter().map(|(a, b)| (index[a], index[b])).collect::<Vec<_>>(), &is_group, &hints);
        if outside {
            self.outside_siblings.set(true);
        }
        let mut n_ranks = rank.iter().copied().max().map_or(0, |m| m + 1);
        // A chain laid across the flow: one layer, in the chain's order.
        if self.flat.contains(&g) {
            rank = vec![0; items.len()];
            n_ranks = 1;
        }
        // Unwired items (a tier of stores, a box of replicas): a landscape grid — or,
        // for a side column, a portrait one (a stack of one or two columns).
        let portrait = self.portrait.contains(&g);
        if n_ranks == 1 && edges.is_empty() && (items.len() >= GRID_FROM || (portrait && items.len() >= 2)) {
            let n = items.len();
            let cols = if portrait { ((n as f64 / 2.0).sqrt().floor() as usize).max(1) } else { n.div_ceil(n.div_ceil(((n as f64 * 2.0).sqrt()).ceil() as usize)) };
            let rows = n.div_ceil(cols);
            rank = (0..n).map(|i| i / cols).collect();
            n_ranks = rows;
        }
        let mut layers: Vec<Vec<Item>> = vec![Vec::new(); n_ranks];
        for (i, &it) in items.iter().enumerate() {
            layers[rank[i]].push(it);
        }
        // Long edges thread through the layers between their ends as dummies, so the
        // items are ordered around them and each gets a gutter of its own.
        let (ordered, through) = order_through(&layers, &edges, |it| rank[index[it]], false);
        let mut corridors: Vec<Vec<Corridor>> = through.into_iter().map(|cs| cs.into_iter().map(|(a, b, before)| Corridor { a, b, before }).collect()).collect();
        let mut layers = ordered;
        // Top-to-bottom the slot under the group's title is best taken by a top-layer
        // item nothing enters from above: a fed item there forces the whole content
        // right of the title (see `layout_group`), leaving an empty band under it.
        if !self.frame.lr {
            if let Some(top) = layers.first_mut() {
                let fed = self.fed_items(g, top);
                if top.first().is_some_and(|it| fed.contains(it)) {
                    if let Some(i) = top.iter().position(|it| !fed.contains(it)) {
                        let it = top.remove(i);
                        top.insert(0, it);
                        // The corridors keep their neighbours: one that sat before the
                        // moved item (or anything up to it) now has one more item ahead.
                        for c in corridors.first_mut().into_iter().flatten() {
                            if c.before > 0 && c.before <= i {
                                c.before += 1;
                            }
                        }
                    }
                }
            }
        }

        let rank_of = |it: &Item| rank[index[it]];
        // Where each item's centre falls across the flow with every layer packed from
        // the left — what `settle_group` then slides, keeping the order.
        let spacing = self.config.node_spacing as f64;
        let centre = |it: &Item| -> f64 {
            let li = &layers[rank_of(it)];
            let before: f64 = li.iter().take_while(|x| *x != it).map(|&x| self.size(x).0 + spacing).sum();
            before + self.size(*it).0 / 2.0
        };
        let mut gaps = crate::gaps::gaps_for_tracks_with(n_ranks, edges.iter().map(|(a, b)| ((rank_of(a), rank_of(b)), (centre(a), centre(b)), ladders.contains(&(*a, *b)))), self.config);
        for &(a, b, l) in &labels {
            let (ra, rb) = (rank_of(&a), rank_of(&b));
            if ra.abs_diff(rb) == 1 {
                let gap = &mut gaps[ra.min(rb)];
                *gap = gap.max(self.label_along(l) + self.label_room());
            }
        }

        // Gutters within each layer: the configured spacing, widened where the
        // corridors of the edges dropping through the layer landed.
        let cross_gaps: Vec<Vec<f64>> = layers
            .iter()
            .enumerate()
            .map(|(r, layer)| {
                let base = self.tier_gaps(layer);
                let mut spans = Vec::with_capacity(layer.len());
                let mut x = 0.0;
                for (i, &it) in layer.iter().enumerate() {
                    spans.push((x, x + self.size(it).0));
                    x += self.size(it).0 + base.get(i).copied().unwrap_or(0.0);
                }
                let through: Vec<f64> = corridors[r].iter().map(|c| corridor_x(&spans, c.before)).collect();
                let bordered: Vec<bool> = layer.iter().map(|it| matches!(it, Item::Group(_))).collect();
                gutters_for_through(&spans, &bordered, &through, &base, &self.config.tokens)
            })
            .collect();
        if switches::debug(Topic::Gutters) {
            let depths: Vec<f64> = layers.iter().map(|l| l.iter().map(|&it| self.size(it).1).fold(0.0, f64::max)).collect();
            eprintln!("group {} layers={} depths={depths:?} gaps={gaps:?}", self.compiled.groups[g].id, layers.len());
        }
        let cross_len = |r: usize| -> f64 { layers[r].iter().map(|&it| self.size(it).0).sum::<f64>() + cross_gaps[r].iter().sum::<f64>() };
        let widest = (0..layers.len()).map(cross_len).fold(0.0, f64::max);
        let mut pos = HashMap::new();
        let mut main = 0.0;
        for (r, layer) in layers.iter().enumerate() {
            let offsets = self.layer_offsets(layer);
            let depth = layer.iter().zip(&offsets).map(|(&it, o)| o + self.size(it).1).fold(0.0, f64::max);
            let mut cross = (widest - cross_len(r)) / 2.0;
            for (i, &it) in layer.iter().enumerate() {
                let c = self.size(it).0;
                pos.insert(it, (cross, main + offsets[i]));
                cross += c + cross_gaps[r].get(i).copied().unwrap_or(0.0);
            }
            main += depth + if r + 1 < n_ranks { gaps[r] } else { 0.0 };
        }
        (layers, pos, (widest, main), corridors)
    }

    /// From the top of an item to the middle of its drawn mark, if it is a captioned node.
    fn mark_middle(&self, it: Item) -> Option<f64> {
        match it {
            Item::Node(n) => crate::mark_middle(&self.compiled.graph[n], &self.config.tokens),
            Item::Group(_) => None,
        }
    }

    /// How far along the flow each item of a layer starts. Top-to-bottom the marks of
    /// captioned nodes (tiles, logos, flowchart markers) line up — their centres on one
    /// line, the way a row of icons reads — and a box starts level with the marks'
    /// tops; a node with a longer caption just hangs lower. Left-to-right every item is
    /// centred across its column, which centres its mark too.
    fn layer_offsets(&self, layer: &[Item]) -> Vec<f64> {
        if self.frame.lr || layer.iter().all(|&it| self.mark_middle(it).is_none()) {
            let depth = layer.iter().map(|&it| self.size(it).1).fold(0.0, f64::max);
            return layer.iter().map(|&it| (depth - self.size(it).1) / 2.0).collect();
        }
        let line = layer.iter().filter_map(|&it| self.mark_middle(it)).fold(0.0, f64::max);
        layer.iter().map(|&it| self.mark_middle(it).map_or(0.0, |m| line - m)).collect()
    }

    /// Refits group `g`'s box across the flow to where its items ended up: settling
    /// slides items toward their neighbours inside a box sized before the slide, which
    /// left an empty band on one side. The box keeps its place on the canvas (its
    /// corner moves by what was trimmed), the padding and the title rule are re-applied
    /// to the settled positions, and nothing inside moves.
    fn tighten_group(&mut self, g: usize) {
        let frame = self.frame;
        let tokens = &self.config.tokens;
        let group = &self.compiled.groups[g];
        let block = self.block(g);
        let items: Vec<Item> = block.pos.keys().copied().collect();
        let (lo, hi) = items.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &it| {
            let x = block.pos[&it].0;
            (lo.min(x), hi.max(x + self.size(it).0))
        });
        if !lo.is_finite() {
            return;
        }
        let content = (hi - lo, block.content.1);
        let (w, h) = frame.swap(content);
        let wrapped = self.wrapped.contains(&g);
        let pad = frame.pad(group_padding(tokens, group, w, h, wrapped));
        let mut inset0 = pad[0];
        let mut size0 = content.0 + pad[0] + pad[1];
        let mut title_shift = 0.0_f64;
        if !frame.lr {
            let clear = title_clear_x(group, tokens, wrapped);
            let fed = block.layers.first().map_or(Vec::new(), |top| self.fed_items(g, top));
            for it in fed {
                title_shift = title_shift.max(clear - (inset0 + block.pos[&it].0 - lo + self.size(it).0 / 2.0 + self.title_reach(it)));
            }
            title_shift = title_shift.max(0.0).round();
            inset0 += title_shift;
            size0 += title_shift;
        }
        if !frame.lr {
            let min_w = group_min_width(group, tokens, wrapped);
            if size0 < min_w {
                inset0 += (min_w - size0) / 2.0;
                size0 = min_w;
            }
        }
        if switches::debug(Topic::Gutters) {
            eprintln!("tighten {}: items {lo:.0}..{hi:.0} content {:.0} -> {:.0} inset {:.0} -> {inset0:.0} shift {title_shift:.0} size {:.0} -> {size0:.0}", group.id, block.content.0, content.0, block.inset.0, block.size.0);
        }
        // Items stay put on the canvas: the corner absorbs the trim and the new inset.
        let old_inset = block.inset.0;
        let delta = old_inset + lo - inset0;
        let block = self.blocks[g].as_mut().expect("tightened group has a block");
        for p in block.pos.values_mut() {
            p.0 -= lo;
        }
        block.content.0 = content.0;
        block.inset.0 = inset0;
        block.size.0 = size0;
        block.title_shift = title_shift;
        match self.compiled.group_tree.parent[g] {
            None => self.top_pos.get_mut(&Item::Group(g)).expect("top-level group placed").0 += delta,
            Some(parent) => self.blocks[parent].as_mut().expect("parent block").pos.get_mut(&Item::Group(g)).expect("child placed").0 += delta,
        }
    }

    /// Slides the items of every layer of group `g` across the flow toward their
    /// neighbours outside that layer, reordering them by where they want to be.
    /// Where a corridor of layer `li` of group `g` runs now, across the flow, on the
    /// canvas: the middle of its gutter between the layer's items as placed.
    fn corridor_at(&self, g: usize, li: usize, c: &Corridor) -> f64 {
        let block = self.block(g);
        let spans: Vec<(f64, f64)> = block.layers[li].iter().map(|&it| { let x = self.corner(it).0; (x, x + self.size(it).0) }).collect();
        corridor_x(&spans, c.before)
    }

    /// What a corridor in layer `li` wants to line up with: its edge's ends where they
    /// are adjacent layers, else the same edge's corridor in the neighbouring layer.
    fn corridor_target(&self, g: usize, li: usize, c: &Corridor) -> f64 {
        let block = self.block(g);
        let layer_of = |it: &Item| block.layers.iter().position(|l| l.contains(it));
        let mut sum = 0.0;
        let mut n = 0.0;
        for other in [li.checked_sub(1), Some(li + 1)].into_iter().flatten().filter(|&o| o < block.layers.len()) {
            let end = [c.a, c.b].into_iter().find(|it| layer_of(it) == Some(other));
            let x = match end {
                Some(Item::Node(nd)) => Some(self.center(nd).0),
                Some(it @ Item::Group(_)) => Some(self.corner(it).0 + self.size(it).0 / 2.0),
                None => block.corridors.get(other).and_then(|cs| cs.iter().find(|d| d.a == c.a && d.b == c.b)).map(|d| self.corridor_at(g, other, d)),
            };
            if let Some(x) = x {
                sum += x;
                n += 1.0;
            }
        }
        if n > 0.0 { sum / n } else { self.corridor_at(g, li, c) }
    }

    /// The gaps between a tier's neighbours: the sub-flow rule between two nodes, the
    /// node spacing beside a group (its border takes its own gutter).
    fn tier_gaps(&self, items: &[Item]) -> Vec<f64> {
        items
            .windows(2)
            .map(|w| match (w[0], w[1]) {
                (Item::Node(a), Item::Node(b)) => crate::sugiyama::sub_flow_gap(a, b, self.compiled, self.config),
                _ => f64::from(self.config.node_spacing),
            })
            .collect()
    }

    /// Settles every group, outermost first, then tightens them, innermost first (a
    /// tightened child shrinks its parent's content).
    fn settle_all(&mut self, outer_first: &[usize]) {
        for &g in outer_first {
            if self.blocks[g].is_some() {
                self.settle_group(g);
            }
        }
        for &g in outer_first.iter().rev() {
            if self.blocks[g].is_some() {
                self.tighten_group(g);
            }
        }
    }

    fn settle_group(&mut self, g: usize) {
        let origin = self.origin(g).0;
        let (content_cross, layer_count) = (self.block(g).content.0, self.block(g).layers.len());
        let requests = self.pass_requests.get(&g).cloned().unwrap_or_default();
        // The child that carries an item's chain on: of the next layer's items fed by
        // it alone, the one heading the most nodes downstream (ties: the first in
        // order). An item alone in its layer lines up over that child when the child's
        // row cannot move (it fills the group) or lines up over its own child in turn:
        // a chain settles on its widest row, each item above it over its child, each
        // below it under its parent (section 38).
        let (chain_child, over_child) = {
            let my_row = self
                .compiled
                .graph
                .node_indices()
                .find(|&n| self.item_in(Some(g), n).is_some())
                .and_then(|n| self.item_in(None, n))
                .and_then(|it| self.unit_row.get(&it).copied());
            let layer_of = |it: &Item| self.block(g).layers.iter().position(|l| l.contains(it));
            // An item's partners before it along the flow: in an earlier layer of the
            // group, or outside it on an earlier tier.
            let parents_of = |it: Item, li: usize| -> Vec<Item> {
                let mut v: Vec<Item> = Vec::new();
                for e in self.compiled.graph.edge_references() {
                    for (mine, theirs) in [(e.source(), e.target()), (e.target(), e.source())] {
                        if mine == theirs || self.item_in(Some(g), mine) != Some(it) {
                            continue;
                        }
                        let inside = self.item_in(Some(g), theirs);
                        let before = match inside.and_then(|t| layer_of(&t)) {
                            Some(l) => l < li,
                            None => {
                                let their_row = self.item_in(None, theirs).and_then(|u| self.unit_row.get(&u).copied());
                                matches!((my_row, their_row), (Some(m), Some(t)) if t < m)
                            }
                        };
                        if before {
                            v.push(inside.unwrap_or(Item::Node(theirs)));
                        }
                    }
                }
                v.sort();
                v.dedup();
                v
            };
            let mut chain_child: Vec<Option<Item>> = vec![None; layer_count];
            let mut over_child = vec![false; layer_count];
            for li in (0..layer_count.saturating_sub(1)).rev() {
                let layers = &self.block(g).layers;
                let [it] = layers[li][..] else { continue };
                let row = layers[li + 1].clone();
                let child = row.iter().copied().filter(|&c| parents_of(c, li + 1) == [it]).max_by_key(|&c| (self.downstream(c), std::cmp::Reverse(row.iter().position(|x| *x == c))));
                let Some(child) = child else { continue };
                // Among siblings the chain must be the main path: the child heads at
                // least two nodes and twice what the rest of the row heads together
                // (a near tie, or a one-node chain, is no spine to straighten).
                if row.len() > 1 {
                    let (mine, rest) = (self.downstream(child), row.iter().filter(|&&c| c != child).map(|&c| self.downstream(c)).sum::<usize>());
                    if mine < 2 || mine < 2 * rest {
                        continue;
                    }
                }
                let used = row.iter().map(|&c| self.size(c).0).sum::<f64>() + self.tier_gaps(&row).iter().sum::<f64>();
                chain_child[li] = Some(child);
                over_child[li] = used >= content_cross - 0.5 || over_child[li + 1];
                if switches::debug(Topic::Groups) {
                    let nm = |i: Item| match i { Item::Node(n) => self.compiled.graph[n].id.clone(), Item::Group(h) => format!("group {}", self.compiled.groups[h].id) };
                    let ds: Vec<String> = row.iter().map(|&c| format!("{}={}{}", nm(c), self.downstream(c), if parents_of(c, li + 1) == [it] { "" } else { "*" })).collect();
                    eprintln!("chain: group {} layer {li} {} over {} (row {:?}, row {:.0} of {:.0}, lines over: {})", self.compiled.groups[g].id, nm(it), nm(child), ds, used, content_cross, over_child[li]);
                }
            }
            (chain_child, over_child)
        };
        for (li, &lines_over) in over_child.iter().enumerate() {
            let layer = self.block(g).layers[li].clone();
            let own = self.block(g).corridors.get(li).cloned().unwrap_or_default();
            // An edge passing straight through the group wants the same place in
            // every layer: a corridor with that coordinate as its target, kept apart
            // from the group's own corridors (which are stored with the block).
            let n_own = own.len();
            let mut corridors = own;
            for &(a, b, x) in &requests {
                corridors.push(Corridor { a: Item::Node(a), b: Item::Node(b), before: 0 });
                let _ = x;
            }
            // The group's tier, found through any node inside it (a group of groups has
            // no node of its own).
            let my_row = self
                .compiled
                .graph
                .node_indices()
                .find(|&n| self.item_in(Some(g), n).is_some())
                .and_then(|n| self.item_in(None, n))
                .and_then(|it| self.unit_row.get(&it).copied());
            let layer_of = |it: &Item| self.block(g).layers.iter().position(|l| l.contains(it));
            // Per item, each partner outside the layer: the node, where this item's corner
            // would put its end straight across from it, and whether the partner lies
            // before the item along the flow (`Some(true)`), after it, or beside it.
            let mut pulls: HashMap<Item, Vec<(NodeIndex, f64, Option<bool>)>> = HashMap::new();
            let mut order_key: HashMap<Item, f64> = HashMap::new();
            for &it in &layer {
                let (mut cnt, mut centre_sum) = (0.0, 0.0);
                let item_cross = self.corner(it).0;
                let mut v = Vec::new();
                for e in self.compiled.graph.edge_references() {
                    for (mine, theirs) in [(e.source(), e.target()), (e.target(), e.source())] {
                        if mine == theirs || self.item_in(Some(g), mine) != Some(it) {
                            continue;
                        }
                        let inside = self.item_in(Some(g), theirs);
                        if inside.is_some_and(|t| layer.contains(&t)) {
                            continue;
                        }
                        let before = match inside.and_then(|t| layer_of(&t)) {
                            Some(l) => Some(l < li),
                            None => {
                                let their_row = self.item_in(None, theirs).and_then(|u| self.unit_row.get(&u).copied());
                                match (my_row, their_row) {
                                    (Some(m), Some(t)) if t != m => Some(t < m),
                                    _ => None,
                                }
                            }
                        };
                        let offset = self.center(mine).0 - item_cross;
                        v.push((theirs, self.center(theirs).0 - offset - origin, before));
                        centre_sum += self.center(theirs).0;
                        cnt += 1.0;
                    }
                }
                let cur = self.block(g).pos[&it].0;
                // Ordered by where the neighbours are (ties — siblings fed by one node —
                // keep their declared order).
                order_key.insert(it, if cnt > 0.0 { (centre_sum / cnt * 4.0).round() / 4.0 } else { origin + cur + self.size(it).0 / 2.0 });
                pulls.insert(it, v);
            }
            // The last pass moves nothing by its targets: each item slides onto a
            // partner's line it nearly stands on, the layer's gaps kept (section 50).
            if self.snap {
                let xs: Vec<f64> = layer.iter().map(|it| self.block(g).pos[it].0).collect();
                let widths: Vec<f64> = layer.iter().map(|&it| self.size(it).0).collect();
                let gaps: Vec<f64> = (1..layer.len()).map(|i| xs[i] - xs[i - 1] - widths[i - 1]).collect();
                let lines: Vec<Vec<f64>> = layer.iter().map(|it| pulls[it].iter().filter(|p| p.2.is_some() && !self.follower(p.0)).map(|p| p.1).collect()).collect();
                let xs = snap_to_lines(&widths, &xs, &gaps, &lines, f64::from(self.config.node_spacing), Some((0.0, content_cross)));
                let block = self.blocks[g].as_mut().expect("settled group has a block");
                for (it, x) in layer.iter().zip(xs) {
                    block.pos.get_mut(it).expect("layer item has a position").0 = x;
                }
                continue;
            }
            let mut sorted = layer;
            sorted.sort_by(|a, b| order_key[a].total_cmp(&order_key[b]).then(a.cmp(b)));
            // Placed by the offset-aware targets. An item alone in its layer with one
            // partner before it along the flow sits straight under that partner (the
            // arrow between them is a line, not a step; section 38); any other item goes
            // to the mean of all its partners' targets.
            let mut desired: HashMap<Item, (f64, f64)> = HashMap::new();
            for &it in &sorted {
                let v = &pulls[&it];
                let cur = self.block(g).pos[&it].0;
                let mut parents: Vec<NodeIndex> = v.iter().filter(|p| p.2 == Some(true)).map(|p| p.0).collect();
                parents.dedup();
                let over: Vec<f64> = if lines_over { v.iter().filter(|p| self.item_in(Some(g), p.0) == chain_child[li]).map(|p| p.1).collect() } else { Vec::new() };
                let d = if !over.is_empty() {
                    (over.iter().sum::<f64>() / over.len() as f64, v.len() as f64)
                } else if let ([parent], [_]) = (&parents[..], &sorted[..]) {
                    let under: Vec<f64> = v.iter().filter(|p| p.0 == *parent).map(|p| p.1).collect();
                    (under.iter().sum::<f64>() / under.len() as f64, v.len() as f64)
                } else if !v.is_empty() {
                    (v.iter().map(|p| p.1).sum::<f64>() / v.len() as f64, v.len() as f64)
                } else {
                    (cur, 0.05)
                };
                desired.insert(it, d);
            }
            // The corridors slot in by what they line up with, among the items as
            // sorted (an item's key is where its neighbours are, a corridor's where its
            // edge runs).
            let corridors: Vec<Corridor> = corridors
                .iter()
                .enumerate()
                .map(|(k, c)| {
                    let key = if k < n_own { self.corridor_target(g, li, c) } else { requests[k - n_own].2 };
                    Corridor { before: sorted.iter().take_while(|it| order_key[*it] <= key).count(), ..*c }
                })
                .collect();
            let widths: Vec<f64> = sorted.iter().map(|&it| self.size(it).0).collect();
            let want: Vec<f64> = sorted.iter().map(|it| desired[it].0).collect();
            let wts: Vec<f64> = sorted.iter().map(|it| desired[it].1).collect();
            // Edges dropping through this layer — from a layer above to one below, or
            // from outside the group past it — keep a lane each in the gutter they use.
            let mut through: Vec<f64> = Vec::new();
            for e in self.compiled.graph.edge_references() {
                let (a, b) = (e.source(), e.target());
                let (ia, ib) = (self.item_in(Some(g), a), self.item_in(Some(g), b));
                let passes = match (ia.and_then(|it| layer_of(&it)), ib.and_then(|it| layer_of(&it))) {
                    // Both inside: the layer's corridors cover it (see below).
                    (Some(_), Some(_)) => false,
                    (Some(l), None) | (None, Some(l)) => {
                        let outside = if ia.is_some() { b } else { a };
                        let their_row = self.item_in(None, outside).and_then(|it| self.unit_row.get(&it).copied());
                        match (my_row, their_row) {
                            (Some(mine), Some(theirs)) if theirs < mine => l > li,
                            (Some(mine), Some(theirs)) if theirs > mine => l < li,
                            _ => false,
                        }
                    }
                    _ => false,
                };
                if passes {
                    through.push((self.center(a).0 + self.center(b).0) / 2.0 - origin);
                }
            }
            let base = self.tier_gaps(&sorted);
            let mut spans = Vec::with_capacity(sorted.len());
            let mut x = 0.0;
            for (i, &w) in widths.iter().enumerate() {
                spans.push((x, x + w));
                x += w + base.get(i).copied().unwrap_or(0.0);
            }
            let start = sorted.first().map_or(0.0, |it| self.block(g).pos[it].0);
            let spans: Vec<(f64, f64)> = spans.iter().map(|&(a, b)| (a + start, b + start)).collect();
            // The group's own long edges take the gutter their corridor sits in.
            through.extend(corridors.iter().map(|c| corridor_x(&spans, c.before)));
            let bordered: Vec<bool> = sorted.iter().map(|it| matches!(it, Item::Group(_))).collect();
            let gaps = gutters_for_through(&spans, &bordered, &through, &base, &self.config.tokens);
            let used = widths.iter().sum::<f64>() + gaps.iter().sum::<f64>();
            let xs = place_in_order(&widths, &want, &wts, &gaps, Some((0.0, (content_cross - used).max(0.0))));
            let block = self.blocks[g].as_mut().expect("settled group has a block");
            for (it, x) in sorted.iter().zip(xs) {
                block.pos.get_mut(it).expect("layer item has a position").0 = x;
            }
            block.layers[li] = sorted;
            if li < block.corridors.len() {
                block.corridors[li] = corridors.into_iter().take(n_own).collect();
            }
        }
        if !requests.is_empty() && !self.snap {
            self.open_pass_through(g, &requests);
        }
    }

    /// Opens one straight band through every layer of group `g` for each edge that
    /// passes through it: wide enough for a lane with a stub's clearance on each side,
    /// at one cross coordinate for all layers (the rightmost left bound of the gutters
    /// the corridors sit in, past the title), moving the items beyond it outward where
    /// a layer's gutter is too narrow. The band is recorded for the router.
    fn open_pass_through(&mut self, g: usize, requests: &[(NodeIndex, NodeIndex, f64)]) {
        let clearance = self.config.tokens.stub_clearance();
        let lane = self.config.tokens.channel_pitch().max(10.0);
        let group_gap = self.config.tokens.group_gap();
        let width = 2.0 * clearance + 2.0 * lane;
        let origin = self.origin(g);
        let title_end = if self.frame.lr { f64::NEG_INFINITY } else { self.corner(Item::Group(g)).0 + title_clear_x(&self.compiled.groups[g], &self.config.tokens, self.wrapped.contains(&g)) };
        let mut lines = Vec::new();
        for &(_, _, x) in requests {
            let layer_count = self.block(g).layers.len();
            // Per layer: the gutter the band goes in (items before it / from it on)
            // and that gutter's clear bounds.
            let mut cuts: Vec<(usize, f64, f64)> = Vec::with_capacity(layer_count);
            for li in 0..layer_count {
                let layer = &self.block(g).layers[li];
                let before = layer.iter().filter(|&&it| self.corner(it).0 + self.size(it).0 / 2.0 < x).count();
                let pad = |it: Item| if matches!(it, Item::Group(_)) { lane * 1.25 } else { clearance };
                let left = before.checked_sub(1).map_or(f64::NEG_INFINITY, |i| { let it = layer[i]; self.corner(it).0 + self.size(it).0 + pad(it) });
                let right = layer.get(before).map_or(f64::INFINITY, |&it| self.corner(it).0 - pad(it));
                cuts.push((before, left, right));
            }
            let start = cuts.iter().map(|c| c.1).fold(title_end, f64::max).max(x - width / 2.0);
            let shifts: Vec<f64> = cuts.iter().map(|&(_, _, right)| (start + width - right).max(0.0)).collect();
            for li in 0..layer_count {
                if shifts[li] <= 0.0 {
                    continue;
                }
                let moved: Vec<Item> = self.block(g).layers[li][cuts[li].0..].to_vec();
                let block = self.blocks[g].as_mut().expect("group with a pass-through has a block");
                for it in moved {
                    block.pos.get_mut(&it).expect("layer item has a position").0 += shifts[li];
                }
            }
            let (y0, y1) = (origin.1, origin.1 + self.block(g).content.1);
            lines.push((start + width / 2.0, y0 - group_gap, y1 + group_gap));
            if switches::debug(Topic::Corridors) {
                eprintln!("pass-through {}: wanted {x:.0}, band {:.0}..{:.0}, shifts {:?}", self.compiled.groups[g].id, start, start + width, shifts.iter().map(|s| s.round()).collect::<Vec<_>>());
            }
        }
        self.corridor_lines.insert(g, lines);
    }
}

/// Widths of the gutters between boxes placed side by side (`spans` = each box's
/// `(start, end)` across the flow, in order) once the edges dropping *through* this row
/// get a lane each: `through` holds where each such edge would like to cross (the
/// middle of its two ends), and every one is charged to the nearest gutter — the one it
/// falls in, or the closest when it falls on a box. The gutters outside the row's ends
/// are free. A gutter beside a bordered box also keeps a lane's width off that border
/// (where a line would read as tracing it); beside a plain node a stub's clearance.
/// `base[i]` is the gutter's width without any of that (labels, configured spacing).
fn gutters_for_through(spans: &[(f64, f64)], bordered: &[bool], through: &[f64], base: &[f64], tokens: &crate::DesignTokens) -> Vec<f64> {
    let n = spans.len();
    if n < 2 {
        return base.to_vec();
    }
    let mut demand = vec![0usize; n - 1];
    for &x in through {
        if x <= spans[0].0 || x >= spans[n - 1].1 {
            continue;
        }
        let nearest = (1..n)
            .map(|i| {
                let (lo, hi) = (spans[i - 1].1, spans[i].0);
                let d = if x < lo { lo - x } else if x > hi { x - hi } else { 0.0 };
                (i - 1, d)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i);
        if let Some(i) = nearest {
            demand[i] += 1;
        }
    }
    let lane = tokens.channel_pitch();
    let side = |b: bool| if b { lane * 1.25 } else { tokens.stub_clearance() };
    if switches::debug(Topic::Gutters) {
        eprintln!("gutters: spans={spans:?} through={through:?} demand={demand:?}");
    }
    (0..n - 1)
        .map(|i| {
            if demand[i] == 0 {
                return base[i];
            }
            let lanes = (demand[i].min(crate::gaps::MAX_CHANNELS) as f64 + 1.0) * lane;
            base[i].max(lanes + side(bordered[i]) + side(bordered[i + 1]))
        })
        .collect()
}

/// Size of an edge label as the annotation pass will draw it: a long one-line label is
/// wrapped onto two lines (see `edge_label_wrap_chars`).
fn label_box(label: &str, tokens: &crate::DesignTokens) -> (f64, f64) {
    let font = tokens.edge_label_font_size;
    let mut lines = label.lines().count().max(1);
    let longest = label.lines().map(|l| l.chars().count()).max().unwrap_or(0);
    let mut w = tokens.widest(label.lines(), font, false);
    if lines == 1 && longest > tokens.edge_label_wrap_chars {
        let longest_word = label.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(0);
        w = (longest.div_ceil(2).max(longest_word) + 2) as f64 * tokens.char_width(font);
        lines = 2;
    }
    (w, lines as f64 * tokens.line_height(font) + 2.0)
}

/// Weighted isotonic placement of boxes in a fixed left-to-right order: minimises
/// `Σ weight·(x - desired)²` subject to box `i+1` starting at least `gaps[i]` after
/// box `i` ends (pool-adjacent-violators on gap-shifted coordinates), then clamps
/// into `[lo, hi]` (on the shifted axis, when bounds are given). Returns left edges.
pub(crate) fn place_in_order(widths: &[f64], desired: &[f64], weights: &[f64], gaps: &[f64], bounds: Option<(f64, f64)>) -> Vec<f64> {
    let n = widths.len();
    let mut prefix = vec![0.0; n];
    for i in 1..n {
        prefix[i] = prefix[i - 1] + widths[i - 1] + gaps[i - 1];
    }
    // Blocks of (weight sum, weighted target sum, count).
    let mut blocks: Vec<(f64, f64, usize)> = Vec::with_capacity(n);
    for i in 0..n {
        let w = weights[i].max(1e-6);
        blocks.push((w, w * (desired[i] - prefix[i]), 1));
        while blocks.len() >= 2 {
            let (w1, s1, c1) = blocks[blocks.len() - 1];
            let (w0, s0, c0) = blocks[blocks.len() - 2];
            if s0 / w0 > s1 / w1 {
                blocks.pop();
                *blocks.last_mut().unwrap() = (w0 + w1, s0 + s1, c0 + c1);
            } else {
                break;
            }
        }
    }
    let mut out = Vec::with_capacity(n);
    for (w, s, c) in blocks {
        let mut y = s / w;
        if let Some((lo, hi)) = bounds {
            y = y.clamp(lo, hi.max(lo));
        }
        for _ in 0..c {
            let i = out.len();
            out.push(y + prefix[i]);
        }
    }
    out
}

/// The last word on a row placed by [`place_in_order`]: an item standing less than
/// `spacing` off a line of its own (where a wire to a partner would run dead straight)
/// slides onto it, the items beside it moving over as far as the gaps need — unless
/// one of them stands on a line of its own, or the row would leave `extent`. Items
/// that would straighten the most wires go first, their nearest line first; an item
/// on a line stays. A reader sees a line that lines up or one that does not, not a
/// least-squares optimum, and a step shorter than a node spacing reads as a kink.
pub(crate) fn snap_to_lines(widths: &[f64], xs: &[f64], gaps: &[f64], lines: &[Vec<f64>], spacing: f64, extent: Option<(f64, f64)>) -> Vec<f64> {
    let mut xs = xs.to_vec();
    let on_line = |x: f64, lines: &[f64]| lines.iter().any(|l| (l - x).abs() < 0.5);
    // (wires straightened, distance, item, line) per candidate move.
    let mut moves: Vec<(usize, f64, usize, f64)> = Vec::new();
    for (i, ls) in lines.iter().enumerate() {
        if on_line(xs[i], ls) {
            continue;
        }
        // Only the line the item asked for: one wire, several to one line, or a fan
        // whose middle line is its mean. Packing took it off that line; a wide group
        // is not moved for one of its many wires.
        let wish = ls.iter().sum::<f64>() / ls.len() as f64;
        for &l in ls {
            let d = (l - xs[i]).abs();
            if d >= spacing || (l - wish).abs() > 0.5 {
                continue;
            }
            moves.push((ls.iter().filter(|m| (*m - l).abs() < 0.5).count(), d, i, l));
        }
    }
    moves.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
    for (_, _, i, l) in moves {
        if on_line(xs[i], &lines[i]) {
            continue;
        }
        let mut cand = xs.clone();
        cand[i] = l;
        for j in i + 1..cand.len() {
            cand[j] = cand[j].max(cand[j - 1] + widths[j - 1] + gaps[j - 1]);
        }
        for j in (0..i).rev() {
            cand[j] = cand[j].min(cand[j + 1] - gaps[j] - widths[j]);
        }
        let breaks = (0..cand.len()).any(|j| j != i && (cand[j] - xs[j]).abs() > 1e-6 && on_line(xs[j], &lines[j]));
        let out = extent.is_some_and(|(lo, hi)| cand.iter().zip(widths).any(|(&x, &w)| x < lo - 1e-6 || x + w > hi + 1e-6));
        if !breaks && !out {
            xs = cand;
        }
    }
    xs
}

/// Longest-path rank per unit over the unit graph, with mutually-reachable units
/// (strongly connected components) sharing one rank, and pure sources pulled down to
/// sit directly above the earliest unit they feed.
///
/// Two units wired both ways follow the majority: the direction with more edges ranks
/// them (a pipeline stage that writes four stores and reads one back sits *above* the
/// stores); a tie keeps them side by side on one tier, unless one of them is where a
/// reader arrives first (`RankHints::upstream`: a public subnet the WAF feeds, beside
/// the private one it feeds and is called back from), which then goes above.
///
/// Two *groups* fed by the same unit (sibling regions under one router, say), or by
/// one node outside the scope, stay side by side when only a light link (at most
/// [`SIBLING_LINK_MAX`] edges) runs from one to the other — a replication arrow
/// between regions is drawn across, not as a reason to stack the second region under
/// the first.
/// Returns the ranks and whether two groups were kept side by side by an outside feeder.
fn unit_ranks(n: usize, edges: &[(usize, usize)], is_group: &[bool], hints: &RankHints) -> (Vec<usize>, bool) {
    use petgraph::algo::tarjan_scc;
    use petgraph::graph::DiGraph;
    let mut count: HashMap<(usize, usize), usize> = HashMap::new();
    for &(a, b) in edges {
        *count.entry((a, b)).or_default() += 1;
    }
    // On a tie the pair sits side by side, unless one member is where a reader
    // arrives first (fed from outside the scope by something the scope does not
    // feed back): then it goes above, and the edges up to it lose the tie.
    let upstream = |u: usize| hints.upstream.get(u).copied().unwrap_or(false);
    let keeps_tie = |a: usize, b: usize| !(upstream(b) && !upstream(a));
    let edges: Vec<(usize, usize)> = edges
        .iter()
        .copied()
        .filter(|&(a, b)| count.get(&(b, a)).is_none_or(|&back| back < count[&(a, b)] || (back == count[&(a, b)] && keeps_tie(a, b))))
        .collect();
    let feeders = |u: usize| edges.iter().filter(move |&&(p, q)| q == u && p != u).map(|&(p, _)| p);
    // Fed by one unit of the scope, or by one node outside it (two regions under a
    // DNS that sits above their account).
    let fed_by = |u: usize| hints.fed_by.get(u).map_or(&[][..], |v| v.as_slice());
    let outside = |a: usize, b: usize| fed_by(a).iter().any(|p| fed_by(b).contains(p));
    let siblings = |a: usize, b: usize| outside(a, b) || feeders(a).any(|p| p != b && feeders(b).any(|q| q == p));
    let light = |a: usize, b: usize| is_group[a] && is_group[b] && count[&(a, b)] <= SIBLING_LINK_MAX;
    let by_outside = edges.iter().any(|&(a, b)| light(a, b) && outside(a, b));
    let mut edges: Vec<(usize, usize)> = edges.iter().copied().filter(|&(a, b)| !(light(a, b) && siblings(a, b))).collect();
    let graph_of = |edges: &[(usize, usize)]| {
        let mut g: DiGraph<(), ()> = DiGraph::new();
        let idx: Vec<_> = (0..n).map(|_| g.add_node(())).collect();
        for &(a, b) in edges {
            g.add_edge(idx[a], idx[b], ());
        }
        g
    };
    // A cycle through three or more units is a pipeline with a feedback arrow (servers
    // report to telemetry, which feeds the ranking that allocates the servers), not a
    // pair calling each other both ways: its lightest link is the feedback, dropped so
    // the rest ranks as a chain. Tied links drop the one into the earliest-declared
    // unit, the one the author put first.
    loop {
        let sccs = tarjan_scc(&graph_of(&edges));
        let Some(cycle) = sccs.iter().find(|c| c.len() >= 3) else { break };
        let inside = |u: usize| cycle.iter().any(|v| v.index() == u);
        let feedback = edges.iter().copied().filter(|&(a, b)| a != b && inside(a) && inside(b)).min_by_key(|&(a, b)| (count[&(a, b)], b, a)).expect("a cycle has links");
        edges.retain(|&e| e != feedback);
    }
    let edges = &edges[..];
    // tarjan_scc returns components in reverse topological order.
    let sccs = tarjan_scc(&graph_of(edges));
    let mut comp = vec![0usize; n];
    for (ci, c) in sccs.iter().enumerate() {
        for v in c {
            comp[v.index()] = ci;
        }
    }
    let nc = sccs.len();
    let mut preds: Vec<HashSet<usize>> = vec![HashSet::new(); nc];
    let mut succs: Vec<HashSet<usize>> = vec![HashSet::new(); nc];
    for &(a, b) in edges {
        let (ca, cb) = (comp[a], comp[b]);
        if ca != cb {
            preds[cb].insert(ca);
            succs[ca].insert(cb);
        }
    }
    let mut rank = vec![0usize; nc];
    for c in (0..nc).rev() {
        rank[c] = preds[c].iter().map(|&p| rank[p] + 1).max().unwrap_or(0);
    }
    for c in 0..nc {
        if preds[c].is_empty() {
            if let Some(m) = succs[c].iter().map(|&s| rank[s]).min() {
                // A group nothing feeds from above that is wired both ways with the
                // tier it feeds (an analytics box reading a store and writing another)
                // sits *beside* that tier, not in a tier of its own above it: a tier
                // of its own would sit across the main flow dropping into that tier.
                let mutual = sccs[c].iter().any(|v| {
                    let u = v.index();
                    // A back edge that was a tie and lost it no longer makes the pair mutual.
                    let back = |w: usize| if count.get(&(w, u)) == count.get(&(u, w)) { edges.contains(&(w, u)) } else { count.contains_key(&(w, u)) };
                    is_group[u] && succs[c].iter().any(|&sc| sccs[sc].iter().any(|w| back(w.index())))
                });
                rank[c] = if mutual { m } else { m.saturating_sub(1) };
            }
        }
    }
    let mut rank: Vec<usize> = (0..n).map(|u| rank[comp[u]]).collect();
    // A `same_rank` list whose members feed one another (a path from one to another)
    // cannot be levelled: levelling pushes the fed member to the feeder's rank, the
    // edge pushes it down again, and so on to the cap — a group once came out with
    // nineteen empty layers. Such a list is ignored (--check warns).
    let reaches = |from: usize, to: usize| -> bool {
        let mut seen = vec![false; n];
        let mut stack = vec![from];
        while let Some(u) = stack.pop() {
            if u == to {
                return true;
            }
            if u < n && !std::mem::replace(&mut seen[u], true) {
                stack.extend(edges.iter().filter(|&&(a, _)| a == u).map(|&(_, b)| b));
            }
        }
        false
    };
    let same: Vec<&Vec<usize>> = hints.same.iter().filter(|set| !set.iter().any(|&u| set.iter().any(|&v| u != v && reaches(u, v)))).collect();
    // Author's hints: pinned ranks hold, `same_rank` lists level to their deepest
    // member, and whatever either feeds is pushed down again until nothing moves.
    let pinned: Vec<Option<usize>> = (0..n).map(|u| hints.pinned.get(u).copied().flatten()).collect();
    if pinned.iter().any(Option::is_some) || !same.is_empty() {
        for (u, p) in pinned.iter().enumerate() {
            if let Some(r) = p {
                rank[u] = *r;
            }
        }
        for _ in 0..(n + same.len() + 2) {
            let mut changed = false;
            for &(a, b) in edges {
                if comp[a] != comp[b] && pinned[b].is_none() && rank[b] < rank[a] + 1 {
                    rank[b] = rank[a] + 1;
                    changed = true;
                }
            }
            for set in &same {
                let m = set.iter().filter_map(|&u| rank.get(u)).copied().max().unwrap_or(0);
                for &u in set.iter() {
                    if u < n && rank[u] != m {
                        rank[u] = m;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }
    (rank, by_outside)
}

/// Tiered placement for diagrams with visual groups — see the module docs.
/// Lays the diagram out with the tier width that makes it squarest: the default
/// budget first, then wider tiers when the result is tall and narrower when it is
/// wide, keeping whichever aspect lies closest to 1 (ties keep the default). A
/// reader sees a square more easily than a strip, and so does a page.
pub(crate) fn layout_compound(compiled: &CompiledGraph, config: &LayoutConfig) -> Result<LayoutResult> {
    let aspect = |r: &LayoutResult| -> f64 {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for nl in r.positions.values() {
            x0 = x0.min(nl.x);
            y0 = y0.min(nl.y);
            x1 = x1.max(nl.x + nl.width);
            y1 = y1.max(nl.y + nl.height);
        }
        if x1 > x0 && y1 > y0 { ((x1 - x0) / (y1 - y0)).ln().abs() } else { 0.0 }
    };
    let base = layout_compound_with(compiled, config, 1.0)?;
    let mut best = (aspect(&base), base);
    if best.0 < 0.4_f64.ln().abs() {
        return Ok(best.1);
    }
    // Tall (more height than width along the page) wants wider tiers; wide wants
    // narrower ones. The frame decides which way "wider tiers" goes.
    let tall = {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for nl in best.1.positions.values() {
            x0 = x0.min(nl.x);
            y0 = y0.min(nl.y);
            x1 = x1.max(nl.x + nl.width);
            y1 = y1.max(nl.y + nl.height);
        }
        (y1 - y0) > (x1 - x0)
    };
    let lr = config.direction == LayoutDirection::LeftToRight;
    // Top-to-bottom a tall page needs wider tiers; left-to-right the tiers run down
    // the page, so a tall page needs narrower ones.
    let scales: &[f64] = if tall != lr { &[1.5, 2.2, 3.2] } else { &[0.7, 0.5, 0.35] };
    for &k in scales {
        let r = layout_compound_with(compiled, config, k)?;
        let a = aspect(&r);
        if a + 1e-9 < best.0 {
            best = (a, r);
        } else {
            break;
        }
    }
    Ok(best.1)
}

fn layout_compound_with(compiled: &CompiledGraph, config: &LayoutConfig, budget_scale: f64) -> Result<LayoutResult> {
    let frame = Frame { lr: config.direction == LayoutDirection::LeftToRight };
    let node_size = compiled.graph.node_indices().map(|n| (n, frame.swap(crate::layout_node_size(compiled, n, config)))).collect();
    let node_group = (0..compiled.groups.len()).flat_map(|g| compiled.group_nodes[g].iter().map(move |&n| (n, g))).collect();
    let mut c = Compound { compiled, config, frame, node_size, blocks: vec![None; compiled.groups.len()], node_group, top_pos: HashMap::new(), unit_row: HashMap::new(), portrait: HashSet::new(), pass_requests: HashMap::new(), corridor_lines: HashMap::new(), flat: HashSet::new(), wrapped: HashSet::new(), outside_siblings: std::cell::Cell::new(false), snap: false };
    let outer_first = compiled.group_tree.outer_first();
    for &g in outer_first.iter().rev() {
        c.layout_group(g);
    }

    // --- Top-level units: outermost groups, then ungrouped nodes --------------------
    let mut units: Vec<Item> = outer_first
        .iter()
        .filter(|&&g| compiled.group_tree.parent[g].is_none() && c.blocks[g].is_some())
        .map(|&g| Item::Group(g))
        .collect();
    let mut ungrouped: Vec<NodeIndex> = compiled.graph.node_indices().filter(|n| !c.node_group.contains_key(n)).collect();
    ungrouped.sort();
    units.extend(ungrouped.into_iter().map(Item::Node));
    let nu = units.len();
    let unit_index: HashMap<Item, usize> = units.iter().enumerate().map(|(i, &u)| (u, i)).collect();
    let unit_of: HashMap<NodeIndex, usize> =
        compiled.graph.node_indices().map(|n| (n, unit_index[&c.item_in(None, n).expect("every node is in a top-level unit")])).collect();
    let bordered = |u: usize| matches!(units[u], Item::Group(_));
    let (gap_cross, gap_main) = frame.swap((config.group_gap_x, config.group_gap_y));

    // Cross-unit edges, node level (for positions) and unit level (for ranks), and the
    // room each labelled one needs across / along the flow.
    let mut cross_all: Vec<(NodeIndex, NodeIndex)> = Vec::new();
    let mut unit_edges: Vec<(usize, usize)> = Vec::new();
    let mut labelled: Vec<(usize, usize, f64, f64)> = Vec::new();
    for e in compiled.graph.edge_references() {
        let (a, b) = (e.source(), e.target());
        let (ua, ub) = (unit_of[&a], unit_of[&b]);
        if ua == ub {
            continue;
        }
        cross_all.push((a, b));
        if e.weight().constraint {
            unit_edges.push((ua, ub));
        }
        if let Some(l) = e.weight().label.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
            labelled.push((ua, ub, c.label_across(l), c.label_along(l)));
        }
    }
    let is_group: Vec<bool> = (0..nu).map(bordered).collect();
    let hints = c.hints(None, &units, &unit_index);
    let (rank, _) = unit_ranks(nu, &unit_edges, &is_group, &hints);

    // --- Side columns: sinks wired to many tiers hang beside them ------------------
    let landscape: Vec<(f64, f64)> = units.iter().map(|&u| c.size(u)).collect();
    let total_area: f64 = landscape.iter().map(|s| s.0 * s.1).sum();
    let hinted = |u: usize| hints.pinned.get(u).is_some_and(Option::is_some) || hints.same.iter().any(|s| s.contains(&u));
    let is_side: Vec<bool> = (0..nu)
        .map(|u| {
            if hinted(u) || landscape[u].0 * landscape[u].1 > SIDE_MAX_AREA * total_area {
                return false;
            }
            let ins: HashSet<usize> = cross_all.iter().map(|(a, b)| (unit_of[a], unit_of[b])).filter(|&(a, b)| b == u && a != u).map(|(a, _)| a).collect();
            let outs: HashSet<usize> = cross_all.iter().map(|(a, b)| (unit_of[a], unit_of[b])).filter(|&(a, b)| a == u && b != u).map(|(_, b)| b).collect();
            let ranks: HashSet<usize> = ins.iter().chain(&outs).map(|&v| rank[v]).collect();
            // Only answers its feeders (a store read back, a dashboard queried), and
            // for a lone node, a hub of at least three.
            ranks.len() >= SIDE_MIN_RANKS && outs.is_subset(&ins) && (is_group[u] || ins.len() >= SIDE_MIN_RANKS)
        })
        .collect();
    let is_side: Vec<bool> = if !config.side_columns || is_side.iter().filter(|&&s| !s).count() < 2 { vec![false; nu] } else { is_side };
    for u in (0..nu).filter(|&u| is_side[u]) {
        if let Item::Group(g) = units[u] {
            c.portrait.insert(g);
            c.layout_group(g);
        }
        if switches::debug(Topic::Side) {
            eprintln!("side column: {}", match units[u] { Item::Node(n) => compiled.graph[n].id.clone(), Item::Group(g) => format!("[{}]", compiled.groups[g].id) });
        }
    }
    let unit_size: Vec<(f64, f64)> = units.iter().map(|&u| c.size(u)).collect();
    let usize_of = |u: usize| unit_size[u];
    // The tiers are built from the main units alone; the edges into side columns are
    // routed across to them afterwards.
    let cross: Vec<(NodeIndex, NodeIndex)> = cross_all.iter().copied().filter(|(a, b)| !is_side[unit_of[a]] && !is_side[unit_of[b]]).collect();

    // --- Tiers: one per rank, wrapped when too wide ------------------------------
    let max_w = (0..nu).filter(|&u| !is_side[u]).map(|u| usize_of(u).0).fold(0.0, f64::max);
    let area: f64 = (0..nu).filter(|&u| !is_side[u]).map(|u| usize_of(u).0 * usize_of(u).1).sum();
    // Always room for two of the widest units side by side.
    let row_budget = (max_w * ROW_WIDTH_SLACK + gap_cross).max((area * ROW_AREA_FACTOR).sqrt()) * budget_scale;
    let max_rank = rank.iter().copied().max().unwrap_or(0);
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for r in 0..=max_rank {
        let mut members: Vec<usize> = (0..nu).filter(|&u| rank[u] == r && !is_side[u]).collect();
        if members.is_empty() {
            continue;
        }
        // Keep the units most tied to the tiers above; wrap the rest below them.
        let from_above = |u: usize| unit_edges.iter().filter(|&&(a, b)| b == u && rank[a] < r).count();
        members.sort_by_key(|&u| (std::cmp::Reverse(from_above(u)), u));
        let mut row: Vec<usize> = Vec::new();
        let mut w = 0.0;
        for u in members {
            let add = if row.is_empty() { usize_of(u).0 } else { gap_cross + usize_of(u).0 };
            if !row.is_empty() && w + add > row_budget {
                row.sort_unstable();
                rows.push(std::mem::take(&mut row));
                w = usize_of(u).0;
            } else {
                w += add;
            }
            row.push(u);
        }
        row.sort_unstable();
        rows.push(row);
    }
    let mut row_of = vec![usize::MAX; nu];
    for (ri, row) in rows.iter().enumerate() {
        for &u in row {
            row_of[u] = ri;
            c.unit_row.insert(units[u], ri);
        }
    }

    // --- Across the flow ------------------------------------------------------------
    for row in &rows {
        let mut x = 0.0;
        for &u in row {
            c.top_pos.insert(units[u], (x, 0.0));
            x += usize_of(u).0 + gap_cross;
        }
    }
    for u in (0..nu).filter(|&u| is_side[u]) {
        c.top_pos.insert(units[u], (0.0, 0.0));
    }
    // Long edges between tiers thread through the tiers between as corridors (see
    // [`Corridor`]): a zero-width slot in each, ordered with the units and given a
    // gutter of its own, so the arrow drops straight through instead of round.
    #[derive(Clone)]
    struct TopCorridor {
        a: NodeIndex,
        b: NodeIndex,
        before: usize,
        /// The group of this tier the edge runs straight through instead of a gutter.
        through: Option<usize>,
    }
    let row_spans = |c: &Compound, rows: &[Vec<usize>], ri: usize| -> Vec<(f64, f64)> {
        rows[ri].iter().map(|&u| { let x = c.top_pos[&units[u]].0; (x, x + usize_of(u).0) }).collect()
    };
    let mut top_corridors: Vec<Vec<TopCorridor>> = vec![Vec::new(); rows.len()];
    for &(a, b) in &cross {
        let (ra, rb) = (row_of[unit_of[&a]], row_of[unit_of[&b]]);
        if ra.abs_diff(rb) < 2 {
            continue;
        }
        let mid = (c.center(a).0 + c.center(b).0) / 2.0;
        for r in ra.min(rb) + 1..ra.max(rb) {
            let before = rows[r].iter().filter(|&&u| c.top_pos[&units[u]].0 + usize_of(u).0 / 2.0 < mid).count();
            top_corridors[r].push(TopCorridor { a, b, before, through: None });
        }
    }
    for sweep in 0..SWEEPS {
        // Units: forward, then back; the first pass only looks at tiers already settled.
        let order: Vec<usize> = if sweep % 2 == 0 { (0..rows.len()).collect() } else { (0..rows.len()).rev().collect() };
        c.pass_requests.clear();
        for &ri in &order {
            let settled = |other: usize| {
                if sweep == 0 { row_of[other] < ri } else if sweep == 1 { row_of[other] > ri } else { true }
            };
            // Two targets per unit: where its *neighbours* are (the order across the
            // tier — so two groups fed by one node tie exactly and keep their declared
            // order), and where its corner would put each wired node straight across from
            // its partner (the position within that order).
            let mut desired_sum: HashMap<usize, (f64, f64)> = HashMap::new();
            let mut order_sum: HashMap<usize, (f64, f64)> = HashMap::new();
            for &(a, b) in &cross {
                for (mine, theirs) in [(a, b), (b, a)] {
                    let (um, ut) = (unit_of[&mine], unit_of[&theirs]);
                    if row_of[um] != ri || !settled(ut) || (row_of[ut] == ri && sweep < 2) {
                        continue;
                    }
                    let offset = c.center(mine).0 - c.top_pos[&units[um]].0;
                    let e = desired_sum.entry(um).or_insert((0.0, 0.0));
                    e.0 += c.center(theirs).0 - offset;
                    e.1 += 1.0;
                    let o = order_sum.entry(um).or_insert((0.0, 0.0));
                    o.0 += c.center(theirs).0;
                    o.1 += 1.0;
                }
            }
            let mut row = rows[ri].clone();
            let desired: HashMap<usize, (f64, f64)> = row
                .iter()
                .map(|&u| match desired_sum.get(&u) {
                    Some(&(s, w)) => (u, (s / w, w)),
                    None => (u, (c.top_pos[&units[u]].0, 0.05)),
                })
                .collect();
            let order_key = |u: usize| match order_sum.get(&u) {
                Some(&(s, w)) => (s / w * 4.0).round() / 4.0,
                None => c.top_pos[&units[u]].0 + usize_of(u).0 / 2.0,
            };
            row.sort_by(|&a, &b| order_key(a).total_cmp(&order_key(b)).then(a.cmp(&b)));
            // Then swap neighbours while that removes crossings with the settled tiers
            // (a wide group's barycentre can put a narrow one on the far side of edges
            // it then has to cross).
            let crossings = |row: &[usize]| -> usize {
                let idx: HashMap<usize, usize> = row.iter().enumerate().map(|(i, &u)| (u, i)).collect();
                let mut ends: Vec<(usize, usize, f64)> = Vec::new();
                for &(a, b) in &cross {
                    for (mine, theirs) in [(a, b), (b, a)] {
                        let (um, ut) = (unit_of[&mine], unit_of[&theirs]);
                        if row_of[um] != ri || !settled(ut) || row_of[ut] == ri {
                            continue;
                        }
                        ends.push((row_of[ut], idx[&um], c.center(theirs).0));
                    }
                }
                let mut n = 0;
                for i in 0..ends.len() {
                    for j in i + 1..ends.len() {
                        let ((ra, ia, xa), (rb, ib, xb)) = (ends[i], ends[j]);
                        if ra == rb && ia != ib && (xa - xb).abs() > 0.5 && ((ia < ib) != (xa < xb)) {
                            n += 1;
                        }
                    }
                }
                n
            };
            // Edges between two units of this tier that would point against the
            // reading direction (right to left): the flow should run one way.
            let backwards = |row: &[usize]| -> usize {
                let idx: HashMap<usize, usize> = row.iter().enumerate().map(|(i, &u)| (u, i)).collect();
                cross
                    .iter()
                    .filter(|(a, b)| {
                        let (ua, ub) = (unit_of[a], unit_of[b]);
                        ua != ub && row_of[ua] == ri && row_of[ub] == ri && idx[&ua] > idx[&ub]
                    })
                    .count()
            };
            let cost = |row: &[usize]| 4 * crossings(row) + backwards(row);
            for _ in 0..4 {
                let mut improved = false;
                for k in 0..row.len().saturating_sub(1) {
                    let before = cost(&row);
                    if before == 0 {
                        break;
                    }
                    row.swap(k, k + 1);
                    if cost(&row) < before {
                        improved = true;
                    } else {
                        row.swap(k, k + 1);
                    }
                }
                if !improved {
                    break;
                }
            }
            let widths: Vec<f64> = row.iter().map(|&u| usize_of(u).0).collect();
            let want: Vec<f64> = row.iter().map(|&u| desired[&u].0).collect();
            let wts: Vec<f64> = row.iter().map(|&u| desired[&u].1).collect();
            // A gap crossed by labelled edges must fit the widest label beside its arrow.
            let gaps: Vec<f64> = (1..row.len())
                .map(|i| {
                    let (left, right) = (&row[..i], &row[i..]);
                    labelled
                        .iter()
                        .filter(|&&(a, b, _, _)| (left.contains(&a) && right.contains(&b)) || (left.contains(&b) && right.contains(&a)))
                        .map(|&(_, _, across, _)| across + c.label_room())
                        .fold(gap_cross, f64::max)
                        .min(gap_cross * MAX_LABEL_GAP_FACTOR)
                })
                .collect();
            // Edges with an end above this tier and one below drop through it: a lane
            // each in the gutter their corridor sits in (below, once the spans are known).
            // So do edges that start or end in a group of this tier at a node the box
            // won't let out straight along the flow: they leave it sideways and run down
            // a gutter beside it.
            let mut through: Vec<f64> = Vec::new();
            for &(a, b) in &cross {
                let (ra, rb) = (row_of[unit_of[&a]], row_of[unit_of[&b]]);
                if ra.min(rb) < ri && ra.max(rb) > ri {
                    continue;
                }
                for (mine, theirs, onward) in [(a, b, rb > ra), (b, a, ra > rb)] {
                    let um = unit_of[&mine];
                    if row_of[um] != ri || row_of[unit_of[&theirs]] == ri {
                        continue;
                    }
                    if let Item::Group(g) = units[um] {
                        if !c.exits_straight(g, mine, onward) {
                            through.push(c.center(mine).0);
                        }
                    }
                }
            }
            if switches::debug(Topic::Gutters) {
                let names: Vec<String> = row.iter().map(|&u| match units[u] { Item::Node(n) => compiled.graph[n].id.clone(), Item::Group(g) => format!("[{}]", compiled.groups[g].id) }).collect();
                eprintln!("row {ri} sweep {sweep}: {names:?}");
            }
            let mut spans = Vec::with_capacity(row.len());
            let mut x = 0.0;
            for (i, &w) in widths.iter().enumerate() {
                spans.push((x, x + w));
                x += w + gaps.get(i).copied().unwrap_or(0.0);
            }
            // Spans in the row's current frame, so the through points compare to them.
            let shift = c.top_pos[&units[row[0]]].0;
            let spans: Vec<(f64, f64)> = spans.iter().map(|&(a, b)| (a + shift, b + shift)).collect();
            // Each corridor slots in by what it lines up with: its edge's end in the
            // neighbouring tier, or the same edge's corridor there; it then takes the
            // gutter at that place in the row as sorted.
            let centres: Vec<f64> = row.iter().map(|&u| c.top_pos[&units[u]].0 + usize_of(u).0 / 2.0).collect();
            for k in 0..top_corridors[ri].len() {
                let (a, b) = (top_corridors[ri][k].a, top_corridors[ri][k].b);
                let mut sum = 0.0;
                let mut n = 0.0;
                for other in [ri.checked_sub(1), Some(ri + 1)].into_iter().flatten().filter(|&o| o < rows.len()) {
                    let x = if row_of[unit_of[&a]] == other {
                        Some(c.center(a).0)
                    } else if row_of[unit_of[&b]] == other {
                        Some(c.center(b).0)
                    } else {
                        top_corridors[other].iter().find(|d| d.a == a && d.b == b).map(|d| corridor_x(&row_spans(&c, &rows, other), d.before))
                    };
                    if let Some(x) = x {
                        sum += x;
                        n += 1.0;
                    }
                }
                let mut via: Option<usize> = None;
                if n > 0.0 {
                    let key = sum / n;
                    top_corridors[ri][k].before = centres.iter().filter(|&&x| x < key).count();
                    // Straight through a group of this tier when the edge's line falls
                    // well inside it: the group opens a lane (see `open_pass_through`).
                    let lane = config.tokens.channel_pitch().max(10.0);
                    for (&u, &(x0, x1)) in row.iter().zip(&spans) {
                        if let Item::Group(g) = units[u] {
                            if config.pass_through && key > x0 + 2.0 * lane && key < x1 - 2.0 * lane {
                                c.pass_requests.entry(g).or_default().push((a, b, key));
                                via = Some(g);
                            }
                        }
                    }
                }
                top_corridors[ri][k].through = via;
                if switches::debug(Topic::Corridors) {
                    let name = |n: NodeIndex| compiled.graph[n].id.clone();
                    let row_desc: Vec<String> = row.iter().zip(&spans).map(|(&u, &(x0, x1))| format!("{}:{x0:.0}..{x1:.0}", match units[u] { Item::Node(n) => name(n), Item::Group(g) => format!("[{}]", compiled.groups[g].id) })).collect();
                    eprintln!("corridor sweep {sweep} row {ri}: {} -> {} key {} via {:?} before {} | {}", name(a), name(b), if n > 0.0 { format!("{:.0}", sum / n) } else { "-".into() }, via.map(|g| compiled.groups[g].id.clone()), top_corridors[ri][k].before, row_desc.join(" "));
                }
                if via.is_none() {
                    through.push(corridor_x(&spans, top_corridors[ri][k].before));
                }
            }
            let row_bordered: Vec<bool> = row.iter().map(|&u| bordered(u)).collect();
            let gaps = gutters_for_through(&spans, &row_bordered, &through, &gaps, &config.tokens);
            let xs = place_in_order(&widths, &want, &wts, &gaps, None);
            for (&u, x) in row.iter().zip(xs) {
                c.top_pos.get_mut(&units[u]).expect("unit placed").0 = x;
            }
            rows[ri] = row;
        }
        c.settle_all(&outer_first);
    }

    // --- The last word across the flow ------------------------------------------
    // Nothing is placed by its targets again (the sweeps have not converged, and one
    // more moves what a reader would not ask to move): an item nearly on a partner's
    // line slides onto it where it stands, the gaps kept. Groups first, then the
    // tiers, twice, so a unit whose partner just moved follows it (section 50).
    c.snap = true;
    for _ in 0..2 {
        c.settle_all(&outer_first);
        for (ri, row) in rows.iter().enumerate() {
            let mut lines: Vec<Vec<f64>> = vec![Vec::new(); row.len()];
            for &(a, b) in &cross {
                for (mine, theirs) in [(a, b), (b, a)] {
                    let (um, ut) = (unit_of[&mine], unit_of[&theirs]);
                    if row_of[um] != ri || row_of[ut] == ri || c.follower(theirs) {
                        continue;
                    }
                    let k = row.iter().position(|&u| u == um).expect("a unit is in its tier");
                    lines[k].push(c.center(theirs).0 - (c.center(mine).0 - c.top_pos[&units[um]].0));
                }
            }
            let xs: Vec<f64> = row.iter().map(|&u| c.top_pos[&units[u]].0).collect();
            let widths: Vec<f64> = row.iter().map(|&u| c.size(units[u]).0).collect();
            let gaps: Vec<f64> = (1..row.len()).map(|i| xs[i] - xs[i - 1] - widths[i - 1]).collect();
            let xs = snap_to_lines(&widths, &xs, &gaps, &lines, f64::from(config.node_spacing), None);
            for (&u, x) in row.iter().zip(xs) {
                c.top_pos.get_mut(&units[u]).expect("unit placed").0 = x;
            }
        }
    }
    c.snap = false;

    // A group that opened a lane through itself grew: units beside it move over.
    for row in &rows {
        let widths: Vec<f64> = row.iter().map(|&u| c.size(units[u]).0).collect();
        let xs: Vec<f64> = row.iter().map(|&u| c.top_pos[&units[u]].0).collect();
        let wts = vec![1.0; row.len()];
        let gaps = vec![gap_cross; row.len().saturating_sub(1)];
        let placed = place_in_order(&widths, &xs, &wts, &gaps, None);
        for (&u, x) in row.iter().zip(placed) {
            c.top_pos.get_mut(&units[u]).expect("unit placed").0 = x;
        }
    }
    let unit_size: Vec<(f64, f64)> = units.iter().map(|&u| c.size(u)).collect();
    let usize_of = |u: usize| unit_size[u];

    // --- Along the flow: tiers stacked, gaps sized for the edges crossing them ------
    // Captioned nodes of one tier line up by their marks, as in a group's row.
    let mut slot: Vec<(f64, f64)> = unit_size.iter().map(|s| (0.0, s.1)).collect();
    for row in rows.iter().filter(|_| !c.frame.lr) {
        let marks: Vec<(Option<f64>, f64)> = row.iter().map(|&u| (c.mark_middle(units[u]), usize_of(u).1)).collect();
        for (&u, s) in row.iter().zip(crate::mark_slots(&marks)) {
            slot[u] = s;
        }
    }
    let row_h: Vec<f64> = rows.iter().map(|r| r.iter().map(|&u| slot[u].1).fold(0.0, f64::max)).collect();
    let mut row_y = vec![0.0_f64; rows.len()];
    for ri in 1..rows.len() {
        let spans = |a: usize, b: usize| {
            let (ra, rb) = (row_of[a], row_of[b]);
            ra.min(rb) < ri && ra.max(rb) >= ri
        };
        let has_border = rows[ri - 1].iter().chain(&rows[ri]).any(|&u| bordered(u));
        // Edges crossing a tier gap drop straight through it unless their ends are
        // offset; those turn in the first gap they cross, and the deepest pile of
        // overlapping turns sets how many tracks the gap must hold.
        let straight = config.tokens.min_port_pitch();
        let mut turns: Vec<(f64, f64)> = cross
            .iter()
            .filter(|(a, b)| spans(unit_of[a], unit_of[b]) && row_of[unit_of[a]].min(row_of[unit_of[b]]) == ri - 1)
            .map(|(a, b)| (c.center(*a).0, c.center(*b).0))
            .filter(|(xa, xb)| (xa - xb).abs() > straight)
            .map(|(xa, xb)| (xa.min(xb), xa.max(xb)))
            .collect();
        // An edge from the row above into a side column runs along this gap to reach
        // it (the column hangs beside the tiers, so the run can be the whole width).
        turns.extend(
            cross_all
                .iter()
                .filter(|(a, b)| {
                    let (ua, ub) = (unit_of[a], unit_of[b]);
                    is_side[ua] != is_side[ub] && row_of[if is_side[ua] { ub } else { ua }] == ri - 1
                })
                .map(|_| (0.0, max_w)),
        );
        let mut gap = crate::gaps::gap_for(crate::gaps::max_overlap(&turns), config).max(if has_border { gap_main } else { 0.0 });
        for &(a, b, _, along) in &labelled {
            if row_of[a].abs_diff(row_of[b]) == 1 && spans(a, b) {
                gap = gap.max((along + c.label_room()).min(gap_main * MAX_LABEL_GAP_FACTOR));
            }
        }
        row_y[ri] = row_y[ri - 1] + row_h[ri - 1] + gap;
    }
    // Within its tier, a shallower unit hugs the side its edges leave from — or, when
    // it is wired to units in its own tier, lines up with those.
    // An arrow along a tier meets a captioned node at its mark's middle, not its box's.
    let middle = |c: &Compound, n: NodeIndex| match c.mark_middle(Item::Node(n)).filter(|_| !c.frame.lr) {
        Some(m) => c.corner(Item::Node(n)).1 + m,
        None => c.center(n).1,
    };
    let offset_main = |c: &Compound, n: NodeIndex| middle(c, n) - c.top_pos[&units[unit_of[&n]]].1;
    for (ri, row) in rows.iter().enumerate() {
        for &u in row {
            let toward = |later: bool| {
                cross
                    .iter()
                    .filter(|(a, b)| {
                        let other = |x: &NodeIndex, y: &NodeIndex| unit_of[x] == u && if later { row_of[unit_of[y]] > ri } else { row_of[unit_of[y]] < ri };
                        other(a, b) || other(b, a)
                    })
                    .count()
            };
            let slack = row_h[ri] - slot[u].1;
            c.top_pos.get_mut(&units[u]).expect("unit placed").1 = row_y[ri] + slot[u].0 + if toward(true) >= toward(false) { slack } else { 0.0 };
        }
    }
    for (ri, row) in rows.iter().enumerate() {
        for &u in row {
            let slack = row_h[ri] - slot[u].1;
            if slack <= 0.0 {
                continue;
            }
            let (mut sum, mut cnt) = (0.0, 0.0);
            for &(a, b) in &cross {
                for (mine, theirs) in [(a, b), (b, a)] {
                    let ut = unit_of[&theirs];
                    if unit_of[&mine] != u || row_of[ut] != ri || slot[ut].1 < slot[u].1 {
                        continue;
                    }
                    sum += middle(&c, theirs) - offset_main(&c, mine);
                    cnt += 1.0;
                }
            }
            if cnt > 0.0 {
                c.top_pos.get_mut(&units[u]).expect("unit placed").1 = (sum / cnt).clamp(row_y[ri] + slot[u].0, row_y[ri] + slot[u].0 + slack);
            }
        }
    }

    let main_len = row_y.last().copied().unwrap_or(0.0) + row_h.last().copied().unwrap_or(0.0);
    let row_span = |c: &Compound, ri: usize| -> (f64, f64) {
        rows[ri].iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &u| {
            let x = c.top_pos[&units[u]].0;
            (lo.min(x), hi.max(x + usize_of(u).0))
        })
    };
    let cross_w = (0..rows.len()).map(|ri| row_span(&c, ri)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (l, h)| (a.min(l), b.max(h)));
    let body = cross_w;
    let cross_w = cross_w.1 - cross_w.0;

    // --- Side columns: beside the tiers they are wired to --------------------------
    // Each hangs on the side its partners lean to, level with their middle, a gutter
    // wide enough for its arrows off the widest tier it spans; a second column on the
    // same side further out.
    let lane = config.tokens.channel_pitch().max(10.0);
    let mut sides: Vec<usize> = (0..nu).filter(|&u| is_side[u]).collect();
    // The centres of every main-body node each side unit is wired to.
    let mut partners: HashMap<usize, Vec<(f64, f64)>> = sides.iter().map(|&u| (u, Vec::new())).collect();
    for (a, b) in &cross_all {
        for (mine, theirs) in [(a, b), (b, a)] {
            if let Some(ps) = partners.get_mut(&unit_of[mine]) {
                if !is_side[unit_of[theirs]] {
                    ps.push(c.center(*theirs));
                }
            }
        }
    }
    sides.sort_by(|&a, &b| {
        let top = |u: usize| partners[&u].iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        top(a).total_cmp(&top(b)).then(a.cmp(&b))
    });
    let mut placed_sides: Vec<(bool, f64, f64, f64, f64)> = Vec::new(); // (right, x0, x1, y0, y1)
    for u in sides {
        let ps = &partners[&u];
        let (w, h) = usize_of(u);
        let (y, right) = if ps.is_empty() {
            (0.0, true)
        } else {
            let cy = ps.iter().map(|p| p.1).sum::<f64>() / ps.len() as f64;
            let cx = ps.iter().map(|p| p.0).sum::<f64>() / ps.len() as f64;
            ((cy - h / 2.0).clamp(0.0, (main_len - h).max(0.0)), cx >= (body.0 + body.1) / 2.0)
        };
        let (y0, y1) = (y, y + h);
        // The body's extent over the tiers this column runs beside.
        let (lo, hi) = (0..rows.len())
            .filter(|&ri| row_y[ri] < y1 && row_y[ri] + row_h[ri] > y0)
            .map(|ri| row_span(&c, ri))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (l, h)| (a.min(l), b.max(h)));
        let (lo, hi) = if lo.is_finite() { (lo, hi) } else { body };
        let gutter = gap_cross + (ps.len().min(crate::gaps::MAX_CHANNELS) as f64) * lane;
        let mut x = if right { hi + gutter } else { lo - gutter - w };
        for &(r, px0, px1, py0, py1) in &placed_sides {
            if r == right && py0 < y1 && py1 > y0 {
                x = if right { x.max(px1 + gap_cross) } else { x.min(px0 - gap_cross - w) };
            }
        }
        placed_sides.push((right, x, x + w, y0, y1));
        c.top_pos.insert(units[u], (x, y));
        if switches::debug(Topic::Side) {
            eprintln!("side column {} at ({x:.0},{y:.0}) {}", u, if right { "right" } else { "left" });
        }
    }

    // --- Folding: a long strip of narrow tiers reads as columns on a page ----------
    // A chain of steps (a flowchart, a state machine, a stack of small groups) is
    // many times taller than wide; like a long procedure in print it continues in
    // the next column, the arrow from the bottom of one column to the top of the
    // next looping round. Only strips fold: anything already near square is left,
    // and so is a drawing with side columns (they already square it).
    let mut lane_hints: HashMap<petgraph::stable_graph::EdgeIndex, f64> = HashMap::new();
    let mut folded = false;
    if config.fold != rdg_schema::Fold::Straight && !frame.lr && placed_sides.is_empty() && rows.len() >= FOLD_MIN_TIERS && main_len > FOLD_ASPECT * cross_w {
        let cols = ((main_len / cross_w).sqrt().round() as usize).clamp(2, 3);
        let edges: Vec<(usize, usize, petgraph::stable_graph::EdgeIndex)> = compiled
            .graph
            .edge_references()
            .map(|e| (row_of[unit_of[&e.source()]], row_of[unit_of[&e.target()]], e.id()))
            .filter(|&(ra, rb, _)| ra != usize::MAX && rb != usize::MAX)
            .collect();
        // Too many arrows across a boundary and the strip stays a strip (see
        // `fold::FOLD_MAX_CONTINUATIONS`).
        let columns = crate::fold::columns(rows.len(), cols, &edges);
        folded = columns.is_some();
        let mut x_start = 0.0;
        for (col, columns) in (0..cols).filter_map(|col| columns.as_ref().map(|c| (col, c))) {
            let fold_gap = columns.gutter(col, config);
            let span = columns.bounds[col]..columns.bounds[col + 1];
            let (lo, hi) = span.clone().map(|ri| row_span(&c, ri)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (l, h)| (a.min(l), b.max(h)));
            let y0 = row_y[span.start];
            // Left to right the bands snake back and forth, each starting under the
            // end of the one before (short hops between bands); top to bottom the
            // columns read like text.
            let mirror = frame.lr && col % 2 == 1;
            for ri in span.clone() {
                for &u in &rows[ri] {
                    let main = usize_of(u).1;
                    let p = c.top_pos.get_mut(&units[u]).expect("unit placed");
                    p.0 += x_start - lo;
                    p.1 = if mirror { main_len - (p.1 - y0) - main } else { p.1 - y0 };
                }
            }
            for &e in &columns.continuations[col] {
                lane_hints.insert(e, x_start + (hi - lo) + fold_gap / 2.0);
            }
            x_start += (hi - lo) + fold_gap;
        }
    }

    // --- Real coordinates (`normalize_positions` moves them onto the margin) --------
    let positions = compiled
        .graph
        .node_indices()
        .map(|n| {
            let (x, y) = frame.swap(c.corner(Item::Node(n)));
            let (width, height) = frame.swap(c.node_size[&n]);
            (n, NodeLayout { x, y, width, height })
        })
        .collect();
    let mut corridor_segments: Vec<(f64, f64, f64, f64)> = Vec::new();
    let mut corridor_groups: Vec<&usize> = c.corridor_lines.keys().collect();
    corridor_groups.sort();
    for g in corridor_groups {
        for &(x, y0, y1) in &c.corridor_lines[g] {
            let (ax, ay) = frame.swap((x, y0));
            let (bx, by) = frame.swap((x, y1));
            corridor_segments.push((ax, ay, bx, by));
        }
    }
    let group_widths = c.blocks.iter().enumerate().filter_map(|(g, b)| Some((g, frame.swap(b.as_ref()?.size).0))).collect();
    let group_title_shift = c.blocks.iter().enumerate().filter_map(|(g, b)| b.as_ref().filter(|b| b.title_shift > 0.0).map(|b| (g, b.title_shift))).collect();
    let group_title_wrapped = c.wrapped.clone();
    Ok(LayoutResult { positions, group_widths, group_title_shift, group_title_wrapped, layered: Some(config.direction), lane_hints, side_columns: placed_sides.len(), corridors: corridor_segments, folded, outside_siblings: c.outside_siblings.get(), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_in_order_respects_gaps_and_pulls_toward_targets() {
        // Both want x=0: they share the overlap cost symmetrically.
        let xs = place_in_order(&[10.0, 10.0], &[0.0, 0.0], &[1.0, 1.0], &[5.0], None);
        assert_eq!(xs, vec![-7.5, 7.5]);
        // No conflict: each lands exactly where wanted.
        let xs = place_in_order(&[10.0, 10.0], &[0.0, 100.0], &[1.0, 1.0], &[5.0], None);
        assert_eq!(xs, vec![0.0, 100.0]);
        // Bounds clamp the whole run.
        let xs = place_in_order(&[10.0], &[-50.0], &[1.0], &[], Some((0.0, 20.0)));
        assert_eq!(xs, vec![0.0]);
    }

    #[test]
    fn an_item_nearly_on_a_line_takes_it_and_one_on_a_line_stays() {
        // Three boxes 50 wide, gaps 10. The middle one stands 20 off its line at 100;
        // taking it pushes the right one over, which has no line; the left one stays.
        let xs = snap_to_lines(&[50.0; 3], &[0.0, 80.0, 140.0], &[10.0, 10.0], &[vec![0.0], vec![100.0], vec![]], 36.0, None);
        assert_eq!(xs, vec![0.0, 100.0, 160.0]);
        // The right one on a line of its own: the middle one cannot push it, and stays.
        let xs = snap_to_lines(&[50.0; 3], &[0.0, 80.0, 140.0], &[10.0, 10.0], &[vec![0.0], vec![100.0], vec![140.0]], 36.0, None);
        assert_eq!(xs, vec![0.0, 80.0, 140.0]);
        // A line a node spacing or more away is a step, not a kink: left alone.
        let xs = snap_to_lines(&[50.0], &[0.0], &[], &[vec![36.0]], 36.0, None);
        assert_eq!(xs, vec![0.0]);
        // Two lines whose mean is on neither: the item asked for their middle, and
        // stays; a fan whose middle line is its mean takes that line.
        let xs = snap_to_lines(&[50.0], &[0.0], &[], &[vec![20.0, 60.0]], 36.0, None);
        assert_eq!(xs, vec![0.0]);
        let xs = snap_to_lines(&[50.0], &[0.0], &[], &[vec![-80.0, 20.0, 120.0]], 36.0, None);
        assert_eq!(xs, vec![20.0]);
    }

    #[test]
    fn mutual_units_follow_the_majority_direction() {
        // 0 -> 1 three times, 1 -> 0 once: 1 sits below 0.
        let r = unit_ranks(2, &[(0, 1), (0, 1), (0, 1), (1, 0)], &[false; 2], &RankHints::default()).0;
        // Two groups fed by one node outside the scope, linked by one edge: side by
        // side, and the rule reports itself; with no shared feeder they stack.
        let dns = NodeIndex::new(7);
        let paired = RankHints { fed_by: vec![vec![dns], vec![dns]], upstream: vec![true, true], ..RankHints::default() };
        assert_eq!(unit_ranks(2, &[(0, 1)], &[true; 2], &paired), (vec![0, 0], true));
        let apart = RankHints { fed_by: vec![vec![dns], vec![NodeIndex::new(8)]], upstream: vec![true, true], ..RankHints::default() };
        assert_eq!(unit_ranks(2, &[(0, 1)], &[true; 2], &apart), (vec![0, 1], false));
        assert_eq!(r, vec![0, 1]);
        // A tie keeps them side by side.
        let r = unit_ranks(2, &[(0, 1), (1, 0)], &[false; 2], &RankHints::default()).0;
        assert_eq!(r, vec![0, 0]);
        // Tied both ways, but the first is fed from outside the scope: it goes above.
        let arrived = RankHints { upstream: vec![true, false], ..RankHints::default() };
        let r = unit_ranks(2, &[(0, 1), (1, 0)], &[true; 2], &arrived).0;
        assert_eq!(r, vec![0, 1]);
        let r = unit_ranks(2, &[(0, 1), (1, 0)], &[false; 2], &RankHints::default()).0;
        assert_eq!(r[0], r[1]);
    }

    #[test]
    fn sibling_groups_with_a_light_link_share_a_tier_but_nodes_do_not() {
        let edges = [(0, 1), (0, 2), (1, 2)];
        let groups = unit_ranks(3, &edges, &[false, true, true], &RankHints::default()).0;
        assert_eq!(groups[1], groups[2]);
        let nodes = unit_ranks(3, &edges, &[false; 3], &RankHints::default()).0;
        assert_eq!(nodes[2], nodes[1] + 1);
    }

    #[test]
    fn hints_pin_and_level_units() {
        // 0 feeds 1 and 3; 1 feeds 2. Units 1 and 3 level; 2 is pinned at the top.
        let hints = RankHints { pinned: vec![None, None, Some(0), None], same: vec![vec![1, 3]], upstream: Vec::new(), fed_by: Vec::new() };
        let r = unit_ranks(4, &[(0, 1), (1, 2), (0, 3)], &[false; 4], &hints).0;
        assert_eq!(r[1], r[3], "same_rank levels 1 and 3");
        assert_eq!(r[2], 0, "pinned despite being fed");
        // A list whose members feed one another is ignored: 1 stays below 0.
        let hints = RankHints { pinned: vec![None, None, None], same: vec![vec![0, 1]], upstream: Vec::new(), fed_by: Vec::new() };
        let r = unit_ranks(3, &[(0, 1), (1, 2)], &[false; 3], &hints).0;
        assert_eq!(r[1], r[0] + 1, "a contradictory list changes nothing");
    }

    #[test]
    fn a_cycle_of_three_ranks_as_a_chain_broken_at_its_lightest_link() {
        // 0 -> 1 (three wires) -> 2 (three) -> 0 (one): a pipeline whose feedback is
        // the single wire back to the top.
        let edges = [(0, 1), (0, 1), (0, 1), (1, 2), (1, 2), (1, 2), (2, 0)];
        let r = unit_ranks(3, &edges, &[true; 3], &RankHints::default()).0;
        assert_eq!((r[0], r[1], r[2]), (0, 1, 2));
        // Tied links drop the one into the earliest-declared unit.
        let r = unit_ranks(3, &[(1, 2), (2, 0), (0, 1)], &[true; 3], &RankHints::default()).0;
        assert_eq!((r[0], r[1], r[2]), (0, 1, 2));
    }

    #[test]
    fn mutually_calling_units_share_a_rank_and_sources_sit_above_targets() {
        // 0 -> 1 <-> 2 -> 3, and a source 4 that only feeds 3.
        let r = unit_ranks(5, &[(0, 1), (1, 2), (2, 1), (2, 3), (4, 3)], &[false; 5], &RankHints::default()).0;
        assert_eq!(r[1], r[2]);
        assert_eq!(r[0] + 1, r[1]);
        assert_eq!(r[3], r[1] + 1);
        assert_eq!(r[4] + 1, r[3]);
    }
    #[test]
    fn a_chain_alone_in_a_narrow_tier_is_laid_across_the_flow() {
        use rdg_schema::{DiagramPayload, EdgeDef, GroupDef, NodeDef};
        let node = |id: &str| NodeDef { id: id.into(), label: id.to_uppercase(), ..Default::default() };
        let group = |id: &str, nodes: &[&str], parent: Option<&str>| GroupDef { id: id.into(), label: id.into(), nodes: nodes.iter().map(|n| (*n).into()).collect(), parent: parent.map(String::from), ..Default::default() };
        // A chain of three (edge) over two wide groups of four unwired nodes each.
        let payload = DiagramPayload {
            nodes: ["dns", "cdn", "waf", "l1", "l2", "l3", "l4", "r1", "r2", "r3", "r4"].into_iter().map(node).collect(),
            edges: vec![
                EdgeDef { from: "dns".into(), to: "cdn".into(), ..Default::default() },
                EdgeDef { from: "cdn".into(), to: "waf".into(), ..Default::default() },
                EdgeDef { from: "waf".into(), to: "l1".into(), ..Default::default() },
                EdgeDef { from: "waf".into(), to: "r1".into(), ..Default::default() },
            ],
            groups: vec![
                group("cloud", &["edge", "left", "right"], None),
                group("edge", &["dns", "cdn", "waf"], Some("cloud")),
                group("left", &["l1", "l2", "l3", "l4"], Some("cloud")),
                group("right", &["r1", "r2", "r3", "r4"], Some("cloud")),
            ],
            ..Default::default()
        };
        let compiled = rdg_graph::build_graph(&payload).expect("a valid diagram");
        let layout = layout_compound(&compiled, &LayoutConfig::default()).expect("a layout");
        let y = |id: &str| layout.positions[&compiled.node_map[id]].y;
        let x = |id: &str| layout.positions[&compiled.node_map[id]].x;
        assert!((y("dns") - y("cdn")).abs() < 1e-6 && (y("cdn") - y("waf")).abs() < 1e-6, "one layer: {} {} {}", y("dns"), y("cdn"), y("waf"));
        assert!(x("dns") < x("cdn") && x("cdn") < x("waf"), "in the chain's order");
    }

    #[test]
    fn a_tier_gap_holds_the_runs_into_a_side_column() {
        use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};
        let node = |id: &str| NodeDef { id: id.into(), label: id.into(), ..Default::default() };
        let edge = |a: &str, b: &str| EdgeDef { from: a.into(), to: b.into(), ..Default::default() };
        // A root over three services, each with a child below, a chain under one of
        // them, and a store three tiers write to: the store hangs beside the tiers as a
        // side column, and the three services' arrows run along the gap under their
        // tier to reach it.
        let payload = DiagramPayload {
            nodes: vec![node("x"), node("a"), node("b"), node("c"), node("d"), node("d2"), node("d3"), node("e"), node("store")],
            edges: vec![edge("x", "a"), edge("x", "b"), edge("x", "c"), edge("a", "d"), edge("b", "d2"), edge("c", "d3"), edge("d", "e"), edge("a", "store"), edge("b", "store"), edge("c", "store"), edge("d", "store"), edge("e", "store")],
            ..Default::default()
        };
        let compiled = rdg_graph::build_graph(&payload).expect("a valid diagram");
        // The default tier gap is narrower than two runs need, so the room has to be
        // asked for.
        let config = LayoutConfig::default();
        let layout = layout_compound(&compiled, &config).expect("a layout");
        let at = |id: &str| &layout.positions[&compiled.node_map[id]];
        // The writers in a's tier, and the gap from that tier to the next one down.
        let writers = ["a", "b", "c", "d", "e"].iter().filter(|id| (at(id).y - at("a").y).abs() < 0.5).count();
        assert!(writers >= 2, "a shares its tier with another writer");
        let bottom = at("a").y + at("a").height;
        let next = layout.positions.values().map(|nl| nl.y).filter(|&y| y > bottom + 0.5).fold(f64::INFINITY, f64::min);
        let gap = next - bottom;
        assert!(gap + 0.5 >= crate::gaps::gap_for(writers, &config), "a gap of {gap} for {writers} runs, needs {}", crate::gaps::gap_for(writers, &config));
    }

    #[test]
    fn a_lone_parent_lines_up_over_the_child_that_carries_its_chain() {
        use rdg_schema::{DiagramPayload, EdgeDef, GroupDef, NodeDef};
        let node = |id: &str| NodeDef { id: id.into(), label: id.into(), ..Default::default() };
        let edge = |a: &str, b: &str| EdgeDef { from: a.into(), to: b.into(), ..Default::default() };
        // A gateway alone in its tier feeds an identity service and a BFF; the BFF
        // heads three services below the group, the identity service nothing. The two
        // fill the group's width, so the gateway comes to stand over the BFF.
        let payload = DiagramPayload {
            nodes: vec![node("gw"), node("idp"), node("bff"), node("a"), node("b"), node("c")],
            edges: vec![edge("gw", "idp"), edge("gw", "bff"), edge("bff", "a"), edge("bff", "b"), edge("bff", "c")],
            groups: vec![GroupDef { id: "edge".into(), label: "Edge".into(), nodes: ["gw", "idp", "bff"].iter().map(|n| (*n).into()).collect(), ..Default::default() }],
            ..Default::default()
        };
        let compiled = rdg_graph::build_graph(&payload).expect("a valid diagram");
        let layout = layout_compound(&compiled, &LayoutConfig::default()).expect("a layout");
        let cx = |id: &str| {
            let nl = &layout.positions[&compiled.node_map[id]];
            nl.x + nl.width / 2.0
        };
        assert!((cx("gw") - cx("bff")).abs() < 0.5, "the gateway over the BFF: {} against {}", cx("gw"), cx("bff"));
    }

    #[test]
    fn a_node_alone_in_its_layer_sits_under_its_one_parent() {
        use rdg_schema::{DiagramPayload, EdgeDef, GroupDef, NodeDef};
        let node = |id: &str, label: &str| NodeDef { id: id.into(), label: label.into(), ..Default::default() };
        let edge = |a: &str, b: &str| EdgeDef { from: a.into(), to: b.into(), ..Default::default() };
        let group = |id: &str, nodes: &[&str], parent: Option<&str>| GroupDef { id: id.into(), label: id.into(), nodes: nodes.iter().map(|n| (*n).into()).collect(), parent: parent.map(String::from), ..Default::default() };
        // Two regions under one WAF. In region B a load balancer, an app and a wide
        // replica stand each alone in their subnet; the replica is also fed sideways by
        // region A's primary, far to the left. The replica sits under the app.
        let payload = DiagramPayload {
            nodes: vec![node("waf", "WAF"), node("alb_a", "ALB"), node("primary", "RDS primary"), node("lb", "LB"), node("app", "app"), node("replica", "RDS replica (standby)")],
            edges: vec![edge("waf", "alb_a"), edge("waf", "lb"), edge("alb_a", "primary"), edge("lb", "app"), edge("app", "replica"), edge("primary", "replica")],
            groups: vec![
                group("cloud", &["a", "b"], None),
                group("a", &["alb_a", "primary"], Some("cloud")),
                group("b", &["public", "private", "data"], Some("cloud")),
                group("public", &["lb"], Some("b")),
                group("private", &["app"], Some("b")),
                group("data", &["replica"], Some("b")),
            ],
            ..Default::default()
        };
        let compiled = rdg_graph::build_graph(&payload).expect("a valid diagram");
        let layout = layout_compound(&compiled, &LayoutConfig::default()).expect("a layout");
        let cx = |id: &str| {
            let nl = &layout.positions[&compiled.node_map[id]];
            nl.x + nl.width / 2.0
        };
        assert!(cx("primary") < cx("replica"), "region A stands left of region B");
        assert!((cx("app") - cx("replica")).abs() < 0.5, "the replica under the app: {} against {}", cx("replica"), cx("app"));
    }
}
