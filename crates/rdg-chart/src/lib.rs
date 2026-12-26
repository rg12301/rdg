//! Data-driven chart kinds (`bar`, `line`, `area`, `pie`, `donut`, `mindmap`, `sankey`, `heatmap`, `treemap`, `scatter`, `quadrant`, `tree`, `gitgraph`, `venn`, `radar`, `histogram`, `waterfall`, `funnel`, `kanban`, `journey`, …).
//!
//! A chart has no graph, routing or review: its payload ([`ChartPayload`]) is laid out
//! straight into a [`Scene`] of primitives in canvas pixels, which the SVG and draw.io
//! writers encode. Every design value (palette, sizes, gaps, colours) comes from the
//! theme's `chart:` block.

mod axis;
mod bar;
mod chrome;
pub mod format;
mod gantt;
mod gitgraph;
mod heatmap;
pub mod labels;
mod line;
mod mindmap;
mod pie;
mod quadrant;
mod radar;
mod timeline;
mod sankey;
mod treemap;
mod tree;
mod venn;
mod histogram;
mod waterfall;
mod funnel;
mod kanban;
mod journey;
pub mod scale;
mod scatter;
pub mod scene;
pub mod time;

use rdg_render_core::theme::Theme;
use rdg_schema::chart::{AxisDef, ChartKind, ChartPayload};

pub use scene::Scene;
use scene::{Join, Lights, Role, Shape};

/// A problem with a chart payload, at a YAML path (`series[1].values`).
#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    /// Blocks rendering (else a warning).
    pub error: bool,
    pub path: String,
    pub message: String,
    pub hint: Option<String>,
}

impl Issue {
    fn error(path: &str, message: &str) -> Self {
        Issue { error: true, path: path.into(), message: message.into(), hint: None }
    }

    fn warning(path: &str, message: &str) -> Self {
        Issue { error: false, path: path.into(), message: message.into(), hint: None }
    }
}

/// An error for each field in `fields` (name, given) that is given but means nothing to
/// a `kind` chart, so a stray key is never silently dropped.
fn not_for(kind: &str, fields: &[(&str, bool)]) -> Vec<Issue> {
    fields.iter().filter(|(_, given)| *given).map(|(f, _)| Issue::error(f, &format!("`{f}` does not apply to a {kind} chart"))).collect()
}

/// The scatter and quadrant fields, for the other kinds to refuse with [`not_for`]:
/// `points` as the caller reads it, and the axis words only for kinds with `x` and `y`
/// (the others refuse those whole).
fn point_fields(p: &ChartPayload, points: bool, axes: bool) -> Vec<(&'static str, bool)> {
    let axis = |a: &Option<AxisDef>, f: fn(&AxisDef) -> bool| a.as_ref().is_some_and(f);
    let mut fields = vec![("points", points), ("trend", p.trend), ("size", p.size.is_some()), ("split", p.split.is_some()), ("quadrants", p.quadrants.is_some()), ("ticks", p.ticks)];
    if axes {
        fields.extend([
            ("x.log", axis(&p.x, |a| a.log)),
            ("y.log", axis(&p.y, |a| a.log)),
            ("x.low", axis(&p.x, |a| a.low.is_some())),
            ("x.high", axis(&p.x, |a| a.high.is_some())),
            ("y.low", axis(&p.y, |a| a.low.is_some())),
            ("y.high", axis(&p.y, |a| a.high.is_some())),
        ]);
    }
    fields
}

