//! Data-driven chart kinds (`bar`, `line`, `area`, `pie`, `donut`, `mindmap`, `sankey`, `heatmap`, `treemap`, …).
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
mod heatmap;
pub mod labels;
mod line;
mod mindmap;
mod pie;
mod timeline;
mod sankey;
mod treemap;
pub mod scale;
pub mod scene;
pub mod time;

use rdg_render_core::theme::Theme;
use rdg_schema::chart::{ChartKind, ChartPayload};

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

/// Every problem with `payload` drawn in `theme` (which sets the series limit).
pub fn validate(payload: &ChartPayload, theme: &Theme) -> Vec<Issue> {
    match payload.kind() {
        Ok(ChartKind::Bar) => {
            let mut issues = bar::issues(payload, theme.chart.palette.len());
            issues.extend(pie::fields_on_bar(payload));
            issues
        }
        Ok(ChartKind::Line) => line::issues(payload, theme.chart.palette.len(), false),
        Ok(ChartKind::Area) => line::issues(payload, theme.chart.palette.len(), true),
        Ok(kind @ (ChartKind::Pie | ChartKind::Donut)) => pie::issues(payload, kind, theme.chart.palette.len()),
        Ok(ChartKind::Mindmap) => {
            let mut issues = mindmap::issues(payload, theme.chart.palette.len());
            issues.extend(treemap::values_on_mindmap(payload));
            issues
        }
        Ok(ChartKind::Gantt) => gantt::issues(payload, theme.chart.palette.len()),
        Ok(ChartKind::Timeline) => timeline::issues(payload, theme.chart.palette.len()),
        Ok(ChartKind::Sankey) => sankey::issues(payload),
        Ok(ChartKind::Heatmap) => heatmap::issues(payload, &chrome::Ctx::new(theme)),
        Ok(ChartKind::Treemap) => treemap::issues(payload, theme.chart.palette.len()),
        Err(e) => vec![Issue::error("diagram_type", &e.to_string())],
    }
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
    }
}
