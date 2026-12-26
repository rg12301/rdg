//! Pure-Rust layered layout: topological sort + longest-path ranking + barycentric
//! crossing reduction + chain straightening.

use crate::switches::{self, Topic};
use anyhow::Result;
use petgraph::stable_graph::{EdgeIndex, NodeIndex};
use petgraph::visit::{EdgeRef, IntoEdgeReferences};
use std::collections::{HashMap, HashSet};

use rdg_graph::CompiledGraph;

use crate::{LayoutConfig, LayoutDirection, LayoutResult, NodeLayout};

/// Pure-Rust layered layout via topological sort + longest-path ranking + barycentric crossing reduction.
pub(crate) fn layout_topological(
    compiled: &CompiledGraph,
    config: &LayoutConfig,
) -> Result<LayoutResult> {
    use petgraph::algo::toposort;

    // A self-loop (a table whose parent is a row of itself) is drawn but never ranks.
    let no_self_loops = petgraph::visit::EdgeFiltered::from_fn(&compiled.graph, |e| e.source() != e.target());
    let mut topo_order = toposort(&no_self_loops, None).map_err(|_| {
        anyhow::anyhow!("topological sort failed — unexpected cycle after FAS pass")
    })?;
    // `toposort` lists the last-written of several unconnected parts first, which put
    // it leftmost (or topmost). The parts go in the order they were written, each by
    // its first node in `nodes:`; within a part the order is kept.
    let mut parts = petgraph::unionfind::UnionFind::new(petgraph::visit::NodeIndexable::node_bound(&compiled.graph));
    for e in compiled.graph.edge_references() {
        parts.union(e.source().index(), e.target().index());
    }
    let mut first_of: HashMap<usize, usize> = HashMap::new();
    for n in compiled.graph.node_indices() {
        first_of.entry(parts.find(n.index())).or_insert(n.index());
    }
    topo_order.sort_by_key(|n| first_of[&parts.find(n.index())]);

    // Longest path over the ranking edges (`constraint: false` edges are drawn but
    // never push their target down a rank).
    let ranked_preds = |node: NodeIndex| {
        compiled.graph.edges_directed(node, petgraph::Direction::Incoming).filter(move |e| e.weight().constraint && e.source() != node).map(|e| e.source())
    };
    // A dense web (more than `density_threshold` edges per node) laid out by longest
    // path becomes one long chain with most arrows looping back up it — nearly every
    // node has a predecessor one rank up. Such a graph has no real hierarchy to show,
    // so its nodes fill a compact block instead: about √n per rank, in topological
    // (that is, declaration) order, and the arrows go where they go.
    let n = compiled.graph.node_count();
    let density = compiled.graph.edge_count() as f64 / n.max(1) as f64;
    let per_rank = if density > config.tokens.density_threshold { Some(block_width(n)) } else { None };
    let mut layer: HashMap<NodeIndex, usize> = HashMap::with_capacity(topo_order.len());
    for (i, &node) in topo_order.iter().enumerate() {
        let node_layer = match per_rank {
            Some(w) => i / w,
            None => ranked_preds(node).filter_map(|p| layer.get(&p).copied()).max().map_or(0, |m| m + 1),
        };
        layer.insert(node, node_layer);
    }

    // A pure source sits directly above the first node it feeds (not at the very top,
    // which strands a lookup table several ranks away from the one table that uses it).
    if per_rank.is_none() {
        let sources: Vec<NodeIndex> = topo_order.iter().copied().filter(|&n| ranked_preds(n).next().is_none()).collect();
        for n in sources {
            if let Some(first) = compiled.graph.neighbors_directed(n, petgraph::Direction::Outgoing).filter_map(|s| layer.get(&s).copied()).min() {
                layer.insert(n, first.saturating_sub(1));
            }
        }
    }
    apply_rank_hints(compiled, &mut layer, &topo_order);
    let strays = if per_rank.is_none() { stack_strays(compiled, &mut layer, &topo_order) } else { 0..0 };

    let max_layer = layer.values().copied().max().unwrap_or(0);
    let mut layer_buckets: Vec<Vec<NodeIndex>> = vec![Vec::new(); max_layer + 1];
    // Iterate `topo_order` (a `Vec`, insertion-order-stable), not `&layer` — `layer` is a
    // `HashMap`, whose iteration order is randomized per process (Rust's default hasher
    // seeds itself from the OS on each run). Two nodes landing in the same layer with no
    // barycentric neighbors on one side tie in `minimise_crossings`' sort, so their
    // relative order there falls back to whatever order they were pushed into the bucket
    // here — meaning the same YAML could silently lay out differently between runs, purely
    // from hash-seed randomness, never from anything in the diagram itself. Confirmed
    // directly: repeated runs of the same command on the same class-diagram sample produced
    // different edge routing (and different resulting draw.io corner-rounding artifacts).
    for &node in &topo_order {
        let l = layer[&node];
        layer_buckets[l].push(node);
    }
    // The block of strays reads in the author's order (the topological order lists
    // unconnected nodes last declared first).
    for bucket in &mut layer_buckets[strays] {
        bucket.sort_by_key(|n| n.index());
    }

    minimise_crossings(&mut layer_buckets, compiled);

    let mut node_sizes: HashMap<NodeIndex, (f64, f64)> = HashMap::new();
    for &node in &topo_order {
        node_sizes.insert(node, crate::layout_node_size(compiled, node, config));
    }

    let mut positions: HashMap<NodeIndex, NodeLayout> =
        HashMap::with_capacity(compiled.graph.node_count());

    let gaps = crate::gaps::rank_gaps(compiled, &layer, config);
    let gap_after = |rank: usize| gaps.get(rank).copied().unwrap_or(config.rank_spacing as f64);

    let axis = match config.direction {
        LayoutDirection::TopToBottom => Axis::X,
        LayoutDirection::LeftToRight => Axis::Y,
    };

    match config.direction {
        LayoutDirection::TopToBottom => {
            let layer_widths: Vec<f64> = layer_buckets
                .iter()
                .map(|bucket| {
                    if bucket.is_empty() {
                        return 0.0;
                    }
                    let sum_w: f64 = bucket.iter().map(|n| node_sizes[n].0).sum();
                    let gaps = (bucket.len() - 1) as f64 * config.node_spacing as f64;
                    sum_w + gaps
                })
                .collect();

            let max_layer_width = layer_widths.iter().copied().fold(0.0_f64, f64::max);
            let mut current_y = 0.0_f64;

            for (row, bucket) in layer_buckets.iter().enumerate() {
                if bucket.is_empty() {
                    continue;
                }
                let total_w = layer_widths[row];
                let x_offset = (max_layer_width - total_w).max(0.0) / 2.0;
                let slots = crate::mark_slots(&bucket.iter().map(|n| (crate::mark_middle(&compiled.graph[*n], &config.tokens), node_sizes[n].1)).collect::<Vec<_>>());
                let max_h_in_layer = slots.iter().map(|s| s.1).fold(0.0_f64, f64::max);

                let mut current_x = x_offset;
                for (&node, (offset, depth)) in bucket.iter().zip(slots) {
                    let (nw, nh) = node_sizes[&node];
                    let node_y = current_y + (max_h_in_layer - depth) / 2.0 + offset;
                    positions.insert(
                        node,
                        NodeLayout {
                            x: current_x,
                            y: node_y,
                            width: nw,
                            height: nh,
                        },
                    );
                    current_x += nw + config.node_spacing as f64;
                }

                current_y += max_h_in_layer + gap_after(row);
            }
        }
        LayoutDirection::LeftToRight => {
            let layer_heights: Vec<f64> = layer_buckets
                .iter()
                .map(|bucket| {
                    if bucket.is_empty() {
                        return 0.0;
                    }
                    let sum_h: f64 = bucket.iter().map(|n| node_sizes[n].1).sum();
                    let gaps = (bucket.len() - 1) as f64 * config.node_spacing as f64;
                    sum_h + gaps
                })
                .collect();

            let max_layer_height = layer_heights.iter().copied().fold(0.0_f64, f64::max);
            let mut current_x = 0.0_f64;

            for (col, bucket) in layer_buckets.iter().enumerate() {
                if bucket.is_empty() {
                    continue;
                }
                let total_h = layer_heights[col];
                let y_offset = (max_layer_height - total_h).max(0.0) / 2.0;
                let max_w_in_col = bucket
                    .iter()
                    .map(|n| node_sizes[n].0)
                    .fold(0.0_f64, f64::max);

                let mut current_y = y_offset;
                for &node in bucket {
                    let (nw, nh) = node_sizes[&node];
                    let node_x = current_x + (max_w_in_col - nw) / 2.0;
                    positions.insert(
                        node,
                        NodeLayout {
                            x: node_x,
                            y: current_y,
                            width: nw,
                            height: nh,
                        },
                    );
                    current_y += nh + config.node_spacing as f64;
                }

                current_x += max_w_in_col + gap_after(col);
            }
        }
    }

    // A schema (class, er) has no path a reader traces: its ranks keep the plain
    // placement. A flow has its main path held straight and its branches set apart.
    let (spine, spine_edges) = if is_schema(compiled) { (Vec::new(), Vec::new()) } else { spine(compiled, &topo_order) };
    let spine: HashSet<NodeIndex> = spine.into_iter().collect();
    let gaps_across: Vec<Vec<f64>> = layer_buckets.iter().map(|b| b.windows(2).map(|w| sub_flow_gap(w[0], w[1], compiled, config)).collect()).collect();
    straighten_layers(&mut positions, &layer_buckets, compiled, &gaps_across, &spine, axis);
    restack_for_tracks(&mut positions, &layer_buckets, &layer, compiled, config);

    let fold = crate::fold::fold_strip(&mut positions, &layer_buckets, compiled, config);
    Ok(LayoutResult { positions, layered: Some(config.direction), lane_hints: fold.lanes, folded: fold.folded, spine: spine_edges, ..Default::default() })
}

