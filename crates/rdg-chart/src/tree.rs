//! Trees and org charts: a top-down hierarchy of cards joined by square elbows.
//!
//! The tree is given nested under `root` or as a flat `people` list whose entries name
//! their `parent`. It is laid out by mindmap's tidy-tree code turned on its side: each
//! subtree's contour holds, per level, its depth band (down the page) and its extent
//! across, a level's band reaching back up over the connectors that feed it; siblings
//! are packed against each other's contours level against level, from both ends and
//! averaged, and a parent is centred over its first and last child (Reingold–Tilford,
//! Walker). A child sits a level gap under its own parent. A connector runs down from
//! the parent's bottom middle to a bus halfway across the gap, along the bus, and down
//! into the child's top middle. While the tree is wider than `tree.max_width`, the level
//! of leaf groups whose stacking narrows it most is stacked: the leaves go one under
//! another below their parent, joined to a trunk down the parent's left side, as org
//! charts draw a manager's individual contributors; then runs of siblings hang in
//! columns off a trunk from the bus, until it fits. Cards are one neutral fill, or with
//! `branch_colors` a tint of their top-level branch's palette colour (in a theme that
//! hatches, whose greys a tint collapses, also a band of the full colour and the
//! branch's hatch across the top); text is always in the text inks, the label over an
//! optional muted `detail`.

use std::collections::HashMap;

use rdg_render_core::theme::ChartTree;
use rdg_schema::chart::{ChartPayload, MindmapNode};

use crate::Issue;
use crate::chrome::{Ctx, Header, assemble};
use crate::mindmap::{Contour, Span, arrange, merge, rgb, tint, wrap};
use crate::scene::{Anchor, Arrow, Baseline, Card, Corners, Frame, Hatch, Item, Rect, Role, Scene, Shape, Stroke};

/// Every problem with a tree payload; `palette` is the theme's branch limit.
pub(crate) fn issues(p: &ChartPayload, palette: usize) -> Vec<Issue> {
    let mut issues = crate::not_for(
        "tree",
        &[
            ("categories", !p.categories.is_empty()),
            ("series", !p.series.is_empty()),
            ("data", p.data.is_some()),
            ("x", p.x.is_some()),
            ("y", p.y.is_some()),
            ("slices", !p.slices.is_empty()),
            ("sections", !p.sections.is_empty()),
            ("tasks", !p.tasks.is_empty()),
            ("events", !p.events.is_empty()),
            ("links", !p.links.is_empty()),
            ("values", !p.values.is_empty()),
            ("items", !p.items.is_empty()),
            ("layout", p.layout.is_some()),
            ("depth", p.depth.is_some()),
        ],
    );
    if p.legend == Some(true) {
        issues.push(Issue::warning("legend", "a tree names every node on its card; `legend` is ignored"));
    }
    let root = match hierarchy(p) {
        Ok(root) => root,
        Err(e) => {
            issues.push(e);
            return issues;
        }
    };
    let mut check = |label: &str, color: Option<&str>, path: &str| {
        if label.trim().is_empty() {
            issues.push(Issue::error(&format!("{path}.label"), "a node needs a label"));
        }
        if color.is_some_and(|c| rgb(c).is_none()) {
            issues.push(Issue::error(&format!("{path}.color"), "expected a hex colour such as `#257de0`"));
        }
    };
    if p.root.is_some() {
        walk(&root, "root", &mut |node, path| check(&node.label, node.color.as_deref(), path));
        walk(&root, "root", &mut |node, path| {
            if node.value.is_some() {
                issues.push(Issue::error(&format!("{path}.value"), "`value` is a treemap field; a tree node has a `label` and a `detail`"));
            }
        });
    } else {
        for (i, q) in p.people.iter().enumerate() {
            check(&q.label, q.color.as_deref(), &format!("people[{i}]"));
        }
    }
    let k = root.children.len();
    if p.branch_colors && k > palette {
        issues.push(Issue {
            error: true,
            path: "branch_colors".into(),
            message: format!("{k} top-level branches, but the theme's palette has {palette} colours"),
            hint: Some(format!("drop `branch_colors`, or keep at most {palette} nodes under the top one")),
        });
    }
    issues
}

/// The tree fields on the other kinds that share its nodes (mindmap, treemap).
pub(crate) fn fields_elsewhere(p: &ChartPayload, kind: &str) -> Vec<Issue> {
    let mut issues = crate::not_for(kind, &[("people", !p.people.is_empty()), ("branch_colors", p.branch_colors)]);
    let mut check = |node: &MindmapNode, path: &str| {
        if node.detail.is_some() {
            issues.push(Issue::error(&format!("{path}.detail"), &format!("`detail` is a tree field; a {kind} node has one label")));
        }
    };
    if let Some(root) = &p.root {
        walk(root, "root", &mut check);
    }
    for (i, item) in p.items.iter().enumerate() {
        walk(item, &format!("items[{i}]"), &mut check);
    }
    issues
}

/// Calls `f` on every node with its YAML path, parents first.
fn walk(node: &MindmapNode, path: &str, f: &mut impl FnMut(&MindmapNode, &str)) {
    f(node, path);
    for (i, c) in node.children.iter().enumerate() {
        walk(c, &format!("{path}.children[{i}]"), f);
    }
}

