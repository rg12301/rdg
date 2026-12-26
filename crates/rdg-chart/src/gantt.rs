//! Gantt charts: tasks as bars on a calendar, one row each, grouped in sections.
//!
//! A task starts at its `start` or else when the last of its `after` tasks ends
//! (finish to start), and ends at its `end` or after its `duration`; a milestone is a
//! diamond at its start. The time axis runs along the top, in two tiers when the span
//! crosses the coarser unit (months over weeks or days, days over hours), with hairline
//! gridlines at the lower tier's ticks. Section names stand bold in a left column with
//! their task names right-aligned against the chart, every other section on a tinted
//! band; bars take a palette slot per section. Dependencies are orthogonal elbows
//! through the empty part of a row, and `today` is a dashed line (never the clock).

use std::collections::HashMap;

use rdg_schema::chart::{ChartPayload, TaskDef};

use crate::Issue;
use crate::chrome::{Ctx, Header, assemble};
use crate::scale::Linear;
use crate::scene::{Anchor, Arrow, Baseline, Corners, Diamond, Item, Line, Name, Rect, Role, Scene, Shape, Stroke, num, with_alpha};
use crate::time::{self, DAY, HOUR, Unit, WEEK};

/// From the baseline of "Today" to the top of its line.
const TODAY_GAP: f64 = 4.0;

const DATE_HINT: &str = "write dates as YYYY-MM-DD or YYYY-MM-DDTHH:MM";

/// A task as resolved: in row order within its section.
#[derive(Debug, Clone)]
struct Task {
    label: String,
    section: Option<usize>,
    start: i64,
    end: i64,
    milestone: bool,
    /// Done share, 0 to 1.
    progress: Option<f64>,
    /// Indices of the tasks it starts after.
    after: Vec<usize>,
}

#[derive(Debug)]
struct Plan {
    sections: Vec<String>,
    /// Grouped: the tasks of no section first, then each section's in order.
    tasks: Vec<Task>,
}

/// `Write spec` → `write-spec`: what `after` may call a task with no `id`.
fn slug(label: &str) -> String {
    let mut out = String::new();
    for c in label.trim().chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// `5d`, `2w`, `1.5h` in seconds (`d` is a calendar day).
fn duration(s: &str) -> Option<i64> {
    let s = s.trim();
    let unit = match s.chars().last()? {
        'h' => HOUR,
        'd' => DAY,
        'w' => WEEK,
        _ => return None,
    };
    let n: f64 = s[..s.len() - 1].trim().parse().ok()?;
    (n.is_finite() && n >= 0.0).then(|| (n * unit as f64).round() as i64)
}

/// A span in the largest whole unit: `5d`, `2h`, `1.5h`.
fn duration_text(secs: i64) -> String {
    if secs % DAY == 0 { format!("{}d", secs / DAY) } else { format!("{}h", num(secs as f64 / HOUR as f64)) }
}

/// An instant at its own precision: `Mar 2, 2026`; `Mar 14 02:30`.
fn when(t: i64) -> String {
    let unit = if time::precision(&[t]) >= Unit::Day { Unit::Day } else { Unit::Minute };
    let (own, context) = time::label_parts(t, unit);
    time::join_label(&own, &context, unit)
}

/// The dependency walk's tables: depth first, a task's start the latest end it waits for.
struct Walk<'a> {
    after: &'a [Vec<usize>],
    own_start: &'a [Option<i64>],
    own_end: &'a [Option<i64>],
    length: &'a [Option<i64>],
    /// 0 new, 1 on the stack, 2 done.
    state: Vec<u8>,
    times: Vec<(i64, i64)>,
    stack: Vec<usize>,
    cycles: Vec<Vec<usize>>,
}

impl Walk<'_> {
    fn visit(&mut self, k: usize) {
        self.state[k] = 1;
        self.stack.push(k);
        let mut ready: Option<i64> = None;
        for &a in &self.after[k] {
            match self.state[a] {
                1 => {
                    let from = self.stack.iter().position(|&s| s == a).unwrap_or(0);
                    self.cycles.push(self.stack[from..].to_vec());
                }
                0 => self.visit(a),
                _ => {}
            }
            if self.state[a] == 2 {
                ready = Some(ready.map_or(self.times[a].1, |r| r.max(self.times[a].1)));
            }
        }
        let start = self.own_start[k].or(ready).unwrap_or(0);
        let end = self.own_end[k].or_else(|| self.length[k].map(|l| start + l)).unwrap_or(start);
        self.times[k] = (start, end);
        self.stack.pop();
        self.state[k] = 2;
    }
}

/// What a task is read from, with its YAML path and its section.
struct Source<'a> {
    def: &'a TaskDef,
    path: String,
    section: Option<usize>,
}