/// The flow's main path: the heaviest chain of forward arrows from a source to a sink,
/// an error-styled arrow counting a third of a plain one, ties to the arrow declared
/// first. A reader traces it before anything else, so the straightening keeps it in
/// one line and hangs the branches off it, instead of centring every decision between
/// its next step and its reject and letting the path stagger across the page. A fan
/// arrow ends it: its members are one group centred under the trunk, not a path.
/// Returns the path's nodes and its arrows, in flow order.
fn spine(compiled: &CompiledGraph, topo_order: &[NodeIndex]) -> (Vec<NodeIndex>, Vec<EdgeIndex>) {
    let declared: HashMap<EdgeIndex, usize> = compiled.edge_order.iter().enumerate().map(|(i, &e)| (e, i)).collect();
    let mut best: HashMap<NodeIndex, (f64, Option<(NodeIndex, EdgeIndex)>)> = HashMap::with_capacity(topo_order.len());
    for &n in topo_order {
        let mut top = (0.0_f64, None, usize::MAX);
        for e in compiled.graph.edges_directed(n, petgraph::Direction::Incoming) {
            let w = e.weight();
            if w.reversed || !w.constraint || w.set.is_some() || e.source() == n {
                continue;
            }
            let step = if w.edge_style.as_deref() == Some("error") { 0.3 } else { 1.0 };
            let score = best.get(&e.source()).map_or(0.0, |b| b.0) + step;
            let order = declared.get(&e.id()).copied().unwrap_or(usize::MAX);
            if score > top.0 + 1e-9 || ((score - top.0).abs() <= 1e-9 && order < top.2) {
                top = (score, Some((e.source(), e.id())), order);
            }
        }
        best.insert(n, (top.0, top.1));
    }
    let mut end = topo_order[0];
    for &n in topo_order {
        if best[&n].0 > best[&end].0 + 1e-9 {
            end = n;
        }
    }
    let (mut path, mut arrows) = (vec![end], Vec::new());
    while let Some((prev, arrow)) = best[path.last().unwrap()].1 {
        path.push(prev);
        arrows.push(arrow);
    }
    path.reverse();
    arrows.reverse();
    (path, arrows)
}

/// A class or ER diagram: relationships, not a flow with sub-flows.
fn is_schema(compiled: &CompiledGraph) -> bool {
    matches!(compiled.diagram_type.as_str(), "class" | "er")
}

/// The gap between two neighbours of one rank. Two steps of different sub-flows
/// stand further apart than the steps of one sub-flow do along the flow, by the
/// ratio at which a gap reads as a boundary (Kubovy and van den Berg 2008: one and a
/// half times the spacing within), so the branches read as columns and not as rows.
/// Siblings of one fan-out with a leaf among them (a decision's next step beside its
/// reject) keep the plain node spacing: the leaf is no sub-flow to set apart. So do
/// the members of one fan arrow, which the author grouped under it, and every pair
/// of a schema or of a layout with `sub_flow_gaps` off.
pub(crate) fn sub_flow_gap(a: NodeIndex, b: NodeIndex, compiled: &CompiledGraph, config: &LayoutConfig) -> f64 {
    let plain = f64::from(config.node_spacing);
    if is_schema(compiled) || !config.sub_flow_gaps {
        return plain;
    }
    let wide = plain.max(switches::tune("SUBFLOW_RATIO", 1.5) * f64::from(config.rank_spacing));
    let set_of = |n: NodeIndex| compiled.sets.iter().position(|s| s.members.contains(&n));
    let parents = |n: NodeIndex| -> HashSet<NodeIndex> {
        compiled.graph.edges_directed(n, petgraph::Direction::Incoming).filter(|e| !e.weight().reversed).map(|e| e.source()).collect()
    };
    let leaf = |n: NodeIndex| compiled.graph.edges_directed(n, petgraph::Direction::Outgoing).all(|e| e.weight().reversed);
    let siblings = !parents(a).is_disjoint(&parents(b));
    let one_fan = set_of(a).is_some_and(|k| set_of(b) == Some(k));
    if one_fan || (siblings && (leaf(a) || leaf(b))) { plain } else { wide }
}