/// The tree as nested nodes: `root` as written, or `people` assembled by `parent`.
/// A missing tree, both forms, a duplicate id, a parent no one has, no top node or two,
/// and a cycle are errors naming the entry.
fn hierarchy(p: &ChartPayload) -> Result<MindmapNode, Issue> {
    match (&p.root, p.people.is_empty()) {
        (Some(_), false) => return Err(Issue::error("people", "give the tree as `root` or as `people`, not both")),
        (Some(root), true) => return Ok(root.clone()),
        (None, true) => {
            return Err(Issue {
                error: true,
                path: "root".into(),
                message: "a tree needs `root` (the top node, its reports under `children`) or `people` (a flat list, each naming its `parent`)".into(),
                hint: None,
            });
        }
        (None, false) => {}
    }
    let people = &p.people;
    let ids: Vec<&str> = people.iter().map(|q| q.id.as_deref().unwrap_or(&q.label).trim()).collect();
    let mut index: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, id) in ids.iter().enumerate() {
        let same = index.entry(id).or_default();
        // Two written ids clash; a label standing in for an id only when a parent names it.
        if let Some(&j) = same.iter().find(|&&j| people[j].id.is_some()).filter(|_| people[i].id.is_some()) {
            return Err(Issue { error: true, path: format!("people[{i}].id"), message: format!("`{id}` is also the id of people[{j}]"), hint: Some("ids are unique".into()) });
        }
        same.push(i);
    }
    let mut parent = vec![None; people.len()];
    let mut top: Option<usize> = None;
    for (i, q) in people.iter().enumerate() {
        match q.parent.as_deref().map(str::trim) {
            None => {
                if let Some(first) = top {
                    return Err(Issue {
                        error: true,
                        path: format!("people[{i}].parent"),
                        message: format!("`{}` has no parent, and neither has `{}` (people[{first}]): a tree has one top node", ids[i], ids[first]),
                        hint: Some(format!("give one of them a `parent`, e.g. `parent: {}`", ids[first])),
                    });
                }
                top = Some(i);
            }
            Some(name) => match index.get(name).map(Vec::as_slice) {
                Some(&[j]) => parent[i] = Some(j),
                Some(same) if !same.is_empty() => {
                    let which: Vec<String> = same.iter().map(|j| format!("people[{j}]")).collect();
                    return Err(Issue {
                        error: true,
                        path: format!("people[{i}].parent"),
                        message: format!("`{name}` names {} entries ({})", same.len(), which.join(", ")),
                        hint: Some("give the one meant an `id` and name it here".into()),
                    });
                }
                _ => {
                    return Err(Issue {
                        error: true,
                        path: format!("people[{i}].parent"),
                        message: format!("`{name}` is no one's id in `people`"),
                        hint: rdg_schema::closest_match(name, ids.iter().copied()).map(|m| format!("did you mean `{m}`?")),
                    });
                }
            },
        }
    }
    // Every entry but the top one has a parent, so one that never reaches the top is on
    // (or hangs from) a cycle: follow parents from the first such entry until one repeats.
    let reaches_top = |mut i: usize| {
        for _ in 0..people.len() {
            match parent[i] {
                Some(j) => i = j,
                None => return true,
            }
        }
        false
    };
    if let Some(start) = (0..people.len()).find(|&i| !reaches_top(i)) {
        let mut seen = vec![start];
        let mut at = parent[start].expect("only the top node has no parent");
        while !seen.contains(&at) {
            seen.push(at);
            at = parent[at].expect("only the top node has no parent");
        }
        let from = seen.iter().position(|&i| i == at).expect("the repeat was seen");
        let cycle = &seen[from..];
        let first = *cycle.iter().min().expect("a cycle has a member");
        let k = cycle.iter().position(|&i| i == first).expect("its member");
        let names: Vec<&str> = cycle[k..].iter().chain(&cycle[..k]).chain([&first]).map(|&i| ids[i]).collect();
        return Err(Issue { error: true, path: format!("people[{first}].parent"), message: format!("a cycle: {}", names.join(" → ")), hint: None });
    }
    let top = top.expect("no cycle and no missing parent leave a top node");
    let mut children = vec![Vec::new(); people.len()];
    for (i, pa) in parent.iter().enumerate() {
        if let Some(j) = pa {
            children[*j].push(i);
        }
    }
    fn build(i: usize, p: &ChartPayload, children: &[Vec<usize>]) -> MindmapNode {
        let q = &p.people[i];
        MindmapNode { label: q.label.clone(), children: children[i].iter().map(|&c| build(c, p, children)).collect(), color: q.color.clone(), value: None, detail: q.detail.clone() }
    }
    Ok(build(top, p, &children))
}

struct Node {
    label: Vec<String>,
    detail: Vec<String>,
    depth: usize,
    parent: Option<usize>,
    children: Vec<usize>,
    /// Top-level branch it belongs to (`None`: the top node).
    branch: Option<usize>,
    fill: String,
    /// In a theme that hatches, a coloured card's strip across its top: the full
    /// colour, and its branch's hatch.
    band: Option<(String, Option<Hatch>)>,
    /// The card's size for its own text, then as drawn (see [`fit`]).
    natural: (f64, f64),
    w: f64,
    h: f64,
}

/// How a parent hangs its children.
#[derive(Clone)]
enum Hang {
    /// Side by side under a bus, except that each run `[a, b)` of them (indices into
    /// the parent's children) hangs in a column off a trunk dropping from the bus.
    Spread(Vec<(usize, usize)>),
    /// All in one column off a trunk down the parent's left side.
    Stacked,
}

/// The children hanging in one column with node `i` (all of its parent's when the
/// parent is stacked), or `None` when `i` is packed side by side.
fn column<'a>(nodes: &'a [Node], hang: &[Hang], i: usize) -> Option<&'a [usize]> {
    let p = nodes[i].parent?;
    let kids = &nodes[p].children;
    match &hang[p] {
        Hang::Stacked => Some(kids),
        Hang::Spread(runs) => {
            let k = kids.iter().position(|&c| c == i).expect("a child of its parent");
            runs.iter().find(|&&(a, b)| a <= k && k < b).map(|&(a, b)| &kids[a..b])
        }
    }
}

/// Stacks node `i` and everything under it: an outline, each node's children in a
/// column under it, so nothing in it reaches left of its own card.
fn outline(nodes: &[Node], hang: &mut [Hang], i: usize) {
    if !nodes[i].children.is_empty() {
        hang[i] = Hang::Stacked;
        for &c in &nodes[i].children {
            outline(nodes, hang, c);
        }
    }
}

/// Card sizes as drawn: the cards side by side on one level share its tallest height,
/// so a row lines up; the cards of a column keep their own heights and share their
/// widest width, so the column has one right edge.
fn fit(nodes: &mut [Node], hang: &[Hang]) {
    let levels = nodes.iter().map(|n| n.depth).max().unwrap_or(0) + 1;
    let mut row = vec![0.0f64; levels];
    for i in 0..nodes.len() {
        if column(nodes, hang, i).is_none() {
            row[nodes[i].depth] = row[nodes[i].depth].max(nodes[i].natural.1);
        }
    }
    let sizes: Vec<(f64, f64)> = (0..nodes.len())
        .map(|i| match column(nodes, hang, i) {
            Some(col) => (col.iter().map(|&c| nodes[c].natural.0).fold(0.0, f64::max), nodes[i].natural.1),
            None => (nodes[i].natural.0, row[nodes[i].depth]),
        })
        .collect();
    for (n, (w, h)) in nodes.iter_mut().zip(sizes) {
        (n.w, n.h) = (w, h);
    }
}

/// Each member's top-left in a column, and the column's extent (see [`hang_column`]).
type Column = (Vec<(f64, f64)>, Span);

