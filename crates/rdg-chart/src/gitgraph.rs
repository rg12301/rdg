//! Git graphs: commits in order along a time axis, one lane per branch.
//!
//! Every entry of `commits` takes its own step along the time axis (left to right, or
//! top to bottom with `orientation: vertical`). A branch's commits are dots on its lane,
//! joined by a line in its palette colour; main is lane 0 and slot 0, later branches
//! take lanes and slots in the order they start. A branch-off leaves its parent across
//! the lanes and turns along the new lane; a merge runs along its branch's lane and turns
//! across into the merge commit, a ring; both corners are rounded and drawn in the colour
//! of the branch that moves. Connectors that would share a run stand side by side.
//! A lane is taken again once its branch has merged and done nothing since. Each commit's label (its branch's name at the branch's first commit,
//! tag pills, a muted id, the message) stands beside its dot: across, above it like a
//! flag from the dot, the pills over the message so it takes little room along the lane,
//! each commit at the least x where no label meets another, a dot or a connector; down,
//! on one line in one column right of the lanes.

use std::cmp::Reverse;

use rdg_layout::wrap_label;
use rdg_render_core::theme::ChartGitgraph;
use rdg_schema::chart::{ChartPayload, CommitType, Orientation, Stack};
use rdg_schema::closest_match;

use crate::Issue;
use crate::chrome::{Ctx, Header, assemble};
use crate::mindmap::tint;
use crate::scatter::{Dot, dot_shape};
use crate::scene::{Anchor, Baseline, Card, Circle, Corners, Item, Line, Link, Name, Rect, Role, Scene, Shape, Stroke};

/// How a commit is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    Dot,
    /// A merge commit: a ring.
    Merge,
    Highlight,
    Reverse,
}

#[derive(Debug, Clone)]
struct Commit {
    branch: usize,
    /// The branch's previous commit (or the commit the branch starts from), then a merge's
    /// other head.
    parents: Vec<usize>,
    mark: Mark,
    message: Option<String>,
    id: Option<String>,
    tags: Vec<String>,
    /// A cherry-pick's source commit.
    picked: Option<usize>,
}

#[derive(Debug, Default)]
struct History {
    /// Branch names in the order they start.
    branches: Vec<String>,
    commits: Vec<Commit>,
}

/// True when `target` is `from` or one of its ancestors.
fn reaches(commits: &[Commit], from: usize, target: usize) -> bool {
    let mut seen = vec![false; commits.len()];
    let mut stack = vec![from];
    while let Some(c) = stack.pop() {
        if c == target {
            return true;
        }
        if !std::mem::replace(&mut seen[c], true) {
            stack.extend(&commits[c].parents);
        }
    }
    false
}

impl History {
    fn find(&self, name: &str) -> Option<usize> {
        self.branches.iter().position(|b| b == name)
    }

    /// "`name` names no branch yet", with the closest branch as a hint.
    fn unknown(&self, path: String, field: &str, name: &str) -> Issue {
        let hint = closest_match(name, self.branches.iter().map(String::as_str)).map_or_else(|| "a branch exists once a commit names it in `branch`".to_string(), |b| format!("did you mean `{b}`?"));
        Issue { error: true, path: format!("{path}.{field}"), message: format!("`{name}` names no branch yet"), hint: Some(hint) }
    }