/// Re-stacks the ranks along the flow with each gap sized for the arrows that turn in
/// it. The first placement sized every gap for every arrow spanning it, which a long
/// arrow dropping straight through does not need (see `gaps::gaps_for_tracks_with`);
/// now that the positions across the flow are known, a gap holds only the turns that
/// pile up in it, and a strip of states stops being three times taller than it reads.
fn restack_for_tracks(
    positions: &mut HashMap<NodeIndex, NodeLayout>,
    layer_buckets: &[Vec<NodeIndex>],
    layer: &HashMap<NodeIndex, usize>,
    compiled: &CompiledGraph,
    config: &LayoutConfig,
) {
    let tb = config.direction == LayoutDirection::TopToBottom;
    let across = |n: NodeIndex| positions.get(&n).map_or(0.0, |p| if tb { p.x + p.width / 2.0 } else { p.y + p.height / 2.0 });
    // A member of a fan arrow turns onto a ladder rung whatever its ends line up, and
    // the rungs run the whole fan's width (every member and the shared node), one lane
    // each plus the trunk's own leg beyond them: the fan takes that much room as a block.
    let span_of = |nodes: &[NodeIndex]| nodes.iter().map(|&n| across(n)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)));
    let set_span: Vec<(f64, f64)> = compiled.sets.iter().map(|s| span_of(&[s.members.as_slice(), &[s.shared]].concat())).collect();
    let edges = compiled.graph.edge_references().filter_map(|e| {
        let (a, b) = (*layer.get(&e.source())?, *layer.get(&e.target())?);
        let span = e.weight().set.map_or((across(e.source()), across(e.target())), |k| set_span[k]);
        Some(((a, b), span, e.weight().set.is_some()))
    });
    let trunks = compiled.sets.iter().zip(&set_span).filter_map(|(s, &span)| {
        let m = *s.members.first()?;
        Some(((*layer.get(&s.shared)?, *layer.get(&m)?), span, true))
    });
    let gaps = crate::gaps::gaps_for_tracks_with(layer_buckets.len(), edges.chain(trunks), config);
    let mut next = 0.0_f64;
    for (r, bucket) in layer_buckets.iter().enumerate() {
        let (lo, hi) = bucket.iter().filter_map(|n| positions.get(n)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
            if tb { (lo.min(p.y), hi.max(p.y + p.height)) } else { (lo.min(p.x), hi.max(p.x + p.width)) }
        });
        if !lo.is_finite() {
            continue;
        }
        let shift = next - lo;
        for n in bucket {
            if let Some(p) = positions.get_mut(n) {
                if tb { p.y += shift } else { p.x += shift }
            }
        }
        next = hi + shift + gaps.get(r).copied().unwrap_or(config.rank_spacing as f64);
    }
}

/// 3-pass median crossing minimisation over the compiled graph's nodes.
pub(crate) fn minimise_crossings(layer_buckets: &mut [Vec<NodeIndex>], compiled: &CompiledGraph) {
    let edges: Vec<(NodeIndex, NodeIndex)> = compiled.graph.edge_indices().filter_map(|e| compiled.graph.edge_endpoints(e)).collect();
    let rank: HashMap<NodeIndex, usize> = layer_buckets.iter().enumerate().flat_map(|(r, l)| l.iter().map(move |&n| (n, r))).collect();
    let (ordered, _) = order_through(layer_buckets, &edges, |n| rank[n], true);
    for (bucket, layer) in layer_buckets.iter_mut().zip(ordered) {
        *bucket = layer;
    }
}

/// The real items per layer, and per layer each long edge's ends with how many of
/// the layer's items its dummy sits before: what [`order_through`] returns.
pub(crate) type Threaded<T> = (Vec<Vec<T>>, Vec<Vec<(T, T, usize)>>);

/// The slot an ordering pass works on: an item, or a long edge's dummy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Slot<T> {
    Real(T),
    Dummy(usize),
}

/// Threads every edge spanning two or more layers through the layers between as a
/// chain of dummies, orders the slots by the median rule, and returns the real items
/// per layer with, per layer, each long edge's ends and how many of the layer's items
/// its dummy sits before (0 = before the first, `len` = after the last). The dummies
/// are what keep a layer from being arranged across an arrow that only passes it.
/// `seeded`: see [`order_layers`].
pub(crate) fn order_through<T: Copy + Eq + std::hash::Hash>(layers: &[Vec<T>], edges: &[(T, T)], rank_of: impl Fn(&T) -> usize, seeded: bool) -> Threaded<T> {
    let mut slots: Vec<Vec<Slot<T>>> = layers.iter().map(|l| l.iter().map(|&it| Slot::Real(it)).collect()).collect();
    let mut slot_edges: Vec<(Slot<T>, Slot<T>)> = Vec::new();
    let mut dummies: Vec<(T, T)> = Vec::new();
    for &(a, b) in edges {
        let (ra, rb) = (rank_of(&a), rank_of(&b));
        if ra.abs_diff(rb) < 2 {
            slot_edges.push((Slot::Real(a), Slot::Real(b)));
            continue;
        }
        let (first, last) = if ra < rb { (a, b) } else { (b, a) };
        let mut prev = Slot::Real(first);
        for layer in slots.iter_mut().take(ra.max(rb)).skip(ra.min(rb) + 1) {
            let d = Slot::Dummy(dummies.len());
            dummies.push((a, b));
            layer.push(d);
            slot_edges.push((prev, d));
            prev = d;
        }
        slot_edges.push((prev, Slot::Real(last)));
    }
    order_layers(&mut slots, &slot_edges, seeded);
    let mut out_layers = Vec::with_capacity(slots.len());
    let mut through = Vec::with_capacity(slots.len());
    for layer in &slots {
        let mut items = Vec::new();
        let mut cs = Vec::new();
        for &sl in layer {
            match sl {
                Slot::Real(it) => items.push(it),
                Slot::Dummy(k) => cs.push((dummies[k].0, dummies[k].1, items.len())),
            }
        }
        out_layers.push(items);
        through.push(cs);
    }
    (out_layers, through)
}

