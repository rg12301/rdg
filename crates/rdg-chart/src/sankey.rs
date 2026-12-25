//! Sankey diagrams: flows between stages, each band as wide as its value.
//!
//! The layout is d3-sankey's, ported step for step: a node's value is the larger of
//! what flows in and out; its column comes from its longest path from a source (or to
//! a sink) and the alignment; one value-to-pixel scale `ky` is set by the most crowded
//! column; each column is stacked and spread, then six rounds of relaxation pull every
//! node toward the weighted middle of its neighbours (`alpha = 0.99^i`) and push the
//! nodes of a column apart again (`beta = max(1 − alpha, (i + 1) / 6)`); a node's bands
//! are stacked in the order of their other ends. Declared `nodes` fix the order within
//! a column. Nodes are bars in their palette colour, bands are filled ribbons beneath
//! them in a tint of one end's colour, and each node is named with its value outside
//! the bar, toward the middle of the chart. A name that would push the columns apart
//! moves inside one of its node's bands instead, where the band holds it, and so does one
//! that would lie across a band's edge; failing that it stands off the flow.

use std::collections::HashMap;

use rdg_schema::chart::{ChartPayload, LinkColor, SankeyAlign};

use crate::Issue;
use crate::chrome::{Ctx, Header, MIN_CONTRAST, assemble, contrast};
use crate::format::Format;
use crate::labels::spread;
use crate::mindmap::{graphic_ink, rgb, tint};
use crate::scene::{Anchor, Baseline, Corners, Hatch, Hatched, Item, Join, Lights, Name, Path, Rect, Role, Scene, Seg, Shape, Stroke, with_alpha};

/// d3-sankey's relaxation rounds.
const ITERATIONS: usize = 6;

/// Points across and down a label at which its chip's colour is sampled.
const CHIP_GRID: (usize, usize) = (12, 4);

/// The flows as read: nodes in order (declared ones first, then the rest as the links
/// name them), links in author order as `(source, target, value)`.
struct Flows {
    ids: Vec<String>,
    labels: Vec<String>,
    colors: Vec<Option<String>>,
    links: Vec<(usize, usize, f64)>,
}

fn read(p: &ChartPayload) -> Flows {
    let mut f = Flows { ids: Vec::new(), labels: Vec::new(), colors: Vec::new(), links: Vec::new() };
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut add = |f: &mut Flows, id: &str, label: Option<&String>, color: Option<&String>| {
        *index.entry(id.to_string()).or_insert_with(|| {
            f.ids.push(id.to_string());
            f.labels.push(label.cloned().unwrap_or_else(|| id.to_string()));
            f.colors.push(color.cloned());
            f.ids.len() - 1
        })
    };
    for n in &p.nodes {
        add(&mut f, &n.id, n.label.as_ref(), n.color.as_ref());
    }
    for l in &p.links {
        let (s, t) = (add(&mut f, &l.from, None, None), add(&mut f, &l.to, None, None));
        f.links.push((s, t, l.value));
    }
    f
}

/// Every problem with a sankey payload.
pub(crate) fn issues(p: &ChartPayload) -> Vec<Issue> {
    let mut issues = Vec::new();
    let foreign = [("categories", !p.categories.is_empty()), ("series", !p.series.is_empty()), ("data", p.data.is_some()), ("slices", !p.slices.is_empty()), ("root", p.root.is_some()), ("x", p.x.is_some()), ("y", p.y.is_some())];
    for (field, set) in foreign {
        if set {
            issues.push(Issue::error(field, &format!("`{field}` is not a sankey field; a sankey is drawn from `links`")));
        }
    }
    if p.legend == Some(true) {
        issues.push(Issue::warning("legend", "a sankey names its nodes itself; `legend` is ignored"));
    }
    if p.links.is_empty() {
        issues.push(Issue { hint: Some("links: [{from: Visits, to: Signup, value: 1200}, …]".into()), ..Issue::error("links", "a sankey needs `links`: flows from one node to another") });
        return issues;
    }
    for (i, l) in p.links.iter().enumerate() {
        for (end, id) in [("from", &l.from), ("to", &l.to)] {
            if id.trim().is_empty() {
                issues.push(Issue::error(&format!("links[{i}].{end}"), "a link needs a node id at both ends"));
            }
        }
        if !l.value.is_finite() || l.value < 0.0 {
            issues.push(Issue::error(&format!("links[{i}].value"), "a flow is 0 or more"));
        }
        if l.from == l.to {
            issues.push(Issue { hint: Some("a flow that stays put is not a flow; drop the link".into()), ..Issue::error(&format!("links[{i}]"), &format!("`{}` links to itself", l.from)) });
        }
    }
    let named: Vec<&str> = p.links.iter().flat_map(|l| [l.from.as_str(), l.to.as_str()]).collect();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for (i, n) in p.nodes.iter().enumerate() {
        if let Some(first) = seen.insert(n.id.as_str(), i) {
            issues.push(Issue::error(&format!("nodes[{i}].id"), &format!("`{}` is declared twice (also nodes[{first}])", n.id)));
        }
        if !named.contains(&n.id.as_str()) {
            let hint = rdg_schema::closest_match(&n.id, named.iter().copied()).map(|m| format!("did you mean `{m}`?"));
            issues.push(Issue { hint, ..Issue::error(&format!("nodes[{i}].id"), &format!("no link names `{}`", n.id)) });
        }
        if n.color.as_deref().is_some_and(|c| rgb(c).is_none()) {
            issues.push(Issue::error(&format!("nodes[{i}].color"), "expected a hex colour such as `#257de0`"));
        }
    }
    if issues.iter().any(|i| i.error) {
        return issues;
    }
    if p.links.iter().map(|l| l.value).sum::<f64>() <= 0.0 {
        issues.push(Issue::error("links", "the flows add up to 0: there is nothing to draw"));
    }
    let f = read(p);
    if let Some(cycle) = find_cycle(f.ids.len(), &f.links) {
        let path: Vec<&str> = cycle.iter().map(|&i| f.ids[i].as_str()).collect();
        issues.push(Issue {
            hint: Some("a sankey flows one way; draw a returning flow as its own node (`Trial (renewed)`)".into()),
            ..Issue::error("links", &format!("the links run in a circle: {}", path.join(" → ")))
        });
    }
    issues
}

/// A cycle among the links as its nodes, the first repeated at the end; `None` when
/// the links run one way (depth-first search, sources in order, links in order).
fn find_cycle(n: usize, links: &[(usize, usize, f64)]) -> Option<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(s, t, _) in links {
        out[s].push(t);
    }
    // 0: not seen, 1: on the path, 2: done.
    let mut state = vec![0u8; n];
    for start in 0..n {
        if state[start] != 0 {
            continue;
        }
        let mut path = vec![start];
        let mut next = vec![0usize];
        state[start] = 1;
        while let (Some(&node), Some(k)) = (path.last(), next.last_mut()) {
            let Some(&t) = out[node].get(*k) else {
                state[node] = 2;
                path.pop();
                next.pop();
                continue;
            };
            *k += 1;
            match state[t] {
                0 => {
                    state[t] = 1;
                    path.push(t);
                    next.push(0);
                }
                1 => {
                    let from = path.iter().position(|&v| v == t).expect("a node on the path");
                    let mut cycle = path[from..].to_vec();
                    cycle.push(t);
                    return Some(cycle);
                }
                _ => {}
            }
        }
    }
    None
}

#[derive(Debug, Clone, Default)]
struct Node {
    value: f64,
    depth: usize,
    height: usize,
    layer: usize,
    y0: f64,
    y1: f64,
    /// Links out, in stacking order.
    out: Vec<usize>,
    /// Links in, in stacking order.
    inn: Vec<usize>,
}

#[derive(Debug, Clone)]
struct Link {
    source: usize,
    target: usize,
    value: f64,
    width: f64,
    /// Middle of the band at the source and at the target.
    y0: f64,
    y1: f64,
}

/// d3-sankey's layout on one axis: columns and the y of every node and band in a plot
/// `extent` px tall. Columns are x-free; the caller spaces them.
struct Sankey {
    nodes: Vec<Node>,
    links: Vec<Link>,
    columns: Vec<Vec<usize>>,
    /// The gap between nodes of a column.
    py: f64,
    /// Pixels per unit of value.
    ky: f64,
}

