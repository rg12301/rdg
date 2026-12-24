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
//! into the child's top middle. While the tree is wider than `tree.max_width`, the leaf
//! group whose stacking narrows it most is stacked: its leaves go one under another
//! below their parent, joined to a trunk down the parent's left side, as org charts
//! draw a manager's individual contributors. Cards are one neutral fill, or with
//! `branch_colors` a tint of their top-level branch's palette colour; text is always
//! in the text inks, the label over an optional muted `detail`.

use std::collections::HashMap;

use rdg_schema::chart::{ChartPayload, MindmapNode};

use crate::Issue;
use crate::chrome::{Ctx, Header, assemble};
use crate::mindmap::{Contour, Span, arrange, merge, rgb, tint, wrap};
use crate::scene::{Anchor, Arrow, Baseline, Card, Item, Role, Scene, Shape, Stroke};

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
    /// The card's size for its own text, then as drawn (see [`fit`]).
    natural: (f64, f64),
    w: f64,
    h: f64,
}

/// Card sizes as drawn: the cards side by side on one level share its tallest height,
/// so a row lines up; a stacked parent's leaves keep their own heights and share their
/// widest width, so the column has one right edge.
fn fit(nodes: &mut [Node], stacked: &[bool]) {
    let under_stack = |n: &Node| n.parent.is_some_and(|p| stacked[p]);
    let levels = nodes.iter().map(|n| n.depth).max().unwrap_or(0) + 1;
    let mut row = vec![0.0f64; levels];
    for n in nodes.iter().filter(|n| !under_stack(n)) {
        row[n.depth] = row[n.depth].max(n.natural.1);
    }
    for i in 0..nodes.len() {
        let (w, h) = match nodes[i].parent {
            Some(p) if stacked[p] => (nodes[p].children.iter().map(|&c| nodes[c].natural.0).fold(0.0, f64::max), nodes[i].natural.1),
            _ => (nodes[i].natural.0, row[nodes[i].depth]),
        };
        (nodes[i].w, nodes[i].h) = (w, h);
    }
}

/// Where every card goes: its top-left corner, with the top node's centre at x 0.
/// `stacked[i]`: node `i`'s children (all leaves) stand one under another.
fn place(nodes: &[Node], stacked: &[bool], ctx: &Ctx) -> Vec<(f64, f64)> {
    let t = &ctx.theme.chart.tree;
    let n = nodes.len();
    let gap = |j: usize, k: usize| if j + k == 0 { t.sibling_gap } else { t.cousin_gap };
    // Each node's offset from its parent: the centre's across for a packed child, the
    // top-left from the parent's centre and top for a stacked leaf.
    let mut rel = vec![(0.0, 0.0); n];
    let mut contours: Vec<Contour> = vec![Vec::new(); n];
    // Children are numbered after their parent, so this visits every subtree first.
    for i in (0..n).rev() {
        let (w, h) = (nodes[i].w, nodes[i].h);
        let mut contour = vec![Span { x0: 0.0, x1: h, top: -w / 2.0, bottom: w / 2.0 }];
        let kids = &nodes[i].children;
        if kids.is_empty() {
        } else if stacked[i] {
            let left = -w / 2.0 + 2.0 * t.indent;
            let mut y = h + t.level_gap / 2.0;
            let mut right = left;
            for &c in kids {
                rel[c] = (left, y);
                y += nodes[c].h + t.stack_gap;
                right = right.max(left + nodes[c].w);
            }
            contour.push(Span { x0: h, x1: y - t.stack_gap, top: -w / 2.0 + t.indent, bottom: right });
        } else {
            let offsets = arrange(&kids.iter().map(|&c| &contours[c]).collect::<Vec<_>>(), &gap);
            for (&c, off) in kids.iter().zip(offsets) {
                rel[c] = (off, 0.0);
                merge(&mut contour, &contours[c], 1, h + t.level_gap, off);
            }
            // The children's level reaches up to this card: the bus crosses that gap,
            // and a neighbour's card must not.
            contour[1].x0 = h;
        }
        contours[i] = contour;
    }
    let mut centre = vec![0.0; n];
    let mut at = vec![(0.0, 0.0); n];
    for i in 0..n {
        let node = &nodes[i];
        at[i] = match node.parent {
            None => (-node.w / 2.0, 0.0),
            Some(p) if stacked[p] => (centre[p] + rel[i].0, at[p].1 + rel[i].1),
            Some(p) => (centre[p] + rel[i].0 - node.w / 2.0, at[p].1 + nodes[p].h + t.level_gap),
        };
        centre[i] = at[i].0 + node.w / 2.0;
    }
    at
}

/// The drawing's width: from the leftmost card's left to the rightmost's right.
fn width(nodes: &[Node], at: &[(f64, f64)]) -> f64 {
    let (lo, hi) = nodes.iter().zip(at).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (n, &(x, _))| (lo.min(x), hi.max(x + n.w)));
    hi - lo
}

