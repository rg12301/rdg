//! Folds a long strip of tiers into columns, like a long procedure continued in the
//! next column of a page: a chain of fifteen steps is otherwise fifteen times taller
//! than wide, and a reader (or a page) sees a square far more easily than a strip.

use std::collections::HashMap;

use petgraph::stable_graph::NodeIndex;

use crate::{LayoutConfig, LayoutDirection, NodeLayout};

/// A strip folds only from this many tiers, and only when it is this many times
/// longer along the flow than across it. The fold is a bet the review judges against
/// the unfolded strip on the routed result (measured: at 1.6 the fold never won, and
/// the extra candidate moved one group layout for the worse).
pub(crate) const FOLD_MIN_TIERS: usize = 4;
pub(crate) const FOLD_ASPECT: f64 = 2.2;
/// At most this many arrows may continue the strip across one column boundary (the
/// gutter between the columns holds a lane for each); more, and the strip stays a strip.
pub(crate) const FOLD_MAX_CONTINUATIONS: usize = 6;
/// A column boundary may sit this many tiers either side of the even split, where
/// fewer arrows cross it.
const FOLD_CUT_PLAY: usize = 2;

/// The columns a strip of `n` tiers folds into, or `None` when some boundary would be
/// crossed by more than [`FOLD_MAX_CONTINUATIONS`] arrows. `edges` holds every arrow as
/// `(tier from, tier to, id)`.
pub(crate) struct Columns {
    /// Column `c` holds the tiers `bounds[c]..bounds[c + 1]`.
    pub bounds: Vec<usize>,
    /// Per column, the arrows that leave it for a later column: they run up the gutter
    /// after it (the last column's list is empty).
    pub continuations: Vec<Vec<petgraph::stable_graph::EdgeIndex>>,
    /// The continuations that land on the next column's first tier: they enter it from
    /// above.
    pub entry: Vec<petgraph::stable_graph::EdgeIndex>,
}

impl Columns {
    /// The gutter after column `c`: two node gaps plus a lane per arrow running up it.
    pub fn gutter(&self, c: usize, config: &LayoutConfig) -> f64 {
        f64::from(config.node_spacing) * 2.0 + (self.continuations[c].len() + 1) as f64 * config.tokens.channel_pitch()
    }
}

pub(crate) fn columns(n: usize, cols: usize, edges: &[(usize, usize, petgraph::stable_graph::EdgeIndex)]) -> Option<Columns> {
    // Each boundary sits near its even split, at the tier the fewest arrows cross
    // (ties to the even split): every crossing arrow is a lane in the gutter.
    let per = n.div_ceil(cols);
    let mut bounds = vec![0];
    for k in 1..cols {
        let even = k * per;
        let lo = bounds.last().map_or(1, |&b| b + 1);
        let cut = (even.saturating_sub(FOLD_CUT_PLAY)..=even + FOLD_CUT_PLAY)
            .filter(|&t| t >= lo && t < n)
            .min_by_key(|&t| (edges.iter().filter(|&&(a, b, _)| a < t && b >= t).count(), t.abs_diff(even)))?;
        bounds.push(cut);
    }
    bounds.push(n);
    let column = |t: usize| bounds.windows(2).position(|w| t >= w[0] && t < w[1]);
    let mut continuations = vec![Vec::new(); cols];
    let mut entry = Vec::new();
    for &(a, b, e) in edges {
        let (Some(ca), Some(cb)) = (column(a), column(b)) else { continue };
        if cb > ca {
            continuations[ca].push(e);
            if b == bounds[cb] {
                entry.push(e);
            }
        }
    }
    (continuations.iter().all(|c| c.len() <= FOLD_MAX_CONTINUATIONS)).then_some(Columns { bounds, continuations, entry })
}