    /// The history `p.commits` writes, and every problem with it. An entry with an error
    /// is left out, so what is read stays a valid history.
    fn read(p: &ChartPayload, palette: usize) -> (History, Vec<Issue>) {
        let mut h = History::default();
        let mut issues = Vec::new();
        if p.commits.is_empty() {
            issues.push(Issue::error("commits", "a git graph needs `commits`: each a commit on a `branch`, or a `merge` of one branch `into` another"));
        }
        let mut heads: Vec<usize> = Vec::new();
        let mut current: Option<usize> = None;
        let mut ids: Vec<(String, usize)> = Vec::new();
        for (i, c) in p.commits.iter().enumerate() {
            let path = format!("commits[{i}]");
            let field = |f: &str| format!("{path}.{f}");
            let n = h.commits.len();
            let alone = |what: &str, fields: &[(&str, bool)], issues: &mut Vec<Issue>| {
                let stray: Vec<Issue> = fields.iter().filter(|f| f.1).map(|(f, _)| Issue::error(&field(f), &format!("`{f}` does not go with `{what}`"))).collect();
                let ok = stray.is_empty();
                issues.extend(stray);
                ok
            };
            let mark = match c.kind {
                CommitType::Normal => Mark::Dot,
                CommitType::Highlight => Mark::Highlight,
                CommitType::Reverse => Mark::Reverse,
            };
            let commit = if let Some(src) = &c.merge {
                if !alone("merge", &[("branch", c.branch.is_some()), ("from", c.from.is_some()), ("cherry_pick", c.cherry_pick.is_some())], &mut issues) {
                    continue;
                }
                let Some(into) = c.into.as_deref().map(|b| h.find(b).ok_or(b)).or_else(|| current.map(Ok)) else {
                    issues.push(Issue::error(&field("merge"), "the first entry cannot be a merge: no branch exists yet"));
                    continue;
                };
                let into = match into {
                    Ok(b) => b,
                    Err(name) => {
                        issues.push(h.unknown(path, "into", name));
                        continue;
                    }
                };
                let Some(from) = h.find(src) else {
                    issues.push(h.unknown(path, "merge", src));
                    continue;
                };
                if from == into {
                    issues.push(Issue { error: true, path: field("merge"), message: format!("`{src}` is merged into itself"), hint: Some("name the other branch in `into` (default: the branch of the entry before)".into()) });
                    continue;
                }
                if reaches(&h.commits, heads[into], heads[from]) {
                    let target = &h.branches[into];
                    issues.push(Issue::error(&field("merge"), &format!("nothing to merge: every commit of `{src}` is already in `{target}`")));
                    continue;
                }
                Commit { branch: into, parents: vec![heads[into], heads[from]], mark: Mark::Merge, message: None, id: None, tags: Vec::new(), picked: None }
            } else if let Some(pick) = &c.cherry_pick {
                if !alone("cherry_pick", &[("from", c.from.is_some()), ("into", c.into.is_some())], &mut issues) {
                    continue;
                }
                let Some(&(_, source)) = ids.iter().find(|(id, _)| id == pick) else {
                    let hint = closest_match(pick, ids.iter().map(|(id, _)| id.as_str())).map_or_else(|| "give the commit to copy an `id`".to_string(), |id| format!("did you mean `{id}`?"));
                    issues.push(Issue { error: true, path: field("cherry_pick"), message: format!("no commit before this one has the id `{pick}`"), hint: Some(hint) });
                    continue;
                };
                // With no branch named, the current one (some commit, the source, exists).
                let target = match c.branch.as_deref().map(|b| h.find(b).ok_or(b)).or_else(|| current.map(Ok)).unwrap_or(Ok(h.commits[source].branch)) {
                    Ok(b) => b,
                    Err(name) => {
                        issues.push(h.unknown(path, "branch", name));
                        continue;
                    }
                };
                if reaches(&h.commits, heads[target], source) {
                    issues.push(Issue::error(&field("cherry_pick"), &format!("`{pick}` is already on `{}`", h.branches[target])));
                    continue;
                }
                let message = c.message.clone().or_else(|| h.commits[source].message.clone());
                Commit { branch: target, parents: vec![heads[target]], mark, message, id: None, tags: Vec::new(), picked: Some(source) }
            } else {
                if !alone("a commit", &[("into", c.into.is_some())], &mut issues) {
                    continue;
                }
                let name = c.branch.clone().or_else(|| current.map(|b| h.branches[b].clone())).unwrap_or_else(|| "main".into());
                if name.trim().is_empty() {
                    issues.push(Issue::error(&field("branch"), "a branch needs a name"));
                    continue;
                }
                match h.find(&name) {
                    Some(b) => {
                        if c.from.is_some() {
                            issues.push(Issue::error(&field("from"), &format!("`from` starts a branch, but `{name}` has started already")));
                            continue;
                        }
                        Commit { branch: b, parents: vec![heads[b]], mark, message: None, id: None, tags: Vec::new(), picked: None }
                    }
                    None => {
                        let base = match c.from.as_deref().map(|f| h.find(f).ok_or(f)) {
                            Some(Ok(b)) => Some(b),
                            Some(Err(f)) => {
                                issues.push(Issue { hint: Some("start that branch with a commit of its own first".into()), ..h.unknown(path, "from", f) });
                                continue;
                            }
                            None => current,
                        };
                        if h.branches.len() == palette {
                            issues.push(Issue { error: true, path: field("branch"), message: format!("`{name}` is branch {}, but the theme's palette has {palette} colours", palette + 1), hint: Some("draw a shorter stretch of history, or fewer branches".into()) });
                            continue;
                        }
                        h.branches.push(name);
                        heads.push(n);
                        Commit { branch: h.branches.len() - 1, parents: base.map(|b| heads[b]).into_iter().collect(), mark, message: None, id: None, tags: Vec::new(), picked: None }
                    }
                }
            };
            let mut commit = Commit { tags: c.tags.clone(), id: c.id.clone(), ..commit };
            commit.message = c.message.clone().or(commit.message);
            if let Some(id) = &c.id {
                if let Some((_, k)) = ids.iter().find(|(x, _)| x == id) {
                    issues.push(Issue::error(&field("id"), &format!("`{id}` is already the id of commit {k}")));
                    continue;
                }
                ids.push((id.clone(), n));
            }
            heads[commit.branch] = n;
            current = Some(commit.branch);
            h.commits.push(commit);
        }
        (h, issues)
    }

    /// The lane of each branch: main on lane 0, then each branch on the first lane whose
    /// branch has merged, done nothing since, and ended before this one starts; else a
    /// new lane.
    fn lanes(&self) -> Vec<usize> {
        let n = self.branches.len();
        let (mut first, mut last, mut out) = (vec![usize::MAX; n], vec![0; n], vec![None; n]);
        for (i, c) in self.commits.iter().enumerate() {
            first[c.branch] = first[c.branch].min(i);
            last[c.branch] = i;
            if c.mark == Mark::Merge {
                out[self.commits[c.parents[1]].branch] = Some(i);
            }
        }
        let mut lane = vec![0; n];
        // The branch on each lane so far.
        let mut held: Vec<usize> = Vec::new();
        for b in 0..n {
            // Its line starts at the commit it branches from.
            let from = self.commits[first[b]].parents.first().copied().unwrap_or(first[b]);
            lane[b] = match held.iter().position(|&o| out[o].is_some_and(|m| m > last[o] && m < from)) {
                Some(l) => {
                    held[l] = b;
                    l
                }
                None => {
                    held.push(b);
                    held.len() - 1
                }
            };
        }
        lane
    }
}

/// Every problem with a git graph payload; `palette` is the theme's branch limit.
pub(crate) fn issues(p: &ChartPayload, palette: usize) -> Vec<Issue> {
    let (_, mut issues) = History::read(p, palette);
    let set = [
        ("categories", !p.categories.is_empty()),
        ("series", !p.series.is_empty()),
        ("data", p.data.is_some()),
        ("stack", p.stack != Stack::None),
        ("sort", p.sort.is_some()),
        ("x", p.x.is_some()),
        ("y", p.y.is_some()),
        ("today", p.today.is_some()),
        ("weekends", p.weekends),
        ("nodes", !p.nodes.is_empty()),
        ("rows", !p.rows.is_empty()),
        ("columns", !p.columns.is_empty()),
    ];
    issues.extend(set.into_iter().filter(|s| s.1).map(|(f, _)| Issue::error(f, &format!("a git graph has no `{f}`: it reads `commits` and `orientation`"))));
    if p.legend == Some(true) {
        issues.push(Issue::warning("legend", "a git graph names each branch at its first commit; `legend` is ignored"));
    }
    issues
}