/// Which parents stack their leaves, sized to match (see [`fit`]): none while the tree
/// fits `tree.max_width`; else, one level at a time, every leaf group (a parent whose
/// two or more children are all leaves) of the level whose stacking narrows the tree
/// most, until it fits or no level narrows it. A whole level at once, so cousins are
/// drawn alike.
fn stacking(nodes: &mut [Node], ctx: &Ctx) -> Vec<bool> {
    let max = ctx.theme.chart.tree.max_width;
    let groups: Vec<(usize, usize)> = (0..nodes.len()).filter(|&i| nodes[i].children.len() >= 2 && nodes[i].children.iter().all(|&c| nodes[c].children.is_empty())).map(|i| (i, nodes[i].depth)).collect();
    let mut open: Vec<usize> = groups.iter().map(|&(_, d)| d).collect();
    open.sort_unstable();
    open.dedup();
    let measure = |nodes: &mut [Node], stacked: &[bool]| {
        fit(nodes, stacked);
        width(nodes, &place(nodes, stacked, ctx))
    };
    let mut stacked = vec![false; nodes.len()];
    let mut wide = measure(nodes, &stacked);
    while wide > max {
        let with = |d: usize| {
            let mut s = stacked.clone();
            groups.iter().filter(|&&(_, gd)| gd == d).for_each(|&(g, _)| s[g] = true);
            s
        };
        let best = open.iter().map(|&d| (d, measure(nodes, &with(d)))).min_by(|a, b| a.1.total_cmp(&b.1));
        match best {
            Some((d, w)) if w < wide - 0.5 => {
                stacked = with(d);
                open.retain(|&o| o != d);
                wide = w;
            }
            _ => break,
        }
    }
    fit(nodes, &stacked);
    stacked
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
        let h = (label.len() as f64 * label_lh + detail.len() as f64 * detail_lh + 2.0 * t.padding_y).ceil();
        let fill = color.as_deref().map_or_else(|| t.fill.clone(), |c| tint(c, &background, t.tint));
        nodes.push(Node { label, detail, depth, parent, children: Vec::new(), branch, fill, natural: (w, h), w, h });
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
    let stacked = stacking(&mut nodes, ctx);
    let at: Vec<(f64, f64)> = place(&nodes, &stacked, ctx).into_iter().zip(&nodes).map(|((x, y), n)| ((x + n.w / 2.0).round() - n.w / 2.0, y.round())).collect();

    // --- Items: connectors under the cards they join --------------------------------------
    let mut items: Vec<Item> = Vec::new();
    let card_index = |i: usize| n - 1 + i;
    let stroke = Stroke { color: t.line_color.clone(), width: t.line_width, dash: None };
    for i in 1..n {
        let p = nodes[i].parent.expect("only the top node has no parent");
        let ((px, py), (x, y)) = (at[p], at[i]);
        let bottom = py + nodes[p].h;
        let points = if stacked[p] {
            let (trunk, mid) = (px + t.indent, y + nodes[i].h / 2.0);
            vec![(trunk, bottom), (trunk, mid), (x, mid)]
        } else {
            let (from, to) = (px + nodes[p].w / 2.0, x + nodes[i].w / 2.0);
            if (from - to).abs() < 0.5 {
                vec![(from, bottom), (from, y)]
            } else {
                let bus = bottom + t.level_gap / 2.0;
                vec![(from, bottom), (from, bus), (to, bus), (to, y)]
            }
        };
        let arrow = Arrow { points, stroke: stroke.clone(), head: 0.0, from: Some(card_index(p)), to: Some(card_index(i)) };
        items.push(Item { role: Role::Mark, series: nodes[i].branch, name: None, shape: Shape::Arrow(arrow) });
    }
    for (node, &(x, y)) in nodes.iter().zip(&at) {
        let block = node.label.len() as f64 * label_lh + node.detail.len() as f64 * detail_lh;
        let mid = x + node.w / 2.0;
        let mut top = y + (node.h - block) / 2.0;
        let mut lines = Vec::new();
        let rows = node.label.iter().map(|l| (l, t.label_size, label_lh, bold(node.depth), &ctx.theme.text.primary)).chain(node.detail.iter().map(|l| (l, t.detail_size, detail_lh, false, &ctx.theme.text.muted)));
        for (text, size, lh, bold, ink) in rows {
            if let Shape::Text(text) = ctx.text(mid, top, text, Anchor::Middle, Baseline::Hanging, size, bold, ink) {
                lines.push(text);
            }
            top += lh;
        }
        let card = Card { x, y, w: node.w, h: node.h, fill: Some(node.fill.clone()), radius: t.radius.min(node.h / 2.0), underline: None, lines };
        items.push(Item { role: Role::Mark, series: node.branch, name: None, shape: Shape::Card(card) });
    }

    let stacks = stacked.iter().filter(|&&s| s).count();
    let notes = if stacks > 0 { vec![format!("{stacks} leaf group(s) stacked under their parent to narrow the tree toward {} px", t.max_width)] } else { Vec::new() };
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
        let s = scene(&wide(3, 3, 6));
        assert!(arrows(&s).iter().any(|a| a.points.len() == 3), "too wide: the leaves stack, their parents are still centred");
        let mut kids: HashMap<usize, Vec<usize>> = HashMap::new();
        for a in arrows(&s).into_iter().filter(|a| a.points.len() != 3) {
            kids.entry(a.from.unwrap()).or_default().push(a.to.unwrap());
        }
        for (p, k) in kids {
            let mid = |c: &Card| c.x + c.w / 2.0;
            let (a, b) = (card(&s, k[0]), card(&s, *k.last().unwrap()));
            assert!((mid(&card(&s, p)) - (mid(&a) + mid(&b)) / 2.0).abs() <= 1.0, "{}", name(&card(&s, p)));
            // Children sit a level gap under their parent, in one row.
            assert!(k.iter().all(|&c| card(&s, c).y == a.y));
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