impl Plan {
    /// The plan and every problem with it.
    fn read(p: &ChartPayload) -> (Plan, Vec<Issue>) {
        let mut issues = Vec::new();
        let mut sections: Vec<String> = Vec::new();
        let mut sources: Vec<Source> = Vec::new();
        if !p.sections.is_empty() && !p.tasks.is_empty() {
            issues.push(Issue::error("tasks", "give either `sections` (each with its tasks) or one `tasks` list, not both"));
        }
        for (s, sec) in p.sections.iter().enumerate() {
            if sec.tasks.is_empty() {
                issues.push(Issue::warning(&format!("sections[{s}].tasks"), "a section without tasks is left out"));
            }
            sections.push(sec.name.clone());
            for (i, def) in sec.tasks.iter().enumerate() {
                let path = format!("sections[{s}].tasks[{i}]");
                if def.section.is_some() {
                    issues.push(Issue::warning(&format!("{path}.section"), "a task under `sections` belongs to that section; `section` is ignored"));
                }
                sources.push(Source { def, path, section: Some(s) });
            }
        }
        if p.sections.is_empty() {
            // The flat list, grouped by section in order of first mention, keeping the
            // author's order within each; tasks of no section come first.
            for def in &p.tasks {
                if let Some(name) = &def.section {
                    if !sections.contains(name) {
                        sections.push(name.clone());
                    }
                }
            }
            let group = |def: &TaskDef| def.section.as_ref().and_then(|n| sections.iter().position(|s| s == n));
            let mut flat: Vec<Source> = p.tasks.iter().enumerate().map(|(i, def)| Source { def, path: format!("tasks[{i}]"), section: group(def) }).collect();
            flat.sort_by_key(|s| s.section.map_or(0, |i| i + 1));
            sources = flat;
        }
        if sources.is_empty() && issues.is_empty() {
            issues.push(Issue::error("sections", "a gantt chart needs tasks: `sections` (each with `tasks`) or one `tasks` list"));
        }

        // Ids: the author's or the slugged label, each unique.
        let mut ids: HashMap<String, usize> = HashMap::new();
        for (k, src) in sources.iter().enumerate() {
            let id = src.def.id.clone().unwrap_or_else(|| slug(&src.def.label));
            if let Some(&other) = ids.get(&id) {
                let field = if src.def.id.is_some() { "id" } else { "label" };
                issues.push(Issue { error: true, path: format!("{}.{field}", src.path), message: format!("`{id}` is already the id of {}", sources[other].path), hint: Some("give one of them its own `id`".into()) });
            } else {
                ids.insert(id, k);
            }
        }

        // The fields of each task, before any dependency.
        let n = sources.len();
        let mut own_start: Vec<Option<i64>> = vec![None; n];
        let mut length: Vec<Option<i64>> = vec![None; n];
        let mut own_end: Vec<Option<i64>> = vec![None; n];
        let mut after: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut milestone = vec![false; n];
        let mut progress = vec![None; n];
        for (k, src) in sources.iter().enumerate() {
            let (d, path) = (src.def, &src.path);
            let date = |field: &str, v: &Option<String>, issues: &mut Vec<Issue>| {
                let v = v.as_deref()?;
                let t = time::parse(v);
                if t.is_none() {
                    issues.push(Issue { error: true, path: format!("{path}.{field}"), message: format!("`{v}` is not an ISO date"), hint: Some(DATE_HINT.into()) });
                }
                t
            };
            own_start[k] = date("start", &d.start, &mut issues);
            own_end[k] = date("end", &d.end, &mut issues);
            if let Some(v) = &d.duration {
                length[k] = duration(v);
                if length[k].is_none() {
                    let hint = if v.trim().ends_with('m') { "minutes are not a unit: write 0.5h" } else { "a number then h (hours), d (calendar days) or w (weeks): 5d, 2w, 1.5h" };
                    issues.push(Issue { error: true, path: format!("{path}.duration"), message: format!("`{v}` is not a duration"), hint: Some(hint.into()) });
                }
            }
            for (j, a) in d.after.iter().enumerate() {
                match ids.get(a) {
                    Some(&i) if i == k => issues.push(Issue::error(&format!("{path}.after[{j}]"), &format!("`{a}` is this task itself"))),
                    Some(&i) => after[k].push(i),
                    None => issues.push(Issue {
                        error: true,
                        path: if d.after.len() == 1 { format!("{path}.after") } else { format!("{path}.after[{j}]") },
                        message: format!("unknown task id `{a}`"),
                        hint: rdg_schema::closest_match(a, ids.keys().map(String::as_str)).map(|m| format!("did you mean `{m}`?")),
                    }),
                }
            }
            milestone[k] = d.milestone;
            if d.milestone && (d.duration.is_some() || d.end.is_some()) {
                issues.push(Issue::error(&format!("{path}.{}", if d.end.is_some() { "end" } else { "duration" }), "a milestone is a moment: drop `end` and `duration`"));
            }
            if d.end.is_some() && d.duration.is_some() {
                issues.push(Issue::error(&format!("{path}.duration"), "give `end` or `duration`, not both"));
            }
            if d.start.is_none() && d.after.is_empty() {
                issues.push(Issue { error: true, path: format!("{path}.start"), message: "a task needs a `start` date or `after` (the tasks it follows)".into(), hint: None });
            }
            if !d.milestone && d.end.is_none() && d.duration.is_none() {
                issues.push(Issue::error(&format!("{path}.duration"), "a task needs `end` or `duration` (or `milestone: true`)"));
            }
            if let Some(pc) = d.progress {
                if !(0.0..=100.0).contains(&pc) {
                    issues.push(Issue::error(&format!("{path}.progress"), &format!("{pc} is not a percent from 0 to 100")));
                } else if d.milestone {
                    issues.push(Issue::warning(&format!("{path}.progress"), "a milestone has no progress; ignored"));
                } else {
                    progress[k] = Some(pc / 100.0);
                }
            }
        }

        let mut walk = Walk { after: &after, own_start: &own_start, own_end: &own_end, length: &length, state: vec![0; n], times: vec![(0, 0); n], stack: Vec::new(), cycles: Vec::new() };
        for k in 0..n {
            if walk.state[k] == 0 {
                walk.visit(k);
            }
        }
        let Walk { times, cycles, .. } = walk;
        for cycle in &cycles {
            let id = |i: usize| sources[i].def.id.clone().unwrap_or_else(|| slug(&sources[i].def.label));
            let mut names: Vec<String> = cycle.iter().map(|&i| id(i)).collect();
            names.push(id(cycle[0]));
            issues.push(Issue { error: true, path: format!("{}.after", sources[cycle[0]].path), message: format!("a dependency cycle: {}", names.join(" → ")), hint: Some("a task cannot wait, through others, for itself".into()) });
        }

        let mut tasks = Vec::with_capacity(n);
        for (k, src) in sources.iter().enumerate() {
            let (start, mut end) = times[k];
            let mut is_milestone = milestone[k];
            if end < start {
                issues.push(Issue::error(&format!("{}.end", src.path), &format!("`{}` is before the task starts ({})", src.def.end.as_deref().unwrap_or_default(), when(start))));
                end = start;
            } else if end == start && !is_milestone && (src.def.end.is_some() || src.def.duration.is_some()) {
                issues.push(Issue::warning(&src.path, "a task of no length is drawn as a milestone"));
                is_milestone = true;
            }
            if let Some(s) = own_start[k] {
                for &a in &after[k] {
                    if s < times[a].1 && !cycles.iter().any(|c| c.contains(&k)) {
                        issues.push(Issue::warning(&format!("{}.start", src.path), &format!("starts before `{}` ends ({})", sources[a].def.label, when(times[a].1))));
                    }
                }
            }
            tasks.push(Task { label: src.def.label.clone(), section: src.section, start, end, milestone: is_milestone, progress: progress[k], after: after[k].clone() });
        }
        if let Some(t) = &p.today {
            if time::parse(t).is_none() {
                issues.push(Issue { error: true, path: "today".into(), message: format!("`{t}` is not an ISO date"), hint: Some(DATE_HINT.into()) });
            }
        }
        (Plan { sections, tasks }, issues)
    }

    /// The first and last instant of any task.
    fn span(&self) -> (i64, i64) {
        let lo = self.tasks.iter().map(|t| t.start).min().unwrap_or(0);
        let hi = self.tasks.iter().map(|t| t.end).max().unwrap_or(0);
        (lo, hi)
    }
}

/// Fields of other kinds a gantt chart does not read.
fn foreign_fields(p: &ChartPayload) -> Vec<Issue> {
    let set = [
        ("categories", !p.categories.is_empty()),
        ("series", !p.series.is_empty()),
        ("data", p.data.is_some()),
        ("slices", !p.slices.is_empty()),
        ("events", !p.events.is_empty()),
        ("stack", p.stack != rdg_schema::chart::Stack::None),
        ("orientation", p.orientation.is_some()),
        ("sort", p.sort.is_some()),
        ("x", p.x.is_some()),
        ("y", p.y.is_some()),
    ];
    set.into_iter().filter(|s| s.1).map(|(f, _)| Issue::error(f, &format!("a gantt chart has no `{f}`: it reads `sections` (or `tasks`), `today` and `weekends`"))).collect()
}

/// Every problem with a gantt payload; `palette` is the theme's section limit.
pub(crate) fn issues(p: &ChartPayload, palette: usize) -> Vec<Issue> {
    let (plan, mut issues) = Plan::read(p);
    issues.extend(foreign_fields(p));
    if plan.sections.len() > palette {
        issues.push(Issue {
            error: true,
            path: "sections".into(),
            message: format!("{} sections, but the theme's palette has {palette} colours", plan.sections.len()),
            hint: Some("merge sections, or split the plan into two charts".into()),
        });
    }
    if let (Some(t), false) = (p.today.as_deref().and_then(time::parse), issues.iter().any(|i| i.error)) {
        let (lo, hi) = plan.span();
        if t < lo || t > hi {
            issues.push(Issue::warning("today", &format!("{} is outside the plan ({} to {}); no line is drawn", when(t), when(lo), when(hi))));
        }
    }
    issues
}

/// Where a task's mark sits in the plot.
#[derive(Debug, Clone, Copy)]
struct Geo {
    x0: f64,
    x1: f64,
    mid: f64,
    /// Half the mark's height.
    half: f64,
    /// The corner radius: an arrow meets the top or bottom edge at least this far in.
    r: f64,
    milestone: bool,
}