/// One piece of a label's first row: a pill (branch name, tag) or a run of text.
struct Piece {
    text: String,
    size: f64,
    bold: bool,
    color: String,
    /// A pill's fill.
    pill: Option<String>,
    w: f64,
    h: f64,
}

/// A commit's label: one row of pieces, then lines of the message. Across, the row holds
/// the pills (none: no row) and the lines the whole message.
struct Label {
    row: Vec<Piece>,
    /// The commit is its branch's first, so the row starts with the branch's name.
    first: bool,
    rest: Vec<String>,
    row_h: f64,
    w: f64,
    h: f64,
}

impl Label {
    /// The label of commit `i`. Across, the message wraps under the pills and the id shows only when
    /// there is no message (an id per commit would spread the commits far apart); down,
    /// both show on one line. `None` when there is nothing to say.
    fn new(ctx: &Ctx, h: &History, i: usize, colors: &[String], background: &str, across: bool) -> Option<Label> {
        let g = &ctx.theme.chart.gitgraph;
        let c = &h.commits[i];
        let pill = |text: &str, fill: String, bold: bool, color: &str| {
            let w = ctx.tokens.text_width(text, g.pill_size, bold) + 2.0 * g.pill_pad_x;
            Piece { text: text.into(), size: g.pill_size, bold, color: color.into(), pill: Some(fill), w, h: ctx.line_height(g.pill_size) + 2.0 * g.pill_pad_y }
        };
        let words = |text: &str, color: &str| Piece { text: text.into(), size: g.label_size, bold: false, color: color.into(), pill: None, w: ctx.text_width(text, g.label_size), h: ctx.line_height(g.label_size) };
        let mut row = Vec::new();
        let first = c.parents.first().is_none_or(|&p| h.commits[p].branch != c.branch);
        if first {
            row.push(pill(&h.branches[c.branch], tint(&colors[c.branch], background, g.branch_tint), true, &g.label_color));
        }
        row.extend(c.tags.iter().map(|t| pill(t, g.tag_fill.clone(), false, &g.tag_color)));
        if !across || c.message.is_none() {
            row.extend(c.id.iter().map(|id| words(id, &g.id_color)));
        }
        let mut lines = c.message.as_deref().map(|m| if across { wrap_label(m, g.wrap) } else { vec![m.to_string()] }).unwrap_or_default().into_iter();
        if !across {
            row.extend(lines.next().map(|l| words(&l, &g.label_color)));
        }
        let rest: Vec<String> = lines.collect();
        if row.is_empty() && rest.is_empty() {
            return None;
        }
        // As tall as a pill whatever the row holds, so the rows of one band line up.
        let row_h = if row.is_empty() { 0.0 } else { (ctx.line_height(g.pill_size) + 2.0 * g.pill_pad_y).max(ctx.line_height(g.label_size)) };
        let row_w = row.iter().map(|p| p.w).sum::<f64>() + g.pill_gap * row.len().saturating_sub(1) as f64;
        let w = rest.iter().map(|l| ctx.text_width(l, g.label_size)).fold(row_w, f64::max);
        let h = row_h + rest.len() as f64 * ctx.line_height(g.label_size);
        Some(Label { row, first, rest, row_h, w, h })
    }

    /// The label's items with its first row's middle at `(x, mid)`, left-aligned. The branch's
    /// name is the branch's, not the commit's, so it has a series and no datum.
    fn items(&self, ctx: &Ctx, x: f64, mid: f64, series: usize, datum: usize) -> Vec<Item> {
        let g = &ctx.theme.chart.gitgraph;
        let mut items = Vec::new();
        let mut push = |shape, datum| items.push(Item { role: Role::Label, series: Some(series), name: None, datum, shape });
        let mut left = x;
        for (k, p) in self.row.iter().enumerate() {
            let shape = match &p.pill {
                Some(fill) => {
                    let lines = match ctx.text(left + p.w / 2.0, mid - p.h / 2.0 + g.pill_pad_y, &p.text, Anchor::Middle, Baseline::Hanging, p.size, p.bold, &p.color) {
                        Shape::Text(t) => vec![t],
                        _ => Vec::new(),
                    };
                    Shape::Card(Card { x: left, y: mid - p.h / 2.0, w: p.w, h: p.h, fill: Some(fill.clone()), radius: p.h / 2.0, underline: None, lines })
                }
                None => ctx.text(left, mid, &p.text, Anchor::Start, Baseline::Middle, p.size, p.bold, &p.color),
            };
            push(shape, (k > 0 || !self.first).then_some(datum));
            left += p.w + g.pill_gap;
        }
        let lh = ctx.line_height(g.label_size);
        for (k, line) in self.rest.iter().enumerate() {
            push(ctx.text(x, mid + self.row_h / 2.0 + k as f64 * lh, line, Anchor::Start, Baseline::Hanging, g.label_size, false, &g.label_color), Some(datum));
        }
        items
    }
}

/// A connector from `a` to `b` in (time, lane) coordinates, turning once with a rounded
/// corner: across the lanes at `a`'s time then along `b`'s lane (`turn_first`), or
/// along `a`'s lane then across at `b`'s time. As [`Link`] points.
fn elbow(a: (f64, f64), b: (f64, f64), turn_first: bool, corner: f64) -> Vec<(f64, f64)> {
    let r = corner.min((b.0 - a.0).abs() / 2.0).min((b.1 - a.1).abs() / 2.0);
    let (st, sl) = ((b.0 - a.0).signum(), (b.1 - a.1).signum());
    // Link turns through its inner points' midpoints, so a corner of radius r needs its
    // neighbours 2r from it.
    if turn_first {
        vec![a, (a.0, b.1 - sl * 2.0 * r), (a.0, b.1), (a.0 + st * 2.0 * r, b.1), b]
    } else {
        vec![a, (b.0 - st * 2.0 * r, a.1), (b.0, a.1), (b.0, a.1 + sl * 2.0 * r), b]
    }
}