/// 3-pass median crossing minimisation: alternately sorts each layer by the median
/// position of its neighbours in the layer above (forward) and below (backward), then
/// transposes. `seeded` says the layers came in a meaningful order (the flat layout
/// seeds them topologically): an item with no neighbour on the sweep side then keeps
/// its slot instead of going to the end, where it would drag its neighbours on the
/// other side after it, and items whose medians tie go by the mean of their
/// neighbours, which tells a node under two parents from the arrow passing it on one
/// side. The compound layout's groups measured worse under both rules (ride-hailing
/// +6 crossings) and keep the plain sort.
fn order_layers<T: Copy + Eq + std::hash::Hash>(layer_buckets: &mut [Vec<T>], edges: &[(T, T)], seeded: bool) {
    let mut preds: HashMap<T, Vec<T>> = HashMap::new();
    let mut succs: HashMap<T, Vec<T>> = HashMap::new();
    for &(a, b) in edges {
        preds.entry(b).or_default().push(a);
        succs.entry(a).or_default().push(b);
    }
    // The sort key: the neighbours' median, then (seeded) their mean; `None` without
    // a neighbour on that side.
    let key = |item: T, positions: &HashMap<T, f64>, incoming: bool| -> Option<(f64, f64)> {
        let neighbours = if incoming { preds.get(&item) } else { succs.get(&item) };
        let mut ps: Vec<f64> = neighbours.into_iter().flatten().filter_map(|n| positions.get(n).copied()).collect();
        // `total_cmp` keeps this panic-free even on a NaN/Inf coordinate.
        ps.sort_by(f64::total_cmp);
        let median = *ps.get(ps.len() / 2)?;
        let mean = if seeded { ps.iter().sum::<f64>() / ps.len() as f64 } else { 0.0 };
        Some((median, mean))
    };
    let index_of = |layer: &[T]| -> HashMap<T, f64> { layer.iter().enumerate().map(|(i, &n)| (n, i as f64)).collect() };
    let sort_layer = |layer: &mut [T], positions: &HashMap<T, f64>, incoming: bool| {
        let keys: Vec<Option<(f64, f64)>> = layer.iter().map(|&it| key(it, positions, incoming).or((!seeded).then_some((f64::MAX / 2.0, 0.0)))).collect();
        let mut movable: Vec<((f64, f64), T)> = layer.iter().zip(&keys).filter_map(|(&it, k)| k.map(|k| (k, it))).collect();
        movable.sort_by(|a, b| a.0.0.total_cmp(&b.0.0).then(a.0.1.total_cmp(&b.0.1)));
        let mut next = movable.into_iter().map(|(_, it)| it);
        for (slot, k) in layer.iter_mut().zip(&keys) {
            if k.is_some() {
                *slot = next.next().expect("one sorted item per keyed slot");
            }
        }
    };
    for _pass in 0..3 {
        for i in 1..layer_buckets.len() {
            let prev = index_of(&layer_buckets[i - 1]);
            sort_layer(&mut layer_buckets[i], &prev, true);
        }
        for i in (0..layer_buckets.len().saturating_sub(1)).rev() {
            let next = index_of(&layer_buckets[i + 1]);
            sort_layer(&mut layer_buckets[i], &next, false);
        }
    }
    transpose(layer_buckets, &preds, &succs);
}

/// Crossings between two adjacent layers, given each layer's order and the edges
/// between them (as neighbour lists on the lower layer's items).
fn crossings_between<T: Copy + Eq + std::hash::Hash>(upper: &[T], lower: &[T], preds: &HashMap<T, Vec<T>>) -> usize {
    let pos: HashMap<T, usize> = upper.iter().enumerate().map(|(i, &n)| (n, i)).collect();
    let mut ends: Vec<(usize, usize)> = Vec::new();
    for (j, item) in lower.iter().enumerate() {
        for p in preds.get(item).into_iter().flatten() {
            if let Some(&i) = pos.get(p) {
                ends.push((j, i));
            }
        }
    }
    let mut count = 0;
    for a in 0..ends.len() {
        for b in a + 1..ends.len() {
            let ((j1, i1), (j2, i2)) = (ends[a], ends[b]);
            if (j1 < j2 && i1 > i2) || (j1 > j2 && i1 < i2) {
                count += 1;
            }
        }
    }
    count
}

/// Sugiyama's *transpose* step: swap adjacent items of a layer whenever that removes
/// crossings with the layers on either side, until nothing improves. The median sort
/// above is blind to ties and to the two neighbouring layers at once; this catches the
/// crossings it leaves (two fan-outs from side-by-side sources crossing each other).
fn transpose<T: Copy + Eq + std::hash::Hash>(layers: &mut [Vec<T>], preds: &HashMap<T, Vec<T>>, succs: &HashMap<T, Vec<T>>) {
    let n = layers.len();
    let around = |layers: &[Vec<T>], i: usize| -> usize {
        let mut c = 0;
        if i > 0 {
            c += crossings_between(&layers[i - 1], &layers[i], preds);
        }
        if i + 1 < n {
            c += crossings_between(&layers[i + 1], &layers[i], succs);
        }
        c
    };
    for _round in 0..8 {
        let mut improved = false;
        for i in 0..n {
            for k in 0..layers[i].len().saturating_sub(1) {
                let before = around(layers, i);
                if before == 0 {
                    break;
                }
                layers[i].swap(k, k + 1);
                if around(layers, i) < before {
                    improved = true;
                } else {
                    layers[i].swap(k, k + 1);
                }
            }
        }
        if !improved {
            break;
        }
    }
}

// ---------------------------------------------------------------------------
// Chain straightening (lightweight stand-in for Brandes–Köpf coordinate assignment)
// ---------------------------------------------------------------------------

/// The nodes per rank of a compact block of `n` nodes: about √n, so the block is
/// about as wide as it is tall.
fn block_width(n: usize) -> usize {
    ((n as f64 * 1.3).sqrt().ceil() as usize).max(2)
}

/// Nodes with no arrows (and no rank hint) have no rank to show: they sit beside the
/// sources in the first rank while that rank stays no wider than the widest rank of
/// the rest, or a compact block of all the nodes. Past that, a single row of them
/// strings the page out (twelve strays beside a three-step chain made a row 1,658 px
/// wide), so they move into a block of their own after the last rank, in rows as even
/// as the block width allows. Returns the block's ranks (empty when they stay).
fn stack_strays(compiled: &CompiledGraph, layer: &mut HashMap<NodeIndex, usize>, order: &[NodeIndex]) -> std::ops::Range<usize> {
    let hinted: HashSet<&str> = compiled.same_rank.iter().flatten().map(String::as_str).collect();
    let mut strays: Vec<NodeIndex> = order
        .iter()
        .copied()
        .filter(|&n| {
            let node = &compiled.graph[n];
            node.rank.is_none() && !hinted.contains(node.id.as_str()) && compiled.graph.neighbors_undirected(n).all(|m| m == n)
        })
        .collect();
    if strays.is_empty() {
        return 0..0;
    }
    strays.sort_by_key(|n| n.index());
    let stray_set: HashSet<NodeIndex> = strays.iter().copied().collect();
    let mut per_layer: HashMap<usize, usize> = HashMap::new();
    for (n, &l) in layer.iter() {
        if !stray_set.contains(n) {
            *per_layer.entry(l).or_default() += 1;
        }
    }
    let cap = per_layer.values().copied().max().unwrap_or(0).max(block_width(order.len()));
    if per_layer.get(&0).copied().unwrap_or(0) + strays.len() <= cap {
        return 0..0;
    }
    let first = per_layer.keys().max().map_or(0, |&l| l + 1);
    let rows = strays.len().div_ceil(cap);
    let per_row = strays.len().div_ceil(rows);
    for (i, n) in strays.into_iter().enumerate() {
        layer.insert(n, first + i / per_row);
    }
    first..first + rows
}