impl Geo {
    /// Half the mark's width.
    fn half_w(&self) -> f64 {
        if self.milestone { self.half } else { (self.x1 - self.x0) / 2.0 }
    }
}

/// True when the axis-aligned segment `a`–`b` touches the box `r`.
fn hits(a: (f64, f64), b: (f64, f64), r: (f64, f64, f64, f64)) -> bool {
    a.0.min(b.0) <= r.2 && a.0.max(b.0) >= r.0 && a.1.min(b.1) <= r.3 && a.1.max(b.1) >= r.1
}

/// The part of the axis-aligned segment `a`–`b` inside the box `r` (when it `hits`).
fn clip(a: (f64, f64), b: (f64, f64), r: (f64, f64, f64, f64)) -> ((f64, f64), (f64, f64)) {
    let (x0, x1) = (a.0.min(b.0).max(r.0), a.0.max(b.0).min(r.2));
    let (y0, y1) = (a.1.min(b.1).max(r.1), a.1.max(b.1).min(r.3));
    ((x0, y0), (x1, y1))
}

/// The pieces of `pts` that cross the boxes in `avoid`.
fn crossings(pts: &[(f64, f64)], avoid: &[(f64, f64, f64, f64)]) -> Vec<((f64, f64), (f64, f64))> {
    pts.windows(2).flat_map(|w| avoid.iter().filter(|&&r| hits(w[0], w[1], r)).map(|&r| clip(w[0], w[1], r))).collect()
}

/// `pts` without repeated points or a bend that goes straight on.
fn tidy(pts: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(pts.len());
    for q in pts {
        if out.last().is_some_and(|l| (l.0 - q.0).abs() < 1e-6 && (l.1 - q.1).abs() < 1e-6) {
            continue;
        }
        if let [.., a, b] = out[..] {
            let straight = ((a.0 - b.0).abs() < 1e-6 && (b.0 - q.0).abs() < 1e-6) || ((a.1 - b.1).abs() < 1e-6 && (b.1 - q.1).abs() < 1e-6);
            if straight {
                out.pop();
            }
        }
        out.push(q);
    }
    out
}

/// What a dependency arrow is routed through.
struct Room<'a> {
    row_h: f64,
    /// The plot's width: a detour's column stays inside it.
    width: f64,
    stub: f64,
    head: f64,
    /// Other marks and milestone dates.
    avoid: &'a [(f64, f64, f64, f64)],
    /// The arrows already drawn: a route keeps two stubs from them, bar a shared trunk.
    drawn: &'a [Vec<(f64, f64)>],
}

/// An axis-aligned segment, end to end.
type Seg = ((f64, f64), (f64, f64));

fn vertical(s: Seg) -> bool {
    (s.0.0 - s.1.0).abs() < 1e-6
}

/// How far apart `a` and `b` run when they are parallel and side by side for more than
/// `run` (a shorter overlap, such as an entry stub passing, is no run), else `None`.
fn beside(a: Seg, b: Seg, run: f64) -> Option<f64> {
    let overlap = |p: f64, q: f64, r: f64, s: f64| p.min(q).max(r.min(s)) < p.max(q).min(r.max(s)) - run - 1e-6;
    match (vertical(a), vertical(b)) {
        (true, true) => overlap(a.0.1, a.1.1, b.0.1, b.1.1).then(|| (a.0.0 - b.0.0).abs()),
        (false, false) => overlap(a.0.0, a.1.0, b.0.0, b.1.0).then(|| (a.0.1 - b.0.1).abs()),
        _ => None,
    }
}

/// True when `a` and `b` cross, each strictly inside the other's run.
fn cuts(a: Seg, b: Seg) -> bool {
    let inside = |v: f64, p: f64, q: f64| v > p.min(q) + 1e-6 && v < p.max(q) - 1e-6;
    match (vertical(a), vertical(b)) {
        (true, false) => inside(a.0.0, b.0.0, b.1.0) && inside(b.0.1, a.0.1, a.1.1),
        (false, true) => cuts(b, a),
        _ => false,
    }
}

/// True when `s` runs alongside an edge of the box `r` for more than `clear`, outside
/// it and closer than `clear`: a line that reads as the box's underline or outline.
fn hugs(s: Seg, r: (f64, f64, f64, f64), clear: f64) -> bool {
    let edges = [((r.0, r.1), (r.2, r.1)), ((r.0, r.3), (r.2, r.3)), ((r.0, r.1), (r.0, r.3)), ((r.2, r.1), (r.2, r.3))];
    !hits(s.0, s.1, r) && edges.iter().any(|&e| beside(s, e, clear).is_some_and(|d| d < clear))
}

fn same(a: Option<&(f64, f64)>, b: Option<&(f64, f64)>) -> bool {
    a.zip(b).is_some_and(|(a, b)| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6)
}