/// What a fold tells the router: the arrows continuing the strip enter the next
/// column's first node from above (`entry`) and run up the gutter between the
/// columns (`lanes`: the gutter's centre, across the flow).
#[derive(Debug, Default)]
pub(crate) struct FoldHints {
    pub entry: HashMap<petgraph::stable_graph::EdgeIndex, String>,
    pub lanes: HashMap<petgraph::stable_graph::EdgeIndex, f64>,
    /// Whether the strip was folded at all.
    pub folded: bool,
}

/// Folds `tiers` (each a rank's nodes, in flow order) into two or three columns when
/// the layout is a strip. Columns stand a gap apart that leaves room for the arrow
/// looping from the foot of one to the head of the next.
pub(crate) fn fold_strip(
    positions: &mut HashMap<NodeIndex, NodeLayout>,
    tiers: &[Vec<NodeIndex>],
    compiled: &rdg_graph::CompiledGraph,
    config: &LayoutConfig,
) -> FoldHints {
    use petgraph::visit::{EdgeRef, IntoEdgeReferences};
    let mut hints = FoldHints::default();
    let lr = config.direction == LayoutDirection::LeftToRight;
    // Only top-to-bottom strips fold: columns of a downward flow read like text,
    // while a left-to-right strip folded into bands either drags a ribbon of arrows
    // back across the page or loops its hops round the outside.
    if tiers.len() < FOLD_MIN_TIERS || lr || !config.fold {
        return hints;
    }
    // (main, cross) extents of a tier: along the flow and across it.
    let extent = |nodes: &[NodeIndex], positions: &HashMap<NodeIndex, NodeLayout>| {
        nodes.iter().filter_map(|n| positions.get(n)).fold((f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY), |(m0, m1, c0, c1), nl| {
            let (ma, mb, ca, cb) = if lr { (nl.x, nl.x + nl.width, nl.y, nl.y + nl.height) } else { (nl.y, nl.y + nl.height, nl.x, nl.x + nl.width) };
            (m0.min(ma), m1.max(mb), c0.min(ca), c1.max(cb))
        })
    };
    let all: Vec<NodeIndex> = tiers.iter().flatten().copied().collect();
    let (m0, m1, c0, c1) = extent(&all, positions);
    if !(m0.is_finite() && c0.is_finite()) || (m1 - m0) <= FOLD_ASPECT * (c1 - c0) {
        return hints;
    }
    let cols = (((m1 - m0) / (c1 - c0)).sqrt().round() as usize).clamp(2, 3);
    let tier_of: HashMap<NodeIndex, usize> = tiers.iter().enumerate().flat_map(|(t, ns)| ns.iter().map(move |&n| (n, t))).collect();
    let edges: Vec<(usize, usize, petgraph::stable_graph::EdgeIndex)> =
        compiled.graph.edge_references().filter_map(|e| Some((*tier_of.get(&e.source())?, *tier_of.get(&e.target())?, e.id()))).collect();
    // Too many arrows across a boundary and the fold would loop a ribbon round the
    // page instead of a few lines up the gutter.
    let Some(columns) = columns(tiers.len(), cols, &edges) else {
        return hints;
    };
    // The arrows that continue the strip in the next column enter its first node
    // from above.
    for &e in &columns.entry {
        hints.entry.insert(e, "top".to_string());
    }
    hints.folded = true;
    let mut cross_start = c0;
    for (col, conts) in columns.continuations.iter().enumerate() {
        let span = columns.bounds[col]..columns.bounds[col + 1];
        let nodes: Vec<NodeIndex> = tiers[span].iter().flatten().copied().collect();
        let (cm0, _, cc0, cc1) = extent(&nodes, positions);
        // Left to right the bands snake: every other band runs back the other way,
        // starting under the end of the band above, so the arrows from one band to
        // the next are short drops instead of a ribbon across the whole width. Top
        // to bottom the columns read like text.
        let mirror = lr && col % 2 == 1;
        for n in &nodes {
            if let Some(nl) = positions.get_mut(n) {
                if lr {
                    if mirror {
                        // Stacked from the right: the band's first tier ends where the
                        // band above ends, the next tier left of it, and so on.
                        nl.x = m1 - (nl.x - cm0) - nl.width;
                    } else {
                        nl.x -= cm0 - m0;
                    }
                    nl.y += cross_start - cc0;
                } else {
                    nl.y -= cm0 - m0;
                    nl.x += cross_start - cc0;
                }
            }
        }
        // The gutter after this column: where its continuations run up.
        let gap = columns.gutter(col, config);
        let gutter = cross_start + (cc1 - cc0) + gap / 2.0;
        for &e in conts {
            hints.lanes.insert(e, gutter);
        }
        cross_start += (cc1 - cc0) + gap;
    }
    hints
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_graph() -> rdg_graph::CompiledGraph {
        rdg_graph::build_graph(&rdg_schema::DiagramPayload::default()).expect("an empty diagram compiles")
    }

    #[test]
    fn columns_cut_where_the_fewest_arrows_cross() {
        use petgraph::stable_graph::EdgeIndex;
        let e = |k: usize| EdgeIndex::new(k);
        // Eleven tiers, two columns. Arrows across the cut candidates (tiers 4 to 8):
        // three over tier 4, two over tier 5, four over tier 6, three over 7 and 8, so
        // the strip is cut at tier 5.
        let edges = [
            (3, 4, e(0)), (3, 4, e(1)), (3, 4, e(2)),
            (4, 6, e(3)), (4, 5, e(9)),
            (5, 6, e(4)), (5, 6, e(5)), (5, 6, e(6)),
            (6, 8, e(7)), (6, 8, e(8)), (6, 8, e(10)),
        ];
        let c = columns(11, 2, &edges).expect("foldable");
        assert_eq!(c.bounds, vec![0, 5, 11]);
        assert_eq!(c.continuations[0], vec![e(3), e(9)]);
        assert!(c.continuations[1].is_empty());
        // Only the arrows landing on the next column's first tier enter it from above.
        assert_eq!(c.entry, vec![e(9)]);
        // More arrows over every candidate cut than the gutter holds: no fold.
        let many: Vec<_> = (0..7).map(|k| (0, 10, e(k))).collect();
        assert!(columns(11, 2, &many).is_none());
    }

    #[test]
    fn a_long_chain_folds_into_columns_and_a_square_does_not() {
        let config = LayoutConfig::default();
        let mut positions = HashMap::new();
        let tiers: Vec<Vec<NodeIndex>> = (0..12)
            .map(|i| {
                let n = NodeIndex::new(i);
                positions.insert(n, NodeLayout { x: 0.0, y: i as f64 * 100.0, width: 80.0, height: 40.0 });
                vec![n]
            })
            .collect();
        let hints = fold_strip(&mut positions, &tiers, &empty_graph(), &config);
        assert!(hints.lanes.is_empty() && hints.entry.is_empty());
        let max_y = positions.values().map(|p| p.y + p.height).fold(0.0, f64::max);
        let max_x = positions.values().map(|p| p.x + p.width).fold(0.0, f64::max);
        assert!(max_y < 700.0, "folded: {max_y}");
        assert!(max_x > 200.0, "spread into columns: {max_x}");
        // Every column starts at the top again.
        assert!(positions.values().filter(|p| p.y == 0.0).count() >= 2);

        let mut square = HashMap::new();
        let tiers: Vec<Vec<NodeIndex>> = (0..6).map(|i| { let n = NodeIndex::new(i); square.insert(n, NodeLayout { x: 0.0, y: i as f64 * 60.0, width: 300.0, height: 40.0 }); vec![n] }).collect();
        let before = square.clone();
        fold_strip(&mut square, &tiers, &empty_graph(), &config);
        assert_eq!(square[&NodeIndex::new(5)].y, before[&NodeIndex::new(5)].y);
    }
}