/// Applies the author's layout hints to longest-path ranks: a node's `rank:` pins it
/// (nothing pushes it; what it feeds still moves below it), and every `same_rank`
/// list is levelled to its deepest member — then successors are pushed down again
/// until nothing moves. A list whose members feed one another cannot be levelled
/// (the edge pushes the fed member down again, to the cap: a pair once sat nine
/// empty ranks under its parent, with a leaf sibling on the main path's line between
/// them), so it is ignored, as the compound layout ignores it and `--check` warns.
/// Only an arrow that pushes its target down feeds: a `constraint: false` arrow
/// between two members leaves the list standing.
fn apply_rank_hints(compiled: &CompiledGraph, layer: &mut HashMap<NodeIndex, usize>, order: &[NodeIndex]) {
    let pushing = petgraph::visit::EdgeFiltered::from_fn(&compiled.graph, |e| e.weight().constraint);
    let reaches = |a: NodeIndex, b: NodeIndex| petgraph::algo::has_path_connecting(&pushing, a, b, None);
    let sets: Vec<Vec<NodeIndex>> = compiled
        .same_rank
        .iter()
        .map(|ids| ids.iter().filter_map(|id| compiled.node_map.get(id).copied()).collect::<Vec<_>>())
        .filter(|s| s.len() > 1 && !s.iter().any(|&a| s.iter().any(|&b| a != b && reaches(a, b))))
        .collect();
    let pinned: HashMap<NodeIndex, usize> = order.iter().filter_map(|&n| compiled.graph[n].rank.map(|r| (n, r as usize))).collect();
    if sets.is_empty() && pinned.is_empty() {
        return;
    }
    for (&n, &r) in &pinned {
        layer.insert(n, r);
    }
    for _ in 0..(order.len() + sets.len() + 2) {
        let mut changed = false;
        for &n in order {
            if pinned.contains_key(&n) {
                continue;
            }
            let need = compiled
                .graph
                .edges_directed(n, petgraph::Direction::Incoming)
                .filter(|e| e.weight().constraint)
                .filter_map(|e| layer.get(&e.source()).map(|r| r + 1))
                .max()
                .unwrap_or(0);
            if layer.get(&n).is_some_and(|&r| r < need) {
                layer.insert(n, need);
                changed = true;
            }
        }
        for s in &sets {
            let m = s.iter().filter_map(|n| layer.get(n)).copied().max().unwrap_or(0);
            for n in s {
                if layer.get(n) != Some(&m) {
                    layer.insert(*n, m);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
}

/// Which coordinate is the "cross" axis being straightened — X for a top-to-bottom
/// layout (ranks stack in Y, siblings spread in X), Y for left-to-right (ranks stack in
/// X, siblings spread in Y).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    X,
    Y,
}

fn cross_pos(nl: &NodeLayout, axis: Axis) -> f64 {
    match axis {
        Axis::X => nl.x,
        Axis::Y => nl.y,
    }
}

fn cross_size(nl: &NodeLayout, axis: Axis) -> f64 {
    match axis {
        Axis::X => nl.width,
        Axis::Y => nl.height,
    }
}

fn set_cross_pos(nl: &mut NodeLayout, axis: Axis, value: f64) {
    match axis {
        Axis::X => nl.x = value,
        Axis::Y => nl.y = value,
    }
}

/// Nudges each node toward the mean cross-axis center of its already-placed
/// predecessors (down sweep) or successors (up sweep), within the fixed rank order
/// `layer_buckets` already established by [`minimise_crossings`] — never reordering
/// siblings, only shifting them, and never letting two siblings in the same rank
/// overlap or violate `cross_spacing`.
///
/// This is what makes a simple `A -> B -> C` chain draw as a straight line instead of
/// zigzagging whenever a sibling rank has a different width, and what centers a node
/// with several children over the span those children ended up occupying. It is a
/// deliberately lightweight heuristic, not full Brandes–Köpf alignment: it can't always
/// find the single best assignment, but a couple of down/up passes converge on
/// noticeably straighter, more human-drawn-looking output at a fraction of the
/// implementation cost.
fn straighten_layers(
    positions: &mut HashMap<NodeIndex, NodeLayout>,
    layer_buckets: &[Vec<NodeIndex>],
    compiled: &CompiledGraph,
    gaps: &[Vec<f64>],
    spine: &HashSet<NodeIndex>,
    axis: Axis,
) {
    use petgraph::Direction;

    if layer_buckets.len() < 2 {
        return;
    }
    // The spine's line: where its nodes stand on average before anything moves.
    let centre = |n: &NodeIndex| cross_pos(&positions[n], axis) + cross_size(&positions[n], axis) / 2.0;
    let spine_line = spine.iter().map(centre).sum::<f64>() / spine.len().max(1) as f64;
    let pin = Pin { spine, line: spine_line };

    for _pass in 0..2 {
        for (layer, gaps) in layer_buckets.iter().zip(gaps).skip(1) {
            sweep_layer(positions, layer, compiled, Some(Direction::Incoming), gaps, &pin, axis);
        }
        for (layer, gaps) in layer_buckets.iter().zip(gaps).rev().skip(1) {
            sweep_layer(positions, layer, compiled, Some(Direction::Outgoing), gaps, &pin, axis);
        }
    }
    // Then settle every rank between its neighbours on both sides: a one-way sweep
    // leaves whichever direction ran last winning (a node pulled under its children
    // but off its parent), and a leaf rank aligned only to its parents.
    for _pass in 0..4 {
        for (layer, gaps) in layer_buckets.iter().zip(gaps) {
            sweep_layer(positions, layer, compiled, None, gaps, &pin, axis);
        }
    }
    if switches::debug(Topic::Straighten) {
        for (i, layer) in layer_buckets.iter().enumerate() {
            let row: Vec<String> = layer.iter().map(|n| format!("{}@{:.0}", compiled.graph[*n].id, cross_pos(&positions[n], axis) + cross_size(&positions[n], axis) / 2.0)).collect();
            eprintln!("straighten rank {i}: {}", row.join("  "));
        }
    }
}

/// The main path's nodes and the line across the flow they are held to.
struct Pin<'a> {
    spine: &'a HashSet<NodeIndex>,
    line: f64,
}

/// `direction`: which neighbours pull — predecessors, successors, or (`None`) both.
/// `gaps[i]` separates `layer[i]` from `layer[i + 1]`.
fn sweep_layer(
    positions: &mut HashMap<NodeIndex, NodeLayout>,
    layer: &[NodeIndex],
    compiled: &CompiledGraph,
    direction: Option<petgraph::Direction>,
    gaps: &[f64],
    pin: &Pin<'_>,
    axis: Axis,
) {
    // Desired center is computed from a read-only snapshot first — mutating `positions`
    // mid-sweep would make later same-layer lookups see already-shifted neighbors instead
    // of the rank being aligned against.
    let snapshot: &HashMap<NodeIndex, NodeLayout> = positions;
    let desired: Vec<(NodeIndex, f64, f64, f64)> = layer
        .iter()
        .map(|&node| {
            let nl = &snapshot[&node];
            let size = cross_size(nl, axis);
            let current_center = cross_pos(nl, axis) + size / 2.0;
            // A back edge (reversed to break a cycle — a retry loop) barely pulls: the
            // forward chain stays straight and the loop goes round it.
            let dirs: &[petgraph::Direction] = match direction {
                Some(petgraph::Direction::Incoming) => &[petgraph::Direction::Incoming],
                Some(petgraph::Direction::Outgoing) => &[petgraph::Direction::Outgoing],
                None => &[petgraph::Direction::Incoming, petgraph::Direction::Outgoing],
            };
            let neighbor_centers: Vec<(f64, f64)> = dirs
                .iter()
                .flat_map(|&dir| {
                    compiled.graph.edges_directed(node, dir).filter_map(move |e| {
                        let neighbor = match dir {
                            petgraph::Direction::Incoming => e.source(),
                            petgraph::Direction::Outgoing => e.target(),
                        };
                        let weight = if e.weight().reversed { 0.15 } else { 1.0 };
                        snapshot.get(&neighbor).map(|n| (cross_pos(n, axis) + cross_size(n, axis) / 2.0, weight))
                    })
                })
                .filter(|&(_, w)| w > 0.0)
                .collect();
            let total_weight: f64 = neighbor_centers.iter().map(|&(_, w)| w).sum();
            // A node on the spine wants the spine's line, and wants it ten times as
            // much as a branch wants the mean of its neighbours: the branches give way.
            let (target_center, weight) = if pin.spine.contains(&node) {
                (pin.line, 10.0)
            } else if neighbor_centers.is_empty() {
                (current_center, 0.05)
            } else {
                (neighbor_centers.iter().map(|&(c, w)| c * w).sum::<f64>() / total_weight, 1.0)
            };
            (node, target_center, size, weight)
        })
        .collect();

    // The rank keeps its crossing-minimised order; within it every node lands as close
    // to its target as the spacing allows, a crowded run sharing the shortfall both
    // ways (weighted isotonic regression — pushing only rightward from the first node
    // let every rank creep right each pass, and the parents follow, without end).
    let widths: Vec<f64> = desired.iter().map(|d| d.2).collect();
    let wants: Vec<f64> = desired.iter().map(|d| d.1 - d.2 / 2.0).collect();
    let weights: Vec<f64> = desired.iter().map(|d| d.3).collect();
    let mut xs = crate::compound::place_in_order(&widths, &wants, &weights, gaps, None);
    // The spine node lands on its line exactly; the rank's gaps hold, so the rest of
    // the rank slides with it.
    if let Some(i) = desired.iter().position(|d| pin.spine.contains(&d.0)) {
        let shift = pin.line - (xs[i] + widths[i] / 2.0);
        xs.iter_mut().for_each(|x| *x += shift);
    }
    for ((node, _, _, _), x) in desired.into_iter().zip(xs) {
        set_cross_pos(positions.get_mut(&node).unwrap(), axis, x);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restack_sizes_a_gap_for_the_turns_in_it_not_the_arrows_over_it() {
        // a -> b -> c straight down, plus a long arrow a -> d that drops straight
        // through: no gap holds a turn, so every gap is the plain rank spacing.
        let mut payload = rdg_schema::DiagramPayload::default();
        for id in ["a", "b", "c", "d"] {
            payload.nodes.push(rdg_schema::NodeDef { id: id.into(), ..Default::default() });
        }
        for (f, t) in [("a", "b"), ("b", "c"), ("c", "d"), ("a", "d")] {
            payload.edges.push(rdg_schema::EdgeDef { from: f.into(), to: t.into(), ..Default::default() });
        }
        let compiled = rdg_graph::build_graph(&payload).expect("compiles");
        let config = LayoutConfig::default();
        let layout = layout_topological(&compiled, &config).expect("lays out");
        let node = |id: &str| compiled.graph.node_indices().find(|&n| compiled.graph[n].id == id).map(|n| layout.positions[&n].clone()).expect("placed");
        let (a, b) = (node("a"), node("b"));
        assert!((b.y - (a.y + a.height) - f64::from(config.rank_spacing)).abs() < 1e-9, "gap {}", b.y - (a.y + a.height));
    }
    use crate::{LayoutConfig, compute_layout};
    use rdg_graph::build_graph;
    use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};

    fn flow(nodes: &[&str], edges: &[(&str, &str, &str)]) -> DiagramPayload {
        DiagramPayload {
            nodes: nodes.iter().map(|id| NodeDef { id: id.to_string(), label: id.to_string(), ..Default::default() }).collect(),
            edges: edges
                .iter()
                .map(|&(f, t, style)| EdgeDef {
                    from: f.to_string().into(),
                    to: t.to_string().into(),
                    edge_style: (!style.is_empty()).then(|| style.to_string()),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    fn centre(result: &crate::LayoutResult, compiled: &CompiledGraph, id: &str) -> f64 {
        let nl = &result.positions[&compiled.node_map[id]];
        nl.x + nl.width / 2.0
    }

    #[test]
    fn a_long_arrow_orders_the_layers_it_passes_through() {
        // a, b / c, d / f, e: c feeds f and e, and b also feeds f two layers down. On
        // c alone f and e tie and stay as seeded; the long arrow's dummy under b
        // breaks the tie, and f moves to b's side.
        let layers = vec![vec![0, 1], vec![2, 3], vec![4, 5]];
        let edges = [(0, 2), (1, 3), (2, 4), (2, 5), (1, 4)];
        let rank = |it: &usize| layers.iter().position(|l| l.contains(it)).expect("ranked");
        let (ordered, through) = order_through(&layers, &edges, rank, true);
        assert_eq!(ordered[2], vec![5, 4]);
        assert_eq!(through[1], vec![(1, 4, 2)], "the dummy sits after c and d");
    }

    #[test]
    fn an_item_with_no_arrow_on_the_sweep_side_keeps_its_slot() {
        // x, y over m, with only y -> m: sorting the top layer by the layer below
        // gives x no key. Seeded, x holds its slot; otherwise it goes to the end.
        let mut layers = vec![vec![0, 1], vec![2]];
        order_layers(&mut layers, &[(1, 2)], true);
        assert_eq!(layers[0], vec![0, 1]);
        order_layers(&mut layers, &[(1, 2)], false);
        assert_eq!(layers[0], vec![1, 0]);
    }

    #[test]
    fn a_branch_whose_only_arrow_lands_beside_the_main_path_stands_on_that_side() {
        // d fans out to t, a, b, u; a leads down the main path m, r to the ends p and
        // c; t's and u's only arrows both go to c. r's upper median over p and c is
        // c's slot, the same as the dummies' under t and u, so the plain sort leaves
        // one chain on the far side of the main path from c, where a swap of p and c
        // only moves the crossing to the other chain; the mean tells r from them.
        let layers = vec![vec![0], vec![1, 2, 3, 8], vec![4], vec![5], vec![6, 7]];
        let edges = [(0, 1), (0, 2), (0, 3), (0, 8), (2, 4), (4, 5), (5, 6), (5, 7), (1, 7), (8, 7)];
        let rank = |it: &usize| layers.iter().position(|l| l.contains(it)).expect("ranked");
        let side = |ordered: &Vec<Vec<usize>>| {
            let at = |layer: usize, it: usize| ordered[layer].iter().position(|&x| x == it).expect("placed");
            (at(1, 1) < at(1, 2), at(4, 7) < at(4, 6))
        };
        let (plain, _) = order_through(&layers, &edges, rank, false);
        assert_ne!(side(&plain).0, side(&plain).1, "the plain sort strands t: {plain:?}");
        let (seeded, _) = order_through(&layers, &edges, rank, true);
        assert_eq!(side(&seeded).0, side(&seeded).1, "{seeded:?}");
    }

    #[test]
    fn the_main_path_runs_straight_past_its_rejects() {
        // Two checks, each with a reject hanging off it (declared first, as authors
        // do): the path start, check1, step, check2, done keeps one line; the rejects
        // sit to the side. Centring each check between its reject and its next step
        // staggered the path by half a node per check.
        let payload = flow(
            &["start", "check1", "reject1", "step", "check2", "reject2", "done"],
            &[("start", "check1", ""), ("check1", "reject1", "error"), ("check1", "step", ""), ("step", "check2", ""), ("check2", "reject2", "error"), ("check2", "done", "")],
        );
        let compiled = build_graph(&payload).unwrap();
        let result = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
        let line = centre(&result, &compiled, "start");
        for id in ["check1", "step", "check2", "done"] {
            assert!((centre(&result, &compiled, id) - line).abs() < 0.5, "{id} at {} off the line at {line}", centre(&result, &compiled, id));
        }
    }

    #[test]
    fn the_layout_names_the_main_path_arrows_in_order() {
        let payload = flow(
            &["start", "check1", "reject1", "step", "check2", "reject2", "done"],
            &[("start", "check1", ""), ("check1", "reject1", "error"), ("check1", "step", ""), ("step", "check2", ""), ("check2", "reject2", "error"), ("check2", "done", "")],
        );
        let compiled = build_graph(&payload).unwrap();
        let result = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
        let steps: Vec<(&str, &str)> = result.spine.iter().map(|&e| compiled.graph.edge_endpoints(e).unwrap()).map(|(s, t)| (compiled.graph[s].id.as_str(), compiled.graph[t].id.as_str())).collect();
        assert_eq!(steps, [("start", "check1"), ("check1", "step"), ("step", "check2"), ("check2", "done")]);
    }

    #[test]
    fn a_same_rank_pair_joined_by_an_arrow_keeps_its_rank() {
        // primary and replica are asked to share a rank but primary feeds replica, so
        // the hint is dropped: primary stays on the rank after app, beside the cache,
        // and the main path app -> primary runs straight past it.
        let mut payload = flow(&["app", "cache", "primary", "replica"], &[("app", "cache", ""), ("app", "primary", ""), ("primary", "replica", "")]);
        payload.same_rank = vec![vec!["primary".into(), "replica".into()]];
        let compiled = build_graph(&payload).unwrap();
        let result = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
        let y = |id: &str| result.positions[&compiled.node_map[id]].y;
        assert!((y("primary") - y("cache")).abs() < 1e-9, "primary at {} and cache at {}", y("primary"), y("cache"));
        assert!((centre(&result, &compiled, "primary") - centre(&result, &compiled, "app")).abs() < 0.5);
    }

    #[test]
    fn a_same_rank_pair_joined_only_by_an_unconstrained_arrow_is_levelled() {
        // The same four nodes, but the arrow between the pair pushes nothing down
        // (`constraint: false`), so nothing contradicts the list: replica, which no
        // other arrow places, comes down beside primary. With the arrow constraining
        // (the test above) the list is dropped; with no list replica stays at the top.
        let draw = |levelled: bool| {
            let mut payload = flow(&["app", "cache", "primary", "replica"], &[("app", "cache", ""), ("app", "primary", ""), ("primary", "replica", "")]);
            payload.edges[2].constraint = Some(false);
            if levelled {
                payload.same_rank = vec![vec!["primary".into(), "replica".into()]];
            }
            let compiled = build_graph(&payload).unwrap();
            let result = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
            ["app", "primary", "replica"].map(|id| result.positions[&compiled.node_map[id]].y)
        };
        let [app, primary, replica] = draw(true);
        assert!((primary - replica).abs() < 1e-9 && primary > app, "primary at {primary}, replica at {replica}, app at {app}");
        let [app, primary, replica] = draw(false);
        assert!((replica - app).abs() < 1e-9 && primary > app, "no list: replica at {replica} stays beside app at {app}");
    }

    #[test]
    fn a_fan_that_pushes_nothing_down_still_levels_its_members() {
        // mon's fan to a and b is `constraint: false`. a (under api) still comes down
        // beside b (under api, db), as a fan's members do, and mon, which no other
        // arrow places, stays on the first tier beside api.
        let yaml = "nodes: [{id: api}, {id: db}, {id: a}, {id: b}, {id: mon}]\nedges:\n  - {from: api, to: db}\n  - {from: api, to: a}\n  - {from: db, to: b}\n";
        let draw = |fan: &str| {
            let compiled = build_graph(&DiagramPayload::from_yaml(&format!("{yaml}{fan}")).unwrap()).unwrap();
            let result = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
            ["api", "a", "b", "mon"].map(|id| result.positions[&compiled.node_map[id]].y)
        };
        let [api, a, b, mon] = draw("  - {from: mon, to: [a, b], constraint: false}\n");
        assert!((a - b).abs() < 1e-9 && (mon - api).abs() < 1e-9, "a at {a}, b at {b}; mon at {mon}, api at {api}");
        let [_, a, b, _] = draw("  - {from: mon, to: a, constraint: false}\n  - {from: mon, to: b, constraint: false}\n");
        assert!(a < b, "two single arrows level nothing: a at {a}, b at {b}");
    }

    #[test]
    fn two_branches_stand_further_apart_than_their_own_steps() {
        // d forks into two chains of two: the chains' heads are siblings but each
        // leads on, so they are set apart by one and a half rank gaps, not the node
        // spacing; the leaf reject beside the next step keeps the node spacing.
        let payload = flow(
            &["d", "a1", "b1", "a2", "b2", "e", "next", "reject"],
            &[("d", "a1", ""), ("d", "b1", ""), ("a1", "a2", ""), ("b1", "b2", ""), ("a2", "e", ""), ("e", "next", ""), ("e", "reject", "error")],
        );
        let compiled = build_graph(&payload).unwrap();
        let config = LayoutConfig::default();
        let result = compute_layout(&compiled, &config).unwrap();
        let gap = |a: &str, b: &str| {
            let (pa, pb) = (&result.positions[&compiled.node_map[a]], &result.positions[&compiled.node_map[b]]);
            (pb.x.max(pa.x) - pa.x.min(pb.x) - if pa.x < pb.x { pa.width } else { pb.width }).abs()
        };
        let wide = 1.5 * f64::from(config.rank_spacing);
        assert!(gap("a1", "b1") >= wide - 1e-6, "heads {} apart, wanted {wide}", gap("a1", "b1"));
        assert!((gap("next", "reject") - f64::from(config.node_spacing)).abs() < 1e-6, "step and reject {} apart", gap("next", "reject"));
    }

    fn chain_payload(ids: &[&str]) -> DiagramPayload {
        DiagramPayload {
            nodes: ids
                .iter()
                .map(|id| NodeDef {
                    id: id.to_string(),
                    label: id.to_string(),
                    ..Default::default()
                })
                .collect(),
            edges: ids
                .windows(2)
                .map(|w| EdgeDef {
                    from: w[0].to_string().into(),
                    to: w[1].to_string().into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn test_straight_chain_stays_vertically_aligned() {
        // A -> B -> C with no siblings should end up with all three sharing the same
        // x-center once straightened, instead of whatever the raw per-layer centering
        // happened to produce.
        let payload = chain_payload(&["a", "b", "c"]);
        let compiled = build_graph(&payload).unwrap();
        let result = compute_layout(&compiled, &LayoutConfig::default()).unwrap();

        let center = |id: &str| {
            let nl = &result.positions[&compiled.node_map[id]];
            nl.x + nl.width / 2.0
        };
        let (ca, cb, cc) = (center("a"), center("b"), center("c"));
        assert!(
            (ca - cb).abs() < 0.5,
            "a and b should share a center: {ca} vs {cb}"
        );
        assert!(
            (cb - cc).abs() < 0.5,
            "b and c should share a center: {cb} vs {cc}"
        );
    }

    #[test]
    fn test_straightening_does_not_overlap_siblings() {
        // n1 -> n2, n1 -> n3, n1 -> n4: three children in one rank. Straightening should
        // pull n1 toward their combined center without making any two children overlap.
        let payload = DiagramPayload {
            nodes: ["n1", "n2", "n3", "n4"]
                .iter()
                .map(|id| NodeDef {
                    id: id.to_string(),
                    label: id.to_string(),
                    ..Default::default()
                })
                .collect(),
            edges: ["n2", "n3", "n4"]
                .iter()
                .map(|to| EdgeDef {
                    from: "n1".to_string().into(),
                    to: to.to_string().into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let compiled = build_graph(&payload).unwrap();
        let result = compute_layout(&compiled, &LayoutConfig::default()).unwrap();

        let mut children: Vec<&NodeLayout> = ["n2", "n3", "n4"]
            .iter()
            .map(|id| &result.positions[&compiled.node_map[*id]])
            .collect();
        children.sort_by(|a, b| a.x.total_cmp(&b.x));
        for pair in children.windows(2) {
            assert!(
                pair[0].x + pair[0].width <= pair[1].x + 0.01,
                "siblings must not overlap after straightening"
            );
        }
    }

    #[test]
    fn test_explicit_width_height_override_skips_estimation() {
        let mut payload = chain_payload(&["a", "b"]);
        payload.nodes[0].width = Some(300.0);
        payload.nodes[0].height = Some(120.0);
        let compiled = build_graph(&payload).unwrap();
        let result = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
        let nl = &result.positions[&compiled.node_map["a"]];
        assert_eq!(nl.width, 300.0);
        assert_eq!(nl.height, 120.0);
    }

    #[test]
    fn strays_fill_a_block_after_the_flow_once_they_would_string_the_first_rank_out() {
        // Twelve nodes with no arrows beside a three-step chain: in the first rank they
        // would make a row of thirteen; instead they fill even rows of at most the
        // block width (√(1.3 × 15) → 5, so three rows of four) under the chain, in
        // the order they were written.
        let strays: Vec<String> = (0..12).map(|i| format!("s{i}")).collect();
        let mut nodes = vec!["a", "b", "c"];
        nodes.extend(strays.iter().map(String::as_str));
        let compiled = build_graph(&flow(&nodes, &[("a", "b", ""), ("b", "c", "")])).unwrap();
        let result = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
        let at = |id: &str| result.positions[&compiled.node_map[id]].clone();
        let mut rows: Vec<f64> = strays.iter().map(|s| at(s).y).collect();
        rows.dedup();
        assert_eq!(rows.len(), 3, "rows at {rows:?}");
        assert!(rows[0] > at("c").y, "the block starts under the chain");
        for row in strays.chunks(4) {
            let xs: Vec<f64> = row.iter().map(|s| at(s).x).collect();
            assert!(row.iter().all(|s| at(s).y == at(&row[0]).y) && xs.windows(2).all(|w| w[0] < w[1]), "{row:?} is one row, left to right: {xs:?}");
        }

        // One stray beside a wider flow keeps its slot in the first rank.
        let compiled = build_graph(&flow(&["a", "b", "c", "x"], &[("a", "b", ""), ("a", "c", "")])).unwrap();
        let result = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
        let y = |id: &str| result.positions[&compiled.node_map[id]].y;
        assert_eq!(y("x"), y("a"));
    }

    #[test]
    fn separate_parts_keep_the_order_they_were_written_in() {
        // Two chains with no arrow between them, a -> b written before c -> d: a's part
        // comes first, at the left top to bottom and at the top left to right.
        let compiled = build_graph(&flow(&["a", "b", "c", "d"], &[("a", "b", ""), ("c", "d", "")])).unwrap();
        for direction in [LayoutDirection::TopToBottom, LayoutDirection::LeftToRight] {
            let config = LayoutConfig { direction, ..LayoutConfig::default() };
            let result = compute_layout(&compiled, &config).unwrap();
            let at = |id: &str| result.positions[&compiled.node_map[id]].clone();
            let (a, c) = (at("a"), at("c"));
            match direction {
                LayoutDirection::TopToBottom => assert!(a.x < c.x, "a at x {} before c at x {}", a.x, c.x),
                LayoutDirection::LeftToRight => assert!(a.y < c.y, "a at y {} above c at y {}", a.y, c.y),
            }
        }
    }
}