/// A column of subtrees off a trunk: each member's card `indent` right of it, one under
/// another, `stack_gap` below the subtree before. Each member's top-left from the
/// trunk at the column's top, and the column's extent as one span (depth from its top,
/// across from the trunk).
fn hang_column(members: &[usize], nodes: &[Node], contours: &[Contour], t: &ChartTree) -> Column {
    let (mut y, mut right) = (0.0, 0.0f64);
    let mut at = Vec::with_capacity(members.len());
    for &c in members {
        at.push((t.indent, y));
        let (deep, far) = contours[c].iter().fold((0.0f64, 0.0f64), |(d, r), s| (d.max(s.x1), r.max(s.bottom)));
        right = right.max(t.indent + nodes[c].w / 2.0 + far);
        y += deep + t.stack_gap;
    }
    (at, Span { x0: 0.0, x1: y - t.stack_gap, top: 0.0, bottom: right })
}

/// Where every card goes: its top-left corner, with the top node's centre at x 0.
fn place(nodes: &[Node], hang: &[Hang], ctx: &Ctx) -> Vec<(f64, f64)> {
    let t = &ctx.theme.chart.tree;
    let n = nodes.len();
    let gap = |j: usize, k: usize| if j + k == 0 { t.sibling_gap } else { t.cousin_gap };
    // Each node's offset from its parent: the centre's across for a packed child, the
    // top-left from the parent's centre and top for a card in a column.
    let mut rel = vec![(0.0, 0.0); n];
    let mut contours: Vec<Contour> = vec![Vec::new(); n];
    // Children are numbered after their parent, so this visits every subtree first.
    for i in (0..n).rev() {
        let (w, h) = (nodes[i].w, nodes[i].h);
        let mut contour = vec![Span { x0: 0.0, x1: h, top: -w / 2.0, bottom: w / 2.0 }];
        let kids = &nodes[i].children;
        match &hang[i] {
            _ if kids.is_empty() => {}
            Hang::Stacked => {
                let (trunk, top) = (-w / 2.0 + t.indent, h + t.level_gap / 2.0);
                let (at, span) = hang_column(kids, nodes, &contours, t);
                for (&c, (dx, dy)) in kids.iter().zip(at) {
                    rel[c] = (trunk + dx, top + dy);
                }
                // The trunk runs from this card's bottom.
                contour.push(Span { x0: h, x1: top + span.x1, top: trunk, bottom: trunk + span.bottom });
            }
            Hang::Spread(runs) => {
                // Lone children and columns, in the children's order.
                let mut units: Vec<(usize, usize, bool)> = Vec::new();
                let mut k = 0;
                while k < kids.len() {
                    let end = runs.iter().find(|r| r.0 == k).map(|r| r.1);
                    units.push((k, end.unwrap_or(k + 1), end.is_some()));
                    k = end.unwrap_or(k + 1);
                }
                let columns: Vec<Option<Column>> = units.iter().map(|&(a, b, col)| col.then(|| hang_column(&kids[a..b], nodes, &contours, t))).collect();
                let shapes: Vec<Contour> = units.iter().zip(&columns).map(|(&(a, ..), col)| col.as_ref().map_or_else(|| contours[kids[a]].clone(), |(_, span)| vec![*span])).collect();
                let offsets = arrange(&shapes.iter().collect::<Vec<_>>(), &gap);
                for (((&(a, b, _), col), shape), off) in units.iter().zip(&columns).zip(&shapes).zip(offsets) {
                    match col {
                        // A column's trunk is its place on the bus.
                        Some((at, _)) => {
                            for (&c, &(dx, dy)) in kids[a..b].iter().zip(at) {
                                rel[c] = (off + dx, h + t.level_gap + dy);
                            }
                        }
                        None => rel[kids[a]] = (off, 0.0),
                    }
                    merge(&mut contour, shape, 1, h + t.level_gap, off);
                }
                // The children's level reaches up to this card: the bus crosses that gap,
                // and a neighbour's card must not.
                contour[1].x0 = h;
            }
        }
        contours[i] = contour;
    }
    let mut centre = vec![0.0; n];
    let mut at = vec![(0.0, 0.0); n];
    for i in 0..n {
        let node = &nodes[i];
        at[i] = match node.parent {
            None => (-node.w / 2.0, 0.0),
            Some(p) if column(nodes, hang, i).is_some() => (centre[p] + rel[i].0, at[p].1 + rel[i].1),
            Some(p) => (centre[p] + rel[i].0 - node.w / 2.0, at[p].1 + nodes[p].h + t.level_gap),
        };
        centre[i] = at[i].0 + node.w / 2.0;
    }
    at
}

/// The drawing's width and height: from the leftmost card's left to the rightmost's
/// right, and from the top to the lowest card's bottom.
fn extent(nodes: &[Node], at: &[(f64, f64)]) -> (f64, f64) {
    let (lo, hi, deep) = nodes.iter().zip(at).fold((f64::INFINITY, f64::NEG_INFINITY, 0.0f64), |(lo, hi, deep), (n, &(x, y))| (lo.min(x), hi.max(x + n.w), deep.max(y + n.h)));
    (hi - lo, deep)
}

