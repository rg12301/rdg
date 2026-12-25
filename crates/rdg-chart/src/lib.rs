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
    match payload.kind()? {
        ChartKind::Bar => Ok(bar::layout(payload, &ctx)),
        ChartKind::Line => Ok(line::layout(payload, &ctx, false)),
        ChartKind::Area => Ok(line::layout(payload, &ctx, true)),
        kind @ (ChartKind::Pie | ChartKind::Donut) => Ok(pie::layout(payload, kind, &ctx)),
        ChartKind::Mindmap => Ok(mindmap::layout(payload, &ctx)),
        ChartKind::Gantt => Ok(gantt::layout(payload, &ctx)),
        ChartKind::Timeline => Ok(timeline::layout(payload, &ctx)),
        ChartKind::Sankey => Ok(sankey::layout(payload, &ctx)),
        ChartKind::Heatmap => Ok(heatmap::layout(payload, &ctx)),
        ChartKind::Treemap => Ok(treemap::layout(payload, &ctx)),
        ChartKind::Scatter => Ok(scatter::layout(payload, &ctx)),
        ChartKind::Quadrant => Ok(quadrant::layout(payload, &ctx)),
        ChartKind::Tree => Ok(tree::layout(payload, &ctx)),
        ChartKind::Gitgraph => Ok(gitgraph::layout(payload, &ctx)),
        ChartKind::Venn => Ok(venn::layout(payload, &ctx)),
        ChartKind::Radar => Ok(radar::layout(payload, &ctx)),
        ChartKind::Histogram => Ok(histogram::layout(payload, &ctx)),
        ChartKind::Waterfall => Ok(waterfall::layout(payload, &ctx)),
        ChartKind::Funnel => Ok(funnel::layout(payload, &ctx)),
        ChartKind::Kanban => Ok(kanban::layout(payload, &ctx)),
        ChartKind::Journey => Ok(journey::layout(payload, &ctx)),
    }
}
