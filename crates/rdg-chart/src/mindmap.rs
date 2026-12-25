//! Mindmaps: a central topic with branches, laid out as a horizontal tidy tree.
//!
//! The first-level branches go right, or are split left and right so the two halves'
//! leaf counts are as equal as author order allows (the first branches right, the rest
//! left, each side read top to bottom). Each side is a Reingold–Tilford tree whose
//! children start a gap past their own parent's outer edge (not in a column shared by
//! the whole level): every subtree is packed against its neighbours' contours, level
//! against level wherever their spans across the page meet, with a theme gap, packed
//! again from the other end and the two averaged (so a small subtree between two big
//! ones floats midway), and a parent's branch point (a box's middle, an underline) is
//! centred on its first and last child's (a lone child hangs below it instead, its top
//! on that line, so its branch bends like a sibling's). The root is a pill in the primary text ink; each first-level branch takes the
//! next palette slot in order and its descendants inherit it; first-level topics are
//! bold on a tint of that colour, deeper topics stand on an underline in it, and smooth
//! curves join a parent's edge to a child's start, thinner level by level.

use rdg_schema::chart::{ChartPayload, MindmapLayout, MindmapNode};

use crate::Issue;
use crate::chrome::{Ctx, Header, assemble};
use crate::scene::{Anchor, Baseline, Card, Item, Link, Role, Scene, Shape, Stroke};

/// Levels below the root past which a map warns that it is getting deep.
const DEEP: usize = 4;

/// Every problem with a mindmap payload; `palette` is the theme's branch limit.
pub(crate) fn issues(p: &ChartPayload, palette: usize) -> Vec<Issue> {
    let mut issues = Vec::new();
    let bar_fields = [("categories", !p.categories.is_empty()), ("series", !p.series.is_empty()), ("data", p.data.is_some()), ("x", p.x.is_some()), ("y", p.y.is_some())];
    for (field, set) in bar_fields {
        if set {
            issues.push(Issue::error(field, &format!("`{field}` is a bar chart field; a mindmap is drawn from `root`")));
        }
    }
    if p.legend == Some(true) {
        issues.push(Issue::warning("legend", "a mindmap names its branches itself; `legend` is ignored"));
    }
    let Some(root) = &p.root else {
        issues.push(Issue::error("root", "a mindmap needs `root`: the central topic, with its branches under `children`"));
        return issues;
    };
    let k = root.children.len();
    if k > palette {
        issues.push(Issue {
            error: true,
            path: "root.children".into(),
            message: format!("{k} first-level branches, but the theme's palette has {palette} colours"),
            hint: Some(format!("keep at most {palette} and group the rest under a shared topic")),
        });
    }
    let mut deep: Option<(String, usize)> = None;
    walk(root, "root", 0, &mut |node, path, depth| {
        if node.label.trim().is_empty() {
            issues.push(Issue::error(&format!("{path}.label"), "a topic needs a label"));
        }
        if node.color.as_deref().is_some_and(|c| rgb(c).is_none()) {
            issues.push(Issue::error(&format!("{path}.color"), "expected a hex colour such as `#257de0`"));
        }
        if depth > DEEP && deep.as_ref().is_none_or(|(_, d)| depth > *d) {
            deep = Some((path.to_string(), depth));
        }
    });
    if let Some((path, depth)) = deep {
        issues.push(Issue::warning(&path, &format!("{depth} levels below the root: a map deeper than {DEEP} levels gets hard to read")));
    }
    issues
}

/// Calls `f` on every node with its YAML path and depth, parents first.
fn walk(node: &MindmapNode, path: &str, depth: usize, f: &mut impl FnMut(&MindmapNode, &str, usize)) {
    f(node, path, depth);
    for (i, c) in node.children.iter().enumerate() {
        walk(c, &format!("{path}.children[{i}]"), depth + 1, f);
    }
}

/// `#rgb` / `#rrggbb` as channels.
pub(crate) fn rgb(c: &str) -> Option<[f64; 3]> {
    let h = c.trim().strip_prefix('#')?;
    let h: String = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect(),
        6 => h.to_string(),
        _ => return None,
    };
    let ch = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok().map(f64::from);
    Some([ch(0)?, ch(2)?, ch(4)?])
}