impl Sankey {
    /// `fixed`: keep each column in node order (declared nodes), never re-sort it by y.
    fn new(n: usize, links: &[(usize, usize, f64)], align: SankeyAlign, extent: f64, padding: f64, fixed: bool) -> Self {
        let mut nodes = vec![Node::default(); n];
        let links: Vec<Link> = links.iter().map(|&(source, target, value)| Link { source, target, value, width: 0.0, y0: 0.0, y1: 0.0 }).collect();
        for (i, l) in links.iter().enumerate() {
            nodes[l.source].out.push(i);
            nodes[l.target].inn.push(i);
        }
        for node in &mut nodes {
            let sum = |ls: &[usize]| ls.iter().map(|&i| links[i].value).sum::<f64>();
            node.value = sum(&node.out).max(sum(&node.inn));
        }
        let mut s = Sankey { nodes, links, columns: Vec::new(), py: 0.0, ky: 0.0 };
        s.depths();
        s.layers(align);
        s.breadths(extent, padding, fixed);
        s.link_breadths();
        s
    }

    /// Depth: the longest path from a source (breadth first, each visit overwriting);
    /// height: the same backwards. The links run one way (checked by [`issues`]).
    fn depths(&mut self) {
        for forward in [true, false] {
            let mut current: Vec<bool> = vec![true; self.nodes.len()];
            let mut x = 0;
            while current.contains(&true) {
                let mut next = vec![false; self.nodes.len()];
                for (i, _) in current.iter().enumerate().filter(|(_, c)| **c) {
                    let node = &mut self.nodes[i];
                    let ends: Vec<usize> = if forward {
                        node.depth = x;
                        node.out.iter().map(|&l| self.links[l].target).collect()
                    } else {
                        node.height = x;
                        node.inn.iter().map(|&l| self.links[l].source).collect()
                    };
                    ends.into_iter().for_each(|e| next[e] = true);
                }
                x += 1;
                assert!(x <= self.nodes.len() + 1, "the links run one way");
                current = next;
            }
        }
    }

    /// Each node's column from the alignment; columns list nodes in node order.
    fn layers(&mut self, align: SankeyAlign) {
        let n = self.nodes.iter().map(|d| d.depth).max().unwrap_or(0) + 1;
        let mut columns = vec![Vec::new(); n];
        for i in 0..self.nodes.len() {
            let node = &self.nodes[i];
            let at = match align {
                SankeyAlign::Left => node.depth as f64,
                SankeyAlign::Right => n as f64 - 1.0 - node.height as f64,
                SankeyAlign::Justify if node.out.is_empty() => n as f64 - 1.0,
                SankeyAlign::Justify => node.depth as f64,
                SankeyAlign::Center if !node.inn.is_empty() => node.depth as f64,
                SankeyAlign::Center if !node.out.is_empty() => node.out.iter().map(|&l| self.nodes[self.links[l].target].depth).min().unwrap_or(0) as f64 - 1.0,
                SankeyAlign::Center => 0.0,
            };
            let layer = at.floor().clamp(0.0, n as f64 - 1.0) as usize;
            self.nodes[i].layer = layer;
            columns[layer].push(i);
        }
        self.columns = columns;
    }

    fn breadths(&mut self, extent: f64, padding: f64, fixed: bool) {
        let most = self.columns.iter().map(Vec::len).max().unwrap_or(1);
        self.py = padding.min(extent / (most as f64 - 1.0));
        self.initialize(extent);
        for i in 0..ITERATIONS {
            let alpha = 0.99f64.powi(i as i32);
            let beta = (1.0 - alpha).max((i + 1) as f64 / ITERATIONS as f64);
            self.relax(false, alpha, beta, extent, fixed);
            self.relax(true, alpha, beta, extent, fixed);
        }
    }

    /// Stacks every column from the top with `py` gaps, then shares the column's slack
    /// out evenly (a gap above each node and one under the last).
    fn initialize(&mut self, extent: f64) {
        let py = self.py;
        let sum = |c: &Vec<usize>, nodes: &[Node]| c.iter().map(|&i| nodes[i].value).sum::<f64>();
        self.ky = self.columns.iter().filter(|c| !c.is_empty()).map(|c| (extent - (c.len() as f64 - 1.0) * py) / sum(c, &self.nodes)).fold(f64::INFINITY, f64::min);
        for c in 0..self.columns.len() {
            let column = self.columns[c].clone();
            let mut y = 0.0;
            for &i in &column {
                let node = &mut self.nodes[i];
                node.y0 = y;
                node.y1 = y + node.value * self.ky;
                y = node.y1 + py;
                for &l in &self.nodes[i].out.clone() {
                    self.links[l].width = self.links[l].value * self.ky;
                }
            }
            let share = (extent - y + py) / (column.len() as f64 + 1.0);
            for (k, &i) in column.iter().enumerate() {
                self.nodes[i].y0 += share * (k + 1) as f64;
                self.nodes[i].y1 += share * (k + 1) as f64;
            }
            for &i in &column {
                self.sort_out(i);
                self.sort_in(i);
            }
        }
    }

    /// One sweep: right to left moving each node toward its targets (`forward` false),
    /// or left to right toward its sources; then the column is re-sorted (unless its
    /// order is fixed) and its collisions resolved with strength `beta`.
    fn relax(&mut self, forward: bool, alpha: f64, beta: f64, extent: f64, fixed: bool) {
        let n = self.columns.len();
        let order: Vec<usize> = if forward { (1..n).collect() } else { (0..n.saturating_sub(1)).rev().collect() };
        for c in order {
            for &i in &self.columns[c].clone() {
                let (mut y, mut w) = (0.0, 0.0);
                let links = if forward { &self.nodes[i].inn } else { &self.nodes[i].out };
                for &l in links {
                    let link = &self.links[l];
                    let (source, target) = (link.source, link.target);
                    let v = link.value * (self.nodes[target].layer as f64 - self.nodes[source].layer as f64);
                    y += if forward { self.target_top(source, target) } else { self.source_top(source, target) } * v;
                    w += v;
                }
                if w <= 0.0 {
                    continue;
                }
                let dy = (y / w - self.nodes[i].y0) * alpha;
                self.nodes[i].y0 += dy;
                self.nodes[i].y1 += dy;
                self.reorder_node_links(i);
            }
            if !fixed {
                let nodes = &self.nodes;
                self.columns[c].sort_by(|&a, &b| nodes[a].y0.total_cmp(&nodes[b].y0));
            }
            self.resolve_collisions(c, beta, extent);
        }
    }

    /// From the middle node out, pushes overlapping nodes up and down, then back
    /// inside `[0, extent]` from the bottom and the top.
    fn resolve_collisions(&mut self, c: usize, alpha: f64, extent: f64) {
        let column = self.columns[c].clone();
        let i = column.len() >> 1;
        let Some(&subject) = column.get(i) else { return };
        let (top, bottom) = (self.nodes[subject].y0 - self.py, self.nodes[subject].y1 + self.py);
        self.push_up(&column, top, i as isize - 1, alpha);
        self.push_down(&column, bottom, i + 1, alpha);
        self.push_up(&column, extent, column.len() as isize - 1, alpha);
        self.push_down(&column, 0.0, 0, alpha);
    }

    fn push_down(&mut self, column: &[usize], mut y: f64, from: usize, alpha: f64) {
        for &i in column.iter().skip(from) {
            let node = &mut self.nodes[i];
            let dy = (y - node.y0) * alpha;
            if dy > 1e-6 {
                node.y0 += dy;
                node.y1 += dy;
            }
            y = node.y1 + self.py;
        }
    }

    fn push_up(&mut self, column: &[usize], mut y: f64, from: isize, alpha: f64) {
        let Ok(from) = usize::try_from(from) else { return };
        for &i in column[..=from].iter().rev() {
            let node = &mut self.nodes[i];
            let dy = (node.y1 - y) * alpha;
            if dy > 1e-6 {
                node.y0 -= dy;
                node.y1 -= dy;
            }
            y = node.y0 - self.py;
        }
    }

    /// The `target.y0` that would make the band from `source` level.
    fn target_top(&self, source: usize, target: usize) -> f64 {
        let s = &self.nodes[source];
        let mut y = s.y0 - (s.out.len() as f64 - 1.0) * self.py / 2.0;
        for &l in &s.out {
            if self.links[l].target == target {
                break;
            }
            y += self.links[l].width + self.py;
        }
        for &l in &self.nodes[target].inn {
            if self.links[l].source == source {
                break;
            }
            y -= self.links[l].width;
        }
        y
    }

    /// The `source.y0` that would make the band into `target` level.
    fn source_top(&self, source: usize, target: usize) -> f64 {
        let t = &self.nodes[target];
        let mut y = t.y0 - (t.inn.len() as f64 - 1.0) * self.py / 2.0;
        for &l in &t.inn {
            if self.links[l].source == source {
                break;
            }
            y += self.links[l].width + self.py;
        }
        for &l in &self.nodes[source].out {
            if self.links[l].target == target {
                break;
            }
            y -= self.links[l].width;
        }
        y
    }

    /// After node `i` moved: its neighbours re-stack their bands by the other end's y.
    fn reorder_node_links(&mut self, i: usize) {
        for l in self.nodes[i].inn.clone() {
            self.sort_out(self.links[l].source);
        }
        for l in self.nodes[i].out.clone() {
            self.sort_in(self.links[l].target);
        }
    }