/// The elbow from predecessor `p` to successor `s` (finish to start). A route is clean
/// when it crosses no bar, runs alongside no bar edge closer than a stub, and runs
/// alongside no drawn arrow closer than two stubs (arrows that leave or reach the same
/// point may share a trunk), a run being longer than a stub. The first clean plain
/// route in order wins; else the best detour through the gaps between rows, entering
/// the successor from its left end or from the gap before its row; else the least bad
/// route. Routes rank by bars crossed, then edges hugged and arrows crowded, then
/// arrows crossed, then bends, then length.
fn route(p: Geo, s: Geo, room: &Room) -> Vec<(f64, f64)> {
    let Room { row_h, width, stub, head, avoid, drawn } = *room;
    let dir = if s.mid >= p.mid { 1.0 } else { -1.0 };
    let (p_out, s_in) = (p.mid + dir * p.half, s.mid - dir * s.half);
    // The gap past the predecessor's row, and the gap before the successor's.
    let (p_gap, s_gap) = (p.mid + dir * row_h / 2.0, s.mid - dir * row_h / 2.0);
    let entry_x = if s.milestone { s.x0 - s.half } else { s.x0 };
    let exit_x = if p.milestone { p.x0 } else { p.x1 - stub.max(p.r).min(p.half_w()) };
    let flat = |x: f64| x >= p.x0 + p.r - 1e-6 && x <= p.x1 - p.r + 1e-6;
    let mut routes = Vec::new();
    // A milestone within the predecessor's span: straight down onto its top corner, where
    // that leaves the flat of the edge and is long enough to read as an arrow…
    if s.milestone && flat(s.x0) && (s_in - p_out).abs() >= head + stub {
        routes.push(vec![(s.x0, p_out), (s.x0, s_in)]);
    }
    // …else down a stub before its left corner, and right into that.
    if s.milestone && s.x0 <= p.x1 + 1e-6 && flat(entry_x - stub.max(head)) {
        let x = entry_x - stub.max(head);
        routes.push(vec![(x, p_out), (x, s.mid), (entry_x, s.mid)]);
    }
    // Starting later: right along the predecessor's row, then down onto the successor.
    if !p.milestone && s.x0 > p.x1 + 1e-6 {
        let x = if s.milestone { s.x0 } else { s.x0 + stub.max(s.r).min(s.half_w()) };
        routes.push(vec![(p.x1, p.mid), (x, p.mid), (x, s_in)]);
    }
    // Starting at its end: down, then right into the successor's start.
    if exit_x <= entry_x - head {
        routes.push(vec![(exit_x, p_out), (exit_x, s.mid), (entry_x, s.mid)]);
    }
    // Starting before the way down: down into the gap, back left, down, right in.
    let back = entry_x - stub.max(head);
    routes.push(vec![(exit_x, p_out), (exit_x, p_gap), (back, p_gap), (back, s.mid), (entry_x, s.mid)]);
    let segments = |r: &[(f64, f64)]| r.windows(2).map(|w| (w[0], w[1])).collect::<Vec<Seg>>();
    let length = |r: &[(f64, f64)]| r.windows(2).map(|w| (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs()).sum::<f64>();
    let flaws = |r: &[(f64, f64)]| {
        let mine = segments(r);
        let hugged: usize = mine.iter().map(|&a| avoid.iter().filter(|&&b| hugs(a, b, stub)).count()).sum();
        let (mut crowded, mut crossed) = (0, 0);
        for d in drawn {
            let trunk = same(d.first(), r.first()) || same(d.last(), r.last());
            for b in segments(d) {
                for &a in &mine {
                    crowded += usize::from(beside(a, b, stub).is_some_and(|gap| gap < 2.0 * stub - 1e-6 && !(trunk && gap < 1e-6)));
                    crossed += usize::from(cuts(a, b));
                }
            }
        }
        ((crossings(r, avoid).len(), hugged + crowded, crossed, r.len()), length(r))
    };
    let routes: Vec<_> = routes.into_iter().map(tidy).collect();
    if let Some(clean) = routes.iter().find(|r| matches!(flaws(r), ((0, 0, _, _), _))) {
        return clean.clone();
    }
    // Detours: along the gap past the predecessor to a column clear of a blocking
    // box's start or end, down it, and either right into the successor's start (a
    // column left of it) or along the gap before the successor's row and in.
    let columns: Vec<f64> = avoid.iter().flat_map(|r| (1..=3).flat_map(move |m| [r.0 - m as f64 * stub, r.2 + m as f64 * stub])).filter(|x| (0.0..=width).contains(x)).collect();
    let left_in = columns.iter().filter(|&&x| x <= back + 1e-6).map(|&x| vec![(exit_x, p_out), (exit_x, p_gap), (x, p_gap), (x, s.mid), (entry_x, s.mid)]);
    let gap_in = columns.iter().map(|&x| vec![(exit_x, p_out), (exit_x, p_gap), (x, p_gap), (x, s_gap), (back, s_gap), (back, s.mid), (entry_x, s.mid)]);
    let all = routes.into_iter().chain(left_in.chain(gap_in).map(tidy));
    let ranked = all.map(|r| (flaws(&r), r));
    ranked.min_by(|(a, _), (b, _)| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))).map(|(_, r)| r).unwrap_or_default()
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    // `crate::layout` refused any payload with errors.
    let (plan, _) = Plan::read(p);
    let c = &ctx.theme.chart;
    let (ax, g) = (&c.axis, &c.gantt);
    let pw = c.plot.width;
    let surface = p.canvas.as_ref().and_then(|c| c.background.as_deref()).unwrap_or(&ctx.theme.canvas.background).to_string();

    // --- Time scale -------------------------------------------------------------------
    let (lo, hi) = plan.span();
    let finest = time::precision(&plan.tasks.iter().flat_map(|t| [t.start, t.end]).collect::<Vec<_>>());
    let pad = if finest >= Unit::Day { DAY } else { HOUR };
    let (lo, hi) = if lo < hi { (lo, hi) } else { (lo - pad, hi + pad) };
    let width = |s: &str| ctx.text_width(s, ax.label_size);
    let mut count = (pw / ax.tick_spacing_x).max(2.0);
    let (d0, d1, iv, ticks, lower, upper) = loop {
        let iv = time::interval(lo, hi, count, finest);
        let (d0, d1) = time::nice(lo, hi, iv);
        let ticks = time::ticks_of(d0, d1, iv);
        let coarser = iv.unit.coarser().filter(|&u| time::boundaries(d0, d1, u).iter().any(|&b| b > d0 && b < d1));
        let lower: Vec<String> = if coarser.is_some() { ticks.iter().map(|&t| time::label_parts(t, iv.unit).0).collect() } else { time::tick_labels(&ticks, iv.unit) };
        let step = pw * (ticks.get(1).zip(ticks.first()).map_or(d1 - d0, |(b, a)| b - a) as f64) / (d1 - d0) as f64;
        let widest = lower.iter().map(|l| width(l)).fold(0.0, f64::max);
        if widest + ax.label_gap <= step || count <= 1.0 {
            break (d0, d1, iv, ticks, lower, coarser);
        }
        count = (count * 0.75).max(1.0);
    };
    let xs = Linear { domain: (d0 as f64, d1 as f64), range: (0.0, pw) };
    let x = |t: i64| xs.map(t as f64);

    // --- Rows -------------------------------------------------------------------------
    let rh = g.row_height;
    let bh = rh * g.bar;
    // (section header row, or a task) in order.
    let mut rows: Vec<Result<usize, usize>> = Vec::new();
    let mut last_section = None;
    for (k, t) in plan.tasks.iter().enumerate() {
        if t.section != last_section {
            if let Some(s) = t.section {
                rows.push(Err(s));
            }
            last_section = t.section;
        }
        rows.push(Ok(k));
    }
    let rows_h = rows.len() as f64 * rh;
    let row_of = |k: usize| rows.iter().position(|r| *r == Ok(k)).unwrap_or(0);
    let mid = |row: usize| row as f64 * rh + rh / 2.0;
    // A slot per section; tasks of no section are the palette's first colour, or the
    // neutral grey beside named sections.
    let fill_of = |t: &Task| match t.section {
        Some(s) => &c.palette[s],
        None if plan.sections.is_empty() => &c.palette[0],
        None => &c.other,
    };

    // --- Label column -----------------------------------------------------------------
    let task_w = plan.tasks.iter().map(|t| ctx.text_width(&t.label, g.label_size)).fold(0.0, f64::max);
    let section_w = plan.sections.iter().map(|s| ctx.bold_width(s, g.label_size)).fold(0.0, f64::max);
    let column = if plan.sections.is_empty() { task_w } else { section_w.max(g.indent + task_w) };
    let left = -g.label_gap - column;

    let mut items: Vec<Item> = Vec::new();
    let item = |role, series, name: Option<Name>, shape| Item { role, series, name, datum: None, shape };
    let grid = Stroke { color: c.grid.color.clone(), width: c.grid.width, dash: None };
    let axis_stroke = Stroke { color: ax.color.clone(), width: ax.width, dash: None };

    // Every other section on a band, under everything.
    let mut band = 0;
    for (r, row) in rows.iter().enumerate() {
        let Err(s) = *row else { continue };
        let n = rows[r + 1..].iter().take_while(|row| row.is_ok()).count() + 1;
        if band % 2 == 0 {
            let rect = Rect { x: left - g.label_gap / 2.0, y: r as f64 * rh, w: pw - left + g.label_gap / 2.0, h: n as f64 * rh, fill: g.band.clone(), corners: Corners::default(), hatch: None };
            items.push(item(Role::Grid, Some(s), None, Shape::Rect(rect)));
        }
        band += 1;
    }
    if p.weekends {
        let mut day = d0 - d0.rem_euclid(DAY);
        while day < d1 {
            if time::weekday(day) == 5 {
                let (a, b) = (x(day.max(d0)), x((day + 2 * DAY).min(d1)));
                if b > a {
                    items.push(item(Role::Grid, None, None, Shape::Rect(Rect { x: a, y: 0.0, w: b - a, h: rows_h, fill: g.weekend.clone(), corners: Corners::default(), hatch: None })));
                }
            }
            day += DAY;
        }
    }
    // "Today" stands on its line in a row of its own between the plot and the dates, so
    // the line never runs through a date, wherever the day falls.
    let tier = ctx.line_height(ax.label_size) + ax.label_gap;
    let today = p.today.as_deref().and_then(time::parse).filter(|&t| t >= lo && t <= hi).map(|t| {
        let word = ctx.text(x(t), -ax.tick_length - ax.label_gap, "Today", Anchor::Middle, Baseline::Alphabetic, ax.label_size, true, &g.today_color);
        (x(t), word)
    });
    let lift = if today.is_some() { tier } else { 0.0 };
    let dates = -lift - ax.tick_length;
    for &t in &ticks {
        // A tick reaches up to its date, but not through the word.
        let under_word = today.as_ref().is_some_and(|(_, word)| {
            let (x0, _, x1, _) = word.bounds();
            x(t) > x0 - ax.label_gap / 2.0 && x(t) < x1 + ax.label_gap / 2.0
        });
        let top = if under_word { -ax.tick_length } else { dates };
        items.push(item(Role::Grid, None, None, Shape::Line(Line { x1: x(t), y1: top, x2: x(t), y2: rows_h, stroke: grid.clone() })));
    }

    // --- Axis -------------------------------------------------------------------------
    items.push(item(Role::Axis, None, None, Shape::Line(Line { x1: 0.0, y1: 0.0, x2: pw, y2: 0.0, stroke: axis_stroke.clone() })));
    for (&t, label) in ticks.iter().zip(&lower) {
        items.push(item(Role::Axis, None, None, ctx.text(x(t), dates - ax.label_gap, label, Anchor::Middle, Baseline::Alphabetic, ax.label_size, false, &ax.label_color)));
    }
    if let Some(unit) = upper {
        // The coarser unit's spans, each named at its left where the name fits.
        let bounds = time::boundaries(d0, d1, unit);
        let pad = ax.label_gap / 2.0;
        let mut kept = Vec::new();
        for (i, &b) in bounds.iter().enumerate().filter(|&(_, &b)| b < d1) {
            let (from, to) = (x(b.max(d0)), bounds.get(i + 1).map_or(pw, |&n| x(n.min(d1))));
            if from > 0.0 {
                items.push(item(Role::Axis, None, None, Shape::Line(Line { x1: from, y1: dates - 2.0 * tier, x2: from, y2: dates - tier, stroke: axis_stroke.clone() })));
            }
            kept.push((b, from, to));
        }
        // Names that fit their span (tried with the year), the year on the first kept
        // and where it changes.
        let fitting: Vec<(i64, f64)> = kept
            .iter()
            .filter(|&&(b, from, to)| {
                let (own, context) = time::label_parts(b, unit);
                from + pad + width(&time::join_label(&own, &context, unit)) <= to
            })
            .map(|&(b, from, _)| (b, from))
            .collect();
        let names = time::tick_labels(&fitting.iter().map(|k| k.0).collect::<Vec<_>>(), unit);
        for ((_, from), name) in fitting.iter().zip(names) {
            items.push(item(Role::Axis, None, None, ctx.text(from + pad, dates - tier - ax.label_gap, &name, Anchor::Start, Baseline::Alphabetic, ax.label_size, false, &ax.label_color)));
        }
    }

    // --- Bars and milestones ------------------------------------------------------------
    let radius = c.bar.radius;
    let mut geo: Vec<Geo> = Vec::with_capacity(plan.tasks.len());
    let mut mark_of: Vec<usize> = Vec::with_capacity(plan.tasks.len());
    let mut labels: Vec<Item> = Vec::new();
    let mut date_boxes = Vec::new();
    for (k, t) in plan.tasks.iter().enumerate() {
        let m = mid(row_of(k));
        let fill = fill_of(t);
        let series = t.section;
        if t.milestone {
            let cx = x(t.start);
            geo.push(Geo { x0: cx, x1: cx, mid: m, half: bh / 2.0, r: 0.0, milestone: true });
            mark_of.push(items.len());
            let d = Diamond { cx, cy: m, w: bh, h: bh, fill: g.milestone.clone(), stroke: None };
            items.push(item(Role::Mark, series, Some(Name::new(&t.label, " · ", &when(t.start))), Shape::Diamond(d)).of(k));
            let date = ctx.text(cx + bh / 2.0 + c.value_label.gap, m, &when_short(t.start, iv.unit), Anchor::Start, Baseline::Middle, ax.label_size, false, &ax.label_color);
            date_boxes.push(date.bounds());
            labels.push(item(Role::Label, series, None, date).of(k));
            continue;
        }
        let (x0, x1) = (x(t.start), x(t.end));
        let w = x1 - x0;
        let r = radius.min(bh / 2.0).min(w / 2.0);
        geo.push(Geo { x0, x1, mid: m, half: bh / 2.0, r, milestone: false });
        let span = format!("{}, {}{}", when(t.start), duration_text(t.end - t.start), t.progress.map(|pc| format!(", {}% done", num(pc * 100.0))).unwrap_or_default());
        let name = Name::new(&t.label, " · ", &span);
        let hatch = ctx.hatch(t.section.unwrap_or(0), fill);
        mark_of.push(items.len());
        let bar_fill = if t.progress.is_some_and(|pc| pc < 1.0) { with_alpha(fill, g.remainder) } else { fill.clone() };
        items.push(item(Role::Mark, series, Some(name), Shape::Rect(Rect { x: x0, y: m - bh / 2.0, w, h: bh, fill: bar_fill, corners: Corners::uniform(r), hatch: hatch.clone() })).of(k));
        if let Some(pc) = t.progress.filter(|&pc| pc > 0.0 && pc < 1.0) {
            let corners = Corners { tl: r, bl: r, tr: 0.0, br: 0.0 };
            items.push(item(Role::Mark, series, None, Shape::Rect(Rect { x: x0, y: m - bh / 2.0, w: w * pc, h: bh, fill: fill.clone(), corners, hatch })).of(k));
        }
    }

    // --- Dependencies -------------------------------------------------------------------
    let arrow_stroke = Stroke { color: g.arrow_color.clone(), width: g.arrow_width, dash: None };
    let mut drawn: Vec<Vec<(f64, f64)>> = Vec::new();
    for (k, t) in plan.tasks.iter().enumerate() {
        for &a in &t.after {
            let others = (0..geo.len()).filter(|&j| j != a && j != k).map(|j| items[mark_of[j]].shape.bounds());
            let avoid: Vec<_> = others.chain(date_boxes.iter().copied()).collect();
            let room = Room { row_h: rh, width: pw, stub: g.arrow_stub, head: g.arrow_head, avoid: &avoid, drawn: &drawn };
            let points = route(geo[a], geo[k], &room);
            drawn.push(points.clone());
            let datum = plan.tasks.len() + drawn.len();
            // Where no route is clear, the arrow keeps clear of what it crosses by a halo.
            for (from, to) in crossings(&points, &avoid) {
                let halo = Stroke { color: surface.clone(), width: g.arrow_width + 2.0 * g.arrow_halo, dash: None };
                items.push(item(Role::Mark, None, None, Shape::Line(Line { x1: from.0, y1: from.1, x2: to.0, y2: to.1, stroke: halo })).of(datum));
            }
            let arrow = Arrow { points, stroke: arrow_stroke.clone(), head: g.arrow_head, from: Some(mark_of[a]), to: Some(mark_of[k]) };
            items.push(item(Role::Mark, None, None, Shape::Arrow(arrow)).of(datum));
        }
    }

    // --- Today --------------------------------------------------------------------------
    if let Some((tx, word)) = today {
        let stroke = Stroke { color: g.today_color.clone(), width: g.today_width, dash: Some(g.today_dash.clone()) };
        items.push(item(Role::Axis, None, None, Shape::Line(Line { x1: tx, y1: -ax.tick_length - ax.label_gap + TODAY_GAP, x2: tx, y2: rows_h, stroke })));
        labels.push(item(Role::Axis, None, None, word));
    }

    // --- Names --------------------------------------------------------------------------
    for (r, row) in rows.iter().enumerate() {
        let m = mid(r);
        match *row {
            Err(s) => items.push(item(Role::Axis, Some(s), None, ctx.text(left, m, &plan.sections[s], Anchor::Start, Baseline::Middle, g.label_size, true, &g.section_color))),
            Ok(k) => items.push(item(Role::Axis, plan.tasks[k].section, None, ctx.text(-g.label_gap, m, &plan.tasks[k].label, Anchor::End, Baseline::Middle, g.label_size, false, &g.label_color)).of(k)),
        }
    }
    items.extend(labels);

    let header = Header { title: p.title.as_deref(), description: p.description.as_deref(), legend: Vec::new() };
    let canvas = p.canvas.as_ref();
    assemble(ctx, items, &header, canvas.and_then(|c| c.margin), canvas.and_then(|c| c.background.as_deref()), Vec::new())
}