/// `share` of `color` over `background`, or `color` when either is not hex.
pub(crate) fn tint(color: &str, background: &str, share: f64) -> String {
    let (Some(c), Some(b)) = (rgb(color), rgb(background)) else { return color.to_string() };
    let m = |i: usize| (c[i] * share + b[i] * (1.0 - share)).round() as u8;
    format!("#{:02x}{:02x}{:02x}", m(0), m(1), m(2))
}

/// `color` moved toward `ink` by the least share (in fiftieths) that clears 3:1 against
/// every one of `backgrounds`, WCAG's least contrast for graphics; `ink` when none does.
pub(crate) fn graphic_ink(color: &str, backgrounds: &[&str], ink: &str) -> String {
    (0..=50).map(|k| tint(ink, color, f64::from(k) / 50.0)).find(|c| backgrounds.iter().all(|b| crate::chrome::contrast(c, b) >= 3.0)).unwrap_or_else(|| ink.to_string())
}

/// Leaves under each first-level branch → how many go right: the split whose halves'
/// leaf counts differ least, the right half the larger on a tie, both halves non-empty.
fn split(leaves: &[usize]) -> usize {
    if leaves.len() < 2 {
        return leaves.len();
    }
    let total: usize = leaves.iter().sum();
    (1..leaves.len())
        .min_by_key(|&s| {
            let right: usize = leaves[..s].iter().sum();
            (right.abs_diff(total - right), right < total - right)
        })
        .expect("two or more branches give a split")
}

/// A subtree's extent per level: how far out it runs from its root's start (`x0`, `x1`,
/// a level's band reaching back over the curves that feed it) and `(top, bottom)`
/// relative to its root's branch line.
#[derive(Clone, Copy)]
pub(crate) struct Span {
    pub(crate) x0: f64,
    pub(crate) x1: f64,
    pub(crate) top: f64,
    pub(crate) bottom: f64,
}

pub(crate) type Contour = Vec<Span>;

/// Merges `c`, moved out by `dx` and down by `dy`, into `acc` from level `from` on.
pub(crate) fn merge(acc: &mut Contour, c: &Contour, from: usize, dx: f64, dy: f64) {
    for (j, s) in c.iter().enumerate() {
        let s = Span { x0: s.x0 + dx, x1: s.x1 + dx, top: s.top + dy, bottom: s.bottom + dy };
        match acc.get_mut(j + from) {
            Some(a) => *a = Span { x0: a.x0.min(s.x0), x1: a.x1.max(s.x1), top: a.top.min(s.top), bottom: a.bottom.max(s.bottom) },
            None => acc.push(s),
        }
    }
}

/// Offsets of subtrees stacked top to bottom, each as close under the ones before as
/// `gap(level, level)` allows wherever two levels' spans across the page meet.
fn pack(contours: &[&Contour], gap: &impl Fn(usize, usize) -> f64) -> Vec<f64> {
    let mut acc: Contour = Vec::new();
    let mut offsets = Vec::with_capacity(contours.len());
    for c in contours {
        let off = acc
            .iter()
            .enumerate()
            .flat_map(|(j, a)| c.iter().enumerate().filter(move |(_, b)| a.x0 < b.x1 && b.x0 < a.x1).map(move |(k, b)| a.bottom - b.top + gap(j, k)))
            .fold(f64::NEG_INFINITY, f64::max);
        let off = if off.is_finite() { off } else { 0.0 };
        merge(&mut acc, c, 0, 0.0, off);
        offsets.push(off);
    }
    offsets
}

/// Centre offsets of sibling subtrees: packed from the top and from the bottom,
/// averaged, then centred on the first and last.
pub(crate) fn arrange(contours: &[&Contour], gap: &impl Fn(usize, usize) -> f64) -> Vec<f64> {
    let Some(last) = contours.len().checked_sub(1) else { return Vec::new() };
    let down = pack(contours, gap);
    let mirrored: Vec<Contour> = contours.iter().rev().map(|c| c.iter().map(|s| Span { top: -s.bottom, bottom: -s.top, ..*s }).collect()).collect();
    let up = pack(&mirrored.iter().collect::<Vec<_>>(), gap);
    let avg: Vec<f64> = (0..=last).map(|i| (down[i] + up[last] - up[last - i]) / 2.0).collect();
    let mid = (avg[0] + avg[last]) / 2.0;
    avg.iter().map(|a| a - mid).collect()
}