    /// Node `i`'s bands out, by their target's top (then author order).
    fn sort_out(&mut self, i: usize) {
        let mut out = std::mem::take(&mut self.nodes[i].out);
        out.sort_by(|&a, &b| self.nodes[self.links[a].target].y0.total_cmp(&self.nodes[self.links[b].target].y0).then(a.cmp(&b)));
        self.nodes[i].out = out;
    }

    /// Node `i`'s bands in, by their source's top (then author order).
    fn sort_in(&mut self, i: usize) {
        let mut inn = std::mem::take(&mut self.nodes[i].inn);
        inn.sort_by(|&a, &b| self.nodes[self.links[a].source].y0.total_cmp(&self.nodes[self.links[b].source].y0).then(a.cmp(&b)));
        self.nodes[i].inn = inn;
    }

    /// Each node's bands stacked from its top, out on the right and in on the left.
    fn link_breadths(&mut self) {
        for node in &self.nodes {
            let (mut y0, mut y1) = (node.y0, node.y0);
            for &l in &node.out {
                let link = &mut self.links[l];
                link.y0 = y0 + link.width / 2.0;
                y0 += link.width;
            }
            for &l in &node.inn {
                let link = &mut self.links[l];
                link.y1 = y1 + link.width / 2.0;
                y1 += link.width;
            }
        }
    }
}

/// Each node's palette slot (`None`: the neutral grey) and a note when the palette ran
/// out. Slots go in node order; past the palette, whole columns from the left keep
/// their colours while they fit and the rest are grey, so no column mixes the two.
fn slots(s: &Sankey, palette: usize) -> (Vec<Option<usize>>, Option<String>) {
    let n = s.nodes.len();
    let mut coloured = vec![true; n];
    let mut note = None;
    if n > palette {
        let mut count = 0;
        let mut grey = 0;
        for column in &s.columns {
            let fits = count + column.len() <= palette && grey == 0;
            if fits {
                count += column.len();
            } else {
                grey += column.len();
                column.iter().for_each(|&i| coloured[i] = false);
            }
        }
        note = Some(format!("{n} nodes, but the palette has {palette} colours: the {grey} nodes of the columns past them are grey"));
    }
    let mut next = 0;
    let slots = coloured
        .iter()
        .map(|&c| {
            c.then(|| {
                next += 1;
                next - 1
            })
        })
        .collect();
    (slots, note)
}

/// Where a node's label sits: right of the node or left of it, and its middle y when it
/// was put somewhere (inside a band, or off the flow) rather than at its node's middle.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spot {
    right: bool,
    at: Option<f64>,
}

/// Each label's middle y: a label with a place of its own there; the rest of a column's
/// side at their nodes' middles, spread `step` apart. `None` when one of the rest would
/// come within `step` of a label with its own place.
fn label_ys(s: &Sankey, spots: &[Spot], step: f64) -> Option<Vec<f64>> {
    let mut ys = vec![0.0; s.nodes.len()];
    for column in &s.columns {
        for side in [true, false] {
            let all: Vec<usize> = column.iter().copied().filter(|&i| spots[i].right == side).collect();
            let mut free: Vec<usize> = all.iter().copied().filter(|&i| spots[i].at.is_none()).collect();
            let mid = |i: usize| (s.nodes[i].y0 + s.nodes[i].y1) / 2.0;
            free.sort_by(|&a, &b| mid(a).total_cmp(&mid(b)));
            let spread_ys = spread(&free.iter().map(|&i| mid(i)).collect::<Vec<_>>(), step, f64::NEG_INFINITY, f64::INFINITY);
            free.iter().zip(spread_ys).for_each(|(&i, y)| ys[i] = y);
            all.iter().for_each(|&i| if let Some(y) = spots[i].at { ys[i] = y });
            let mut side_ys: Vec<f64> = all.iter().map(|&i| ys[i]).collect();
            side_ys.sort_by(f64::total_cmp);
            if side_ys.windows(2).any(|w| w[1] - w[0] < step - 1e-9) {
                return None;
            }
        }
    }
    Some(ys)
}

/// What a label needs to sit inside a band: the node width, the gap between a node and
/// its label, and the label's line with padding above and below.
struct Room {
    dx: f64,
    gap: f64,
    line: f64,
}

impl Room {
    /// The middle y at which node `i`'s label, `w` wide, sits inside band `l` on the
    /// node's `right` (or left) side at column pitch `kx`: where the band holds the line
    /// over the label's whole width, within the gap, no other band crossing it.
    fn inside(&self, s: &Sankey, i: usize, l: usize, right: bool, w: f64, kx: f64) -> Option<f64> {
        if w + 2.0 * self.gap > kx - self.dx {
            return None;
        }
        let (a, b) = self.span(s, i, right, w, kx);
        let band = &s.links[l];
        let (lo, hi) = sweep(s, band, kx, self.dx, a, b)?;
        let (top, bottom) = (hi - band.width / 2.0, lo + band.width / 2.0);
        if bottom - top < self.line {
            return None;
        }
        let y = (top + bottom) / 2.0;
        let (y0, y1) = (y - self.line / 2.0, y + self.line / 2.0);
        let crossed = s.links.iter().enumerate().filter(|&(k, o)| k != l && o.width > 0.0).any(|(_, o)| sweep(s, o, kx, self.dx, a, b).is_some_and(|(lo, hi)| lo - o.width / 2.0 < y1 && hi + o.width / 2.0 > y0));
        (!crossed).then_some(y)
    }

    /// The x range of node `i`'s label, `w` wide, right or left of it.
    fn span(&self, s: &Sankey, i: usize, right: bool, w: f64, kx: f64) -> (f64, f64) {
        let face = s.nodes[i].layer as f64 * kx + if right { self.dx } else { 0.0 };
        if right { (face + self.gap, face + self.gap + w) } else { (face - self.gap - w, face - self.gap) }
    }

    /// The middle ys at which node `i`'s label stands just above and just below the node
    /// and its bands on that side, no further than a line from the node and beside no
    /// other node of its column.
    fn off_flow(&self, s: &Sankey, i: usize, right: bool, w: f64, kx: f64) -> Vec<f64> {
        let node = &s.nodes[i];
        let (a, b) = self.span(s, i, right, w, kx);
        let bands = if right { &node.out } else { &node.inn };
        let (top, bottom) = bands.iter().filter_map(|&l| sweep(s, &s.links[l], kx, self.dx, a, b).map(|(lo, hi)| (lo - s.links[l].width / 2.0, hi + s.links[l].width / 2.0))).fold((node.y0, node.y1), |(t, u), (lo, hi)| (t.min(lo), u.max(hi)));
        [(top - self.line / 2.0, node.y0 - top), (bottom + self.line / 2.0, bottom - node.y1)]
            .into_iter()
            .filter(|&(y, away)| away <= self.line && s.columns[node.layer].iter().all(|&o| o == i || s.nodes[o].y1 <= y - self.line / 2.0 || s.nodes[o].y0 >= y + self.line / 2.0))
            .map(|(y, _)| y)
            .collect()
    }
}