/// The data fields of the kinds that draw no points, for scatter and quadrant to refuse.
fn other_kinds_data(p: &ChartPayload) -> [(&'static str, bool); 10] {
    [
        ("slices", !p.slices.is_empty()),
        ("root", p.root.is_some()),
        ("sections", !p.sections.is_empty()),
        ("tasks", !p.tasks.is_empty()),
        ("events", !p.events.is_empty()),
        ("links", !p.links.is_empty()),
        ("values", !p.values.is_empty()),
        ("items", !p.items.is_empty()),
        ("people", !p.people.is_empty()),
        ("steps", !p.steps.is_empty()),
    ]
}

/// Every problem with `payload` drawn in `theme` (which sets the series limit).
pub fn validate(payload: &ChartPayload, theme: &Theme) -> Vec<Issue> {
    let kind = match payload.kind() {
        Ok(kind) => kind,
        Err(e) => return vec![Issue::error("diagram_type", &e.to_string())],
    };
    let mut issues = match kind {
        ChartKind::Bar => {
            let mut issues = bar::issues(payload, theme.chart.palette.len());
            issues.extend(pie::fields_on_bar(payload));
            issues
        }
        ChartKind::Line => line::issues(payload, theme.chart.palette.len(), false),
        ChartKind::Area => line::issues(payload, theme.chart.palette.len(), true),
        kind @ (ChartKind::Pie | ChartKind::Donut) => pie::issues(payload, kind, theme.chart.palette.len()),
        ChartKind::Mindmap => {
            let mut issues = mindmap::issues(payload, theme.chart.palette.len());
            issues.extend(treemap::values_on_mindmap(payload));
            issues.extend(tree::fields_elsewhere(payload, "mindmap"));
            issues
        }
        ChartKind::Gantt => {
            let mut issues = gantt::issues(payload, theme.chart.palette.len());
            issues.extend(journey::steps_on_gantt(payload));
            issues
        }
        ChartKind::Timeline => timeline::issues(payload, theme.chart.palette.len()),
        ChartKind::Sankey => sankey::issues(payload),
        ChartKind::Heatmap => {
            let mut issues = heatmap::issues(payload, &chrome::Ctx::new(theme));
            issues.extend(kanban::cards_on_heatmap(payload));
            issues
        }
        ChartKind::Treemap => {
            let mut issues = treemap::issues(payload, theme.chart.palette.len());
            issues.extend(tree::fields_elsewhere(payload, "treemap"));
            issues
        }
        ChartKind::Scatter => scatter::issues(payload, theme.chart.point.max_series),
        ChartKind::Quadrant => quadrant::issues(payload),
        ChartKind::Tree => tree::issues(payload, theme.chart.palette.len()),
        ChartKind::Gitgraph => gitgraph::issues(payload, theme.chart.palette.len()),
        ChartKind::Venn => venn::issues(payload),
        ChartKind::Radar => radar::issues(payload, theme.chart.point.max_series),
        ChartKind::Histogram => histogram::issues(payload),
        ChartKind::Waterfall => waterfall::issues(payload),
        ChartKind::Funnel => funnel::issues(payload),
        ChartKind::Kanban => kanban::issues(payload, theme.chart.palette.len()),
        ChartKind::Journey => journey::issues(payload, &chrome::Ctx::new(theme)),
    };
    let name = payload.diagram_type.trim().to_ascii_lowercase();
    match kind {
        // Bar names its own (a series' `points` included).
        ChartKind::Bar => {}
        ChartKind::Scatter | ChartKind::Quadrant => issues.extend(not_for(&name, &other_kinds_data(payload))),
        ChartKind::Line | ChartKind::Area | ChartKind::Histogram | ChartKind::Waterfall => issues.extend(not_for(&name, &point_fields(payload, payload.points.is_some(), true))),
        ChartKind::Pie | ChartKind::Donut | ChartKind::Mindmap | ChartKind::Gantt | ChartKind::Timeline | ChartKind::Sankey | ChartKind::Heatmap | ChartKind::Treemap | ChartKind::Tree | ChartKind::Radar | ChartKind::Funnel | ChartKind::Kanban | ChartKind::Journey => {
            issues.extend(not_for(&name, &point_fields(payload, payload.points.is_some(), false)));
        }
        ChartKind::Gitgraph | ChartKind::Venn => {
            issues.extend(not_for(&name, &other_kinds_data(payload)));
            issues.extend(not_for(&name, &point_fields(payload, payload.points.is_some(), false)));
        }
    }
    if kind != ChartKind::Gitgraph {
        issues.extend(not_for(&name, &[("commits", !payload.commits.is_empty())]));
    }
    if kind != ChartKind::Venn {
        issues.extend(not_for(&name, &[("sets", !payload.sets.is_empty()), ("overlaps", !payload.overlaps.is_empty())]));
    }
    if kind != ChartKind::Radar {
        issues.extend(not_for(&name, &[("axes", !payload.axes.is_empty())]));
    }
    // The histogram's binning and the waterfall's and funnel's steps, for every other kind
    // (scatter and quadrant refuse `steps` with the other kinds' data).
    if kind != ChartKind::Histogram {
        issues.extend(not_for(&name, &[("bins", payload.bins.is_some()), ("bin_width", payload.bin_width.is_some())]));
    }
    if !matches!(kind, ChartKind::Waterfall | ChartKind::Funnel | ChartKind::Scatter | ChartKind::Quadrant) {
        issues.extend(not_for(&name, &[("steps", !payload.steps.is_empty())]));
    }
    // `interactive: true` picks neither, so either one here was asked for by name.
    let fx = payload.interactive.unwrap_or_default();
    for (effect, on) in [("steps", fx.steps), ("flow", fx.flow)] {
        if on {
            issues.push(Issue::warning(&format!("interactive.{effect}"), &format!("`{effect}` does nothing on a chart: it plays a diagram's arrows")));
        }
    }
    issues
}

/// Lays `payload` out in `theme`.
///
/// # Errors
///
/// A payload [`validate`] finds an error in.
pub fn layout(payload: &ChartPayload, theme: &Theme) -> anyhow::Result<Scene> {
    if let Some(i) = validate(payload, theme).into_iter().find(|i| i.error) {
        anyhow::bail!("{}: {}", i.path, i.message);
    }
    let ctx = chrome::Ctx::new(theme);
    let kind = payload.kind()?;
    let mut scene = match kind {
        ChartKind::Bar => bar::layout(payload, &ctx),
        ChartKind::Line => line::layout(payload, &ctx, false),
        ChartKind::Area => line::layout(payload, &ctx, true),
        kind @ (ChartKind::Pie | ChartKind::Donut) => pie::layout(payload, kind, &ctx),
        ChartKind::Mindmap => mindmap::layout(payload, &ctx),
        ChartKind::Gantt => gantt::layout(payload, &ctx),
        ChartKind::Timeline => timeline::layout(payload, &ctx),
        ChartKind::Sankey => sankey::layout(payload, &ctx),
        ChartKind::Heatmap => heatmap::layout(payload, &ctx),
        ChartKind::Treemap => treemap::layout(payload, &ctx),
        ChartKind::Scatter => scatter::layout(payload, &ctx),
        ChartKind::Quadrant => quadrant::layout(payload, &ctx),
        ChartKind::Tree => tree::layout(payload, &ctx),
        ChartKind::Gitgraph => gitgraph::layout(payload, &ctx),
        ChartKind::Venn => venn::layout(payload, &ctx),
        ChartKind::Radar => radar::layout(payload, &ctx),
        ChartKind::Histogram => histogram::layout(payload, &ctx),
        ChartKind::Waterfall => waterfall::layout(payload, &ctx),
        ChartKind::Funnel => funnel::layout(payload, &ctx),
        ChartKind::Kanban => kanban::layout(payload, &ctx),
        ChartKind::Journey => journey::layout(payload, &ctx),
    };
    // A layout that says so itself knows more than the scene shows.
    if scene.lights == Lights::Datum {
        scene.lights = lights(kind, &scene);
    }
    Ok(scene)
}

/// What pointing at a mark lights: its series where the kind draws series and this chart
/// has at least two of them, else its own datum. One line's or outline's dots are never
/// apart from it, so those kinds light the series even when it is the only one. A kind
/// that joins its marks lights along the joins.
fn lights(kind: ChartKind, scene: &Scene) -> Lights {
    let by_series = match kind {
        ChartKind::Line | ChartKind::Area | ChartKind::Radar => return Lights::Series,
        ChartKind::Mindmap | ChartKind::Tree | ChartKind::Gantt | ChartKind::Gitgraph => return Lights::Flow(joins(kind, scene)),
        ChartKind::Bar | ChartKind::Pie | ChartKind::Donut | ChartKind::Scatter | ChartKind::Timeline | ChartKind::Treemap | ChartKind::Venn => true,
        ChartKind::Sankey | ChartKind::Heatmap | ChartKind::Quadrant | ChartKind::Histogram | ChartKind::Waterfall | ChartKind::Funnel | ChartKind::Kanban | ChartKind::Journey => false,
    };
    let mut series = scene.items.iter().filter(|it| it.role == Role::Mark).filter_map(|it| it.series);
    let first = series.next();
    if by_series && series.any(|s| Some(s) != first) { Lights::Series } else { Lights::Datum }
}

/// The scene's links and arrows with the data they join.
fn joins(kind: ChartKind, scene: &Scene) -> Vec<Join> {
    let datum = |item: Option<usize>| item.and_then(|i| scene.items[i].datum);
    scene
        .items
        .iter()
        .filter_map(|it| {
            let (from, to) = match &it.shape {
                Shape::Link(l) => (Some(l.from), Some(l.to)),
                Shape::Arrow(a) => (a.from, a.to),
                _ => return None,
            };
            // Only a cherry-pick's line is on no branch.
            Some(Join { link: it.datum?, from: datum(from)?, to: datum(to)?, aside: kind == ChartKind::Gitgraph && it.series.is_none() })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn scene(yaml: &str) -> Scene {
        layout(&ChartPayload::from_yaml(yaml).unwrap(), &Theme::builtin("light").unwrap()).unwrap()
    }

    #[test]
    fn a_marks_name_knows_where_its_value_starts() {
        let cases = [
            ("diagram_type: pie\nslices: [{label: \"a: b\", value: 1}, {label: c, value: 3}]\n", "a: b", "1 (25%)"),
            ("diagram_type: bar\ncategories: [\"9: 30\"]\nseries: [{name: x, values: [2]}, {name: y, values: [4]}]\n", "y · 9: 30", "4"),
            ("diagram_type: gantt\ntasks: [{label: Go, start: 2026-03-02, end: 2026-03-09, progress: 50}]\n", "Go", "Mar 2, 2026, 7d, 50% done"),
            ("diagram_type: heatmap\nrows: [r, s]\ncolumns: [c]\nvalues: [[1], [null]]\n", "s · c", "no data"),
            ("diagram_type: scatter\nseries: [{name: s, points: [{x: 1, y: 2, label: p}, {x: 3, y: 4}]}]\n", "s: p", "(1, 2)"),
            ("diagram_type: kanban\ncolumns: [{name: A, cards: [{label: Fix it}]}]\n", "Fix it", ""),
        ];
        for (yaml, who, value) in cases {
            let scene = layout(&ChartPayload::from_yaml(yaml).unwrap(), &Theme::builtin("light").unwrap()).unwrap();
            let names: Vec<(&str, &str)> = scene.items.iter().filter_map(|it| it.name.as_ref()).map(|n| n.parts()).collect();
            assert!(names.contains(&(who, value)), "{names:?}");
        }
    }

    #[test]
    fn every_mark_of_every_example_has_a_datum_and_its_labels_share_it() {
        let mut kinds = Vec::new();
        for dir in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")).unwrap() {
            let dir = dir.unwrap().path();
            let yaml = std::fs::read_to_string(dir.join(dir.file_name().unwrap()).with_extension("yaml")).unwrap();
            if !rdg_schema::chart::is_chart_kind(&yaml) {
                continue;
            }
            // A mono theme too: hatches add chips, second strokes and dashes.
            for theme in ["light", "mono-light"] {
                let payload = ChartPayload::from_yaml(&yaml).unwrap();
                let scene = layout(&payload, &Theme::builtin(theme).unwrap()).unwrap();
                let kind = payload.kind().unwrap();
                let marks: Vec<&scene::Item> = scene.items.iter().filter(|it| it.role == Role::Mark).collect();
                for it in &scene.items {
                    match it.role {
                        Role::Mark => assert!(it.datum.is_some(), "{dir:?}: {it:?}"),
                        Role::Label => match it.datum {
                            // A Venn region has a label and no mark of its own.
                            Some(_) if kind == ChartKind::Venn && it.series.is_none() => {}
                            Some(d) => assert!(marks.iter().any(|m| m.datum == Some(d) && (m.series == it.series || kind == ChartKind::Histogram || kind == ChartKind::Funnel)), "{dir:?}: {it:?}"),
                            // The frame's words: a donut's total, a quadrant's name, a column's
                            // count; and a branch's label, which is its series'.
                            None => assert!(matches!(kind, ChartKind::Donut | ChartKind::Quadrant | ChartKind::Kanban) || (kind == ChartKind::Gitgraph && it.series.is_some()), "{dir:?}: {it:?}"),
                        },
                        // A heatmap's row and column labels are data of their own, a gantt's
                        // row label is its task's.
                        Role::Axis if it.datum.is_some() => assert!(kind == ChartKind::Heatmap || kind == ChartKind::Gantt && marks.iter().any(|m| m.datum == it.datum), "{dir:?}: {it:?}"),
                        Role::Title | Role::Description | Role::Rule | Role::Axis | Role::Grid | Role::Legend => assert_eq!(it.datum, None, "{dir:?}: {it:?}"),
                    }
                }
                // Two named marks are two data, but for a journey's step (its dot, its card
                // and its actors) and a line's or an area's pieces between gaps.
                if !matches!(kind, ChartKind::Journey | ChartKind::Line | ChartKind::Area) {
                    let mut named: Vec<usize> = marks.iter().filter(|m| m.name.is_some()).filter_map(|m| m.datum).collect();
                    let n = named.len();
                    named.sort_unstable();
                    named.dedup();
                    assert_eq!(named.len(), n, "{dir:?}");
                }
                kinds.push(format!("{kind:?}"));
            }
        }
        kinds.sort_unstable();
        kinds.dedup();
        assert_eq!(kinds.len(), 22, "an example of every kind: {kinds:?}");
    }

    #[test]
    fn a_chart_lights_series_only_where_it_draws_two() {
        let lights = |yaml: &str| scene(yaml).lights;
        assert_eq!(lights("diagram_type: bar\ncategories: [a, b]\nseries: [{name: x, values: [1, 2]}, {name: y, values: [2, 1]}]\n"), Lights::Series);
        assert_eq!(lights("diagram_type: bar\ndata: {a: 1, b: 2}\n"), Lights::Datum);
        // One line or outline still lights with its dots.
        for one in ["diagram_type: line\ndata: {a: 1, b: 2}\n", "diagram_type: area\ndata: {a: 1, b: 2}\n", "diagram_type: radar\naxes: [a, b, c]\nseries: [{name: x, values: [1, 2, 3]}]\n"] {
            assert_eq!(lights(one), Lights::Series, "{one}");
        }
        assert_eq!(lights("diagram_type: pie\ndata: {a: 1, b: 2}\n"), Lights::Series);
        assert_eq!(lights("diagram_type: timeline\nevents: [{date: 2026-01-01, label: a}, {date: 2026-02-01, label: b}]\n"), Lights::Datum);
        // Its bars take three slots (up, down, total), which are not series.
        assert_eq!(lights("diagram_type: waterfall\nsteps: [{label: a, value: 3, total: true}, {label: b, value: -1}, {label: c, value: 2}]\n"), Lights::Datum);
    }

    #[test]
    fn a_pie_labels_and_lists_other_under_one_series() {
        let s = scene("diagram_type: pie\ndata: {a: 50, b: 30, c: 1, d: 1}\nother: 2\nlegend: true\n");
        let of = |role: Role| s.items.iter().filter(|it| it.role == role).filter_map(|it| it.series).max();
        assert_eq!((of(Role::Mark), of(Role::Label)), (Some(8), Some(8)));
        assert_eq!(of(Role::Legend), Some(8));
    }

    /// The links a chart's flow follows, as "from > to" by the names of the marks they join,
    /// one that is no step of it in brackets.
    fn flow(yaml: &str) -> Vec<String> {
        let s = scene(yaml);
        let Lights::Flow(joins) = &s.lights else { panic!("{:?}", s.lights) };
        let name = |d: usize| {
            let it = s.items.iter().find(|it| it.role == Role::Mark && it.datum == Some(d) && (it.name.is_some() || matches!(it.shape, Shape::Card(_)))).unwrap();
            let text = if let Shape::Card(c) = &it.shape { c.lines[0].text.clone() } else { it.name.as_deref().unwrap().to_string() };
            text.split([':', ' ']).next().unwrap().to_string()
        };
        let mut drawn: Vec<usize> = joins.iter().map(|j| j.link).collect();
        drawn.sort_unstable();
        drawn.dedup();
        assert_eq!(drawn.len(), joins.len(), "a datum per link");
        assert!(joins.iter().all(|j| s.items.iter().any(|it| it.role == Role::Mark && it.datum == Some(j.link))));
        joins.iter().map(|j| if j.aside { format!("({} > {})", name(j.from), name(j.to)) } else { format!("{} > {}", name(j.from), name(j.to)) }).collect()
    }

    #[test]
    fn a_kind_that_joins_its_marks_lights_along_the_joins() {
        let sankey = flow("diagram_type: sankey\nlinks: [{from: a, to: b, value: 3}, {from: b, to: c, value: 1}, {from: b, to: d, value: 2}]\n");
        assert_eq!(sankey, ["a > b", "b > c", "b > d"]);
        for kind in ["tree", "mindmap"] {
            assert_eq!(flow(&format!("diagram_type: {kind}\nroot: {{label: a, children: [{{label: b, children: [c]}}, d]}}\n")), ["a > b", "b > c", "a > d"]);
        }
        let gantt = flow("diagram_type: gantt\ntasks: [{label: a, id: a, start: 2026-01-01, duration: 2d}, {label: b, id: b, after: a, duration: 1d}, {label: c, after: [a, b], duration: 1d}]\n");
        assert_eq!(gantt, ["a > b", "a > c", "b > c"]);
        let git = flow("diagram_type: gitgraph\ncommits: [{branch: main, message: m0}, {branch: fix, message: f1}, {branch: main, message: m1}, {cherry_pick: f1, message: p}, {merge: fix, into: main, message: x}]\n".replace("message: f1", "id: f1, message: f1").as_str());
        assert!(git.contains(&"(f1 > p)".to_string()) && ["m0 > f1", "m0 > m1", "m1 > p", "p > x", "f1 > x"].iter().all(|j| git.contains(&(*j).to_string())), "{git:?}");
    }

    #[test]
    fn a_venn_region_belongs_to_every_set_it_lies_in() {
        let s = scene("diagram_type: venn\nsets: [{label: A, size: 40}, {label: B, size: 50}, {label: C, size: 30}]\noverlaps: [{sets: [A, B], size: 12}, {sets: [B, C], size: 8}]\n");
        let Lights::Sets(regions) = &s.lights else { panic!("{:?}", s.lights) };
        // The text of each region's count, with its sets.
        let mut counts: Vec<(&str, &[usize])> = Vec::new();
        for (datum, sets) in regions {
            counts.extend(s.items.iter().filter(|it| it.datum == Some(*datum)).filter_map(|it| if let scene::Shape::Text(t) = &it.shape { Some((t.text.as_str(), sets.as_slice())) } else { None }));
        }
        assert!(counts.contains(&("12", &[0, 1])) && counts.contains(&("8", &[1, 2])), "{counts:?}");
        assert!(regions.iter().all(|(datum, _)| *datum >= 3), "a set's own marks keep their series");
    }

    #[test]
    fn steps_and_flow_written_out_on_a_chart_warn() {
        let theme = Theme::builtin("light").unwrap();
        let paths = |interactive: &str| {
            let p = ChartPayload::from_yaml(&format!("diagram_type: bar\ndata: {{a: 1}}\ninteractive: {interactive}\n")).unwrap();
            validate(&p, &theme).iter().map(|i| (i.error, i.path.clone())).collect::<Vec<_>>()
        };
        assert_eq!(paths("true"), []);
        assert_eq!(paths("{highlight: true, tooltips: true}"), []);
        assert_eq!(paths("{highlight: true, tooltips: true, steps: true}"), [(false, "interactive.steps".to_string())]);
        assert_eq!(paths("{flow: true}"), [(false, "interactive.flow".to_string())]);
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: bar\ninteractive: {highlite: true}\n").unwrap_err());
        assert!(e.contains("highlite") && e.contains("highlight"), "{e}");
    }
}