struct Topic {
    lines: Vec<String>,
    depth: usize,
    parent: Option<usize>,
    children: Vec<usize>,
    /// First-level branch it belongs to (`None`: the root).
    branch: Option<usize>,
    color: String,
    /// +1 right of the root, −1 left.
    side: f64,
    w: f64,
    h: f64,
    /// Branch line's offset from the parent's, then the absolute top-left.
    rel: f64,
    x: f64,
    y: f64,
}

impl Topic {
    /// How far below its top a topic's branches meet it: a box's middle, a deeper
    /// topic's underline.
    fn anchor_dy(&self) -> f64 {
        if self.depth >= 2 { self.h } else { self.h / 2.0 }
    }

    /// Where branches toward `side` leave (`out`) or arrive: a box's side middle, a
    /// deeper topic's underline end.
    fn anchor(&self, side: f64, out: bool) -> (f64, f64) {
        (if (side > 0.0) == out { self.x + self.w } else { self.x }, self.y + self.anchor_dy())
    }
}

/// A label wider than `max` as two lines broken at the space that balances them best.
pub(crate) fn wrap(ctx: &Ctx, label: &str, size: f64, max: f64) -> Vec<String> {
    let label = label.trim();
    let words: Vec<&str> = label.split_whitespace().collect();
    if ctx.text_width(label, size) <= max || words.len() < 2 {
        return vec![label.to_string()];
    }
    let halves = |i: usize| (words[..i].join(" "), words[i..].join(" "));
    // From the end, so a tie keeps the longer line first.
    let best = (1..words.len())
        .rev()
        .min_by(|&a, &b| {
            let width = |i: usize| {
                let (l, r) = halves(i);
                ctx.text_width(&l, size).max(ctx.text_width(&r, size))
            };
            width(a).total_cmp(&width(b))
        })
        .expect("two or more words");
    let (first, second) = halves(best);
    vec![first, second]
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    let c = &ctx.theme.chart;
    let m = &c.mindmap;
    // `crate::layout` refused a payload without a root.
    let root = p.root.as_ref().expect("validated: a mindmap has a root");
    let background = p.canvas.as_ref().and_then(|c| c.background.clone()).unwrap_or_else(|| ctx.theme.canvas.background.clone());
    let custom = |n: &MindmapNode| n.color.clone().filter(|_| ctx.theme.custom_colors);
    let style = |depth: usize| match depth {
        0 => &m.root,
        1 => &m.branch,
        _ => &m.topic,
    };

    // --- Topics, parents first, with their colours and sizes ----------------------------
    let mut topics: Vec<Topic> = Vec::new();
    let mut stack = vec![(root, None::<usize>, 0usize, None::<usize>, String::new())];
    while let Some((node, parent, depth, branch, inherited)) = stack.pop() {
        let i = topics.len();
        let branch = branch.or_else(|| parent.map(|_| topics[0].children.len()));
        let color = match (custom(node), depth) {
            (Some(own), _) => own,
            (None, 0) => ctx.theme.text.primary.clone(),
            (None, 1) => c.palette[branch.expect("a first-level topic is a branch")].clone(),
            (None, _) => inherited,
        };
        let s = style(depth);
        let lines = wrap(ctx, &node.label, s.size, m.wrap_width);
        let text_w = lines.iter().map(|l| ctx.text_width(l, s.size)).fold(0.0, f64::max);
        let text_h = lines.len() as f64 * ctx.line_height(s.size);
        let h = if depth >= 2 { text_h + s.padding_y } else { text_h + 2.0 * s.padding_y };
        topics.push(Topic { lines, depth, parent, children: Vec::new(), branch, color: color.clone(), side: 1.0, w: text_w + 2.0 * s.padding_x, h, rel: 0.0, x: 0.0, y: 0.0 });
        if let Some(pi) = parent {
            topics[pi].children.push(i);
        }
        // Reversed onto the stack, so children come out (and are numbered) in order.
        let inherited = if depth == 0 { String::new() } else { color };
        for child in node.children.iter().rev() {
            stack.push((child, Some(i), depth + 1, branch, inherited.clone()));
        }
    }
    // A depth-first pop order visits a branch's whole subtree before its next sibling, so
    // the branch index assigned at depth 1 (children counted so far) is its position.
    let n = topics.len();

    // --- Sides --------------------------------------------------------------------------
    let first: Vec<usize> = topics[0].children.clone();
    let mut leaves = vec![0usize; n];
    for i in (0..n).rev() {
        leaves[i] = if topics[i].children.is_empty() { 1 } else { topics[i].children.iter().map(|&c| leaves[c]).sum() };
    }
    let right = match p.layout.unwrap_or_default() {
        MindmapLayout::Right => first.len(),
        MindmapLayout::Balanced => split(&first.iter().map(|&b| leaves[b]).collect::<Vec<_>>()),
    };
    for i in 1..n {
        let parent = topics[i].parent.expect("only the root has no parent");
        topics[i].side = if parent == 0 { if first[..right].contains(&i) { 1.0 } else { -1.0 } } else { topics[parent].side };
    }

    // --- Tidy tree: contours bottom up, offsets, then positions top down ----------------
    let mut contours: Vec<Contour> = vec![Vec::new(); n];
    for i in (0..n).rev() {
        // Contours run from the line branches meet, so a parent's branch point is
        // centred on its children's. A topic's lone child hangs from that line instead,
        // its top on it: on the line it would read as the end of its parent's label.
        let w = topics[i].w;
        let own = Span { x0: 0.0, x1: w, top: -topics[i].anchor_dy(), bottom: topics[i].h - topics[i].anchor_dy() };
        let groups: Vec<Vec<usize>> = if i == 0 { vec![first[..right].to_vec(), first[right..].to_vec()] } else { vec![topics[i].children.clone()] };
        let gap = |j: usize, k: usize| if i == 0 { m.branch_gap } else if j + k == 0 { m.sibling_gap } else { m.cousin_gap };
        let mut contour = vec![own];
        for group in groups {
            let offsets = match group[..] {
                [lone] if i != 0 => vec![topics[lone].anchor_dy()],
                _ => arrange(&group.iter().map(|&ch| &contours[ch]).collect::<Vec<_>>(), &gap),
            };
            for (&ch, off) in group.iter().zip(offsets) {
                topics[ch].rel = off;
                merge(&mut contour, &contours[ch], 1, w + m.level_gap, off);
            }
        }
        // The children's level reaches back to this topic's edge: the curves to them
        // cross that gap, and a neighbour's label must not.
        if let Some(children) = contour.get_mut(1) {
            children.x0 = w;
        }
        contours[i] = contour;
    }
    // A topic starts a level gap past its parent's outer edge (the root's from its
    // centre): `start` is that distance from the root's centre, outward.
    let mut at = vec![0.0; n];
    let mut start = vec![0.0; n];
    for i in 0..n {
        let t = &topics[i];
        at[i] = t.parent.map_or(0.0, |p| at[p] + t.rel);
        start[i] = match t.parent {
            None => 0.0,
            Some(0) => topics[0].w / 2.0 + m.level_gap,
            Some(p) => start[p] + topics[p].w + m.level_gap,
        };
        let x = match (t.depth, t.side > 0.0) {
            (0, _) => -t.w / 2.0,
            (_, true) => start[i],
            (_, false) => -start[i] - t.w,
        };
        (topics[i].x, topics[i].y) = (x, at[i] - t.anchor_dy());
    }

    // --- Items: links under the cards they join ------------------------------------------
    let mut items: Vec<Item> = Vec::new();
    let card_index = |i: usize| n - 1 + i;
    for (i, t) in topics.iter().enumerate().skip(1) {
        let parent = t.parent.expect("only the root has no parent");
        let (a, b) = (topics[parent].anchor(t.side, true), t.anchor(t.side, false));
        // A curve across the gap whose slope at its middle is a cubic S-curve's (d3's
        // link) through the same ends.
        let q = (b.0 - a.0) / 4.0;
        let points = vec![a, (a.0 + q, a.1), (b.0 - q, b.1), b];
        let width = m.stroke_widths[(t.depth - 1).min(m.stroke_widths.len() - 1)];
        let link = Link { from: card_index(parent), to: card_index(i), points, stroke: Stroke { color: t.color.clone(), width, dash: None } };
        items.push(Item { role: Role::Mark, series: t.branch, name: None, datum: Some(topics.len() + i), shape: Shape::Link(link) });
    }
    for (i, t) in topics.iter().enumerate() {
        let s = style(t.depth);
        let (fill, underline, ink) = match t.depth {
            0 => (Some(t.color.clone()), None, ctx.ink_on(&t.color).to_string()),
            1 => (Some(tint(&t.color, &background, m.tint)), None, ctx.theme.text.primary.clone()),
            d => {
                let width = m.stroke_widths[(d - 1).min(m.stroke_widths.len() - 1)];
                (None, Some(Stroke { color: t.color.clone(), width, dash: None }), ctx.theme.text.primary.clone())
            }
        };
        let (x, anchor) = match (t.depth, t.side > 0.0) {
            (0 | 1, _) => (t.x + t.w / 2.0, Anchor::Middle),
            (_, true) => (t.x + s.padding_x, Anchor::Start),
            (_, false) => (t.x + t.w - s.padding_x, Anchor::End),
        };
        let top = if t.depth >= 2 { t.y } else { t.y + s.padding_y };
        let lh = ctx.line_height(s.size);
        let lines = t
            .lines
            .iter()
            .enumerate()
            .filter_map(|(k, l)| match ctx.text(x, top + k as f64 * lh, l, anchor, Baseline::Hanging, s.size, s.bold, &ink) {
                Shape::Text(text) => Some(text),
                _ => None,
            })
            .collect();
        let radius = s.radius.min(t.h / 2.0);
        let card = Card { x: t.x, y: t.y, w: t.w, h: t.h, fill, radius, underline, lines };
        items.push(Item { role: Role::Mark, series: t.branch, name: None, datum: Some(i), shape: Shape::Card(card) });
    }

    let header = Header { title: p.title.as_deref(), description: p.description.as_deref(), legend: Vec::new() };
    let canvas = p.canvas.as_ref();
    assemble(ctx, items, &header, canvas.and_then(|c| c.margin), canvas.and_then(|c| c.background.as_deref()), Vec::new())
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

    fn links(s: &Scene) -> Vec<Link> {
        s.items
            .iter()
            .filter_map(|item| match &item.shape {
                Shape::Link(l) => Some(l.clone()),
                _ => None,
            })
            .collect()
    }

    fn card(s: &Scene, i: usize) -> Card {
        let Shape::Card(c) = &s.items[i].shape else { panic!("item {i} is not a card") };
        c.clone()
    }

    /// A map with uneven branches, a long label, and a deep chain.
    const MAP: &str = "diagram_type: mindmap
title: Launch plan
root:
  label: Launch plan
  children:
    - {label: Marketing, children: [Blog post, Launch video, {label: Press kit, children: [Logos, Screenshots, Founder quotes]}]}
    - {label: Engineering, children: [Load test, Runbooks, {label: On-call rota for the first two weeks after launch, children: [Primary, Secondary]}]}
    - {label: Support, children: [Help centre articles, Macros]}
    - {label: Sales, children: [{label: Pricing page, children: [Annual plan, {label: Enterprise, children: [Quotes, Procurement]}]}]}
    - Legal
";

    #[test]
    fn no_two_topics_overlap() {
        for layout in ["balanced", "right"] {
            let s = scene(&format!("{MAP}layout: {layout}\n"));
            let cards = cards(&s);
            assert_eq!(cards.len(), 24);
            for (a, (_, p)) in cards.iter().enumerate() {
                for (_, q) in &cards[a + 1..] {
                    let apart = p.x + p.w <= q.x || q.x + q.w <= p.x || p.y + p.h <= q.y || q.y + q.h <= p.y;
                    assert!(apart, "{layout}: {:?} overlaps {:?}", p.lines[0].text, q.lines[0].text);
                }
            }
        }
    }

    #[test]
    fn a_child_sits_on_its_parents_side() {
        let s = scene(MAP);
        let root = card(&s, cards(&s)[0].0);
        let centre = root.x + root.w / 2.0;
        let (mut left, mut right) = (0, 0);
        for l in links(&s) {
            let (p, c) = (card(&s, l.from), card(&s, l.to));
            let outward = if c.x > centre { 1.0 } else { -1.0 };
            if l.from == cards(&s)[0].0 {
                if outward > 0.0 { right += 1 } else { left += 1 }
            } else {
                assert_eq!(p.x > centre, c.x > centre, "a child stays on its parent's side");
            }
            // Further out than its parent, and the curve runs between their facing ends.
            let (p_out, c_in) = if outward > 0.0 { (p.x + p.w, c.x) } else { (p.x, c.x + c.w) };
            assert!((c_in - p_out) * outward > 0.0);
            assert!((l.points[0].0 - p_out).abs() < 1e-9 && (l.points.last().unwrap().0 - c_in).abs() < 1e-9);
        }
        assert_eq!((right, left), (2, 3));
    }

    #[test]
    fn a_child_starts_a_level_gap_past_its_own_parent() {
        let theme = Theme::builtin("light").unwrap();
        let m = &theme.chart.mindmap;
        for layout in ["balanced", "right"] {
            let s = scene(&format!("{MAP}layout: {layout}\n"));
            let root = cards(&s)[0].0;
            for l in links(&s) {
                let (p, c) = (card(&s, l.from), card(&s, l.to));
                let right = c.x > p.x;
                let edge = match (l.from == root, right) {
                    (true, _) => p.x + p.w / 2.0 + if right { p.w / 2.0 } else { -p.w / 2.0 },
                    (false, true) => p.x + p.w,
                    (false, false) => p.x,
                };
                let gap = if right { c.x - edge } else { edge - (c.x + c.w) };
                assert!((gap - m.level_gap).abs() < 1e-6, "{layout}: {:?} starts {gap} past {:?}", c.lines[0].text, p.lines[0].text);
                // The curve leaves the parent's edge and bends at once: no straight run.
                assert_eq!(l.points.len(), 4);
            }
            // An underline is as long as its own label.
            for (_, c) in cards(&s).iter().filter(|(_, c)| c.underline.is_some()) {
                let text = c.lines.iter().map(|t| t.width).fold(0.0, f64::max);
                assert!((c.w - text - 2.0 * m.topic.padding_x).abs() < 1e-6, "{:?}", c.lines[0].text);
            }
        }
    }

    #[test]
    fn the_balanced_split_equalises_leaf_counts() {
        // Marketing 5, Engineering 4, Support 2, Sales 3, Legal 1: 9 right, 6 left.
        assert_eq!(split(&[5, 4, 2, 3, 1]), 2);
        assert_eq!(split(&[3, 1, 1, 1]), 1);
        assert_eq!(split(&[1, 2, 1]), 2, "on a tie the right half is the larger");
        assert_eq!(split(&[1, 1, 1, 1, 1, 1]), 3);
        assert_eq!(split(&[7]), 1);
        assert_eq!(split(&[9, 1]), 1, "both halves keep a branch");
    }

    #[test]
    fn colours_are_inherited_down_a_branch() {
        let s = scene(MAP);
        let theme = Theme::builtin("light").unwrap();
        for item in &s.items {
            let Some(b) = item.series else { continue };
            let want = &theme.chart.palette[b];
            match &item.shape {
                Shape::Link(l) => assert_eq!(&l.stroke.color, want),
                Shape::Card(c) => {
                    if let Some(u) = &c.underline {
                        assert_eq!(&u.color, want);
                    }
                    assert!(c.lines.iter().all(|t| t.color == theme.text.primary), "text is in the text ink");
                }
                _ => {}
            }
        }
        // A branch's own colour reaches its whole subtree.
        let s = scene("diagram_type: mindmap\nroot: {label: R, children: [{label: A, color: '#123456', children: [{label: B, children: [C]}]}]}\n");
        let colours: Vec<String> = links(&s).iter().map(|l| l.stroke.color.clone()).collect();
        assert_eq!(colours, ["#123456"; 3]);
    }

    #[test]
    fn a_parents_branch_point_is_centred_on_its_children() {
        let s = scene(MAP);
        let by_parent = links(&s).into_iter().fold(std::collections::BTreeMap::<usize, Vec<usize>>::new(), |mut m, l| {
            m.entry(l.from).or_default().push(l.to);
            m
        });
        // Where branches meet a topic: a box's middle, an underline.
        let mid = |c: &Card| if c.underline.is_some() { c.y + c.h } else { c.y + c.h / 2.0 };
        for (parent, children) in by_parent {
            let p = card(&s, parent);
            if children.len() == 1 && parent != cards(&s)[0].0 {
                continue; // a lone child hangs below its parent's line
            }
            // The root is centred on each side's children separately.
            let sides: Vec<Vec<usize>> = [true, false].iter().map(|&r| children.iter().copied().filter(|&c| (card(&s, c).x > p.x) == r).collect()).collect();
            for side in sides.iter().filter(|v| !v.is_empty()) {
                let (a, b) = (card(&s, side[0]), card(&s, *side.last().unwrap()));
                assert!((mid(&p) - (mid(&a) + mid(&b)) / 2.0).abs() < 1e-6, "{:?}", p.lines[0].text);
            }
        }
    }

    #[test]
    fn a_lone_child_hangs_from_its_parents_line_on_a_curve() {
        let theme = Theme::builtin("light").unwrap();
        let m = &theme.chart.mindmap;
        let s = scene("diagram_type: mindmap\nlayout: right\nroot: {label: Outage, children: [{label: Actions, children: [{label: Validate pool settings in CI, children: [Owner Payments team]}, Alert sooner]}]}\n");
        let lone = links(&s).into_iter().find(|l| card(&s, l.to).lines[0].text == "Owner Payments team").unwrap();
        let (p, c) = (card(&s, lone.from), card(&s, lone.to));
        let (p_line, c_line) = (p.y + p.h, c.y + c.h);
        // The parent's underline ends a stem's run before the child's starts ...
        assert!(c.x - (p.x + p.w) >= m.level_gap - 1e-9);
        // ... and the child hangs below it, its top on the parent's line, so the stem bends.
        assert!((c.y - p_line).abs() < 1e-9, "{} vs {p_line}", c.y);
        let (a, b) = (lone.points[0], *lone.points.last().unwrap());
        assert!((a.1 - p_line).abs() < 1e-9 && (b.1 - c_line).abs() < 1e-9 && b.1 - a.1 >= c.h - 1e-9, "a curve, not a straight continuation: {:?}", lone.points);
        // A box's lone child hangs from its middle the same way.
        let s = scene(MAP);
        let lone = links(&s).into_iter().find(|l| card(&s, l.to).lines[0].text == "Pricing page").unwrap();
        let (p, c) = (card(&s, lone.from), card(&s, lone.to));
        assert!((c.y - (p.y + p.h / 2.0)).abs() < 1e-9);
    }

    #[test]
    fn a_long_label_wraps_onto_two_lines() {
        let s = scene(MAP);
        let wrapped = cards(&s).into_iter().find(|(_, c)| c.lines.len() == 2).expect("one label wraps").1;
        assert_eq!(format!("{} {}", wrapped.lines[0].text, wrapped.lines[1].text), "On-call rota for the first two weeks after launch");
        // Broken at the space that balances the two lines.
        let (a, b) = (wrapped.lines[0].width, wrapped.lines[1].width);
        assert!((a - b).abs() <= 6.0 * 7.2, "{a} vs {b}");
        assert!(wrapped.lines.iter().all(|t| t.top() + t.height <= wrapped.y + wrapped.h + 1e-9), "text stays above its underline");
    }

    #[test]
    fn validation_names_the_field() {
        let theme = Theme::builtin("light").unwrap();
        let nine: Vec<String> = (0..9).map(|i| format!("b{i}")).collect();
        let p = ChartPayload::from_yaml(&format!("diagram_type: mindmap\nroot: {{label: R, children: {nine:?}}}\n")).unwrap();
        let e = crate::validate(&p, &theme);
        assert_eq!(e[0].path, "root.children");
        assert!(e[0].error && e[0].message.contains("8 colours"));
        let p = ChartPayload::from_yaml("diagram_type: mindmap\nroot: {label: R, children: [{label: ' ', color: blue}, {label: a, children: [{label: b, children: [{label: c, children: [{label: d, children: [e]}]}]}]}]}\n").unwrap();
        let e: Vec<(bool, String)> = crate::validate(&p, &theme).into_iter().map(|i| (i.error, i.path)).collect();
        assert_eq!(
            e,
            [
                (true, "root.children[0].label".to_string()),
                (true, "root.children[0].color".to_string()),
                (false, "root.children[1].children[0].children[0].children[0].children[0]".to_string())
            ]
        );
        let p = ChartPayload::from_yaml("diagram_type: mindmap\ncategories: [a]\n").unwrap();
        let e: Vec<String> = crate::validate(&p, &theme).into_iter().map(|i| i.path).collect();
        assert_eq!(e, ["categories", "root"]);
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: mindmap\nroot: {label: R, chldren: [a]}\n").unwrap_err());
        assert!(e.contains("children"), "{e}");
    }
}