/// The y range band `l`'s middle sweeps over `[a, b]` (cut to its own span) at column
/// pitch `kx`, or `None` where the band does not reach. Its edges are cubics with both
/// control points at the middle x: across, `1.5t(1 − t) + t³` of the span; down,
/// `3t² − 2t³` of the drop, both rising with `t`.
fn sweep(s: &Sankey, l: &Link, kx: f64, dx: f64, a: f64, b: f64) -> Option<(f64, f64)> {
    let (sx, tx) = (s.nodes[l.source].layer as f64 * kx + dx, s.nodes[l.target].layer as f64 * kx);
    let (a, b) = (a.max(sx), b.min(tx));
    if a >= b {
        return None;
    }
    let t_at = |x: f64| {
        let u = (x - sx) / (tx - sx);
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..40 {
            let t: f64 = (lo + hi) / 2.0;
            if 1.5 * t * (1.0 - t) + t * t * t < u { lo = t } else { hi = t }
        }
        (lo + hi) / 2.0
    };
    let y = |t: f64| l.y0 + (l.y1 - l.y0) * t * t * (3.0 - 2.0 * t);
    let (ya, yb) = (y(t_at(a)), y(t_at(b)));
    Some((ya.min(yb), ya.max(yb)))
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    // `crate::layout` refused any payload with errors.
    let f = read(p);
    let c = &ctx.theme.chart;
    let sk = &c.sankey;
    let vl = &c.value_label;
    let s = Sankey::new(f.ids.len(), &f.links, p.align.unwrap_or_default(), c.plot.height, sk.node_padding, !p.nodes.is_empty());
    let (slots, note) = slots(&s, c.palette.len());
    let fills: Vec<String> = (0..s.nodes.len())
        .map(|i| match (f.colors[i].clone().filter(|_| ctx.theme.custom_colors), slots[i]) {
            (Some(own), _) => own,
            (None, Some(k)) => c.palette[k].clone(),
            (None, None) => c.other.clone(),
        })
        .collect();

    // A node's hatch, when the theme hatches and the node is tall enough to show two of
    // its periods; a shorter one is a smudge, so it is drawn plain.
    let hatches: Vec<Option<Hatch>> = s.nodes.iter().zip(&slots).zip(&fills).map(|((n, k), fill)| k.filter(|_| n.y1 - n.y0 >= 2.0 * c.hatch_spacing).and_then(|k| ctx.hatch(k, fill))).collect();
    let band_end = |l: &Link| match p.link_color.unwrap_or_default() {
        LinkColor::Source => Some(l.source),
        LinkColor::Target => Some(l.target),
        LinkColor::Neutral => None,
    };
    // Where the theme hatches its greys alone cannot tell the bands apart: a band carries
    // its end node's hatch, in lines that clear 3:1 on its tint, and an outline that
    // clears 3:1 on the surface, which a light tint does not.
    let band_hatch = |l: &Link| band_end(l).and_then(|e| hatches[e].clone());
    let hatched = |l: &Link| l.width > 0.0 && band_hatch(l).is_some();

    // --- Labels: toward the middle, stacked apart where a column's nodes are close ------
    let values: Vec<f64> = s.nodes.iter().map(|n| n.value).collect();
    let most = values.iter().copied().fold(0.0, f64::max);
    // One prefix for the chart, the decimals each value needs.
    let base = Format::for_ticks(most, most, rdg_schema::chart::NumberFormat::Auto, false);
    let units = p.units.as_deref().map(|u| format!(" {u}")).unwrap_or_default();
    let value_text = |v: f64| format!("{}{units}", base.for_values(&[v]).format(v));
    let texts: Vec<String> = (0..s.nodes.len()).map(|i| format!("{} {}", f.labels[i], value_text(values[i]))).collect();
    let widths: Vec<f64> = texts.iter().map(|t| ctx.text_width(t, vl.size)).collect();
    let cols = s.columns.len();
    let lh = ctx.line_height(vl.size);
    let step = lh + sk.label_spacing;
    let dx = sk.node_width;
    let kx0 = (c.plot.width - dx) / (cols as f64 - 1.0);
    let room = |line: f64| Room { dx, gap: sk.label_gap, line };
    let label_span = |i: usize, right: bool, kx: f64| room(lh).span(&s, i, right, widths[i], kx);
    let covers = |l: &Link, a: f64, b: f64, top: f64, bottom: f64, kx: f64| sweep(&s, l, kx, dx, a, b).is_some_and(|(lo, hi)| lo - l.width / 2.0 < bottom && hi + l.width / 2.0 > top);
    let on_hatch = |i: usize, right: bool, y: f64, kx: f64| {
        let (a, b) = label_span(i, right, kx);
        s.links.iter().any(|l| hatched(l) && covers(l, a, b, y - lh / 2.0, y + lh / 2.0, kx))
    };
    // Across a band's edge: some band runs behind a part of the label only.
    let split = |i: usize, right: bool, y: f64, kx: f64| {
        let (a, b) = label_span(i, right, kx);
        let (top, bottom) = (y - lh / 2.0, y + lh / 2.0);
        let holds = |l: &Link| sweep(&s, l, kx, dx, a, b).is_some_and(|(lo, hi)| hi - l.width / 2.0 <= top + 1e-6 && lo + l.width / 2.0 >= bottom - 1e-6);
        s.links.iter().any(|l| l.width > 0.0 && covers(l, a, b, top + 1e-6, bottom - 1e-6, kx) && !holds(l))
    };

    // A gap holds the right-side labels of the column before it and the left-side labels
    // of the one after; each must clear the far column, and two at one height each other.
    let gap_needs = |g: usize, spots: &[Spot], ys: &[f64]| {
        let (before, after): (Vec<usize>, Vec<usize>) = (s.columns[g].iter().copied().filter(|&i| spots[i].right).collect(), s.columns[g + 1].iter().copied().filter(|&i| !spots[i].right).collect());
        let alone = before.iter().chain(&after).map(|&i| widths[i] + sk.label_gap).fold(0.0, f64::max);
        let facing = before
            .iter()
            .flat_map(|&a| after.iter().map(move |&b| (a, b)))
            .filter(|&(a, b)| (ys[a] - ys[b]).abs() < step)
            .map(|(a, b)| widths[a] + widths[b] + 2.0 * sk.label_gap)
            .fold(0.0, f64::max);
        dx + alone.max(facing) + sk.label_gap
    };
    let pitch = |spots: &[Spot], ys: &[f64]| (0..cols - 1).map(|g| gap_needs(g, spots, ys)).fold(kx0, f64::max);

    // The left half's labels go right of their node, the right half's left of it. An end
    // column has its labels outside, over the bare canvas, when a band there is hatched or
    // when one of its labels finds no single ground inside.
    let ends = [0, cols - 1];
    let mut outside = ends.map(|e| s.links.iter().any(|l| hatched(l) && [l.source, l.target].iter().any(|&n| s.nodes[n].layer == e)));
    let (spots, ys, kx) = loop {
        let is_out = |layer: usize| ends.iter().zip(outside).any(|(&e, out)| out && e == layer);
        let mut spots: Vec<Spot> = s.nodes.iter().map(|n| Spot { right: (2 * n.layer < cols) != is_out(n.layer), at: None }).collect();
        let mut ys = label_ys(&s, &spots, step).expect("labels beside their nodes spread apart");
        // Columns spaced so every label fits its gap, beside one facing it. A label that
        // widens its gap moves inside one of its node's bands that holds it, the move that
        // narrows the chart most first, then the one nearest the node's middle.
        let mut kx = pitch(&spots, &ys);
        while kx > kx0 + 1e-9 {
            let over: Vec<usize> = (0..cols - 1).filter(|&g| gap_needs(g, &spots, &ys) > kx0 + 1e-9).collect();
            let mut best: Option<(f64, f64, usize, Spot, Vec<f64>)> = None;
            for (i, node) in s.nodes.iter().enumerate() {
                let widens = over.iter().any(|&g| (node.layer == g && spots[i].right) || (node.layer == g + 1 && !spots[i].right));
                if spots[i].at.is_some() || !widens {
                    continue;
                }
                for (right, bands) in [(true, &node.out), (false, &node.inn)] {
                    for &l in bands {
                        let Some(y) = room(lh + 2.0 * vl.padding).inside(&s, i, l, right, widths[i], kx0) else { continue };
                        let mut tried = spots.clone();
                        tried[i] = Spot { right, at: Some(y) };
                        let Some(tried_ys) = label_ys(&s, &tried, step) else { continue };
                        let (k, drift) = (pitch(&tried, &tried_ys), (y - (node.y0 + node.y1) / 2.0).abs());
                        if k < kx - 1e-9 && best.as_ref().is_none_or(|b| (k, drift) < (b.0, b.1)) {
                            best = Some((k, drift, i, tried[i], tried_ys));
                        }
                    }
                }
            }
            let Some((k, _, i, spot, tried_ys)) = best else { break };
            (kx, spots[i], ys) = (k, spot, tried_ys);
        }
        // A label on a hatch or across a band's edge moves inside the thickest plain band
        // of its node that holds it, on either side, or off the flow beside its node, where
        // that widens no gap. When one is on a hatch or changes side, its column follows.
        for (layer, column) in s.columns.iter().enumerate() {
            let hatch = column.iter().any(|&i| on_hatch(i, spots[i].right, ys[i], kx));
            let (first, rest): (Vec<usize>, Vec<usize>) = column.iter().partition(|&&i| hatch || split(i, spots[i].right, ys[i], kx));
            let before: Vec<bool> = first.iter().map(|&i| spots[i].right).collect();
            for (follows, group) in [(false, &first), (true, &rest)] {
                if follows && first.iter().zip(&before).all(|(&i, &b)| spots[i].right == b) {
                    break;
                }
                for &i in group {
                    let node = &s.nodes[i];
                    let mid = (node.y0 + node.y1) / 2.0;
                    let mut bands: Vec<(bool, usize)> = [(true, &node.out), (false, &node.inn)].into_iter().flat_map(|(right, bands)| bands.iter().map(move |&l| (right, l))).filter(|&(_, l)| !hatched(&s.links[l])).collect();
                    let drift = |&(right, l): &(bool, usize)| ((if right { s.links[l].y0 } else { s.links[l].y1 }) - mid).abs();
                    bands.sort_by(|a, b| s.links[b.1].width.total_cmp(&s.links[a.1].width).then(drift(a).total_cmp(&drift(b))));
                    let inside = [lh + 2.0 * vl.padding, lh].into_iter().flat_map(|line| bands.iter().map(move |&(right, l)| (line, right, l))).filter_map(|(line, right, l)| room(line).inside(&s, i, l, right, widths[i], kx).map(|y| (right, y)));
                    let off = [spots[i].right, !spots[i].right].into_iter().filter(|_| !follows && !ends.contains(&layer)).flat_map(|right| room(lh).off_flow(&s, i, right, widths[i], kx).into_iter().map(move |y| (right, y))).filter(|&(right, y)| {
                        let (a, b) = label_span(i, right, kx);
                        !s.links.iter().any(|l| l.width > 0.0 && covers(l, a, b, y - lh / 2.0 + 1e-6, y + lh / 2.0 - 1e-6, kx))
                    });
                    let moved = inside.chain(off).find_map(|(right, y)| {
                        let mut tried = spots.clone();
                        tried[i] = Spot { right, at: Some(y) };
                        label_ys(&s, &tried, step).filter(|t| pitch(&tried, t) <= kx + 1e-9).map(|t| (tried, t))
                    });
                    if let Some(moved) = moved {
                        (spots, ys) = moved;
                    }
                }
            }
        }
        let crowded = ends.map(|e| s.columns[e].iter().any(|&i| split(i, spots[i].right, ys[i], kx)));
        if crowded == [false; 2] {
            break (spots, ys, kx);
        }
        (0..2).for_each(|k| outside[k] |= crowded[k]);
    };
    let x0 = |i: usize| s.nodes[i].layer as f64 * kx;

    let canvas = p.canvas.as_ref();
    let surface = canvas.and_then(|c| c.background.as_deref()).unwrap_or(&ctx.theme.canvas.background);

    // --- Bands, beneath the nodes --------------------------------------------------------
    let mut items = Vec::new();
    let band_fill = |l: &Link| band_end(l).map_or_else(|| c.other.clone(), |e| fills[e].clone());
    let mut joins = Vec::new();
    for (b, l) in s.links.iter().filter(|l| l.width > 0.0).enumerate() {
        joins.push(Join { link: s.nodes.len() + b, from: l.source, to: l.target, aside: false });
        let (end, fill) = (band_end(l), band_fill(l));
        let (sx, tx) = (x0(l.source) + dx, x0(l.target));
        let mx = (sx + tx) / 2.0;
        let h = l.width / 2.0;
        let segs = vec![
            Seg::Move(sx, l.y0 - h),
            Seg::Cubic(mx, l.y0 - h, mx, l.y1 - h, tx, l.y1 - h),
            Seg::Line(tx, l.y1 + h),
            Seg::Cubic(mx, l.y1 + h, mx, l.y0 + h, sx, l.y0 + h),
            Seg::Close,
        ];
        let under = tint(&fill, surface, sk.link_opacity);
        let edge = c.hatch.then(|| Stroke { color: graphic_ink(&under, &[surface], ctx.ink_on(surface)), width: sk.link_edge, dash: None });
        let path = Path { segs, fill: Some(with_alpha(&fill, sk.link_opacity)), stroke: edge };
        let shape = match band_hatch(l) {
            Some(h) => Shape::Hatched(Hatched { path, hatch: Hatch { color: graphic_ink(&under, &[&under], ctx.ink_on(&under)), ..h } }),
            None => Shape::Path(path),
        };
        items.push(Item { role: Role::Mark, series: end.and_then(|e| slots[e]), name: Some(Name::new(&format!("{} → {}", f.labels[l.source], f.labels[l.target]), ": ", &value_text(l.value))), datum: Some(s.nodes.len() + b), shape });
    }

    // --- Nodes -----------------------------------------------------------------------------
    for (i, node) in s.nodes.iter().enumerate() {
        let rect = Rect { x: x0(i), y: node.y0, w: dx, h: node.y1 - node.y0, fill: fills[i].clone(), corners: Corners::default(), hatch: hatches[i].clone() };
        items.push(Item { role: Role::Mark, series: slots[i], name: Some(Name::new(&f.labels[i], ": ", &value_text(node.value))), datum: Some(i), shape: Shape::Rect(rect) });
    }

    // --- Labels -------------------------------------------------------------------------
    // The value labels' ink, or the one that contrasts with the bands behind a label where
    // it was put inside one or the usual ink does not read. A label still over a hatched
    // band or across a band's edge stands on a chip of what most of it would sit on unhatched
    // (at each point of a grid over it, every band there tinted over the canvas in drawing
    // order), so no hatch line runs through the letters. The chip is the line of text, as
    // far past its ends as the line reaches past the letters, so the hatch runs up to them.
    let chip_pad = (lh - vl.size) / 2.0;
    let drawn = s.links.iter().filter(|l| l.width > 0.0);
    let unhatched = |x: f64, y: f64| drawn.clone().filter(|l| covers(l, x - 0.5, x + 0.5, y, y, kx)).fold(surface.to_string(), |under, l| tint(&band_fill(l), &under, sk.link_opacity));
    for (i, spot) in spots.iter().enumerate() {
        let (x, anchor) = if spot.right { (x0(i) + dx + sk.label_gap, Anchor::Start) } else { (x0(i) - sk.label_gap, Anchor::End) };
        let (left, top) = (label_span(i, spot.right, kx).0, ys[i] - lh / 2.0);
        let ground = unhatched(left + widths[i] / 2.0, ys[i]);
        let usual = ground == *surface || (spot.at.is_none() && contrast(&vl.color, &ground) >= MIN_CONTRAST);
        let mut ink = if usual { vl.color.clone() } else { ctx.ink_on(&ground).to_string() };
        if on_hatch(i, spot.right, ys[i], kx) || split(i, spot.right, ys[i], kx) {
            let mut seen: Vec<(String, usize)> = Vec::new();
            for (u, v) in (0..CHIP_GRID.0).flat_map(|u| (0..CHIP_GRID.1).map(move |v| (u, v))) {
                let (fx, fy) = ((u as f64 + 0.5) / CHIP_GRID.0 as f64, (v as f64 + 0.5) / CHIP_GRID.1 as f64);
                let at = unhatched(left + fx * widths[i], top + fy * lh);
                match seen.iter_mut().find(|(c, _)| *c == at) {
                    Some((_, n)) => *n += 1,
                    None => seen.push((at, 1)),
                }
            }
            // The most points; on a tie the first seen, from the top-left.
            let under = seen.iter().rev().max_by_key(|(_, n)| *n).map(|(c, _)| c.clone()).expect("a grid point");
            ink = ctx.ink_on(&under).to_string();
            let chip = Rect { x: left - chip_pad, y: top, w: widths[i] + 2.0 * chip_pad, h: lh, fill: under, corners: Corners::default(), hatch: None };
            items.push(Item { role: Role::Label, series: slots[i], name: None, datum: Some(i), shape: Shape::Rect(chip) });
        }
        items.push(Item { role: Role::Label, series: slots[i], name: None, datum: Some(i), shape: ctx.text(x, ys[i], &texts[i], anchor, Baseline::Middle, vl.size, false, &ink) });
    }

    let header = Header { title: p.title.as_deref(), description: p.description.as_deref(), legend: Vec::new() };
    Scene { lights: Lights::Flow(joins), ..assemble(ctx, items, &header, canvas.and_then(|c| c.margin), canvas.and_then(|c| c.background.as_deref()), note.into_iter().collect()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdg_render_core::theme::Theme;

    const FUNNEL: &str = "diagram_type: sankey\nlinks:\n  - {from: Visits, to: Signup, value: 1200}\n  - {from: Visits, to: Bounced, value: 3800}\n  - {from: Signup, to: Trial, value: 900}\n  - {from: Signup, to: Left, value: 300}\n  - {from: Trial, to: Paid, value: 300}\n  - {from: Trial, to: Churned, value: 600}\n";

    fn payload(yaml: &str) -> ChartPayload {
        ChartPayload::from_yaml(yaml).unwrap()
    }

    fn sankey(yaml: &str) -> (Flows, Sankey) {
        let p = payload(yaml);
        let f = read(&p);
        let s = Sankey::new(f.ids.len(), &f.links, p.align.unwrap_or_default(), 360.0, 8.0, !p.nodes.is_empty());
        (f, s)
    }

    fn node<'a>(f: &Flows, s: &'a Sankey, id: &str) -> &'a Node {
        &s.nodes[f.ids.iter().position(|i| i == id).unwrap()]
    }

    fn errors(yaml: &str) -> Vec<Issue> {
        let theme = Theme::builtin("light").unwrap();
        crate::validate(&payload(yaml), &theme).into_iter().filter(|i| i.error).collect()
    }

    #[test]
    fn bands_carry_each_nodes_flow_through() {
        let (_, s) = sankey(FUNNEL);
        for (i, node) in s.nodes.iter().enumerate() {
            let sum = |ls: &[usize]| ls.iter().map(|&l| s.links[l].width).sum::<f64>();
            let flow = |ls: &[usize]| ls.iter().map(|&l| s.links[l].value).sum::<f64>();
            assert!((sum(&node.out) - flow(&node.out) * s.ky).abs() < 1e-9, "node {i}");
            assert!((sum(&node.inn) - flow(&node.inn) * s.ky).abs() < 1e-9, "node {i}");
            // A node with flow on both sides passes it all through: as tall both ways.
            if !node.out.is_empty() && !node.inn.is_empty() {
                assert!((sum(&node.out) - sum(&node.inn)).abs() < 1e-9 && (sum(&node.out) - (node.y1 - node.y0)).abs() < 1e-9, "node {i}");
            }
        }
    }

    #[test]
    fn a_nodes_height_is_its_value_on_one_scale() {
        let (_, s) = sankey(FUNNEL);
        for node in &s.nodes {
            assert!(((node.y1 - node.y0) / node.value - s.ky).abs() < 1e-12);
        }
        // The scale comes from the most crowded column: the last, four sinks with three gaps.
        assert!((s.ky - (360.0 - 3.0 * 8.0) / 5000.0).abs() < 1e-12, "{}", s.ky);
        assert_eq!(node(&read(&payload(FUNNEL)), &s, "Visits").value, 5000.0);
    }

    #[test]
    fn columns_follow_the_longest_path_and_the_alignment() {
        // A → B → C → D, and A → D straight: D is three steps from A, E one.
        let base = "diagram_type: sankey\nlinks: [{from: A, to: B, value: 2}, {from: B, to: C, value: 2}, {from: C, to: D, value: 2}, {from: A, to: D, value: 1}, {from: A, to: E, value: 1}, {from: X, to: C, value: 1}]\n";
        let layer = |align: &str| {
            let (f, s) = sankey(&format!("{base}align: {align}\n"));
            ["A", "B", "C", "D", "E", "X"].map(|id| node(&f, &s, id).layer)
        };
        assert_eq!(layer("left"), [0, 1, 2, 3, 1, 0]);
        assert_eq!(layer("justify"), [0, 1, 2, 3, 3, 0], "a sink goes to the last column");
        assert_eq!(layer("right"), [0, 1, 2, 3, 3, 1], "a node sits its longest path from a sink");
        assert_eq!(layer("center"), [0, 1, 2, 3, 1, 1], "a source sits just before its nearest target, a sink at its depth");
    }

    #[test]
    fn no_two_nodes_of_a_column_overlap() {
        let many = "diagram_type: sankey\nlinks:\n".to_string() + &(0..9).map(|i| format!("  - {{from: S, to: T{i}, value: {}}}\n  - {{from: R, to: T{i}, value: 1}}\n", 1 + i * i)).collect::<String>();
        for yaml in [FUNNEL, many.as_str()] {
            let (_, s) = sankey(yaml);
            for column in &s.columns {
                let mut ys: Vec<(f64, f64)> = column.iter().map(|&i| (s.nodes[i].y0, s.nodes[i].y1)).collect();
                ys.sort_by(|a, b| a.0.total_cmp(&b.0));
                assert!(ys.windows(2).all(|w| w[1].0 - w[0].1 >= s.py - 1e-6), "{ys:?}");
                assert!(ys.first().unwrap().0 >= -1e-6 && ys.last().unwrap().1 <= 360.0 + 1e-6, "inside the plot: {ys:?}");
            }
        }
    }

    #[test]
    fn declared_nodes_keep_their_order() {
        // Y is fed from the bottom source and X from the top one, but declared above X.
        let yaml = "diagram_type: sankey\nlinks: [{from: A, to: X, value: 5}, {from: B, to: Y, value: 5}, {from: A, to: Z, value: 1}]\nnodes: [A, B, {id: Y, label: Why}, X]\n";
        let (f, s) = sankey(yaml);
        let order = |s: &Sankey, c: usize| {
            let mut column = s.columns[c].clone();
            column.sort_by(|&a, &b| s.nodes[a].y0.total_cmp(&s.nodes[b].y0));
            column.iter().map(|&i| f.ids[i].as_str()).collect::<Vec<_>>()
        };
        assert_eq!((order(&s, 0), order(&s, 1)), (vec!["A", "B"], vec!["Y", "X", "Z"]));
        assert_eq!(f.labels[2], "Why");
        // Left free, relaxation re-sorts a column by where its flows pull it: B rises to Y.
        let free = Sankey::new(f.ids.len(), &f.links, SankeyAlign::Justify, 360.0, 8.0, false);
        assert_eq!((order(&free, 0), order(&free, 1)), (vec!["B", "A"], vec!["Y", "X", "Z"]));
    }

    #[test]
    fn a_cycle_is_rejected_with_its_path() {
        let e = errors("diagram_type: sankey\nlinks: [{from: A, to: B, value: 1}, {from: B, to: C, value: 1}, {from: C, to: A, value: 1}, {from: C, to: D, value: 1}]\n");
        assert_eq!(e.len(), 1);
        assert_eq!((e[0].path.as_str(), e[0].message.as_str()), ("links", "the links run in a circle: A → B → C → A"));
        let e = errors("diagram_type: sankey\nlinks: [{from: A, to: A, value: 1}]\n");
        assert_eq!(e[0].path, "links[0]");
        assert!(find_cycle(3, &[(0, 1, 1.0), (0, 2, 1.0), (1, 2, 1.0)]).is_none(), "a diamond is no cycle");
    }

    #[test]
    fn validation_names_the_field() {
        let paths = |yaml: &str| errors(yaml).into_iter().map(|i| (i.path, i.hint)).collect::<Vec<_>>();
        assert_eq!(paths("diagram_type: sankey\n")[0].0, "links");
        assert_eq!(paths("diagram_type: sankey\nlinks: [{from: A, to: B, value: -1}]\n")[0].0, "links[0].value");
        let typo = paths("diagram_type: sankey\nlinks: [{from: Visits, to: B, value: 1}]\nnodes: [Vistis]\n");
        assert_eq!(typo, [("nodes[0].id".to_string(), Some("did you mean `Visits`?".to_string()))]);
        assert_eq!(paths("diagram_type: sankey\nlinks: [{from: A, to: B, value: 1}]\ncategories: [a]\n")[0].0, "categories");
    }

    #[test]
    fn a_band_meets_its_nodes_exactly() {
        let theme = Theme::builtin("light").unwrap();
        let scene = crate::layout(&payload(FUNNEL), &theme).unwrap();
        let rects: Vec<(String, Rect)> = scene
            .items
            .iter()
            .filter_map(|i| match &i.shape {
                Shape::Rect(r) if i.role == Role::Mark => Some((i.name.as_ref().unwrap().to_string(), r.clone())),
                _ => None,
            })
            .collect();
        let bands: Vec<(String, Vec<Seg>)> = scene
            .items
            .iter()
            .filter_map(|i| match &i.shape {
                Shape::Path(p) => Some((i.name.as_ref().unwrap().to_string(), p.segs.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(bands.len(), 6);
        // Per node, the bands out tile its right edge from the top, the bands in its left.
        let ends: Vec<(&str, &str, [f64; 6])> = bands
            .iter()
            .map(|(name, segs)| {
                let (from, to) = name.split(':').next().unwrap().split_once(" → ").unwrap();
                let (Seg::Move(sx, sy0), Seg::Cubic(.., tx, ty0), Seg::Line(_, ty1), Seg::Cubic(.., sx2, sy1)) = (segs[0], segs[1], segs[2], segs[3]) else { panic!("{segs:?}") };
                assert!((sx2 - sx).abs() < 1e-9 && ((ty1 - ty0) - (sy1 - sy0)).abs() < 1e-9, "{name} keeps its width");
                (from, to, [sx, sy0, sy1, tx, ty0, ty1])
            })
            .collect();
        for (name, r) in &rects {
            let name = name.split(':').next().unwrap();
            for out in [true, false] {
                let mut spans: Vec<(f64, f64, f64)> = ends
                    .iter()
                    .filter(|(from, to, _)| if out { from == &name } else { to == &name })
                    .map(|(_, _, e)| if out { (e[0], e[1], e[2]) } else { (e[3], e[4], e[5]) })
                    .collect();
                spans.sort_by(|a, b| a.1.total_cmp(&b.1));
                let edge = if out { r.x + r.w } else { r.x };
                let mut y = r.y;
                for (x, y0, y1) in spans {
                    assert!((x - edge).abs() < 1e-9 && (y0 - y).abs() < 1e-9, "{name}: a band starts on the node, where the last one ended");
                    y = y1;
                }
                assert!(y <= r.y + r.h + 1e-9, "{name}: the bands fit the node");
            }
        }
    }

    #[test]
    fn labels_face_the_middle_and_never_overlap() {
        let theme = Theme::builtin("light").unwrap();
        let scene = crate::layout(&payload(&format!("{FUNNEL}units: users\n")), &theme).unwrap();
        let texts: Vec<crate::scene::Text> = scene
            .items
            .iter()
            .filter_map(|i| match &i.shape {
                Shape::Text(t) if i.role == Role::Label => Some(t.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(texts.len(), 7);
        let visits = texts.iter().find(|t| t.text == "Visits 5,000 users").unwrap();
        let paid = texts.iter().find(|t| t.text == "Paid 300 users").unwrap();
        assert_eq!((visits.anchor, paid.anchor), (Anchor::Start, Anchor::End), "first column right of its node, last column left");
        for (i, a) in texts.iter().enumerate() {
            for b in &texts[i + 1..] {
                let (ax0, ay0, ax1, ay1) = Shape::Text(a.clone()).bounds();
                let (bx0, by0, bx1, by1) = Shape::Text(b.clone()).bounds();
                assert!(ax1 <= bx0 || bx1 <= ax0 || ay1 <= by0 || by1 <= ay0, "{} overlaps {}", a.text, b.text);
            }
        }
    }

    #[test]
    fn a_label_that_would_widen_its_gap_sits_inside_a_band_that_holds_it() {
        // "Signed up" beside its node would face "Started trial" across one gap and push
        // the columns apart; inside the band from Visits it leaves them at the plot's width.
        let theme = Theme::builtin("light").unwrap();
        let yaml = "diagram_type: sankey\nunits: users\nnodes: [Visits, {id: Signup, label: Signed up}, {id: Trial, label: Started trial}, Paid, Churned, Inactive, Bounced]\nlinks:\n  - {from: Visits, to: Signup, value: 6200}\n  - {from: Visits, to: Bounced, value: 41800}\n  - {from: Signup, to: Trial, value: 3900}\n  - {from: Signup, to: Inactive, value: 2300}\n  - {from: Trial, to: Paid, value: 1100}\n  - {from: Trial, to: Churned, value: 2800}\n";
        let scene = crate::layout(&payload(yaml), &theme).unwrap();
        let node = |name: &str| scene.items.iter().find_map(|i| match &i.shape {
            Shape::Rect(r) if i.name.as_deref().is_some_and(|n| n.starts_with(&format!("{name}:"))) => Some(r.clone()),
            _ => None,
        }).unwrap();
        let (visits, signup) = (node("Visits"), node("Signed up"));
        let (sk, plot) = (&theme.chart.sankey, &theme.chart.plot);
        assert!(node("Bounced").x + sk.node_width - visits.x <= plot.width + 1e-6, "the columns keep to the plot's width");
        let label = scene.items.iter().find_map(|i| match &i.shape {
            Shape::Text(t) if t.text.starts_with("Signed up") => Some(t.clone()),
            _ => None,
        }).unwrap();
        assert_eq!((label.anchor, label.x), (Anchor::End, signup.x - sk.label_gap), "left of its node, toward the band it came in by");
        // Within the band's height at both of its ends, padded by the value label's padding.
        let vl = &theme.chart.value_label;
        let half = Ctx::new(&theme).line_height(vl.size) / 2.0 + vl.padding;
        assert!(label.y - half >= visits.y.max(signup.y) - 1e-6 && label.y + half <= (visits.y + 6200.0 / 48000.0 * visits.h).min(signup.y + signup.h) + 1e-6, "{label:?}");
        let bg = &theme.canvas.background;
        assert_eq!(label.color, Ctx::new(&theme).ink_on(&tint(&theme.chart.palette[0], bg, sk.link_opacity)));
    }

    const CLOUD: &str = include_str!("../../../examples/sankey_cloud_cost_allocation/sankey_cloud_cost_allocation.yaml");
    const SIGNUP: &str = include_str!("../../../examples/sankey_signup_funnel/sankey_signup_funnel.yaml");

    const WATER: &str = include_str!("../../../examples/interactive_sankey_water_use/interactive_sankey_water_use.yaml");

    /// A band as drawn: its source's label, its path and its hatch.
    type Band = (String, Path, Option<Hatch>);

    /// Each node's rect by its label, and every band.
    fn marks(scene: &Scene) -> (HashMap<String, Rect>, Vec<Band>) {
        let label = |i: &Item| i.name.as_deref().unwrap().split([':', '→']).next().unwrap().trim().to_string();
        let nodes = scene.items.iter().filter_map(|i| match &i.shape {
            Shape::Rect(r) if i.role == Role::Mark => Some((label(i), r.clone())),
            _ => None,
        }).collect();
        let bands = scene.items.iter().filter_map(|i| match &i.shape {
            Shape::Path(p) => Some((label(i), p.clone(), None)),
            Shape::Hatched(h) => Some((label(i), h.path.clone(), Some(h.hatch.clone()))),
            _ => None,
        }).collect();
        (nodes, bands)
    }

    #[test]
    fn in_mono_a_band_carries_its_source_nodes_hatch_and_clears_3_to_1() {
        for name in ["mono-light", "mono-dark"] {
            let theme = Theme::builtin(name).unwrap();
            for yaml in [CLOUD, SIGNUP] {
                let (nodes, bands) = marks(&crate::layout(&payload(yaml), &theme).unwrap());
                assert!(bands.iter().any(|(_, _, h)| h.is_some()), "{name}: some band is hatched");
                for (source, path, hatch) in &bands {
                    let node = &nodes[source];
                    assert_eq!(hatch.as_ref().map(|h| h.kind), node.hatch.as_ref().map(|h| h.kind), "{name}: a band from {source} carries its hatch");
                    let edge = path.stroke.as_ref().unwrap_or_else(|| panic!("{name}: a band from {source} is outlined"));
                    assert!(crate::chrome::contrast(&edge.color, &theme.canvas.background) >= 3.0, "{name}: {} on {}", edge.color, theme.canvas.background);
                    if let Some(h) = hatch {
                        let under = tint(&node.fill, &theme.canvas.background, theme.chart.sankey.link_opacity);
                        assert!(crate::chrome::contrast(&h.color, &under) >= 3.0, "{name}: the hatch of a band from {source} reads on its tint");
                    }
                }
            }
        }
        // A colour theme tells bands apart by hue: no hatch, no outline.
        let (_, bands) = marks(&crate::layout(&payload(CLOUD), &Theme::builtin("light").unwrap()).unwrap());
        assert!(bands.iter().all(|(_, p, h)| h.is_none() && p.stroke.is_none()));
    }

    #[test]
    fn a_node_too_short_for_two_hatch_periods_is_drawn_plain() {
        let theme = Theme::builtin("mono-light").unwrap();
        let (nodes, _) = marks(&crate::layout(&payload(SIGNUP), &theme).unwrap());
        let period = theme.chart.hatch_spacing;
        let paid = &nodes["Paid"];
        assert!(paid.h < 2.0 * period && paid.hatch.is_none(), "Paid, {} px tall, is plain", paid.h);
        assert!(nodes.values().any(|r| r.h >= 2.0 * period && r.hatch.is_some()), "taller nodes keep their hatch");
    }

    #[test]
    fn a_label_over_a_hatched_band_stands_on_a_chip_of_what_it_mostly_covers() {
        let theme = Theme::builtin("mono-light").unwrap();
        let (bg, op) = (&theme.canvas.background, theme.chart.sankey.link_opacity);
        // Trials between two others, its bands hatched on both sides: no bare ground beside it.
        let yaml = "diagram_type: sankey\nnodes: [Visits, Signups, Demos, Trials, Calls, Paid]\nlinks:\n  - {from: Visits, to: Signups, value: 90}\n  - {from: Signups, to: Demos, value: 30}\n  - {from: Signups, to: Trials, value: 30}\n  - {from: Signups, to: Calls, value: 30}\n  - {from: Demos, to: Paid, value: 30}\n  - {from: Trials, to: Paid, value: 30}\n  - {from: Calls, to: Paid, value: 30}\n";
        let scene = crate::layout(&payload(yaml), &theme).unwrap();
        let (nodes, _) = marks(&scene);
        let chip = |label: &str| {
            let k = scene.items.iter().position(|i| matches!(&i.shape, Shape::Text(t) if t.text.starts_with(label))).unwrap();
            let Shape::Text(t) = &scene.items[k].shape else { unreachable!() };
            let before = &scene.items[k - 1];
            let chip = match &before.shape {
                Shape::Rect(r) if before.role == Role::Label => Some(r.clone()),
                _ => None,
            };
            if let Some(r) = &chip {
                let (x0, y0, x1, y1) = Shape::Text(t.clone()).bounds();
                assert!(r.x <= x0 && r.y <= y0 && r.x + r.w >= x1 && r.y + r.h >= y1, "{label}: the chip covers the label");
                assert!(crate::chrome::contrast(&t.color, &r.fill) >= 4.5, "{label}: the text reads on its chip");
            }
            chip
        };
        // Beside its node, mostly over the hatched band in from Signups: that band's tint.
        assert_eq!(chip("Trials").expect("a chip").fill, tint(&nodes["Signups"].fill, bg, op));
        // Outside its bar, and over bands that carry no hatch: no chip.
        assert!(chip("Paid").is_none() && chip("Visits").is_none());
    }

    /// Whether a band as drawn covers a point.
    fn covers(path: &Path, x: f64, y: f64) -> bool {
        let (Seg::Move(sx, top), Seg::Cubic(.., tx, end), Seg::Line(_, low)) = (path.segs[0], path.segs[1], path.segs[2]) else { panic!("{path:?}") };
        if x < sx || x > tx {
            return false;
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..40 {
            let t: f64 = (lo + hi) / 2.0;
            if 1.5 * t * (1.0 - t) + t * t * t < (x - sx) / (tx - sx) { lo = t } else { hi = t }
        }
        let y0 = top + (end - top) * lo * lo * (3.0 - 2.0 * lo);
        (y0..=y0 + low - end).contains(&y)
    }

    #[test]
    fn in_mono_a_sankeys_labels_leave_its_hatched_bands_in_sight() {
        for name in ["mono-light", "mono-dark"] {
            let theme = Theme::builtin(name).unwrap();
            let (ctx, size, bg) = (Ctx::new(&theme), theme.chart.value_label.size, &theme.canvas.background);
            let (line, pad) = (ctx.line_height(size), (ctx.line_height(size) - size) / 2.0);
            for (example, yaml) in [("cloud", CLOUD), ("signup", SIGNUP), ("water", WATER)] {
                let scene = crate::layout(&payload(yaml), &theme).unwrap();
                let (nodes, bands) = marks(&scene);
                let grid = |x0: f64, y0: f64, x1: f64, y1: f64| (0..200).flat_map(move |u| (0..20).map(move |v| (x0 + (x1 - x0) * (f64::from(u) + 0.5) / 200.0, y0 + (y1 - y0) * (f64::from(v) + 0.5) / 20.0)));
                let mut hidden = 0.0;
                for (k, item) in scene.items.iter().enumerate() {
                    let Shape::Text(t) = &item.shape else { continue };
                    if item.role != Role::Label {
                        continue;
                    }
                    let (x0, y0, x1, y1) = item.shape.bounds();
                    assert!(nodes.values().all(|n| x1 <= n.x || x0 >= n.x + n.w || y1 <= n.y || y0 >= n.y + n.h), "{name} {example}: {} is off every bar", t.text);
                    if let (Role::Label, Shape::Rect(chip)) = (scene.items[k - 1].role, &scene.items[k - 1].shape) {
                        assert!(chip.w <= ctx.text_width(&t.text, size) + 2.0 * pad + 1e-6 && chip.h <= line + 1e-6, "{name} {example}: {} has a {} x {} chip", t.text, chip.w, chip.h);
                        assert!(crate::chrome::contrast(&t.color, &chip.fill) >= 4.5, "{name} {example}: {}", t.text);
                        let on_band = grid(chip.x, chip.y, chip.x + chip.w, chip.y + chip.h).filter(|&(x, y)| bands.iter().any(|(_, p, _)| covers(p, x, y))).count();
                        hidden += chip.w * chip.h * on_band as f64 / 4000.0;
                        continue;
                    }
                    for (x, y) in grid(x0, y0, x1, y1) {
                        let under = bands.iter().filter(|(_, p, _)| covers(p, x, y)).fold(bg.clone(), |under, (source, _, hatch)| {
                            assert!(hatch.is_none(), "{name} {example}: a hatch runs through {}", t.text);
                            tint(&nodes[source].fill, &under, theme.chart.sankey.link_opacity)
                        });
                        assert!(crate::chrome::contrast(&t.color, &under) >= 4.5, "{name} {example}: {} on {under}", t.text);
                    }
                }
                // At most one label here (Started trial) has hatched bands on both sides:
                // one line of text, 30 characters long.
                let most = line * (ctx.text_width(&"x".repeat(30), size) + 2.0 * pad);
                assert!(hidden <= most, "{name} {example}: chips hide {hidden:.0} square px of the bands, over {most:.0}");
            }
        }
    }

    /// Each label of a scene with its text and bounds, after checking that one set of bands
    /// runs behind all of it, that its ink reads there, and that no two labels meet.
    fn grounded_labels(scene: &Scene, theme: &Theme, what: &str) -> HashMap<String, (f64, f64, f64, f64)> {
        let (nodes, bands) = marks(scene);
        let labels: Vec<_> = scene.items.iter().filter_map(|i| match &i.shape {
            Shape::Text(t) if i.role == Role::Label => Some((t, i.shape.bounds())),
            _ => None,
        }).collect();
        for (k, (t, (x0, y0, x1, y1))) in labels.iter().enumerate() {
            let behind = |u: i32, v: i32| -> Vec<usize> {
                let (x, y) = (x0 + (x1 - x0) * (f64::from(u) + 0.5) / 100.0, y0 + (y1 - y0) * (f64::from(v) + 0.5) / 20.0);
                (0..bands.len()).filter(|&b| covers(&bands[b].1, x, y)).collect()
            };
            let ground = behind(0, 0);
            assert!((0..100).all(|u| (0..20).all(|v| behind(u, v) == ground)), "{what}: {} lies across a band's edge", t.text);
            let under = ground.iter().fold(theme.canvas.background.clone(), |under, &b| tint(&nodes[&bands[b].0].fill, &under, theme.chart.sankey.link_opacity));
            assert!(contrast(&t.color, &under) >= MIN_CONTRAST, "{what}: {} on {under}", t.text);
            for (o, (a0, b0, a1, b1)) in &labels[k + 1..] {
                assert!(x1 <= a0 || a1 <= x0 || y1 <= b0 || b1 <= y0, "{what}: {} meets {}", t.text, o.text);
            }
        }
        labels.into_iter().map(|(t, b)| (t.text.clone(), b)).collect()
    }

    #[test]
    fn a_sankeys_label_never_lies_across_a_bands_edge() {
        for name in ["light", "dark", "classic"] {
            let theme = Theme::builtin(name).unwrap();
            for (example, yaml) in [("cloud", CLOUD), ("signup", SIGNUP), ("water", WATER)] {
                grounded_labels(&crate::layout(&payload(yaml), &theme).unwrap(), &theme, &format!("{name} {example}"));
            }
        }
    }

    #[test]
    fn a_middle_node_thinner_than_its_name_is_named_off_its_bands() {
        // "Sliver" is 7 px tall, with a thin band on each side: no band holds its name.
        let theme = Theme::builtin("light").unwrap();
        let yaml = "diagram_type: sankey\nnodes: [Source, Bulk, Sliver, Rest]\nlinks: [{from: Source, to: Bulk, value: 98}, {from: Source, to: Sliver, value: 2}, {from: Bulk, to: Rest, value: 98}, {from: Sliver, to: Rest, value: 2}]\n";
        let scene = crate::layout(&payload(yaml), &theme).unwrap();
        let labels = grounded_labels(&scene, &theme, "sliver");
        let (_, y0, _, _) = labels["Sliver 2"];
        let sliver = &marks(&scene).0["Sliver"];
        assert!(y0 >= sliver.y + sliver.h - 1e-6 && y0 <= sliver.y + sliver.h + 15.0, "its name stands just below it: {y0} against {}", sliver.y + sliver.h);
    }

    #[test]
    fn past_the_palette_whole_columns_turn_grey() {
        let theme = Theme::builtin("light").unwrap();
        let yaml = "diagram_type: sankey\nlinks:\n".to_string() + &(0..9).map(|i| format!("  - {{from: Budget, to: Team{}, value: 2}}\n  - {{from: Team{}, to: Svc{i}, value: 2}}\n", i % 3, i % 3)).collect::<String>();
        let scene = crate::layout(&payload(&yaml), &theme).unwrap();
        let fill = |name: &str| {
            scene.items.iter().find_map(|i| match &i.shape {
                Shape::Rect(r) if i.name.as_deref().is_some_and(|n| n.starts_with(&format!("{name}:"))) => Some(r.fill.clone()),
                _ => None,
            })
        };
        assert_eq!(fill("Budget").unwrap(), theme.chart.palette[0]);
        assert_eq!(fill("Team2").unwrap(), theme.chart.palette[3]);
        assert!((0..9).all(|i| fill(&format!("Svc{i}")).unwrap() == theme.chart.other));
        assert!(scene.notes[0].contains("the 9 nodes"), "{:?}", scene.notes);
    }
}