/// How far each of `n` lines sharing a run stands from its middle, in order, so none
/// covers another: a line and a ring's width apart, line `keep` (`None`: their middle) in
/// place, and closer when the outermost would else leave past the dot's side.
fn side_by_side(g: &ChartGitgraph, n: usize, keep: Option<usize>) -> impl Iterator<Item = f64> {
    let middle = keep.map_or(n.saturating_sub(1) as f64 / 2.0, |k| k as f64);
    let most = middle.max(n.saturating_sub(1) as f64 - middle).max(1.0);
    let pitch = (g.line_width + g.ring).min((g.dot - g.line_width / 2.0) / most);
    (0..n).map(move |k| (k as f64 - middle) * pitch)
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    let c = &ctx.theme.chart;
    let g = &c.gitgraph;
    let (h, _) = History::read(p, c.palette.len());
    let canvas = p.canvas.as_ref();
    let background = canvas.and_then(|c| c.background.clone()).unwrap_or_else(|| ctx.theme.canvas.background.clone());
    let colors: Vec<String> = c.palette.iter().take(h.branches.len()).cloned().collect();
    let lane_of = h.lanes();
    let lane = |i: usize| lane_of[h.commits[i].branch];
    let lanes = lane_of.iter().max().map_or(0, |m| m + 1);
    let across = p.orientation != Some(Orientation::Vertical);
    let n = h.commits.len();
    let labels: Vec<Option<Label>> = (0..n).map(|i| Label::new(ctx, &h, i, &colors, &background, across)).collect();
    // A dot's reach with its ring; a label keeps `label_gap` past it.
    let knob = g.dot + g.ring;
    // Each connector's turn across the lanes, as the lanes it spans: at the parent of a
    // branch's first commit, at the commit itself for a merge.
    let mut turns: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    for (i, cm) in h.commits.iter().enumerate() {
        for (k, &q) in cm.parents.iter().enumerate() {
            if lane(q) != lane(i) {
                turns[if k == 0 { q } else { i }].push((lane(q).min(lane(i)), lane(q).max(lane(i))));
            }
        }
    }

    // Each commit's time, each lane's place across, and each label's first-row middle.
    let mut times: Vec<f64> = Vec::with_capacity(n);
    let mut at: Vec<f64> = Vec::with_capacity(lanes);
    let mut label_at: Vec<(f64, f64)> = vec![(0.0, 0.0); n];
    if across {
        // A lane's labels stand in the band above it; a band grows to its tallest label.
        let clear = knob + g.label_gap;
        let mut band = vec![0.0_f64; lanes];
        for (i, l) in labels.iter().enumerate() {
            if let Some(l) = l {
                band[lane(i)] = band[lane(i)].max(l.h);
            }
        }
        at.push(if band[0] > 0.0 { band[0] + clear } else { knob });
        for b in 1..lanes {
            at.push(at[b - 1] + g.lane_gap.max(2.0 * clear + band[b]));
        }
        // Commits go left to right, each at the least x it may take: a commit gap past the
        // last, its turn clear of every band it crosses, its label clear of what its band
        // holds. Every label is a flag from its dot; the steps make the room.
        let mut right = vec![f64::NEG_INFINITY; lanes];
        let mut last = vec![f64::NEG_INFINITY; lanes];
        let mut ends = vec![f64::NEG_INFINITY; lanes];
        for i in 0..n {
            let b = lane(i);
            let mut x = times.last().map_or(0.0, |x| x + g.commit_gap);
            for &(lo, hi) in &turns[i] {
                x = right[lo + 1..=hi].iter().fold(x, |x, r| x.max(r + g.corner + g.label_gap));
            }
            match &labels[i] {
                Some(l) => {
                    // Past the band's last label or line, and the lane's last dot (as far as
                    // from a label, so it never reads as that dot's flag).
                    x = x.max(right[b] + g.label_spacing - g.dot).max(last[b] + g.label_spacing);
                    let left = x + g.dot;
                    ends[b] = left + l.w;
                    right[b] = right[b].max(ends[b]);
                    label_at[i] = (left, at[b] - clear - l.h + l.row_h / 2.0);
                }
                // No dot under or against an earlier label of its lane.
                None => x = x.max(ends[b] + g.dot + g.label_spacing),
            }
            for &(lo, hi) in &turns[i] {
                right[lo + 1..=hi].iter_mut().for_each(|r| *r = r.max(x + g.corner));
            }
            last[b] = x;
            times.push(x);
        }
    } else {
        // One row per commit; the labels in one column right of the lanes.
        times.extend((0..n).map(|i| i as f64 * g.row_height));
        at.extend((0..lanes).map(|b| b as f64 * g.lane_width));
        let column = at.last().copied().unwrap_or(0.0) + knob + g.label_gap;
        for (i, t) in times.iter().enumerate() {
            label_at[i] = (column, *t);
        }
    }
    let point = |(t, l): (f64, f64)| if across { (t, l) } else { (l, t) };
    let place = |i: usize| (times[i], at[lane(i)]);

    // Each connector's shift off its commit's time on the run across the lanes, and off its
    // lane on the run along it; by (commit, parent).
    let mut shift = vec![[(0.0, 0.0); 2]; n];
    let ends = || h.commits.iter().enumerate().flat_map(|(i, cm)| cm.parents.iter().enumerate().map(move |(k, &q)| (i, k, q)));
    // The commit a connector runs across the lanes at, then its other end.
    let crossing = |(i, k, q): (usize, usize, usize)| if k == 0 { (q, i) } else { (i, q) };
    for c in 0..n {
        for up in [true, false] {
            // Across at `c`: the branches it starts turn on in time, the nearest lane first, so
            // the nearest stands last; its merge comes from earlier, so it stands first.
            let mut run: Vec<(usize, usize, usize)> = ends().filter(|&e| crossing(e).0 == c && lane(crossing(e).1) != lane(c) && (lane(crossing(e).1) < lane(c)) == up).collect();
            run.sort_by_key(|&(i, k, _)| (k == 0, Reverse(lane(i).abs_diff(lane(c)))));
            // The commit's own label starts at the right of a line going up, so none goes there.
            let keep = (across && up).then(|| run.len().saturating_sub(1));
            for (&(i, k, _), s) in run.iter().zip(side_by_side(g, run.len(), keep)) {
                shift[i][k].0 = s;
            }
        }
        // Along `c`'s lane: its merges, the first to turn outermost on the side it turns to,
        // about the lane's own line.
        let (mut run, mut below): (Vec<_>, Vec<_>) = ends().filter(|&(i, k, q)| q == c && k == 1 && lane(i) != lane(c)).partition(|&(i, ..)| lane(i) < lane(c));
        below.reverse();
        let own = ends().any(|(i, _, q)| q == c && lane(i) == lane(c)).then_some(run.len());
        run.extend(own.map(|_| (c, 0, c)));
        run.extend(below);
        for (&(i, k, _), s) in run.iter().zip(side_by_side(g, run.len(), own)) {
            if i != c {
                shift[i][k].1 = s;
            }
        }
    }

    // Connectors under the dots they join (dot `i` is item `links + i`).
    let mut links: Vec<Item> = Vec::new();
    // A hatching theme repeats its greys past slot 4; those branches' lines are dashed.
    let line = |branch: usize| Stroke { color: colors[branch].clone(), width: g.line_width, dash: (c.hatch && branch >= 4).then(|| g.hatch_dash.clone()) };
    for (i, cm) in h.commits.iter().enumerate() {
        for (k, &q) in cm.parents.iter().enumerate() {
            let ((mut a, mut b), (time, off)) = ((place(q), place(i)), shift[i][k]);
            if k == 0 {
                a.0 += time;
            } else {
                (a.1, b.0) = (a.1 + off, b.0 + time);
            }
            // The branch that moves: the new branch at a branch-off, the merged one at a merge.
            let (points, branch) = match (lane(q) == lane(i), k) {
                (true, _) => (vec![a, b], cm.branch),
                (false, 0) => (elbow(a, b, true, g.corner), cm.branch),
                (false, _) => (elbow(a, b, false, g.corner), h.commits[q].branch),
            };
            let points = points.into_iter().map(point).collect();
            links.push(Item { role: Role::Mark, series: Some(branch), name: None, datum: Some(h.commits.len() + links.len()), shape: Shape::Link(Link { from: q, to: i, points, stroke: line(branch) }) });
        }
        if let Some(s) = cm.picked {
            let points = vec![point(place(s)), point(place(i))];
            let stroke = Stroke { color: g.pick_color.clone(), width: g.pick_width, dash: Some(g.pick_dash.clone()) };
            links.push(Item { role: Role::Mark, series: None, name: Some("cherry-pick".into()), datum: Some(h.commits.len() + links.len()), shape: Shape::Link(Link { from: s, to: i, points, stroke }) });
        }
    }
    // Longer connectors under shorter ones: where two cross, the shorter stays whole.
    let span = |it: &Item| match &it.shape {
        Shape::Link(l) => -(lane(l.from).abs_diff(lane(l.to)) as f64),
        _ => 0.0,
    };
    links.sort_by(|a, b| span(a).total_cmp(&span(b)));
    let base = links.len();
    let mut items = links;
    let mut marks = Vec::new();
    // The item of each commit's own mark, which its links name.
    let mut dot_item = Vec::with_capacity(n);
    let square = |x: f64, y: f64, half: f64, fill: &str, corner: f64| Shape::Rect(Rect { x: x - half, y: y - half, w: 2.0 * half, h: 2.0 * half, fill: fill.into(), corners: Corners::uniform(corner), hatch: None });
    for (i, cm) in h.commits.iter().enumerate() {
        let (x, y) = point(place(i));
        let color = &colors[cm.branch];
        let name = cm.message.clone().or_else(|| cm.id.clone()).map(Name::from);
        // A dot's outline is its surface ring; a merge's is its own colour and a square has none,
        // so theirs lies under them and every line ends as far from every mark.
        let under = match cm.mark {
            Mark::Dot | Mark::Reverse => None,
            Mark::Merge => Some(dot_shape(Dot { cx: x, cy: y, r: g.dot }, background.clone(), g.ring, &background)),
            Mark::Highlight => Some(square(x, y, knob, &background, g.dot / 3.0 + g.ring)),
        };
        marks.extend(under.map(|shape| Item { role: Role::Mark, series: Some(cm.branch), name: None, datum: Some(i), shape }));
        dot_item.push(base + marks.len());
        let mut push = |shape| marks.push(Item { role: Role::Mark, series: Some(cm.branch), name: name.clone(), datum: Some(i), shape });
        match cm.mark {
            Mark::Dot => push(dot_shape(Dot { cx: x, cy: y, r: g.dot }, color.clone(), g.ring, &background)),
            Mark::Merge => push(Shape::Circle(Circle { cx: x, cy: y, r: g.dot - g.line_width / 2.0, fill: Some(background.clone()), stroke: Some(Stroke { dash: None, ..line(cm.branch) }) })),
            Mark::Highlight => push(square(x, y, g.dot, color, g.dot / 3.0)),
            Mark::Reverse => {
                push(dot_shape(Dot { cx: x, cy: y, r: g.dot }, color.clone(), g.ring, &background));
                let (d, stroke) = (g.dot * 0.5, Stroke { color: background.clone(), width: g.ring * 0.75, dash: None });
                for s in [-1.0, 1.0] {
                    marks.push(Item { role: Role::Mark, series: Some(cm.branch), name: None, datum: Some(i), shape: Shape::Line(Line { x1: x - d, y1: y - s * d, x2: x + d, y2: y + s * d, stroke: stroke.clone() }) });
                }
            }
        }
    }
    // Links name dots by commit so far.
    for it in &mut items {
        if let Shape::Link(l) = &mut it.shape {
            (l.from, l.to) = (dot_item[l.from], dot_item[l.to]);
        }
    }
    items.extend(marks);
    for (i, l) in labels.iter().enumerate() {
        if let Some(l) = l {
            let (x, mid) = label_at[i];
            items.extend(l.items(ctx, x, mid, h.commits[i].branch, i));
        }
    }
    let header = Header { title: p.title.as_deref(), description: p.description.as_deref(), legend: Vec::new() };
    assemble(ctx, items, &header, canvas.and_then(|c| c.margin), canvas.and_then(|c| c.background.as_deref()), Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdg_render_core::theme::Theme;

    fn payload(yaml: &str) -> ChartPayload {
        ChartPayload::from_yaml(&format!("diagram_type: gitgraph\n{yaml}")).unwrap()
    }

    fn scene(yaml: &str) -> Scene {
        crate::layout(&payload(yaml), &Theme::builtin("light").unwrap()).unwrap()
    }

    fn errors(yaml: &str) -> Vec<(String, String)> {
        crate::validate(&payload(yaml), &Theme::builtin("light").unwrap()).into_iter().filter(|i| i.error).map(|i| (i.path, i.message)).collect()
    }

    const RELEASE: &str = include_str!("../../../examples/gitgraph_release_flow/gitgraph_release_flow.yaml");

    #[test]
    fn errors_name_the_entry() {
        let e = errors("commits: [{branch: main}, {merge: feture, into: main}]");
        assert_eq!(e[0].0, "commits[1].merge", "{e:?}");
        let e = errors("commits: [{branch: main}, {branch: dev, from: release}]");
        assert_eq!(e[0].0, "commits[1].from", "{e:?}");
        let e = errors("commits: [{branch: main}, {branch: dev}, {merge: dev, into: dev}]");
        assert!(e[0].0 == "commits[2].merge" && e[0].1.contains("into itself"), "{e:?}");
        let e = errors("commits: [{branch: main}, {branch: dev}, {branch: main}, {merge: main, into: dev}, {merge: main, into: dev}]");
        assert!(e.len() == 1 && e[0].0 == "commits[4].merge" && e[0].1.contains("nothing to merge"), "{e:?}");
        let e = errors("commits: [{branch: main, id: a}, {branch: dev, id: a}, {cherry_pick: b}]");
        assert_eq!(e.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["commits[1].id", "commits[2].cherry_pick"]);
        assert_eq!(errors("commits: [{branch: main}, {merge: main, into: dev}]")[0].0, "commits[1].into");
        assert!(errors(RELEASE.trim_start_matches("diagram_type: gitgraph\n")).is_empty());
    }

    fn lanes(yaml: &str) -> Vec<usize> {
        History::read(&payload(yaml), 8).0.lanes()
    }

    #[test]
    fn lanes_go_main_first_then_by_start_and_free_once_merged() {
        // b starts before a (a's first commit comes later), so b takes lane 1.
        assert_eq!(lanes("commits: [m, {branch: b}, {branch: a, from: main}]"), [0, 1, 2]);
        // a merged and did nothing since: c, starting after the merge, takes its lane.
        assert_eq!(lanes("commits: [m, {branch: a}, {merge: a, into: main}, m2, {branch: c}]"), [0, 1, 1]);
        // c starts at the merge itself: its branch-off would run down a's merge line.
        assert_eq!(lanes("commits: [m, {branch: a}, {merge: a, into: main}, {branch: c}]"), [0, 1, 2]);
        // a went on after its merge: its lane stays its own.
        assert_eq!(lanes("commits: [m, {branch: a}, {merge: a, into: main}, {branch: a}, {branch: c, from: main}]"), [0, 1, 2]);
        // c starts before a's merge, so a's line still runs there.
        assert_eq!(lanes("commits: [m, {branch: a}, {branch: main}, {branch: c}, {merge: a, into: main}]"), [0, 1, 2]);
    }

    fn links(s: &Scene) -> Vec<&Link> {
        s.items.iter().filter_map(|i| match &i.shape {
            Shape::Link(l) => Some(l),
            _ => None,
        }).collect()
    }

    #[test]
    fn connectors_join_dots_in_the_colour_of_the_branch_that_moves() {
        let theme = Theme::builtin("light").unwrap();
        let palette = &theme.chart.palette;
        let s = scene("commits: [m1, {branch: feat}, {branch: main}, {merge: feat}]");
        let l = links(&s);
        assert_eq!(l.len(), 4);
        for k in &l {
            assert!(matches!(s.items[k.from].shape, Shape::Circle(_)) && matches!(s.items[k.to].shape, Shape::Circle(_)), "attached to dots");
        }
        // main to main, main to feat (feat moves), feat into main (feat moves), main to main.
        let by_ends = |from: f64, to: f64| l.iter().filter(|k| k.points[0].0 == from && k.points.last().unwrap().0 == to).map(|k| k.stroke.color.clone()).collect::<Vec<_>>();
        let x: Vec<f64> = l.iter().flat_map(|k| [k.points[0].0, k.points.last().unwrap().0]).collect();
        let (t0, t1) = (x.iter().copied().fold(f64::INFINITY, f64::min), x.iter().copied().fold(0.0, f64::max));
        assert!(by_ends(t0, t1).is_empty());
        let off = l.iter().filter(|k| k.points.len() == 5).map(|k| k.stroke.color.clone()).collect::<Vec<_>>();
        assert_eq!(off, [palette[1].clone(), palette[1].clone()], "branch-off and merge are rounded elbows in feat's colour");
        // The merge commit is a ring: filled with the surface, stroked in main's colour.
        let Shape::Circle(ring) = &s.items[l.iter().map(|k| k.to).max().unwrap()].shape else { panic!("the merge is a circle") };
        assert_eq!(ring.fill.as_deref(), Some(theme.canvas.background.as_str()));
        assert_eq!(ring.stroke.as_ref().map(|s| s.color.as_str()), Some(palette[0].as_str()));
    }

    /// The box each label item covers.
    fn label_boxes(s: &Scene) -> Vec<(f64, f64, f64, f64)> {
        s.items.iter().filter(|i| i.role == Role::Label && i.series.is_some()).filter_map(|i| match &i.shape {
            Shape::Card(c) => Some((c.x, c.y, c.x + c.w, c.y + c.h)),
            Shape::Text(t) => {
                let top = match t.baseline {
                    Baseline::Middle => t.y - t.height / 2.0,
                    _ => t.y,
                };
                Some((t.x, top, t.x + t.width, top + t.height))
            }
            _ => None,
        }).collect()
    }

    #[test]
    fn labels_meet_no_label_dot_or_connector() {
        for yaml in [RELEASE.to_string(), format!("{RELEASE}orientation: vertical\n")] {
            let s = crate::layout(&ChartPayload::from_yaml(&yaml).unwrap(), &Theme::builtin("light").unwrap()).unwrap();
            let boxes = label_boxes(&s);
            assert!(boxes.len() > 15, "{}", boxes.len());
            for (k, a) in boxes.iter().enumerate() {
                for b in &boxes[k + 1..] {
                    assert!(a.2 <= b.0 + 0.01 || b.2 <= a.0 + 0.01 || a.3 <= b.1 + 0.01 || b.3 <= a.1 + 0.01, "{a:?} meets {b:?}");
                }
                for i in &s.items {
                    match &i.shape {
                        Shape::Circle(c) => assert!(c.cx + c.r <= a.0 || c.cx - c.r >= a.2 || c.cy + c.r <= a.1 || c.cy - c.r >= a.3, "a dot under {a:?}"),
                        Shape::Link(l) => {
                            for w in l.points.windows(2) {
                                let ((x1, y1), (x2, y2)) = (w[0], w[1]);
                                let crosses = x1.max(x2) > a.0 && x1.min(x2) < a.2 && y1.max(y2) > a.1 && y1.min(y2) < a.3;
                                assert!(!crosses, "a connector through {a:?}: {w:?}");
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// The straight stretches of a connector: each leg up to where its corner starts.
    fn runs(l: &Link) -> Vec<((f64, f64), (f64, f64))> {
        let p = &l.points;
        let mid = |a: (f64, f64), b: (f64, f64)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        if p.len() == 5 { vec![(p[0], mid(p[1], p[2])), (mid(p[2], p[3]), p[4])] } else { vec![(p[0], p[1])] }
    }

    #[test]
    fn connectors_sharing_a_run_stand_side_by_side_and_leave_their_dot() {
        let theme = Theme::builtin("light").unwrap();
        let g = &theme.chart.gitgraph;
        // Two and three branches from one commit; one branch merged twice; a merge beside its
        // branch's own line, on either side of it; a branch starting at a merge.
        let cases = [
            RELEASE.trim_start_matches("diagram_type: gitgraph\n"),
            "commits: [m, {branch: a}, {branch: b, from: main}]\n",
            "commits: [m, {branch: a}, {branch: b, from: main}, {branch: c, from: main}]\n",
            "commits: [m, {branch: a}, {merge: a, into: main}, {branch: a}, {merge: main, into: a}, {branch: main}]\n",
            "commits: [m, {branch: a}, {merge: a, into: main}, {branch: c}]\n",
            "commits: [m, {branch: a}, {branch: b, from: main}, {merge: a, into: main}, {merge: a, into: b}, {branch: a}]\n",
        ];
        for yaml in cases {
            for way in ["", "orientation: vertical\n"] {
                let s = scene(&format!("{yaml}{way}"));
                let l = links(&s);
                for (k, a) in l.iter().enumerate() {
                    for (end, dot) in [(a.points[0], a.from), (*a.points.last().unwrap(), a.to)] {
                        let (x0, y0, x1, y1) = s.items[dot].shape.bounds();
                        let off = (end.0 - (x0 + x1) / 2.0).hypot(end.1 - (y0 + y1) / 2.0);
                        assert!(off + g.line_width / 2.0 <= g.dot + 0.01, "{way}{yaml}: a line {off} px off its dot's centre leaves beside it");
                    }
                    for b in &l[k + 1..] {
                        for (p, q) in runs(a) {
                            for (u, v) in runs(b) {
                                let near = |a: f64, b: f64| (a - b).abs() < g.line_width + 1.0;
                                let shared = |a: f64, b: f64, c: f64, d: f64| a.max(b).min(c.max(d)) - a.min(b).max(c.min(d));
                                let over = match (p.0 == q.0 && u.0 == v.0 && near(p.0, u.0), p.1 == q.1 && u.1 == v.1 && near(p.1, u.1)) {
                                    (true, _) => shared(p.1, q.1, u.1, v.1),
                                    (_, true) => shared(p.0, q.0, u.0, v.0),
                                    _ => 0.0,
                                };
                                assert!(over <= g.corner, "{way}{yaml}: {:?} and {:?} run together for {over} px", a.points, b.points);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_commit_label_starts_at_one_offset_from_its_dot() {
        // Each label's first piece against its own dot: across along x; down, one column.
        for (yaml, across) in [(RELEASE.to_string(), true), (format!("{RELEASE}orientation: vertical\n"), false)] {
            let s = crate::layout(&ChartPayload::from_yaml(&yaml).unwrap(), &Theme::builtin("light").unwrap()).unwrap();
            // A merge's surface ring is a circle of one colour under it.
            let dots = s.items.iter().filter_map(|i| match &i.shape {
                Shape::Circle(c) if c.fill.as_ref() != c.stroke.as_ref().map(|k| &k.color) => Some((c.cx, c.cy)),
                _ => None,
            });
            // Dots and labels are both drawn in commit order; the three merges into develop have no label.
            let starts = |texts: &[&str]| s.items.iter().filter_map(|i| match &i.shape {
                Shape::Card(c) => Some((c.x, c.lines[0].text.clone())),
                Shape::Text(t) => Some((t.x, t.text.clone())),
                _ => None,
            }).filter(|(_, t)| texts.contains(&t.as_str())).map(|(x, _)| x).collect::<Vec<_>>();
            let firsts = ["main", "develop", "feature/sso", "Map IdP groups to roles", "Upgrade Postgres driver", "feature/billing", "hotfix/2.3.1", "v2.3.1", "SSO settings page", "Invoice PDF export", "Update changelog", "v2.4.0"];
            let labelled: Vec<f64> = dots.enumerate().filter(|(i, _)| ![8, 10, 12].contains(i)).map(|(_, d)| d.0).collect();
            if across {
                let x = starts(&firsts);
                assert_eq!(x.len(), labelled.len());
                for ((x, dot), text) in x.iter().zip(&labelled).zip(firsts) {
                    assert!((x - dot - 6.0).abs() < 0.01, "{text} starts {} from its dot", x - dot);
                }
            } else {
                let x = starts(&["main", "develop", "feature/sso", "feature/billing", "hotfix/2.3.1"]);
                assert!(x.len() == 5 && x.iter().all(|v| *v == x[0]), "one column: {x:?}");
            }
        }
    }

    #[test]
    fn pills_stand_over_the_message_so_the_flags_stay_narrow() {
        // Section 221's width (1365 px in light) held without hanging a label back.
        let s = crate::layout(&ChartPayload::from_yaml(RELEASE).unwrap(), &Theme::builtin("light").unwrap()).unwrap();
        assert!(s.width <= 1365.0, "{} wide", s.width);
        let find = |text: &str| s.items.iter().find_map(|i| match &i.shape {
            Shape::Card(c) if c.lines[0].text == text => Some((c.x, c.y + c.h)),
            Shape::Text(t) if t.text == text => Some((t.x, t.y)),
            _ => None,
        }).expect("drawn");
        let (pill, message) = (find("hotfix/2.3.1"), find("Fix token refresh race"));
        assert!(pill.0 == message.0 && pill.1 <= message.1, "{pill:?} over {message:?}");
    }

    #[test]
    fn every_line_ends_as_far_from_every_mark_shape() {
        let yaml = "commits: [{branch: main}, {branch: main, type: highlight}, {branch: main, type: reverse}, {branch: b, from: main}, {branch: main}, {merge: b, into: main}, {branch: b}]";
        for name in ["light", "dark", "mono-light", "mono-dark", "classic"] {
            // The surface the chart stands on, the theme's or its own.
            for canvas in ["", "canvas: {background: '#fff7e6'}\n"] {
                let theme = Theme::builtin(name).unwrap();
                let s = crate::layout(&payload(&format!("{canvas}{yaml}")), &theme).unwrap();
                let ring = theme.chart.gitgraph.ring;
                // How far outside a mark's shape a point is; `seen`: of what is not in the surface's colour.
                let outside = |shape: &Shape, (x, y): (f64, f64), seen: bool| match shape {
                    Shape::Circle(c) => {
                        let k = c.stroke.as_ref().unwrap();
                        let ground = |color: &str| seen && color == s.background;
                        let half = if ground(&k.color) { -k.width / 2.0 } else { k.width / 2.0 };
                        if ground(&k.color) && c.fill.as_deref().is_some_and(ground) { f64::INFINITY } else { (x - c.cx).hypot(y - c.cy) - c.r - half }
                    }
                    Shape::Rect(b) if !(seen && b.fill == s.background) => {
                        let r = b.corners.max();
                        let (dx, dy) = ((x - b.x - b.w / 2.0).abs() - b.w / 2.0 + r, (y - b.y - b.h / 2.0).abs() - b.h / 2.0 + r);
                        dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r
                    }
                    _ => f64::INFINITY,
                };
                let last_link = s.items.iter().rposition(|i| matches!(i.shape, Shape::Link(_))).unwrap();
                for commit in 0..7 {
                    let mark: Vec<&Shape> = s.items[last_link + 1..].iter().filter(|i| i.role == Role::Mark && i.datum == Some(commit)).map(|i| &i.shape).collect();
                    let reach = |p: (f64, f64), seen: bool| mark.iter().map(|m| outside(m, p, seen)).fold(f64::INFINITY, f64::min);
                    let (x0, y0, x1, y1) = mark[0].bounds();
                    for turn in 0..24 {
                        let (sin, cos) = (f64::from(turn) * 15.0).to_radians().sin_cos();
                        let at = |k: i32| ((x0 + x1) / 2.0 + f64::from(k) * 0.01 * cos, (y0 + y1) / 2.0 + f64::from(k) * 0.01 * sin);
                        // Where a line under the mark comes out from it.
                        let out = (0..2000).map(at).find(|&p| reach(p, false) > 0.0).unwrap();
                        let gap = reach(out, true);
                        assert!((gap - ring).abs() < 0.02, "{name}: a line ends {gap} px from commit {commit}'s mark at {} degrees", turn * 15);
                    }
                }
            }
        }
    }

    #[test]
    fn vertical_runs_time_down_and_lanes_across() {
        let s = scene("orientation: vertical\ncommits: [m1, {branch: feat, message: f}, {branch: main, message: m2}]");
        let dots: Vec<(f64, f64)> = s.items.iter().filter_map(|i| match &i.shape {
            Shape::Circle(c) => Some((c.cx, c.cy)),
            _ => None,
        }).collect();
        assert!(dots[0].1 < dots[1].1 && dots[1].1 < dots[2].1, "time runs down: {dots:?}");
        assert!(dots[0].0 == dots[2].0 && dots[1].0 > dots[0].0, "feat's lane right of main's: {dots:?}");
    }
}