/// How every parent hangs its children, cards sized to match (see [`fit`]): side by
/// side while the tree fits `tree.max_width`. Else, first one level at a time, every
/// leaf group (a parent whose two or more children are all leaves) of the level whose
/// stacking narrows the tree most, a whole level at once so cousins are drawn alike;
/// then, while it is still too wide, one run of two or more siblings at a time, each
/// sibling an outline in a column off a trunk from the bus (a parent's whole family:
/// stacked under it), never splitting a run of leaves; of the runs that narrow it, the
/// one that leaves it least tall, then narrowest. Until it fits or nothing narrows it.
fn stacking(nodes: &mut [Node], ctx: &Ctx) -> Vec<Hang> {
    let max = ctx.theme.chart.tree.max_width;
    let n = nodes.len();
    let groups: Vec<(usize, usize)> = (0..n).filter(|&i| nodes[i].children.len() >= 2 && nodes[i].children.iter().all(|&c| nodes[c].children.is_empty())).map(|i| (i, nodes[i].depth)).collect();
    let mut open: Vec<usize> = groups.iter().map(|&(_, d)| d).collect();
    open.sort_unstable();
    open.dedup();
    let measure = |nodes: &mut [Node], hang: &[Hang]| {
        fit(nodes, hang);
        extent(nodes, &place(nodes, hang, ctx))
    };
    let mut hang = vec![Hang::Spread(Vec::new()); n];
    let mut wide = measure(nodes, &hang).0;
    while wide > max {
        let with = |d: usize| {
            let mut s = hang.clone();
            groups.iter().filter(|&&(_, gd)| gd == d).for_each(|&(g, _)| s[g] = Hang::Stacked);
            s
        };
        let best = open.iter().map(|&d| (d, measure(nodes, &with(d)).0)).min_by(|a, b| a.1.total_cmp(&b.1));
        match best {
            Some((d, w)) if w < wide - 0.5 => {
                hang = with(d);
                open.retain(|&o| o != d);
                wide = w;
            }
            _ => break,
        }
    }
    while wide > max {
        let mut best: Option<(Vec<Hang>, f64, f64)> = None;
        for p in 0..n {
            let Hang::Spread(runs) = &hang[p] else { continue };
            let k = nodes[p].children.len();
            for (a, b) in (0..k).flat_map(|a| (a + 2..=k).map(move |b| (a, b))) {
                // A run that meets another takes it in whole: no two columns side by side.
                // Nor does it split a run of leaves, which are drawn alike.
                let leaf = |j: usize| nodes[nodes[p].children[j]].children.is_empty();
                let splits = (a > 0 && leaf(a - 1) && leaf(a)) || (b < k && leaf(b - 1) && leaf(b));
                if splits || runs.iter().any(|&(x, y)| x <= b && a <= y && !(a <= x && y <= b)) {
                    continue;
                }
                let mut next = hang.clone();
                next[p] = if (a, b) == (0, k) {
                    Hang::Stacked
                } else {
                    let mut kept: Vec<(usize, usize)> = runs.iter().copied().filter(|&(x, y)| !(a <= x && y <= b)).collect();
                    kept.push((a, b));
                    kept.sort_unstable();
                    Hang::Spread(kept)
                };
                for &c in &nodes[p].children[a..b] {
                    outline(nodes, &mut next, c);
                }
                let (w, h) = measure(nodes, &next);
                if w < wide - 0.5 && best.as_ref().is_none_or(|&(_, bw, bh)| (h, w) < (bh, bw)) {
                    best = Some((next, w, h));
                }
            }
        }
        match best {
            Some((next, w, _)) => {
                hang = next;
                wide = w;
            }
            None => break,
        }
    }
    fit(nodes, &hang);
    hang
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    let c = &ctx.theme.chart;
    let t = &c.tree;
    let root = hierarchy(p).expect("validated: a tree has one top node");
    let background = p.canvas.as_ref().and_then(|c| c.background.clone()).unwrap_or_else(|| ctx.theme.canvas.background.clone());
    let custom = |n: &MindmapNode| n.color.clone().filter(|_| ctx.theme.custom_colors);
    let any_detail = {
        let mut any = false;
        walk(&root, "", &mut |n, _| any |= n.detail.is_some());
        any
    };
    // A label is a heading when cards carry a second line, and the top node's always.
    let bold = |depth: usize| any_detail || depth == 0;
    let (label_lh, detail_lh) = (ctx.line_height(t.label_size), ctx.line_height(t.detail_size));

    // --- Nodes, parents first, with their fills and sizes -------------------------------
    let mut nodes: Vec<Node> = Vec::new();
    let mut stack = vec![(&root, None::<usize>, 0usize, None::<usize>, None::<String>)];
    while let Some((node, parent, depth, branch, inherited)) = stack.pop() {
        let i = nodes.len();
        let branch = branch.or_else(|| parent.map(|_| nodes[0].children.len()));
        let color = match (custom(node), depth) {
            (Some(own), _) => Some(own),
            (None, 1) if p.branch_colors => Some(c.palette[branch.expect("a top-level node is a branch")].clone()),
            (None, _) => inherited,
        };
        let label = wrap(ctx, &node.label, t.label_size, t.wrap_width);
        let detail = node.detail.as_deref().map(|d| wrap(ctx, d, t.detail_size, t.wrap_width)).unwrap_or_default();
        let text_w = label.iter().map(|l| ctx.text_width(l, t.label_size)).chain(detail.iter().map(|l| ctx.text_width(l, t.detail_size))).fold(0.0, f64::max);
        // Whole pixels, and an even width, so a card's centre (where its connectors
        // meet it) is a whole pixel too.
        let w = 2.0 * ((text_w + 2.0 * t.padding_x).max(t.min_width) / 2.0).ceil();
        let fill = color.as_deref().map_or_else(|| t.fill.clone(), |c| tint(c, &background, t.tint));
        // A theme that hatches has greys too close for a tint to tell branches apart:
        // the card also wears its colour in full, and its branch's hatch, as a band.
        let band = color.clone().filter(|_| c.hatch).map(|full| {
            let hatch = branch.and_then(|b| ctx.hatch(b, &full));
            (full, hatch)
        });
        let h = (label.len() as f64 * label_lh + detail.len() as f64 * detail_lh + 2.0 * t.padding_y + if band.is_some() { t.band } else { 0.0 }).ceil();
        nodes.push(Node { label, detail, depth, parent, children: Vec::new(), branch, fill, band, natural: (w, h), w, h });
        if let Some(pi) = parent {
            nodes[pi].children.push(i);
        }
        // The top node's colour (a custom one) stays its own.
        let inherited = if depth == 0 { None } else { color };
        for child in node.children.iter().rev() {
            stack.push((child, Some(i), depth + 1, branch, inherited.clone()));
        }
    }
    let n = nodes.len();
    let hang = stacking(&mut nodes, ctx);
    let at: Vec<(f64, f64)> = place(&nodes, &hang, ctx).into_iter().zip(&nodes).map(|((x, y), n)| ((x + n.w / 2.0).round() - n.w / 2.0, y.round())).collect();

    // --- Items: connectors under the cards they join --------------------------------------
    let mut items: Vec<Item> = Vec::new();
    // Cards follow the connectors, each banded card followed by its band.
    let card_at: Vec<usize> = nodes.iter().scan(n - 1, |next, node| Some(std::mem::replace(next, *next + 1 + usize::from(node.band.is_some())))).collect();
    let card_index = |i: usize| card_at[i];
    let stroke = Stroke { color: t.line_color.clone(), width: t.line_width, dash: None };
    for i in 1..n {
        let p = nodes[i].parent.expect("only the top node has no parent");
        let ((px, py), (x, y)) = (at[p], at[i]);
        let bottom = py + nodes[p].h;
        let (from, bus, mid) = (px + nodes[p].w / 2.0, bottom + t.level_gap / 2.0, y + nodes[i].h / 2.0);
        let points = match (&hang[p], column(&nodes, &hang, i)) {
            (Hang::Stacked, _) => vec![(px + t.indent, bottom), (px + t.indent, mid), (x, mid)],
            // In a run: down to the bus, along it to the column's trunk, down the trunk.
            (_, Some(_)) => {
                let trunk = x - t.indent;
                if (from - trunk).abs() < 0.5 {
                    vec![(trunk, bottom), (trunk, mid), (x, mid)]
                } else {
                    vec![(from, bottom), (from, bus), (trunk, bus), (trunk, mid), (x, mid)]
                }
            }
            (_, None) => {
                let to = x + nodes[i].w / 2.0;
                if (from - to).abs() < 0.5 { vec![(from, bottom), (from, y)] } else { vec![(from, bottom), (from, bus), (to, bus), (to, y)] }
            }
        };
        let arrow = Arrow { points, stroke: stroke.clone(), head: 0.0, from: Some(card_index(p)), to: Some(card_index(i)) };
        items.push(Item { role: Role::Mark, series: nodes[i].branch, name: None, datum: Some(nodes.len() + i), shape: Shape::Arrow(arrow) });
    }
    for (i, (node, &(x, y))) in nodes.iter().zip(&at).enumerate() {
        let block = node.label.len() as f64 * label_lh + node.detail.len() as f64 * detail_lh;
        let mid = x + node.w / 2.0;
        let band = if node.band.is_some() { t.band } else { 0.0 };
        let mut top = y + band + (node.h - band - block) / 2.0;
        let mut lines = Vec::new();
        let rows = node.label.iter().map(|l| (l, t.label_size, label_lh, bold(node.depth), &ctx.theme.text.primary)).chain(node.detail.iter().map(|l| (l, t.detail_size, detail_lh, false, &ctx.theme.text.muted)));
        for (text, size, lh, bold, ink) in rows {
            if let Shape::Text(text) = ctx.text(mid, top, text, Anchor::Middle, Baseline::Hanging, size, bold, ink) {
                lines.push(text);
            }
            top += lh;
        }
        let radius = t.radius.min(node.h / 2.0);
        let card = Card { x, y, w: node.w, h: node.h, fill: Some(node.fill.clone()), radius, underline: None, lines };
        let Some((fill, hatch)) = &node.band else {
            items.push(Item { role: Role::Mark, series: node.branch, name: None, datum: Some(i), shape: Shape::Card(card) });
            continue;
        };
        // The band is a member of its card, so in draw.io it moves with it.
        let frame = Frame { card, header: 0.0, members: vec![items.len() + 1] };
        items.push(Item { role: Role::Mark, series: node.branch, name: None, datum: Some(i), shape: Shape::Frame(frame) });
        let corners = Corners { tl: radius, tr: radius, br: 0.0, bl: 0.0 };
        let strip = Rect { x, y, w: node.w, h: band, fill: fill.clone(), corners, hatch: hatch.clone() };
        items.push(Item { role: Role::Mark, series: node.branch, name: None, datum: Some(i), shape: Shape::Rect(strip) });
    }

    // Columns of two or more: an outline's lone children are not counted.
    let stacks: usize = hang.iter().zip(&nodes).map(|(h, n)| if let Hang::Spread(runs) = h { runs.len() } else { usize::from(n.children.len() >= 2) }).sum();
    let notes = if stacks > 0 { vec![format!("{stacks} group(s) stacked in columns to narrow the tree toward {} px", t.max_width)] } else { Vec::new() };
    let header = Header { title: p.title.as_deref(), description: p.description.as_deref(), legend: Vec::new() };
    let canvas = p.canvas.as_ref();
    assemble(ctx, items, &header, canvas.and_then(|c| c.margin), canvas.and_then(|c| c.background.as_deref()), notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdg_render_core::theme::Theme;

    fn scene(yaml: &str) -> Scene {
        let theme = Theme::builtin("light").unwrap();
        crate::layout(&ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap()
    }

    fn cards(s: &Scene) -> Vec<(usize, Card)> {
        s.items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| match &item.shape {
                Shape::Card(c) => Some((i, c.clone())),
                _ => None,
            })
            .collect()
    }

    fn arrows(s: &Scene) -> Vec<Arrow> {
        s.items
            .iter()
            .filter_map(|item| match &item.shape {
                Shape::Arrow(a) => Some(a.clone()),
                _ => None,
            })
            .collect()
    }

    fn card(s: &Scene, i: usize) -> Card {
        let Shape::Card(c) = &s.items[i].shape else { panic!("item {i} is not a card") };
        c.clone()
    }

    fn name(c: &Card) -> &str {
        &c.lines[0].text
    }

    /// An org chart: four managers under one head, two of them with three reports.
    const ORG: &str = "diagram_type: orgchart
people:
  - {id: ceo, label: CEO, detail: Ada Byron}
  - {id: a, label: Engineering, detail: Grace Hopper, parent: ceo}
  - {id: b, label: Sales, detail: Joan Clarke, parent: ceo}
  - {id: c, label: Finance, parent: ceo}
  - {id: d, label: People, parent: ceo}
  - {label: Backend, parent: a}
  - {label: Frontend, parent: a}
  - {label: Mobile, parent: a}
  - {label: EMEA, parent: b}
  - {label: Americas, parent: b}
  - {label: APAC, parent: b}
  - {label: Payroll, parent: c}
";

    /// A tree `levels` deep, each node with `fan` children, labels as long as `len`.
    fn wide(levels: usize, fan: usize, len: usize) -> String {
        fn node(depth: usize, levels: usize, fan: usize, len: usize, id: &mut usize) -> String {
            *id += 1;
            let label = format!("n{id} {}", "x".repeat(len));
            if depth == levels {
                return format!("{{label: \"{label}\"}}");
            }
            let kids: Vec<String> = (0..fan).map(|_| node(depth + 1, levels, fan, len, id)).collect();
            format!("{{label: \"{label}\", detail: d, children: [{}]}}", kids.join(", "))
        }
        format!("diagram_type: tree\nroot: {}\n", node(0, levels, fan, len, &mut 0))
    }

    fn assert_apart(s: &Scene, what: &str) {
        let cards = cards(s);
        for (a, (_, p)) in cards.iter().enumerate() {
            for (_, q) in &cards[a + 1..] {
                let apart = p.x + p.w <= q.x || q.x + q.w <= p.x || p.y + p.h <= q.y || q.y + q.h <= p.y;
                assert!(apart, "{what}: {:?} overlaps {:?}", name(p), name(q));
            }
        }
    }

    #[test]
    fn no_two_cards_overlap() {
        assert_apart(&scene(ORG), "org");
        for (levels, fan, len) in [(2, 5, 4), (3, 3, 12), (4, 2, 20), (2, 9, 2), (3, 4, 30)] {
            assert_apart(&scene(&wide(levels, fan, len)), &format!("{levels}x{fan}"));
        }
        // Uneven: one deep chain beside wide shallow groups.
        let s = scene("diagram_type: tree\nroot: {label: R, children: [{label: A, children: [{label: A1, children: [{label: A2, children: [A3, A4]}]}]}, {label: B, children: [B1, B2, B3, B4, B5, B6, B7, B8]}, {label: C, children: [C1]}]}\n");
        assert_apart(&s, "uneven");
    }

    #[test]
    fn connectors_are_square_elbows_through_a_bus_halfway_down() {
        let theme = Theme::builtin("light").unwrap();
        let t = &theme.chart.tree;
        let s = scene(ORG);
        let all = arrows(&s);
        assert_eq!(all.len(), cards(&s).len() - 1, "one connector per child");
        for a in &all {
            let (p, c) = (card(&s, a.from.unwrap()), card(&s, a.to.unwrap()));
            assert_eq!(a.head, 0.0, "no arrowheads");
            for w in a.points.windows(2) {
                assert!(w[0].0 == w[1].0 || w[0].1 == w[1].1, "{} → {}: a slanted run {:?}", name(&p), name(&c), a.points);
            }
            let (first, last) = (a.points[0], *a.points.last().unwrap());
            assert_eq!(first.1, p.y + p.h, "leaves the parent's bottom");
            match a.points.len() {
                // Packed: down from the middle, along the bus, down into the child's top middle.
                2 | 4 => {
                    assert_eq!(first.0, p.x + p.w / 2.0);
                    assert_eq!(last, (c.x + c.w / 2.0, c.y));
                    if a.points.len() == 4 {
                        assert_eq!(a.points[1].1, p.y + p.h + t.level_gap / 2.0);
                    }
                }
                // Stacked: down the trunk, across into the leaf's left middle.
                3 => {
                    assert_eq!(first.0, p.x + t.indent);
                    assert_eq!(last, (c.x, c.y + c.h / 2.0));
                }
                n => panic!("{n} points"),
            }
        }
    }

    #[test]
    fn a_parent_is_centred_over_its_first_and_last_child() {
        let theme = Theme::builtin("light").unwrap();
        let t = &theme.chart.tree;
        let s = scene(&wide(3, 3, 6));
        assert!(arrows(&s).iter().any(|a| a.points.len() == 3), "too wide: the leaves stack, their parents are still centred");
        assert!(arrows(&s).iter().any(|a| a.points.len() == 5), "and some hang in columns off the bus");
        let mid = |c: &Card| c.x + c.w / 2.0;
        // Where each packed child or column meets its parent's bus: the child's middle, or
        // the column's trunk; a stacked parent's trunk is down its left side instead.
        let mut feet: HashMap<usize, Vec<(f64, usize)>> = HashMap::new();
        for a in arrows(&s).into_iter().filter(|a| a.points[0].0 == mid(&card(&s, a.from.unwrap()))) {
            let x = if a.points.len() == 5 { a.points[2].0 } else { a.points[a.points.len() - 2].0 };
            feet.entry(a.from.unwrap()).or_default().push((x, a.to.unwrap()));
        }
        for (p, f) in feet {
            let (lo, hi) = f.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &(x, _)| (lo.min(x), hi.max(x)));
            assert!((mid(&card(&s, p)) - (lo + hi) / 2.0).abs() <= 1.0, "{}", name(&card(&s, p)));
            // The packed children sit a level gap under their parent, in one row.
            let row = card(&s, p).y + card(&s, p).h + t.level_gap;
            assert!(f.iter().filter(|&&(x, c)| x == mid(&card(&s, c))).all(|&(_, c)| card(&s, c).y == row), "{}", name(&card(&s, p)));
        }
    }

    #[test]
    fn cards_side_by_side_on_a_level_line_up() {
        let s = scene(ORG);
        let by_name = |n: &str| cards(&s).into_iter().map(|(_, c)| c).find(|c| name(c) == n).unwrap();
        // Finance has no detail line, Engineering has: one row, one height.
        let (eng, fin) = (by_name("Engineering"), by_name("Finance"));
        assert_eq!((eng.y, eng.h), (fin.y, fin.h));
        assert_eq!(fin.lines.len(), 1);
        // Text is centred in its card, label in the primary ink over the muted detail.
        let theme = Theme::builtin("light").unwrap();
        assert_eq!(eng.lines[0].color, theme.text.primary);
        assert_eq!(eng.lines[1].color, theme.text.muted);
        assert!(eng.lines[1].size < eng.lines[0].size);
        let (top, bottom) = (eng.lines[0].top(), eng.lines[1].top() + eng.lines[1].height);
        assert!(((top - eng.y) - (eng.y + eng.h - bottom)).abs() < 1e-9);
    }

    #[test]
    fn a_tree_too_wide_stacks_whole_levels_of_leaf_groups() {
        let theme = Theme::builtin("light").unwrap();
        let t = &theme.chart.tree;
        // A small tree keeps its leaves side by side.
        let s = scene("diagram_type: tree\nroot: {label: CEO, children: [{label: A, children: [A1, A2, A3]}, {label: B, children: [B1, B2]}]}\n");
        assert!(arrows(&s).iter().all(|a| a.points.len() != 3), "nothing stacked");
        assert!(s.notes.is_empty());
        // Six managers of six reports each would be about 4,000 px wide side by side.
        let s = scene(&wide(2, 6, 2));
        let w = |s: &Scene| {
            let c = cards(s);
            c.iter().map(|(_, c)| c.x + c.w).fold(f64::MIN, f64::max) - c.iter().map(|(_, c)| c.x).fold(f64::MAX, f64::min)
        };
        assert!(w(&s) <= t.max_width, "{}", w(&s));
        let stacked: Vec<Arrow> = arrows(&s).into_iter().filter(|a| a.points.len() == 3).collect();
        assert_eq!(stacked.len(), 36, "every leaf group of the level stacks, so cousins look alike");
        assert_eq!(s.notes.len(), 1);
        // A stacked group: one column with one left edge and one width, top to bottom in
        // author order, a stack gap apart.
        let first = card(&s, stacked[0].from.unwrap());
        let column: Vec<Card> = stacked.iter().filter(|a| card(&s, a.from.unwrap()) == first).map(|a| card(&s, a.to.unwrap())).collect();
        assert_eq!(column.len(), 6);
        for pair in column.windows(2) {
            assert_eq!((pair[0].x, pair[0].w), (pair[1].x, pair[1].w));
            assert!((pair[1].y - (pair[0].y + pair[0].h) - t.stack_gap).abs() <= 1.0);
        }
        assert_eq!(column[0].x, first.x + 2.0 * t.indent);
    }

    #[test]
    fn a_wide_tree_with_mixed_groups_stacks_its_runs_until_it_fits() {
        let theme = Theme::builtin("light").unwrap();
        let t = &theme.chart.tree;
        // The top node has one team (three leads with two reports each) and six people of
        // its own: no level of pure leaf groups brings that under the width.
        let leads: Vec<String> = (1..=3).map(|i| format!("{{label: Lead {i}, detail: a team lead, children: [Report {i}a, Report {i}b]}}")).collect();
        let own: Vec<String> = (1..=6).map(|i| format!("{{label: Staff {i}, detail: reports to the head}}")).collect();
        let s = scene(&format!("diagram_type: tree\nroot: {{label: Head, children: [{{label: Team, children: [{}]}}, {}]}}\n", leads.join(", "), own.join(", ")));
        let c = cards(&s);
        let w = c.iter().map(|(_, c)| c.x + c.w).fold(f64::MIN, f64::max) - c.iter().map(|(_, c)| c.x).fold(f64::MAX, f64::min);
        assert!(w <= t.max_width, "{w}");
        assert_apart(&s, "mixed");
        // The six staff hang in one column off a trunk from the bus: one left edge, one
        // width, top to bottom in author order, each arm into its card's left middle.
        let staff: Vec<(Arrow, Card)> = arrows(&s).into_iter().map(|a| (a.clone(), card(&s, a.to.unwrap()))).filter(|(_, c)| name(c).starts_with("Staff")).collect();
        assert_eq!(staff.len(), 6);
        for (a, c) in &staff {
            assert_eq!(*a.points.last().unwrap(), (c.x, c.y + c.h / 2.0), "{}", name(c));
            assert_eq!(a.points[a.points.len() - 2].0, c.x - t.indent, "the trunk, an indent left of the card");
            for pair in a.points.windows(2) {
                assert!(pair[0].0 == pair[1].0 || pair[0].1 == pair[1].1, "a slanted run {:?}", a.points);
            }
        }
        for pair in staff.windows(2) {
            let ((_, p), (_, q)) = (&pair[0], &pair[1]);
            assert_eq!((p.x, p.w), (q.x, q.w));
            assert!(q.y > p.y, "{} under {}", name(q), name(p));
        }
        // The team's leaders stay side by side, their reports stacked under them.
        let lead_y: Vec<f64> = c.iter().filter(|(_, c)| name(c).starts_with("Lead")).map(|(_, c)| c.y).collect();
        assert!(lead_y.windows(2).all(|p| p[0] == p[1]), "{lead_y:?}");
    }

    #[test]
    fn the_flat_list_draws_the_nested_tree() {
        let nested = scene("diagram_type: tree\nroot: {label: CEO, detail: Ada, children: [{label: CTO, children: [Dev, Ops]}, CFO]}\n");
        let flat = scene("diagram_type: tree\npeople:\n  - {label: CFO, parent: CEO}\n  - {label: CEO, detail: Ada}\n  - {label: Dev, parent: cto}\n  - {id: cto, label: CTO, parent: CEO}\n  - {label: Ops, parent: cto}\n");
        // Siblings keep list order, whatever order the list gives parents in.
        let names = |s: &Scene| cards(s).iter().map(|(_, c)| (name(c).to_string(), c.x, c.y)).collect::<Vec<_>>();
        let mut a = names(&nested);
        let mut b = names(&flat);
        a.sort_by(|p, q| p.0.cmp(&q.0));
        b.sort_by(|p, q| p.0.cmp(&q.0));
        // CFO comes before CTO in the flat list, so the two subtrees swap sides.
        assert_eq!(a.iter().map(|n| &n.0).collect::<Vec<_>>(), b.iter().map(|n| &n.0).collect::<Vec<_>>());
        let x = |v: &[(String, f64, f64)], n: &str| v.iter().find(|e| e.0 == n).unwrap().1;
        assert!(x(&a, "CTO") < x(&a, "CFO") && x(&b, "CFO") < x(&b, "CTO"));
        let reordered = scene("diagram_type: tree\npeople:\n  - {label: CEO, detail: Ada}\n  - {id: cto, label: CTO, parent: CEO}\n  - {label: Dev, parent: cto}\n  - {label: Ops, parent: cto}\n  - {label: CFO, parent: CEO}\n");
        assert_eq!(reordered, nested, "the same tree, the same drawing");
    }

    #[test]
    fn a_broken_flat_list_names_the_entry() {
        let theme = Theme::builtin("light").unwrap();
        let first = |people: &str| {
            let p = ChartPayload::from_yaml(&format!("diagram_type: orgchart\npeople:\n{people}")).unwrap();
            let i = crate::validate(&p, &theme).into_iter().find(|i| i.error).expect("an error");
            (i.path, i.message, i.hint)
        };
        let (path, msg, hint) = first("  - {label: CEO}\n  - {label: CTO, parent: CE0}\n");
        assert_eq!(path, "people[1].parent");
        assert!(msg.contains("`CE0`") && hint.unwrap().contains("`CEO`"), "{msg}");
        let (path, msg, _) = first("  - {label: CEO}\n  - {label: CTO, parent: CEO}\n  - {label: CFO}\n");
        assert_eq!(path, "people[2].parent");
        assert!(msg.contains("one top node") && msg.contains("`CEO`"), "{msg}");
        let (path, msg, _) = first("  - {label: CEO}\n  - {id: a, label: A, parent: c}\n  - {id: b, label: B, parent: a}\n  - {id: c, label: C, parent: b}\n");
        assert_eq!((path.as_str(), msg.as_str()), ("people[1].parent", "a cycle: a → c → b → a"));
        let (path, _, _) = first("  - {id: x, label: CEO}\n  - {id: x, label: CTO, parent: x}\n");
        assert_eq!(path, "people[1].id");
        let (path, msg, _) = first("  - {label: CEO}\n  - {label: SRE, parent: CEO}\n  - {label: SRE, parent: CEO}\n  - {label: Intern, parent: SRE}\n");
        assert_eq!(path, "people[3].parent");
        assert!(msg.contains("people[1], people[2]"), "{msg}");
        // Labels shared by entries no one names are fine.
        let p = ChartPayload::from_yaml("diagram_type: tree\npeople: [{label: CEO}, {label: SRE, parent: CEO}, {label: SRE, parent: CEO}]\n").unwrap();
        assert!(crate::validate(&p, &theme).is_empty());
        // Both forms, or neither.
        let p = ChartPayload::from_yaml("diagram_type: tree\nroot: {label: A}\npeople: [{label: B}]\n").unwrap();
        assert_eq!(crate::validate(&p, &theme)[0].path, "people");
        let p = ChartPayload::from_yaml("diagram_type: tree\ncategories: [a]\n").unwrap();
        let e: Vec<String> = crate::validate(&p, &theme).into_iter().map(|i| i.path).collect();
        assert_eq!(e, ["categories", "root"]);
        let p = ChartPayload::from_yaml("diagram_type: tree\nroot: {label: A, children: [{label: ' ', value: 3}]}\n").unwrap();
        let e: Vec<String> = crate::validate(&p, &theme).into_iter().map(|i| i.path).collect();
        assert_eq!(e, ["root.children[0].label", "root.children[0].value"]);
    }

    #[test]
    fn branch_colours_tint_a_whole_branch_and_text_keeps_its_inks() {
        let theme = Theme::builtin("light").unwrap();
        let t = &theme.chart.tree;
        let neutral = scene(ORG);
        assert!(cards(&neutral).iter().all(|(_, c)| c.fill.as_deref() == Some(t.fill.as_str())), "one neutral card by default");
        let s = scene(&format!("{ORG}branch_colors: true\n"));
        let bg = &theme.canvas.background;
        for (i, c) in cards(&s) {
            let want = match s.items[i].series {
                None => t.fill.clone(),
                Some(b) => tint(&theme.chart.palette[b], bg, t.tint),
            };
            assert_eq!(c.fill.as_deref(), Some(want.as_str()), "{}", name(&c));
            assert!(c.lines.iter().all(|l| l.color == theme.text.primary || l.color == theme.text.muted));
        }
        let by = |n: &str| cards(&s).into_iter().find(|(_, c)| name(c) == n).unwrap().0;
        assert_eq!(s.items[by("Backend")].series, s.items[by("Engineering")].series);
        assert_eq!(s.items[by("APAC")].series, Some(1));
        // More branches than colours is an error only when colours are asked for.
        let nine: Vec<String> = (0..9).map(|i| format!("b{i}")).collect();
        let p = ChartPayload::from_yaml(&format!("diagram_type: tree\nroot: {{label: R, children: {nine:?}}}\nbranch_colors: true\n")).unwrap();
        assert_eq!(crate::validate(&p, &theme)[0].path, "branch_colors");
        let p = ChartPayload::from_yaml(&format!("diagram_type: tree\nroot: {{label: R, children: {nine:?}}}\n")).unwrap();
        assert!(crate::validate(&p, &theme).is_empty());
    }

    #[test]
    fn in_a_hatching_theme_each_branch_keeps_its_own_cue() {
        use crate::chrome::contrast;
        // Four branches, so slots 0 to 3 all appear, and a top node with a detail.
        let yaml = "diagram_type: tree\nbranch_colors: true\nroot: {label: R, detail: top, children: [{label: A, detail: a, children: [A1, A2]}, {label: B, children: [B1]}, {label: C, children: [C1, C2]}, D]}\n";
        for which in ["mono-light", "mono-dark"] {
            let theme = Theme::builtin(which).unwrap();
            let s = crate::layout(&ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap();
            let bg = &theme.canvas.background;
            // Every card, its branch, and its cue: the band its frame holds (fill, hatch).
            let mut seen = Vec::new();
            for item in &s.items {
                let (c, band) = match &item.shape {
                    Shape::Card(c) => (c, None),
                    Shape::Frame(f) => {
                        let [m] = f.members[..] else { panic!("a banded card holds its band alone") };
                        let Shape::Rect(r) = &s.items[m].shape else { panic!("the band is a rect") };
                        assert!(r.y == f.card.y && r.w == f.card.w && r.y + r.h <= f.card.lines[0].top(), "{which}: the band runs across the top, over no text");
                        (&f.card, Some((r.fill.clone(), r.hatch.as_ref().map(|h| h.kind))))
                    }
                    _ => continue,
                };
                let fill = c.fill.as_deref().unwrap();
                assert!(c.lines.iter().all(|l| contrast(&l.color, fill) >= 4.5), "{which}: {} text under 4.5:1", name(c));
                if let Some((band, _)) = &band {
                    assert!(contrast(band, bg) >= 3.0, "{which}: {}'s band {band} under 3:1 on the canvas", name(c));
                }
                seen.push((item.series, band));
            }
            assert!(seen.iter().any(|(b, cue)| b.is_none() && cue.is_none()), "{which}: the top node wears no band");
            for (a, (ba, ca)) in seen.iter().enumerate() {
                for (bb, cb) in &seen[a + 1..] {
                    if ba == bb {
                        assert_eq!(ca, cb, "{which}: one branch, one cue");
                        continue;
                    }
                    // Different branches (or a branch and the top node) differ in pattern,
                    // or in a band only one has, or in greys at least 3:1 apart.
                    let apart = match (ca, cb) {
                        (Some((fa, ha)), Some((fb, hb))) => ha != hb || contrast(fa, fb) >= 3.0,
                        (x, y) => x.is_some() != y.is_some(),
                    };
                    assert!(apart, "{which}: branches {ba:?} and {bb:?} look alike: {ca:?}, {cb:?}");
                }
            }
        }
        // A theme whose colours tell branches apart keeps its tinted cards as they were.
        for which in ["light", "dark", "classic"] {
            let theme = Theme::builtin(which).unwrap();
            let s = crate::layout(&ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap();
            assert!(s.items.iter().all(|i| !matches!(i.shape, Shape::Frame(_))), "{which}: no bands");
        }
    }

    #[test]
    fn tree_fields_are_refused_by_the_kinds_that_share_its_nodes() {
        let theme = Theme::builtin("light").unwrap();
        let p = ChartPayload::from_yaml("diagram_type: mindmap\nroot: {label: R, children: [{label: A, detail: x}]}\nbranch_colors: true\n").unwrap();
        let e: Vec<String> = crate::validate(&p, &theme).into_iter().filter(|i| i.error).map(|i| i.path).collect();
        assert_eq!(e, ["branch_colors", "root.children[0].detail"]);
        let p = ChartPayload::from_yaml("diagram_type: treemap\nitems: [{label: A, value: 1, detail: x}]\n").unwrap();
        let e: Vec<String> = crate::validate(&p, &theme).into_iter().filter(|i| i.error).map(|i| i.path).collect();
        assert_eq!(e, ["items[0].detail"]);
        let p = ChartPayload::from_yaml("diagram_type: scatter\npoints: [[1, 2]]\npeople: [{label: A}]\n").unwrap();
        assert!(crate::validate(&p, &theme).iter().any(|i| i.error && i.path == "people"));
    }
}