/// A milestone's date beside it, as short as the axis allows: `Apr 24`, `06:30`.
fn when_short(t: i64, axis: Unit) -> String {
    time::label_parts(t, if axis < Unit::Day { Unit::Minute } else { Unit::Day }).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdg_render_core::theme::Theme;

    fn read(yaml: &str) -> (Plan, Vec<Issue>) {
        Plan::read(&ChartPayload::from_yaml(yaml).unwrap())
    }

    fn scene(yaml: &str) -> Scene {
        let theme = Theme::builtin("light").unwrap();
        crate::layout(&ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap()
    }

    fn errors(yaml: &str) -> Vec<(String, String)> {
        read(yaml).1.into_iter().filter(|i| i.error).map(|i| (i.path, i.message)).collect()
    }

    fn at(s: &str) -> i64 {
        time::parse(s).unwrap()
    }

    const PLAN: &str = "diagram_type: gantt
today: 2026-03-10
sections:
  - name: Design
    tasks:
      - {id: spec, label: Write spec, start: 2026-03-02, duration: 5d}
      - {id: review, label: Design review, after: spec, duration: 2d, progress: 50}
  - name: Build
    tasks:
      - {id: api, label: Build API, after: [review], end: 2026-03-27}
      - {id: ui, label: Build UI, after: review, duration: 2w}
      - {id: beta, label: Beta, after: [api, ui], milestone: true}
";

    #[test]
    fn after_starts_at_the_latest_end_it_waits_for() {
        let (plan, issues) = read(PLAN);
        assert!(issues.iter().all(|i| !i.error), "{issues:?}");
        let t = |label: &str| plan.tasks.iter().find(|t| t.label == label).unwrap().clone();
        assert_eq!((t("Write spec").start, t("Write spec").end), (at("2026-03-02"), at("2026-03-07")));
        assert_eq!((t("Design review").start, t("Design review").end), (at("2026-03-07"), at("2026-03-09")));
        assert_eq!(t("Build UI").end, at("2026-03-23"), "two weeks after the review");
        // The beta waits for both: the API (27 Mar) ends after the UI (23 Mar).
        assert_eq!(t("Beta").start, at("2026-03-27"));
        assert!(t("Beta").milestone && t("Beta").start == t("Beta").end);
        assert_eq!(plan.sections, ["Design", "Build"]);
    }

    #[test]
    fn durations_read_hours_days_and_weeks() {
        assert_eq!(duration("5d"), Some(5 * DAY));
        assert_eq!(duration("2w"), Some(14 * DAY));
        assert_eq!(duration("1.5h"), Some(5400));
        assert_eq!(duration(" 3 d"), Some(3 * DAY));
        for bad in ["5", "30m", "d", "-1d", "2y", "1.5"] {
            assert_eq!(duration(bad), None, "{bad}");
        }
        assert_eq!(duration_text(5 * DAY), "5d");
        assert_eq!(duration_text(5400), "1.5h");
        let e = errors("diagram_type: gantt\ntasks: [{label: a, start: 2026-03-02, duration: 30m}]\n");
        assert_eq!(e[0].0, "tasks[0].duration");
    }

    #[test]
    fn a_cycle_is_named_and_unknown_ids_get_a_hint() {
        let e = errors("diagram_type: gantt\ntasks:\n  - {id: a, label: A, after: c, duration: 1d}\n  - {id: b, label: B, after: a, duration: 1d}\n  - {id: c, label: C, after: b, duration: 1d}\n");
        assert_eq!(e.len(), 1, "{e:?}");
        assert_eq!(e[0].0, "tasks[0].after");
        assert_eq!(e[0].1, "a dependency cycle: a → c → b → a");
        let (_, issues) = read("diagram_type: gantt\ntasks:\n  - {id: spec, label: Spec, start: 2026-03-02, duration: 1d}\n  - {label: Build, after: spek, duration: 1d}\n");
        let unknown = issues.iter().find(|i| i.error).unwrap();
        assert_eq!((unknown.path.as_str(), unknown.hint.as_deref()), ("tasks[1].after", Some("did you mean `spec`?")));
        let e = errors("diagram_type: gantt\ntasks:\n  - {label: A, duration: 1d}\n  - {label: B, start: 2026-03-02, end: 2026-03-01}\n  - {label: C, start: 2026-03-02, end: 2026-03-04, duration: 2d}\n");
        let paths: Vec<&str> = e.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(paths, ["tasks[0].start", "tasks[2].duration", "tasks[1].end"]);
    }

    fn marks(s: &Scene) -> Vec<&Item> {
        s.items.iter().filter(|i| i.role == Role::Mark && i.name.is_some()).collect()
    }

    #[test]
    fn a_milestone_is_a_diamond_of_bar_height_at_its_date() {
        let s = scene(PLAN);
        let theme = Theme::builtin("light").unwrap();
        let bh = theme.chart.gantt.row_height * theme.chart.gantt.bar;
        let Some(Shape::Diamond(d)) = s.items.iter().map(|i| &i.shape).find(|s| matches!(s, Shape::Diamond(_))) else { panic!("a diamond") };
        assert_eq!((d.w, d.h, d.fill.as_str()), (bh, bh, theme.chart.gantt.milestone.as_str()));
        // At the end of the API bar it follows.
        let api = marks(&s).into_iter().find(|i| i.name.as_deref().is_some_and(|n| n.starts_with("Build API"))).unwrap();
        assert!((api.shape.bounds().2 - d.cx).abs() < 1e-9);
        let label = s.items.iter().find_map(|i| match &i.shape {
            Shape::Text(t) if i.role == Role::Label => Some(t.clone()),
            _ => None,
        });
        let label = label.expect("the milestone's date");
        assert_eq!(label.text, "Mar 27");
        assert!(label.left() > d.cx + d.w / 2.0 && (label.y - d.cy).abs() < 1e-9, "right of it, on its row");
    }

    #[test]
    fn an_arrow_runs_from_the_predecessors_end_to_the_successors_start() {
        let s = scene(PLAN);
        let arrows: Vec<&Arrow> = s.items.iter().filter_map(|i| match &i.shape {
            Shape::Arrow(a) => Some(a),
            _ => None,
        }).collect();
        assert_eq!(arrows.len(), 5);
        for a in &arrows {
            let (from, to) = (s.items[a.from.unwrap()].shape.bounds(), s.items[a.to.unwrap()].shape.bounds());
            let (first, last) = (a.points[0], *a.points.last().unwrap());
            assert!(a.points.windows(2).all(|w| w[0].0 == w[1].0 || w[0].1 == w[1].1), "orthogonal: {:?}", a.points);
            // It leaves its predecessor at the end (its right edge, or its bottom near it)…
            let leaves_end = (first.0 - from.2).abs() < 1e-6 || ((first.1 - from.3).abs() < 1e-6 && first.0 <= from.2 + 1e-6 && first.0 >= from.0 - 1e-6);
            assert!(leaves_end, "{:?} from {from:?}", a.points);
            // …and reaches its successor at the start: its left edge, or its top near it.
            let at_start = (last.0 - to.0).abs() < 1e-6 || ((last.1 - to.1).abs() < 1e-6 && last.0 >= to.0 - 1e-6 && last.0 <= to.0 + (to.2 - to.0) / 2.0 + 1e-6);
            assert!(at_start, "{:?} to {to:?}", a.points);
        }
        // The review starts exactly where the spec ends: down, then right.
        let spec_review = arrows[0];
        assert_eq!(spec_review.points.len(), 3);
        assert_eq!(spec_review.points[1].0, spec_review.points[0].0, "the first leg drops");
        // The UI starts after the review ends?  No: at its end too, so it also drops.
        // The beta starts after the UI ends, but the API's arrow comes down across the UI's
        // row: the UI's drops too and joins it at the diamond's left corner.
        let ui_beta = arrows.iter().find(|a| a.from.is_some_and(|f| s.items[f].name.as_deref().is_some_and(|n| n.starts_with("Build UI")))).unwrap();
        assert_eq!(ui_beta.points[0].0, ui_beta.points[1].0, "the first leg drops");
        assert_eq!(ui_beta.points.last(), arrows[3].points.last(), "one way in");
        // With nothing in the way, right along the predecessor's row, then down.
        let s = scene("diagram_type: gantt\ntasks:\n  - {id: a, label: A, start: 2026-03-02, duration: 4d}\n  - {id: b, label: B, start: 2026-03-10, after: a, duration: 4d}\n");
        let a = s.items.iter().find_map(|i| if let Shape::Arrow(a) = &i.shape { Some(a) } else { None }).unwrap();
        assert_eq!(a.points[0].1, a.points[1].1, "the first leg runs right");
    }

    #[test]
    fn an_arrow_blocked_on_every_plain_route_detours_through_the_gaps() {
        // B follows A at once, but C (unrelated) lies across both the way down from A's
        // end and the way back: only a column left of C's start is clear.
        let s = scene("diagram_type: gantt\ntasks:\n  - {id: a, label: A, start: 2026-03-02, duration: 4d}\n  - {id: c, label: C, start: 2026-03-03, duration: 7d}\n  - {id: b, label: B, after: a, duration: 2d}\n");
        let arrows: Vec<&Arrow> = s.items.iter().filter_map(|i| match &i.shape {
            Shape::Arrow(a) => Some(a),
            _ => None,
        }).collect();
        assert_eq!(arrows.len(), 1);
        let a = arrows[0];
        for (k, bar) in s.items.iter().enumerate().filter(|(_, i)| i.role == Role::Mark && matches!(i.shape, Shape::Rect(_) | Shape::Diamond(_))) {
            if Some(k) == a.from || Some(k) == a.to {
                continue;
            }
            for w in a.points.windows(2) {
                assert!(!hits(w[0], w[1], bar.shape.bounds()), "{:?} meets {:?}", a.points, bar.name);
            }
        }
        // No halo either: the route is clear.
        assert!(!s.items.iter().any(|i| matches!(&i.shape, Shape::Line(l) if l.stroke.width > 1.0 && i.role == Role::Mark)));
        let c = s.items.iter().find(|i| i.name.as_deref().is_some_and(|n| n.starts_with("C "))).unwrap().shape.bounds();
        assert!(a.points.iter().any(|p| p.0 < c.0), "it runs left of C: {:?}", a.points);
    }

    #[test]
    fn with_no_clear_route_an_arrow_takes_the_fewest_crossings() {
        // A box across the whole plot between the two rows: no column gets round it.
        let (p, s) = (Geo { x0: 100.0, x1: 200.0, mid: 13.0, half: 8.0, r: 4.0, milestone: false }, Geo { x0: 200.0, x1: 260.0, mid: 65.0, half: 8.0, r: 4.0, milestone: false });
        let wall = [(-10.0, 31.0, 650.0, 47.0)];
        let r = route(p, s, &Room { row_h: 26.0, width: 640.0, stub: 8.0, head: 5.0, avoid: &wall, drawn: &[] });
        // Down then right crosses it once; the detours are all blocked.
        assert_eq!(r, [(192.0, 21.0), (192.0, 65.0), (200.0, 65.0)]);
        assert_eq!(crossings(&r, &wall), [((192.0, 31.0), (192.0, 47.0))], "the piece a halo goes under");
    }

    #[test]
    fn arrows_keep_two_stubs_apart_and_a_stub_off_the_bars_they_pass() {
        let stub = Theme::builtin("light").unwrap().chart.gantt.arrow_stub;
        for yaml in [include_str!("../../../examples/gantt_product_launch/gantt_product_launch.yaml"), include_str!("../../../examples/gantt_migration_plan/gantt_migration_plan.yaml")] {
            let s = scene(yaml);
            let arrows: Vec<&Arrow> = s.items.iter().filter_map(|i| match &i.shape {
                Shape::Arrow(a) => Some(a),
                _ => None,
            }).collect();
            let segs = |a: &Arrow| a.points.windows(2).map(|w| (w[0], w[1])).collect::<Vec<Seg>>();
            for (i, a) in arrows.iter().enumerate() {
                for b in &arrows[i + 1..] {
                    let trunk = a.points[0] == b.points[0] || a.points.last() == b.points.last();
                    for (sa, sb) in segs(a).into_iter().flat_map(|sa| segs(b).into_iter().map(move |sb| (sa, sb))) {
                        let gap = beside(sa, sb, stub);
                        assert!(gap.is_none_or(|g| g >= 2.0 * stub - 1e-6 || (trunk && g < 1e-6)), "{:?} runs {gap:?} px beside {:?}", a.points, b.points);
                    }
                }
                for (k, bar) in s.items.iter().enumerate().filter(|(_, i)| i.role == Role::Mark && i.name.is_some()) {
                    if Some(k) == a.from || Some(k) == a.to {
                        continue;
                    }
                    for seg in segs(a) {
                        assert!(!hits(seg.0, seg.1, bar.shape.bounds()) && !hugs(seg, bar.shape.bounds(), stub), "{:?} meets or hugs {:?}", a.points, bar.name);
                    }
                }
            }
        }
    }

    #[test]
    fn an_arrow_meets_the_flat_of_a_bars_edge_or_a_corner_of_a_diamond() {
        let g = Theme::builtin("light").unwrap().chart.gantt;
        // A milestone at the end of the bar above, of one two rows up, of a bar too short to
        // leave a stub before the diamond, and of another milestone.
        let ends = "diagram_type: gantt\ntasks:\n  - {id: a, label: A, start: 2026-03-02, duration: 20d}\n  - {id: m, label: M, after: a, milestone: true}\n  - {id: n, label: N, after: a, milestone: true}\n  - {id: b, label: B, after: n, duration: 1d}\n  - {id: o, label: O, after: b, milestone: true}\n  - {id: q, label: Q, after: o, milestone: true}\n  - {id: z, label: Z, after: q, duration: 60d}\n";
        for yaml in [ends, include_str!("../../../examples/gantt_product_launch/gantt_product_launch.yaml"), include_str!("../../../examples/gantt_migration_plan/gantt_migration_plan.yaml"), include_str!("../../../examples/interactive_gantt_store_opening/interactive_gantt_store_opening.yaml")] {
            let s = scene(yaml);
            let joined = |k: usize, (x, y): (f64, f64)| {
                let (x0, y0, x1, y1) = s.items[k].shape.bounds();
                let (near, on) = (|a: f64, b: f64| (a - b).abs() < 1e-6, |v: f64, lo: f64, hi: f64| v >= lo - 1e-6 && v <= hi + 1e-6);
                let r = match &s.items[k].shape {
                    Shape::Rect(b) => b.corners.tl,
                    _ => return (near(x, (x0 + x1) / 2.0) && (near(y, y0) || near(y, y1))) || (near(y, (y0 + y1) / 2.0) && (near(x, x0) || near(x, x1))),
                };
                ((near(y, y0) || near(y, y1)) && on(x, x0 + r, x1 - r)) || ((near(x, x0) || near(x, x1)) && on(y, y0 + r, y1 - r))
            };
            for a in s.items.iter().filter_map(|i| if let Shape::Arrow(a) = &i.shape { Some(a) } else { None }) {
                let name = |k: usize| s.items[k].name.as_deref().unwrap_or_default();
                let (from, to) = (a.from.unwrap(), a.to.unwrap());
                assert!(joined(from, a.points[0]), "{:?} starts off {}", a.points, name(from));
                assert!(joined(to, *a.points.last().unwrap()), "{:?} ends off {}", a.points, name(to));
                let length: f64 = a.points.windows(2).map(|w| (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs()).sum();
                assert!(length >= g.arrow_head + g.arrow_stub, "{:?} is all head", a.points);
            }
        }
    }

    #[test]
    fn no_label_overlaps_a_bar() {
        let s = scene(PLAN);
        let boxes: Vec<(f64, f64, f64, f64)> = s.items.iter().filter(|i| i.role == Role::Mark && matches!(i.shape, Shape::Rect(_) | Shape::Diamond(_))).map(|i| i.shape.bounds()).collect();
        for t in s.items.iter().filter(|i| matches!(i.shape, Shape::Text(_))) {
            let (a, b, c, d) = t.shape.bounds();
            for &(e, f, g, h) in &boxes {
                assert!(c <= e || a >= g || d <= f || b >= h, "{:?} overlaps a mark at {:?}", t.shape, (e, f, g, h));
            }
        }
    }

    #[test]
    fn output_is_the_same_on_every_run_and_today_is_only_what_the_yaml_says() {
        let (a, b) = (scene(PLAN), scene(PLAN));
        assert_eq!(a, b);
        let dashed = |s: &Scene| s.items.iter().filter(|i| matches!(&i.shape, Shape::Line(l) if l.stroke.dash.is_some())).count();
        assert_eq!(dashed(&a), 1, "the today line");
        assert_eq!(dashed(&scene(&PLAN.replace("today: 2026-03-10\n", ""))), 0, "no today line without `today`");
        assert!(a.items.iter().any(|i| matches!(&i.shape, Shape::Text(t) if t.text == "Today")));
    }

    #[test]
    fn today_stands_on_its_line_clear_of_every_date_on_any_day() {
        // Every day of a one-month plan (one tier of dates) and of one into April (two).
        let march = (2..=31).map(|d| format!("2026-03-{d:02}"));
        let days: Vec<String> = march.chain((1..=20).map(|d| format!("2026-04-{d:02}"))).collect();
        let plans = [("2026-03-27", 26), ("2026-04-20", days.len())];
        for (end, date) in plans.iter().flat_map(|&(end, n)| days[..n].iter().map(move |d| (end, d))) {
            let s = scene(&PLAN.replace("today: 2026-03-10", &format!("today: {date}")).replace("end: 2026-03-27", &format!("end: {end}")));
            let texts: Vec<&crate::scene::Text> = s.items.iter().filter_map(|i| if let Shape::Text(t) = &i.shape { Some(t) } else { None }).collect();
            let word = *texts.iter().find(|t| t.text == "Today").unwrap();
            let line = s.items.iter().find_map(|i| match &i.shape {
                Shape::Line(l) if l.stroke.dash.is_some() => Some(l),
                _ => None,
            }).unwrap();
            let gap = line.y1.min(line.y2) - word.y;
            assert!(gap > 0.0 && gap < 8.0 && (word.x - line.x1).abs() < 1e-6, "{date}: the line ends {gap} under the word");
            let b = Shape::Text(word.clone()).bounds();
            assert!(b.0 >= 0.0 && b.1 >= 0.0 && b.2 <= s.width && b.3 <= s.height, "{date}: {b:?} leaves the canvas");
            // The dates over the plot: "Mar 2026", "Mar 9"; a milestone's own date is a label.
            let dates: Vec<_> = s.items.iter().filter(|i| i.role == Role::Axis && matches!(&i.shape, Shape::Text(t) if t.text.starts_with("Mar") || t.text.starts_with("Apr"))).map(|i| i.shape.bounds()).collect();
            assert!(dates.len() > 2, "{date}: {dates:?}");
            for d in dates {
                assert!(b.2 <= d.0 || b.0 >= d.2 || b.3 <= d.1 || b.1 >= d.3, "{date}: the word meets a date {d:?}");
                assert!(!hits((line.x1, line.y1), (line.x2, line.y2), d), "{date}: the line meets a date {d:?}");
            }
        }
    }

    #[test]
    fn a_two_month_plan_has_two_tiers_and_an_hour_plan_hour_ticks() {
        let one = scene(PLAN);
        assert!(!one.items.iter().any(|i| matches!(&i.shape, Shape::Text(t) if t.text.starts_with("Mar 2026"))), "March alone: one tier");
        let s = scene(&PLAN.replace("end: 2026-03-27", "end: 2026-04-24"));
        let axis: Vec<String> = s.items.iter().filter(|i| i.role == Role::Axis).filter_map(|i| match &i.shape {
            Shape::Text(t) => Some(t.text.clone()),
            _ => None,
        }).collect();
        assert!(axis.contains(&"Mar 2026".to_string()) && axis.contains(&"Apr".to_string()), "{axis:?}");
        let hours = scene("diagram_type: gantt\ntasks:\n  - {label: Freeze, start: 2026-03-14T01:00, duration: 1h}\n  - {label: Migrate, after: freeze, duration: 3.5h}\n");
        let axis: Vec<String> = hours.items.iter().filter(|i| i.role == Role::Axis).filter_map(|i| match &i.shape {
            Shape::Text(t) => Some(t.text.clone()),
            _ => None,
        }).collect();
        assert!(axis.iter().any(|t| t.ends_with("01:00")) && axis.iter().any(|t| t == "03:00"), "{axis:?}");
    }

    #[test]
    fn progress_draws_the_done_part_solid_over_a_pale_bar() {
        let s = scene(PLAN);
        let review: Vec<&Rect> = s.items.iter().filter(|i| i.role == Role::Mark && i.series == Some(0)).filter_map(|i| match &i.shape {
            Shape::Rect(r) => Some(r),
            _ => None,
        }).collect();
        // The spec bar, then the review's pale bar and its done half.
        assert_eq!(review.len(), 3);
        assert_eq!(review[1].fill.len(), 9, "the remainder is translucent");
        assert!((review[2].w - review[1].w / 2.0).abs() < 1e-9 && review[2].x == review[1].x);
    }
}
