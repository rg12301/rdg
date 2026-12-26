//! Chart payloads: data-driven kinds (`bar`, …) that have no nodes or edges.
//!
//! A chart is laid out from its data, not from a graph, so it has its own payload. The
//! header fields (`diagram_type`, `title`, `description`, `theme`, `legend`, `canvas`)
//! are spelled and aliased exactly as in [`crate::DiagramPayload`].

use anyhow::Result;
use serde::de::{self, Deserializer, Visitor};
use serde::Deserialize;

use crate::{CanvasConfig, Interactive};

/// The `diagram_type` values that make a payload a chart.
pub const CHART_KINDS: &[&str] = &["bar", "column", "line", "area", "pie", "donut", "mindmap", "gantt", "timeline", "sankey", "heatmap", "treemap", "scatter", "bubble", "quadrant", "tree", "orgchart", "gitgraph", "venn", "radar", "histogram", "waterfall", "funnel", "kanban", "journey"];

/// The chart kinds rdg draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartKind {
    /// Bars or columns, grouped or stacked.
    Bar,
    /// Lines over a time, number or category x axis.
    Line,
    /// Areas filled down to zero, overlapping or stacked.
    Area,
    /// Slices of one whole.
    Pie,
    /// A pie with a hole, the total in the middle.
    Donut,
    /// A central topic with branches, a two-sided tidy tree.
    Mindmap,
    /// Tasks as bars on a calendar, grouped in sections, with dependencies.
    Gantt,
    /// Dated events and periods along one time axis.
    Timeline,
    /// Flows between stages, bands as wide as their values.
    Sankey,
    /// A matrix of values, each cell coloured by its value.
    Heatmap,
    /// Nested rectangles, each as big as its value.
    Treemap,
    /// Points on two numeric axes; bubbles when points carry `size`.
    Scatter,
    /// Points on a square split into four named quadrants.
    Quadrant,
    /// A top-down hierarchy of cards (an org chart, a file tree), elbow connectors.
    Tree,
    /// Commits on branch lanes along time, with branch-offs and merges.
    Gitgraph,
    /// Two or three sets as overlapping circles, sized by their counts when given.
    Venn,
    /// Series as closed polygons over spokes from one centre (a spider chart).
    Radar,
    /// Raw numbers counted into bins on round edges, bars that touch.
    Histogram,
    /// Changes floating from a running total, totals standing on zero.
    Waterfall,
    /// Stages narrowing from the first, bars centred on one axis.
    Funnel,
    /// Cards stacked in equal columns (a sprint board), with work-in-progress limits.
    Kanban,
    /// Steps of a user journey left to right under section bands, a 1–5 score track.
    Journey,
}

/// True when the YAML names a chart kind in `diagram_type` (or its aliases `type`,
/// `kind`). Reads nothing else, so a malformed chart still reaches the chart parser and
/// its own error messages.
pub fn is_chart_kind(yaml: &str) -> bool {
    let Ok(serde_yaml::Value::Mapping(m)) = serde_yaml::from_str::<serde_yaml::Value>(yaml) else {
        return false;
    };
    ["diagram_type", "type", "kind"]
        .iter()
        .filter_map(|k| m.get(*k).and_then(serde_yaml::Value::as_str))
        .any(|v| CHART_KINDS.contains(&v.trim().to_ascii_lowercase().as_str()))
}

/// Root of a chart payload.
///
/// ```yaml
/// diagram_type: bar
/// title: Revenue by quarter
/// categories: [Q1, Q2, Q3, Q4]
/// series:
///   - {name: "2025", values: [12, 15, 14, 19]}
/// ```
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartPayload {
    /// The chart kind: `bar` (or `column`, the same vertical bars), `pie` or `donut`.
    #[serde(alias = "type", alias = "kind")]
    pub diagram_type: String,
    #[serde(default, alias = "name")]
    pub title: Option<String>,
    #[serde(default, alias = "subtitle", alias = "desc")]
    pub description: Option<String>,
    /// Theme name or `{extends: <name>, …overrides}`, as for diagrams.
    #[serde(default)]
    pub theme: Option<serde_yaml::Value>,
    /// Draw the series legend (default: when there are two or more series).
    #[serde(default)]
    pub legend: Option<bool>,
    #[serde(default)]
    pub canvas: Option<CanvasConfig>,
    /// Interactive effects in the SVG output (docs section 305), as for diagrams: `true`
    /// for `highlight` and `tooltips`. `steps` and `flow` mean nothing on a chart, so
    /// `true` leaves `steps` off and either one on was written out.
    #[serde(default, deserialize_with = "chart_interactive")]
    pub interactive: Option<Interactive>,
    /// Category labels along the category axis, in order.
    #[serde(default, deserialize_with = "scalar_labels")]
    pub categories: Vec<String>,
    /// The series, each with one value per category (or its own `points`).
    #[serde(default, alias = "datasets")]
    pub series: Vec<SeriesDef>,
    /// One series in short form: an ordered map of category → value.
    #[serde(default)]
    pub data: Option<serde_yaml::Mapping>,
    /// Pie and donut: the slices in long form, each with its own colour.
    #[serde(default)]
    pub slices: Vec<SliceDef>,
    /// Donut: the big text in the hole (default: the formatted total; `""` for none).
    #[serde(default)]
    pub center: Option<String>,
    /// Donut: small text under `center`.
    #[serde(default)]
    pub center_label: Option<String>,
    /// Pie and donut: keep this many slices and fold the rest into "Other".
    #[serde(default)]
    pub other: Option<usize>,
    #[serde(default)]
    pub stack: Stack,
    /// Which way the chart runs, spelled as a diagram's `direction`: `tb` or `lr`.
    /// Bars: columns (`tb`, default) or horizontal bars (`lr`); a timeline and a git
    /// graph: time left to right (`lr`, default) or top to bottom (`tb`). Unset, each
    /// kind takes its own default. `orientation` is the older name of the key.
    #[serde(default, rename = "direction", alias = "orientation")]
    pub orientation: Option<Orientation>,
    /// Order (default: author order for bars, largest first for pies).
    #[serde(default)]
    pub sort: Option<Sort>,
    /// Value labels at the bar ends: `auto` (one series, at most 12 bars), `true`, `false`.
    /// Heatmaps: the value in each cell. Scatter: point labels (`auto`: where they fit).
    #[serde(default)]
    pub labels: Labels,
    /// Line and area charts: a dot at every point: `auto` (at most 12 points per
    /// series), `true`, `false`.
    #[serde(default)]
    pub markers: Labels,
    /// The category axis (scatter and quadrant: the horizontal value axis).
    #[serde(default)]
    pub x: Option<AxisDef>,
    /// The value axis (also for horizontal bars).
    #[serde(default)]
    pub y: Option<AxisDef>,
    /// Scatter: a least-squares line per series.
    #[serde(default)]
    pub trend: bool,
    /// Scatter: the bubble size channel (`title`, `max`, `format`).
    #[serde(default)]
    pub size: Option<AxisDef>,
    /// Quadrant: the labelled points; scatter: one unnamed series (instead of `series`).
    #[serde(default)]
    pub points: Option<Vec<PointDef>>,
    /// Quadrant: where the dividers cross (default: the middle of each axis).
    #[serde(default)]
    pub split: Option<SplitDef>,
    /// Quadrant: the four quadrants' names.
    #[serde(default)]
    pub quadrants: Option<QuadrantNames>,
    /// Quadrant: numeric ticks on both axes (default: only the `low` / `high` words).
    #[serde(default)]
    pub ticks: bool,
    /// Mindmaps: the central topic, its branches nested under `children`.
    #[serde(default)]
    pub root: Option<MindmapNode>,
    /// Mindmaps: which sides the first-level branches take.
    #[serde(default)]
    pub layout: Option<MindmapLayout>,
    /// Gantt: the date of the dashed "Today" line (never read from the clock).
    #[serde(default, deserialize_with = "opt_scalar")]
    pub today: Option<String>,
    /// Gantt: shade Saturdays and Sundays.
    #[serde(default)]
    pub weekends: bool,
    /// Gantt: the tasks, grouped into named sections. Journey: the steps, likewise.
    #[serde(default)]
    pub sections: Vec<GanttSection>,
    /// Gantt: the tasks as one list, each naming its `section` (or none).
    #[serde(default)]
    pub tasks: Vec<TaskDef>,
    /// Timeline: the events and periods, in any order.
    #[serde(default)]
    pub events: Vec<EventDef>,
    /// Sankey: the flows, each from one node to another.
    #[serde(default)]
    pub links: Vec<SankeyLink>,
    /// Sankey: nodes declared to fix their order in a column, their labels and colours.
    #[serde(default)]
    pub nodes: Vec<SankeyNode>,
    /// Sankey: which column a node takes.
    #[serde(default)]
    pub align: Option<SankeyAlign>,
    /// Sankey: which end's colour a band takes.
    #[serde(default)]
    pub link_color: Option<LinkColor>,
    /// Sankey and treemaps: written after every value in the labels (`users`).
    #[serde(default)]
    pub units: Option<String>,
    /// Heatmaps: the row labels, top to bottom.
    #[serde(default, deserialize_with = "scalar_labels")]
    pub rows: Vec<String>,
    /// Heatmaps: the column labels, left to right (a label each). Kanban: the columns,
    /// each a `name` with its `cards` (a bare label is an empty column).
    #[serde(default)]
    pub columns: Vec<ColumnDef>,
    /// Heatmaps: one list per row, one value per column; `null` is a cell with no data.
    /// Histograms: the raw numbers, one flat list (read as a single row).
    #[serde(default, deserialize_with = "rows_or_list")]
    pub values: Vec<Vec<Option<f64>>>,
    /// Heatmaps: how values map to colour.
    #[serde(default)]
    pub scale: ColorScale,
    /// Heatmaps, `scale: diverging`: the value drawn in the neutral colour (default 0).
    #[serde(default)]
    pub midpoint: Option<f64>,
    /// Heatmaps: the low end of the colour domain (default: the data's, made round).
    #[serde(default)]
    pub min: Option<f64>,
    /// Heatmaps: the high end of the colour domain. Radar: the value at the rim.
    #[serde(default)]
    pub max: Option<f64>,
    /// Heatmaps and treemaps: how cell values (and legend ticks) are written.
    #[serde(default)]
    pub format: Option<NumberFormat>,
    /// Heatmaps: the colour legend's title (what a cell's value measures).
    #[serde(default)]
    pub legend_title: Option<String>,
    /// Treemaps: the top-level items, each a leaf with a `value` or a parent of
    /// `children` (mindmap topics with a value).
    #[serde(default)]
    pub items: Vec<MindmapNode>,
    /// Treemaps: how many levels are drawn (default: all, at most 3).
    #[serde(default)]
    pub depth: Option<usize>,
    /// Trees: the nodes as one flat list, each naming its `parent` (instead of `root`).
    #[serde(default)]
    pub people: Vec<PersonDef>,
    /// Trees: each top-level branch in its palette colour (default: one neutral card).
    #[serde(default)]
    pub branch_colors: bool,
    /// Git graphs: the history, oldest first: commits, merges and cherry-picks.
    #[serde(default)]
    pub commits: Vec<CommitDef>,
    /// Venn: the two or three sets, each a circle.
    #[serde(default)]
    pub sets: Vec<VennSet>,
    /// Venn: what two or three sets share.
    #[serde(default)]
    pub overlaps: Vec<VennOverlap>,
    /// Radar: the spokes, clockwise from 12 o'clock.
    #[serde(default)]
    pub axes: Vec<RadarAxis>,
    /// Histograms: about this many bins, on round edges (default: Sturges' rule).
    #[serde(default)]
    pub bins: Option<usize>,
    /// Histograms: the width of every bin (instead of `bins`).
    #[serde(default)]
    pub bin_width: Option<f64>,
    /// Waterfalls: the steps, each a change or a `total`. Funnels: the stages (long form).
    #[serde(default)]
    pub steps: Vec<StepDef>,
}

/// One radar spoke: its name, and its own value at the rim when it has its own scale.
/// Written as a name, or `{name, max}`.
#[derive(Debug, Clone, PartialEq)]
pub struct RadarAxis {
    pub name: String,
    pub max: Option<f64>,
}

impl<'de> Deserialize<'de> for RadarAxis {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Long {
            #[serde(alias = "label", deserialize_with = "scalar_label")]
            name: String,
            #[serde(default)]
            max: Option<f64>,
        }
        match serde_yaml::Value::deserialize(d)? {
            v @ serde_yaml::Value::Mapping(_) => serde_yaml::from_value::<Long>(v).map(|l| RadarAxis { name: l.name, max: l.max }).map_err(de::Error::custom),
            v => Ok(RadarAxis { name: scalar_text(&v)?, max: None }),
        }
    }
}

/// One waterfall step (a change, or a total of the changes before it) or funnel stage.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepDef {
    #[serde(alias = "name", deserialize_with = "scalar_label")]
    pub label: String,
    /// The change (a waterfall total's: optional, checked against the running total).
    #[serde(default)]
    pub value: Option<f64>,
    /// Waterfalls: a bar from zero to the running total.
    #[serde(default)]
    pub total: bool,
}

/// One node of a tree in the flat form: an `id`, its `label` and the `parent` it
/// reports to (none for the top node).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersonDef {
    /// What `parent` names it by (default: the label).
    #[serde(default, deserialize_with = "opt_scalar")]
    pub id: Option<String>,
    #[serde(alias = "role", alias = "title", deserialize_with = "scalar_label")]
    pub label: String,
    /// A second, muted line under the label (a person's name under the role).
    #[serde(default, deserialize_with = "opt_scalar")]
    pub detail: Option<String>,
    #[serde(default, alias = "manager", alias = "reports_to", deserialize_with = "opt_scalar")]
    pub parent: Option<String>,
    /// Card colour of its branch (honoured when the theme allows custom colours).
    #[serde(default, alias = "colour")]
    pub color: Option<String>,
}

/// One venn set: a map, or a plain label when it has no size.
#[derive(Debug, Clone, PartialEq)]
pub struct VennSet {
    /// What `overlaps` name it by (default: the label).
    pub id: String,
    pub label: String,
    /// How many items it holds; every set has one (area-proportional) or none (the
    /// classic symmetric drawing).
    pub size: Option<f64>,
    /// Fill colour (honoured when the theme allows custom colours).
    pub color: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VennSetDef {
    #[serde(default, deserialize_with = "opt_scalar")]
    id: Option<String>,
    #[serde(default, alias = "name", deserialize_with = "opt_scalar")]
    label: Option<String>,
    #[serde(default, alias = "value")]
    size: Option<f64>,
    #[serde(default, alias = "colour")]
    color: Option<String>,
}

impl<'de> Deserialize<'de> for VennSet {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let v = serde_yaml::Value::deserialize(d)?;
        if !v.is_mapping() {
            let label = scalar_text(&v)?;
            return Ok(VennSet { id: label.clone(), label, size: None, color: None });
        }
        let s: VennSetDef = serde_yaml::from_value(v).map_err(de::Error::custom)?;
        let (id, label) = match (s.id, s.label) {
            (Some(id), Some(label)) => (id, label),
            (Some(one), None) | (None, Some(one)) => (one.clone(), one),
            (None, None) => return Err(de::Error::custom("a set needs an `id` or a `label`")),
        };
        Ok(VennSet { id, label, size: s.size, color: s.color })
    }
}

/// The items two or three venn sets share.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VennOverlap {
    /// The ids of the sets that share them (two or three).
    #[serde(deserialize_with = "scalar_labels")]
    pub sets: Vec<String>,
    /// How many items all of `sets` share (those shared with a third set included).
    #[serde(default, alias = "value")]
    pub size: Option<f64>,
    /// Text in the region (with the size under it, when given).
    #[serde(default, alias = "name", deserialize_with = "opt_scalar")]
    pub label: Option<String>,
}

/// One sankey flow.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SankeyLink {
    #[serde(alias = "source", deserialize_with = "scalar_label")]
    pub from: String,
    #[serde(alias = "target", deserialize_with = "scalar_label")]
    pub to: String,
    pub value: f64,
}

/// One declared sankey node: a map, or a plain id when only its place matters.
#[derive(Debug, Clone, PartialEq)]
pub struct SankeyNode {
    pub id: String,
    /// Shown instead of the id.
    pub label: Option<String>,
    /// Fill colour (honoured when the theme allows custom colours).
    pub color: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SankeyNodeDef {
    #[serde(alias = "name", deserialize_with = "scalar_label")]
    id: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default, alias = "colour")]
    color: Option<String>,
}

impl<'de> Deserialize<'de> for SankeyNode {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let v = serde_yaml::Value::deserialize(d)?;
        if v.is_mapping() {
            let n: SankeyNodeDef = serde_yaml::from_value(v).map_err(de::Error::custom)?;
            return Ok(SankeyNode { id: n.id, label: n.label, color: n.color });
        }
        Ok(SankeyNode { id: scalar_text(&v)?, label: None, color: None })
    }
}

/// Which column a sankey node takes (d3-sankey's node alignments).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SankeyAlign {
    /// Its longest path from a source; every sink in the last column.
    #[default]
    Justify,
    /// Its longest path from a source.
    Left,
    /// Its longest path to a sink, counted from the last column.
    Right,
    /// Its longest path from a source, but a source sits just before its nearest target.
    Center,
}

/// Which colour a sankey band takes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkColor {
    /// Its source node's.
    #[default]
    Source,
    /// Its target node's.
    Target,
    /// The theme's neutral grey.
    Neutral,
}

/// How a heatmap maps values to colour.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorScale {
    /// One hue, light (low) to dark (high): magnitude.
    #[default]
    Sequential,
    /// Two hues either side of a neutral `midpoint`: above or below a baseline.
    Diverging,
}

/// One mindmap topic (or treemap item): a label and its sub-topics. Written as a map,
/// or as a plain label when it has no children (`children: [Blog, Video]`).
#[derive(Debug, Clone, PartialEq)]
pub struct MindmapNode {
    pub label: String,
    pub children: Vec<MindmapNode>,
    /// Colour of this topic's branch (honoured when the theme allows custom colours).
    pub color: Option<String>,
    /// Treemaps: the item's size (a parent's is the sum of its children's).
    pub value: Option<f64>,
    /// Trees: a second, muted line under the label (a person's name under the role).
    pub detail: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MindmapNodeDef {
    #[serde(alias = "text", alias = "name", deserialize_with = "scalar_label")]
    label: String,
    #[serde(default)]
    children: Vec<MindmapNode>,
    #[serde(default, alias = "colour")]
    color: Option<String>,
    #[serde(default)]
    value: Option<f64>,
    #[serde(default, deserialize_with = "opt_scalar")]
    detail: Option<String>,
}

impl<'de> Deserialize<'de> for MindmapNode {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let v = serde_yaml::Value::deserialize(d)?;
        if v.is_mapping() {
            let n: MindmapNodeDef = serde_yaml::from_value(v).map_err(de::Error::custom)?;
            return Ok(MindmapNode { label: n.label, children: n.children, color: n.color, value: n.value, detail: n.detail });
        }
        Ok(MindmapNode { label: scalar_text(&v)?, children: Vec::new(), color: None, value: None, detail: None })
    }
}

/// Where a mindmap's first-level branches go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MindmapLayout {
    /// Split left and right, leaf counts as equal as author order allows.
    #[default]
    Balanced,
    /// All to the right of the root.
    Right,
}

/// A named group of gantt tasks or of journey steps (each kind refuses the other's).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GanttSection {
    #[serde(alias = "title", deserialize_with = "scalar_label")]
    pub name: String,
    #[serde(default)]
    pub tasks: Vec<TaskDef>,
    /// Journey: the section's steps, left to right.
    #[serde(default)]
    pub steps: Vec<JourneyStep>,
}

/// One step of a user journey: what the user does, how it felt (1 to 5) and who takes
/// part.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JourneyStep {
    #[serde(alias = "name", alias = "task", deserialize_with = "scalar_label")]
    pub label: String,
    /// 1 (bad) to 5 (good); required, checked with the step's path.
    #[serde(default)]
    pub score: Option<f64>,
    /// Who takes part: one name, or a list.
    #[serde(default, alias = "actor", deserialize_with = "one_or_many")]
    pub actors: Vec<String>,
}

/// One heatmap column label, or one kanban column with its cards. A bare label reads as
/// a column with no cards.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnDef {
    pub name: String,
    pub cards: Vec<CardDef>,
    /// Kanban: the work-in-progress limit, shown as `cards / wip`.
    pub wip: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ColumnDefMap {
    #[serde(alias = "title", deserialize_with = "scalar_label")]
    name: String,
    #[serde(default, deserialize_with = "cards")]
    cards: Vec<CardDef>,
    #[serde(default, alias = "limit")]
    wip: Option<f64>,
}

impl<'de> Deserialize<'de> for ColumnDef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let label = |name| ColumnDef { name, cards: Vec::new(), wip: None };
        let map = |c: ColumnDefMap| ColumnDef { name: c.name, cards: c.cards, wip: c.wip };
        d.deserialize_any(MapOrLabel { what: "a column: a label, or {name, cards, wip}", label, map, read: std::marker::PhantomData })
    }
}

/// A mapping read as `M` (through the caller's deserializer, so an error keeps its path
/// and line), or a bare label: `To do` is a column with no cards, `Fix login` a card.
struct MapOrLabel<M, L, F> {
    what: &'static str,
    label: L,
    map: F,
    read: std::marker::PhantomData<fn() -> M>,
}

impl<'de, T, M: Deserialize<'de>, L: FnOnce(String) -> T, F: FnOnce(M) -> T> Visitor<'de> for MapOrLabel<M, L, F> {
    type Value = T;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.what)
    }
    fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<T, E> {
        Ok((self.label)(v.to_string()))
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> std::result::Result<T, E> {
        Ok((self.label)(v.to_string()))
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> std::result::Result<T, E> {
        Ok((self.label)(v.to_string()))
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> std::result::Result<T, E> {
        Ok((self.label)(v.to_string()))
    }
    fn visit_bool<E: de::Error>(self, v: bool) -> std::result::Result<T, E> {
        Ok((self.label)(v.to_string()))
    }
    fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> std::result::Result<T, A::Error> {
        M::deserialize(de::value::MapAccessDeserializer::new(map)).map(self.map)
    }
}

/// One kanban card; a bare label is a card with nothing else.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardDef {
    #[serde(alias = "title", alias = "name", deserialize_with = "scalar_label")]
    pub label: String,
    /// Tag pills: one tag, or a list.
    #[serde(default, alias = "tags", deserialize_with = "one_or_many")]
    pub tag: Vec<String>,
    #[serde(default, alias = "assigned", alias = "owner", deserialize_with = "opt_scalar")]
    pub assignee: Option<String>,
    #[serde(default)]
    pub priority: Option<Priority>,
}

/// A column's cards, each a mapping or a bare label.
fn cards<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<CardDef>, D::Error> {
    struct Card(CardDef);
    impl<'de> Deserialize<'de> for Card {
        fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
            let label = |label| Card(CardDef { label, tag: Vec::new(), assignee: None, priority: None });
            d.deserialize_any(MapOrLabel { what: "a card: a label, or {label, tag, assignee, priority}", label, map: Card, read: std::marker::PhantomData })
        }
    }
    Ok(Vec::<Card>::deserialize(d)?.into_iter().map(|c| c.0).collect())
}

/// A kanban card's priority, drawn as a bar in a status colour and written out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    #[serde(alias = "critical", alias = "highest", alias = "very high", alias = "blocker")]
    Urgent,
    High,
    #[serde(alias = "normal", alias = "med")]
    Medium,
    #[serde(alias = "lowest", alias = "very low", alias = "minor")]
    Low,
}

impl Priority {
    /// The word printed on the card.
    pub fn word(self) -> &'static str {
        match self {
            Priority::Urgent => "Urgent",
            Priority::High => "High",
            Priority::Medium => "Medium",
            Priority::Low => "Low",
        }
    }
}

/// One gantt task (or milestone).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskDef {
    /// What `after` names it by (default: the label, slugged).
    #[serde(default, deserialize_with = "opt_scalar")]
    pub id: Option<String>,
    #[serde(alias = "name", deserialize_with = "scalar_label")]
    pub label: String,
    /// ISO date or date-time.
    #[serde(default, deserialize_with = "opt_scalar")]
    pub start: Option<String>,
    #[serde(default, deserialize_with = "opt_scalar")]
    pub end: Option<String>,
    /// `<n>h`, `<n>d` (calendar days) or `<n>w`.
    #[serde(default, deserialize_with = "opt_scalar")]
    pub duration: Option<String>,
    /// Ids this task starts after (finish to start): one, or a list.
    #[serde(default, deserialize_with = "one_or_many")]
    pub after: Vec<String>,
    /// Percent done, 0 to 100.
    #[serde(default)]
    pub progress: Option<f64>,
    #[serde(default)]
    pub milestone: bool,
    /// The section of a task in the flat `tasks` list.
    #[serde(default, deserialize_with = "opt_scalar")]
    pub section: Option<String>,
}

/// One timeline event: a point at `date`, or a period to `end`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventDef {
    #[serde(alias = "start", deserialize_with = "scalar_label")]
    pub date: String,
    #[serde(default, deserialize_with = "opt_scalar")]
    pub end: Option<String>,
    #[serde(alias = "name", deserialize_with = "scalar_label")]
    pub label: String,
    /// A muted line (wrapped) under the label.
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default, deserialize_with = "opt_scalar")]
    pub section: Option<String>,
}

/// One named series of values.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeriesDef {
    #[serde(default, alias = "label", deserialize_with = "scalar_label")]
    pub name: String,
    /// One value per category; `null` is a gap (NaN here).
    #[serde(default, alias = "data", deserialize_with = "values_with_gaps")]
    pub values: Vec<f64>,
    /// Line, area and scatter charts: points instead of `values`, `[x, y]` or
    /// `{x, y, label, size}`; each kind reads `x` its own way (see [`PointDef`]).
    #[serde(default)]
    pub points: Vec<PointDef>,
    /// Fill colour (honoured when the theme allows custom colours).
    #[serde(default, alias = "colour")]
    pub color: Option<String>,
}

/// One pie or donut slice.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SliceDef {
    #[serde(alias = "name", deserialize_with = "scalar_label")]
    pub label: String,
    pub value: f64,
    /// Fill colour (honoured when the theme allows custom colours).
    #[serde(default, alias = "colour")]
    pub color: Option<String>,
}

/// One axis: its title, an explicit range, the number format.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AxisDef {
    #[serde(default, alias = "label")]
    pub title: Option<String>,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub format: Option<NumberFormat>,
    /// Scatter: a log scale (every value above 0).
    #[serde(default)]
    pub log: bool,
    /// Quadrant: the word at the axis' low end.
    #[serde(default)]
    pub low: Option<String>,
    /// Quadrant: the word at the axis' high end.
    #[serde(default)]
    pub high: Option<String>,
}

/// One point of a line, area, scatter or quadrant chart: `{x, y, label, size, color}`
/// or `[x, y]`. `x` is kept as written (numbers as their text) for each kind to read its
/// own way: line and area take a number or an ISO date, scatter and quadrant a number
/// ([`PointDef::x_number`]). A `null` y is a gap (NaN here).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PointDef {
    pub x: String,
    pub y: f64,
    /// Scatter and quadrant: text beside the point.
    pub label: Option<String>,
    /// Scatter: bubble size, the circle's area proportional to it.
    pub size: Option<f64>,
    /// Scatter and quadrant: fill colour (honoured when the theme allows custom colours).
    pub color: Option<String>,
}

impl PointDef {
    /// `x` read as a number; `None` when it is not one (a date, a word).
    pub fn x_number(&self) -> Option<f64> {
        self.x.parse().ok()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PointMap {
    #[serde(deserialize_with = "scalar_label")]
    x: String,
    #[serde(deserialize_with = "nullable")]
    y: f64,
    #[serde(default, alias = "name", deserialize_with = "optional_label")]
    label: Option<String>,
    #[serde(default)]
    size: Option<f64>,
    #[serde(default, alias = "colour")]
    color: Option<String>,
}

impl<'de> Deserialize<'de> for PointDef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = PointDef;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a point: {x, y, label, size} or [x, y]")
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<PointDef, A::Error> {
                const TWO: &str = "two values, [x, y]";
                let x: serde_yaml::Value = seq.next_element()?.ok_or_else(|| de::Error::invalid_length(0, &TWO))?;
                let y: Option<f64> = seq.next_element()?.ok_or_else(|| de::Error::invalid_length(1, &TWO))?;
                if seq.next_element::<de::IgnoredAny>()?.is_some() {
                    return Err(de::Error::invalid_length(3, &TWO));
                }
                Ok(PointDef { x: scalar_text(&x)?, y: y.unwrap_or(f64::NAN), ..PointDef::default() })
            }
            fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> std::result::Result<PointDef, A::Error> {
                let m = PointMap::deserialize(de::value::MapAccessDeserializer::new(map))?;
                Ok(PointDef { x: m.x, y: m.y, label: m.label, size: m.size, color: m.color })
            }
        }
        d.deserialize_any(V)
    }
}

/// Quadrant divider positions, in data units.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplitDef {
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
}

/// The names written in the four quadrants.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuadrantNames {
    #[serde(default)]
    pub top_left: Option<String>,
    #[serde(default)]
    pub top_right: Option<String>,
    #[serde(default)]
    pub bottom_left: Option<String>,
    #[serde(default)]
    pub bottom_right: Option<String>,
}

/// One git graph entry: a commit on `branch`, a merge (`merge` + `into`) or a
/// cherry-pick. Written as a map, or as a plain message (a commit on the current branch).
/// Which fields go together is checked by the layout, which names the entry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CommitDef {
    /// The branch it lands on (default: the branch of the entry before).
    pub branch: Option<String>,
    /// A new branch's first commit: the branch it starts from.
    pub from: Option<String>,
    pub message: Option<String>,
    /// A short hash or name: shown before the message, named by `cherry_pick`.
    pub id: Option<String>,
    pub tags: Vec<String>,
    pub kind: CommitType,
    /// Makes the entry a merge of this branch's head.
    pub merge: Option<String>,
    /// With `merge`: the branch the merge lands on.
    pub into: Option<String>,
    /// Makes the entry a copy of the commit with this id.
    pub cherry_pick: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommitMap {
    #[serde(default, deserialize_with = "opt_scalar")]
    branch: Option<String>,
    #[serde(default, deserialize_with = "opt_scalar")]
    from: Option<String>,
    #[serde(default, alias = "msg", deserialize_with = "opt_scalar")]
    message: Option<String>,
    #[serde(default, deserialize_with = "opt_scalar")]
    id: Option<String>,
    #[serde(default, alias = "tags", deserialize_with = "one_or_many")]
    tag: Vec<String>,
    #[serde(default, rename = "type")]
    kind: CommitType,
    #[serde(default, deserialize_with = "opt_scalar")]
    merge: Option<String>,
    #[serde(default, deserialize_with = "opt_scalar")]
    into: Option<String>,
    #[serde(default, alias = "cherry-pick", deserialize_with = "opt_scalar")]
    cherry_pick: Option<String>,
}

impl<'de> Deserialize<'de> for CommitDef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let v = serde_yaml::Value::deserialize(d)?;
        if v.is_mapping() {
            let c: CommitMap = serde_yaml::from_value(v).map_err(de::Error::custom)?;
            return Ok(CommitDef { branch: c.branch, from: c.from, message: c.message, id: c.id, tags: c.tag, kind: c.kind, merge: c.merge, into: c.into, cherry_pick: c.cherry_pick });
        }
        Ok(CommitDef { message: Some(scalar_text(&v)?), ..CommitDef::default() })
    }
}

/// How a commit is drawn, as Mermaid's `type`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommitType {
    /// A dot.
    #[default]
    #[serde(alias = "NORMAL")]
    Normal,
    /// A square: a commit to notice.
    #[serde(alias = "HIGHLIGHT")]
    Highlight,
    /// A crossed dot: a revert.
    #[serde(alias = "REVERSE")]
    Reverse,
}

/// How tick and value numbers are written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub enum NumberFormat {
    /// Thousands separators under 10,000, compact SI (10K, 2.5M, 1.2B) at or above.
    #[default]
    #[serde(rename = "auto")]
    Auto,
    /// Always compact SI.
    #[serde(rename = "~s", alias = "s", alias = "si")]
    Si,
    /// Always in full, with thousands separators.
    #[serde(rename = ",", alias = "full", alias = ",d")]
    Full,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stack {
    /// Series side by side in each category.
    #[default]
    #[serde(alias = "grouped")]
    None,
    /// Series on top of each other.
    Stacked,
    /// Stacked, each category normalised to 100%.
    Percent,
}

/// A chart's `direction`: `tb` ([`Orientation::Vertical`]) or `lr`
/// ([`Orientation::Horizontal`]), read with every word a diagram's `direction` takes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Orientation {
    #[default]
    Vertical,
    Horizontal,
}

impl Orientation {
    /// The direction `word` names, in any case: `tb` or `lr`, or one of the older words
    /// (`vertical`, `horizontal`, `td`, `top_to_bottom`, `left_to_right`, `v`, `h`).
    pub fn from_word(word: &str) -> Option<Self> {
        match word.trim().to_ascii_lowercase().as_str() {
            "tb" | "td" | "top_to_bottom" | "vertical" | "v" => Some(Self::Vertical),
            "lr" | "left_to_right" | "horizontal" | "h" => Some(Self::Horizontal),
            _ => None,
        }
    }

    /// The canonical spelling: `tb` or `lr`.
    pub fn word(self) -> &'static str {
        match self {
            Self::Vertical => "tb",
            Self::Horizontal => "lr",
        }
    }
}

impl<'de> Deserialize<'de> for Orientation {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let word = String::deserialize(d)?;
        // The place is named here: serde gives a custom error none.
        Self::from_word(&word).ok_or_else(|| de::Error::custom(format!("direction: unknown direction `{word}`, expected `tb` or `lr`")))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    /// Author order.
    #[default]
    None,
    Asc,
    Desc,
}

/// Value labels: `auto`, `true` or `false`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Labels {
    #[default]
    Auto,
    On,
    Off,
}

impl<'de> Deserialize<'de> for Labels {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = Labels;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("auto, true or false")
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> std::result::Result<Labels, E> {
                Ok(if v { Labels::On } else { Labels::Off })
            }
            fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<Labels, E> {
                match v {
                    "auto" => Ok(Labels::Auto),
                    "true" | "on" => Ok(Labels::On),
                    "false" | "off" => Ok(Labels::Off),
                    other => Err(E::unknown_variant(other, &["auto", "true", "false"])),
                }
            }
        }
        d.deserialize_any(V)
    }
}

/// A scalar (string, number, bool) as label text: `2024` is a fine category.
fn scalar_text<E: de::Error>(v: &serde_yaml::Value) -> std::result::Result<String, E> {
    match v {
        serde_yaml::Value::String(s) => Ok(s.clone()),
        serde_yaml::Value::Number(n) => Ok(n.to_string()),
        serde_yaml::Value::Bool(b) => Ok(b.to_string()),
        _ => Err(E::custom("expected a label (text or a number)")),
    }
}

fn scalar_label<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    scalar_text(&serde_yaml::Value::deserialize(d)?)
}

/// Numbers, with `null` (a gap in a line) read as NaN.
fn values_with_gaps<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<f64>, D::Error> {
    Ok(Vec::<Option<f64>>::deserialize(d)?.into_iter().map(|v| v.unwrap_or(f64::NAN)).collect())
}

fn optional_label<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<String>, D::Error> {
    scalar_label(d).map(Some)
}

/// A number, with `null` (a gap) read as NaN.
fn nullable<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::NAN))
}

fn opt_scalar<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<String>, D::Error> {
    Option::<serde_yaml::Value>::deserialize(d)?.as_ref().map(scalar_text).transpose()
}

fn chart_interactive<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Interactive>, D::Error> {
    match serde_yaml::Value::deserialize(d)? {
        serde_yaml::Value::Null => Ok(None),
        serde_yaml::Value::Bool(true) => Ok(Some(Interactive { steps: false, ..Interactive::RECOMMENDED })),
        picks => serde_yaml::from_value(picks).map(Some).map_err(de::Error::custom),
    }
}

/// One label or a list of them (`after: spec` or `after: [api, ui]`).
fn one_or_many<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<String>, D::Error> {
    match serde_yaml::Value::deserialize(d)? {
        serde_yaml::Value::Sequence(items) => items.iter().map(scalar_text).collect(),
        serde_yaml::Value::Null => Ok(Vec::new()),
        one => Ok(vec![scalar_text(&one)?]),
    }
}

/// A list of rows, or one flat list of numbers read as a single row (a histogram's).
fn rows_or_list<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<Vec<Option<f64>>>, D::Error> {
    let items = Vec::<serde_yaml::Value>::deserialize(d)?;
    if items.iter().all(serde_yaml::Value::is_sequence) {
        return items.into_iter().map(|row| serde_yaml::from_value(row).map_err(de::Error::custom)).collect();
    }
    if items.iter().any(serde_yaml::Value::is_sequence) {
        return Err(de::Error::custom("`values` is one list of numbers or a list of rows, not both"));
    }
    Ok(vec![items.into_iter().map(|v| serde_yaml::from_value(v).map_err(de::Error::custom)).collect::<std::result::Result<_, _>>()?])
}

fn scalar_labels<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<String>, D::Error> {
    Vec::<serde_yaml::Value>::deserialize(d)?.iter().map(scalar_text).collect()
}

/// serde's "unknown variant `x`, expected one of `a`, `b`" → "did you mean `a`?" when one
/// is close (an enum value typo: `stack: stacke`).
fn unknown_variant_hint(msg: &str) -> Option<String> {
    let (prefix, rest) = msg.split_once("unknown variant `")?;
    let (word, rest) = rest.split_once('`')?;
    let expected: Vec<&str> = rest.split('`').skip(1).step_by(2).collect();
    let best = crate::closest_match(word, expected.iter().copied())?;
    Some(format!("{prefix}unknown value `{word}` — did you mean `{best}`? (one of {})", expected.join(", ")))
}

impl ChartPayload {
    /// Parse a chart payload.
    ///
    /// # Errors
    ///
    /// Malformed YAML, an unknown key or an unknown value (with a "did you mean" when one
    /// is close).
    pub fn from_yaml(input: &str) -> Result<Self> {
        serde_yaml::from_str(input).map_err(|e| {
            let msg = e.to_string();
            let hinted = crate::unknown_field_hint(&msg).or_else(|| unknown_variant_hint(&msg));
            anyhow::anyhow!(hinted.unwrap_or(msg)).context("failed to deserialize YAML chart payload")
        })
    }

    /// The kind this payload draws.
    ///
    /// # Errors
    ///
    /// A `diagram_type` that is not a chart kind.
    pub fn kind(&self) -> Result<ChartKind> {
        match self.diagram_type.trim().to_ascii_lowercase().as_str() {
            "bar" | "column" => Ok(ChartKind::Bar),
            "line" => Ok(ChartKind::Line),
            "area" => Ok(ChartKind::Area),
            "pie" => Ok(ChartKind::Pie),
            "donut" => Ok(ChartKind::Donut),
            "mindmap" => Ok(ChartKind::Mindmap),
            "gantt" => Ok(ChartKind::Gantt),
            "timeline" => Ok(ChartKind::Timeline),
            "sankey" => Ok(ChartKind::Sankey),
            "heatmap" => Ok(ChartKind::Heatmap),
            "treemap" => Ok(ChartKind::Treemap),
            "scatter" | "bubble" => Ok(ChartKind::Scatter),
            "quadrant" => Ok(ChartKind::Quadrant),
            "tree" | "orgchart" => Ok(ChartKind::Tree),
            "gitgraph" => Ok(ChartKind::Gitgraph),
            "venn" => Ok(ChartKind::Venn),
            "radar" => Ok(ChartKind::Radar),
            "histogram" => Ok(ChartKind::Histogram),
            "waterfall" => Ok(ChartKind::Waterfall),
            "funnel" => Ok(ChartKind::Funnel),
            "kanban" => Ok(ChartKind::Kanban),
            "journey" => Ok(ChartKind::Journey),
            other => anyhow::bail!("`{other}` is not a chart kind ({})", CHART_KINDS.join(", ")),
        }
    }
}

/// The chart properties of the JSON schema, spliced into the root `properties`.
const SCHEMA_PROPERTIES: &str = r##"    "categories": {
      "type": "array",
      "items": { "type": ["string", "number"] },
      "description": "Charts: category labels along the category axis, in order"
    },
    "series": {
      "type": "array",
      "description": "Charts: the series (at most the theme palette's length, 8, a scatter's or radar's 3; fold the rest into \"Other\"), each with one value per category (radar: per axis) or its own points",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "anyOf": [{ "required": ["values"] }, { "required": ["points"] }],
        "properties": {
          "name": { "type": ["string", "number"], "description": "Series name, shown in the legend" },
          "values": { "type": "array", "items": { "type": ["number", "null"] }, "description": "One value per category; null is a gap in a line or area" },
          "points": {
            "type": "array",
            "description": "Line, area and scatter charts: points instead of values, [x, y] or {x, y, label, size}; x a number (line and area: or an ISO date, 2026-01-05), y a number (line and area: or null, a gap)",
            "items": { "$ref": "#/definitions/chart_point" }
          },
          "color": { "type": "string", "description": "Fill colour (themes with custom_colors only)" }
        }
      }
    },
    "data": {
      "type": "object",
      "additionalProperties": { "type": "number" },
      "description": "Charts: one series in short form, an ordered map of category label → value (instead of categories + series)"
    },
    "slices": {
      "type": "array",
      "description": "Pie and donut: the slices in long form (instead of data), in author order",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["label", "value"],
        "properties": {
          "label": { "type": ["string", "number"], "description": "Slice name, printed with its percent" },
          "value": { "type": "number", "minimum": 0 },
          "color": { "type": "string", "description": "Fill colour (themes with custom_colors only)" }
        }
      }
    },
    "center": { "type": "string", "description": "Donut: the big text in the hole (default: the formatted total; \"\" for none)" },
    "center_label": { "type": "string", "description": "Donut: small text under the centre text" },
    "other": { "type": "integer", "minimum": 1, "description": "Pie and donut: keep this many slices and fold the rest into \"Other\"" },
    "stack": { "type": "string", "enum": ["none", "grouped", "stacked", "percent"], "default": "none", "description": "Bar and area charts: side by side or overlapping (none), stacked, or stacked to 100% (percent)" },
    "sort": { "type": "string", "enum": ["none", "asc", "desc"], "description": "Bar charts: order categories by their total (default none = author order). Pie and donut: desc (default, largest first) or none" },
    "labels": { "type": ["boolean", "string"], "enum": [true, false, "auto"], "default": "auto", "description": "Bar charts: value labels at the bar ends (auto = one series and at most 12 bars). Pie and donut: name and percent on every slice (false: a legend instead). Heatmaps: the value in each cell (auto = cells at least 24 px and at most 400 of them). Scatter: point labels (auto = where they fit)" },
    "markers": { "type": ["boolean", "string"], "enum": [true, false, "auto"], "default": "auto", "description": "Line and area charts: a dot at every point (auto = at most 12 points per series)" },
    "x": { "$ref": "#/definitions/chart_axis", "description": "Charts: the category (or time) axis: a title only. Scatter and quadrant: the horizontal value axis" },
    "y": { "$ref": "#/definitions/chart_axis", "description": "Charts: the value axis (also for horizontal bars)" },
    "trend": { "type": "boolean", "default": false, "description": "Scatter charts: a dashed least-squares line per series" },
    "size": { "$ref": "#/definitions/chart_axis", "description": "Scatter charts: the bubble size channel (title, max, format)" },
    "points": { "type": "array", "items": { "$ref": "#/definitions/chart_point" }, "description": "Quadrant charts: the labelled points ({label, x, y}). Scatter: one unnamed series (instead of series)" },
    "split": { "type": "object", "additionalProperties": false, "properties": { "x": { "type": "number" }, "y": { "type": "number" } }, "description": "Quadrant charts: where the dividers cross (default: each axis' middle)" },
    "quadrants": { "type": "object", "additionalProperties": false, "properties": { "top_left": { "type": "string" }, "top_right": { "type": "string" }, "bottom_left": { "type": "string" }, "bottom_right": { "type": "string" } }, "description": "Quadrant charts: the four quadrants' names" },
    "ticks": { "type": "boolean", "default": false, "description": "Quadrant charts: numeric ticks on both axes (default: only the low/high words)" },
    "root": { "$ref": "#/definitions/mindmap_node", "description": "Mindmaps: the central topic; first-level branches (at most 8) under `children`. Trees: the top node, its reports under `children`" },
    "layout": { "type": "string", "enum": ["balanced", "right"], "default": "balanced", "description": "Mindmaps: branches split left and right by leaf count (balanced) or all to the right" },
    "today": { "type": ["string", "number"], "description": "Gantt: the date of the dashed Today line (ISO date; never read from the clock)" },
    "weekends": { "type": "boolean", "default": false, "description": "Gantt: shade Saturdays and Sundays" },
    "sections": {
      "type": "array",
      "description": "Gantt: named groups of tasks, in order; each section takes a palette colour. Journey: named groups of steps, left to right",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["name"],
        "properties": {
          "name": { "type": ["string", "number"] },
          "tasks": { "type": "array", "items": { "$ref": "#/definitions/gantt_task" } },
          "steps": {
            "type": "array",
            "description": "Journey: the section's steps, left to right",
            "items": {
              "type": "object",
              "additionalProperties": false,
              "required": ["label", "score"],
              "properties": {
                "label": { "type": ["string", "number"], "description": "What the user does" },
                "score": { "type": "integer", "minimum": 1, "maximum": 5, "description": "How it felt: 1 (bad) to 5 (good), 3 neutral" },
                "actors": { "type": ["string", "array"], "items": { "type": "string" }, "description": "Who takes part (a legend colour each, at most 8)" }
              }
            }
          }
        }
      }
    },
    "tasks": { "type": "array", "items": { "$ref": "#/definitions/gantt_task" }, "description": "Gantt: the tasks as one list (instead of sections), each naming its section" },
    "events": {
      "type": "array",
      "description": "Timeline: dated events (a dot) and periods (a bar, with end), in any order",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["date", "label"],
        "properties": {
          "date": { "type": ["string", "number"], "description": "ISO date or date-time: 2019, 2019-06, 2021-03-14, 2026-03-14T02:05" },
          "end": { "type": ["string", "number"], "description": "Makes the event a period from date to end" },
          "label": { "type": ["string", "number"] },
          "detail": { "type": "string", "description": "A muted line under the label, wrapped" },
          "section": { "type": ["string", "number"], "description": "Groups events by colour; two or more sections get a legend" }
        }
      }
    },
    "links": {
      "type": "array",
      "description": "Sankey: the flows; nodes are named by the links (declare them under `nodes` to fix order, labels or colours)",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["from", "to", "value"],
        "properties": {
          "from": { "type": ["string", "number"], "description": "Source node id" },
          "to": { "type": ["string", "number"], "description": "Target node id; no cycles" },
          "value": { "type": "number", "minimum": 0, "description": "The flow; the band's width" }
        }
      }
    },
    "align": { "type": "string", "enum": ["justify", "left", "right", "center"], "default": "justify", "description": "Sankey: a node's column, d3-sankey's alignments (justify: sinks in the last column)" },
    "link_color": { "type": "string", "enum": ["source", "target", "neutral"], "default": "source", "description": "Sankey: a band takes its source node's colour, its target's, or the neutral grey" },
    "units": { "type": "string", "description": "Sankey and treemaps: written after every value in the labels (users, USD)" },
    "rows": { "type": "array", "items": { "type": ["string", "number"] }, "description": "Heatmaps: row labels, top to bottom" },
    "columns": {
      "type": "array",
      "description": "Heatmaps: column labels, left to right (keep them short: they never rotate). Kanban: the columns, left to right, each a name with its cards",
      "items": {
        "anyOf": [
          { "type": ["string", "number"] },
          {
            "type": "object",
            "additionalProperties": false,
            "required": ["name"],
            "properties": {
              "name": { "type": ["string", "number"], "description": "Kanban: the column's name" },
              "wip": { "type": "integer", "minimum": 1, "description": "Kanban: the work-in-progress limit, shown as cards / wip; over it the header says so" },
              "cards": {
                "type": "array",
                "description": "Kanban: the column's cards, top to bottom",
                "items": {
                  "type": "object",
                  "additionalProperties": false,
                  "required": ["label"],
                  "properties": {
                    "label": { "type": ["string", "number"], "description": "The card's text, wrapped" },
                    "tag": { "type": ["string", "array"], "items": { "type": "string" }, "description": "Tag pill(s), each tag a palette tint" },
                    "assignee": { "type": ["string", "number"], "description": "Who owns it, a muted line" },
                    "priority": { "type": "string", "enum": ["urgent", "high", "medium", "low"], "description": "A bar on the card's left edge in a status colour, and the word" }
                  }
                }
              }
            }
          }
        ]
      }
    },
    "values": { "type": "array", "items": { "anyOf": [{ "type": "array", "items": { "type": ["number", "null"] } }, { "type": "number" }] }, "description": "Heatmaps: one list per row, one value per column; null is a cell with no data (drawn empty and outlined). Histograms: the raw numbers, one flat list" },
    "scale": { "type": "string", "enum": ["sequential", "diverging"], "default": "sequential", "description": "Heatmaps: one hue light to dark (sequential), or two hues either side of a neutral midpoint (diverging)" },
    "midpoint": { "type": "number", "default": 0, "description": "Heatmaps, diverging: the value drawn in the neutral colour" },
    "min": { "type": "number", "description": "Heatmaps: the low end of the colour domain (default: the data's, made round)" },
    "max": { "type": "number", "description": "Heatmaps: the high end of the colour domain (default: the data's, made round). Radar: the value at the rim of every spoke without its own max (default: the data's, made round)" },
    "format": { "type": "string", "enum": ["auto", "~s", "s", "si", ",", "full"], "description": "Heatmaps and treemaps: how cell values (and legend ticks) are written (as an axis `format`)" },
    "legend_title": { "type": "string", "description": "Heatmaps: the colour legend's title" },
    "items": { "type": "array", "items": { "$ref": "#/definitions/treemap_item" }, "description": "Treemaps: the top-level items (at most 8, each a palette colour; fold the rest into \"Other\"), nested under `children`" },
    "depth": { "type": "integer", "minimum": 1, "maximum": 3, "description": "Treemaps: how many levels are drawn (default: all, at most 3); a cell at the last level stands for its whole subtree" },
    "people": {
      "type": "array",
      "description": "Trees: the nodes as one flat list (instead of root), each naming its parent; exactly one has none",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["label"],
        "properties": {
          "id": { "type": ["string", "number"], "description": "What parent names it by (default: the label)" },
          "label": { "type": ["string", "number"], "description": "The card's text (a role); also `role` or `title`" },
          "detail": { "type": ["string", "number"], "description": "A muted second line (a person's name)" },
          "parent": { "type": ["string", "number"], "description": "The id it reports to (also `manager`); none for the top node" },
          "color": { "type": "string", "description": "Its branch's card colour (themes with custom_colors only)" }
        }
      }
    },
    "branch_colors": { "type": "boolean", "default": false, "description": "Trees: tint each top-level branch's cards in its palette colour (default: one neutral card)" },
    "commits": { "type": "array", "items": { "$ref": "#/definitions/git_commit" }, "description": "Git graphs: the history, oldest first; each entry a commit on `branch` (default: the branch of the entry before, main at first), a merge (`merge` + `into`) or a cherry-pick; a new branch starts from `from` (default: the branch of the entry before)" },
    "sets": {
      "type": "array",
      "minItems": 2,
      "maxItems": 3,
      "description": "Venn: the 2 or 3 sets (past 3, circles cannot show every overlap: use an UpSet-style bar chart), each a circle; with sizes on every set the circles are area-proportional, with none the classic symmetric drawing",
      "items": {
        "oneOf": [
          { "type": ["string", "number"], "description": "A set with no size, named by its label" },
          {
            "type": "object",
            "additionalProperties": false,
            "properties": {
              "id": { "type": ["string", "number"], "description": "What overlaps name it by (default: the label)" },
              "label": { "type": ["string", "number"], "description": "Shown outside the circle" },
              "size": { "type": "number", "exclusiveMinimum": 0, "description": "How many items the set holds (the circle's area)" },
              "color": { "type": "string", "description": "Fill colour (themes with custom_colors only)" }
            }
          }
        ]
      }
    },
    "overlaps": {
      "type": "array",
      "description": "Venn: what sets share; a pair not listed shares nothing",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["sets"],
        "properties": {
          "sets": { "type": "array", "minItems": 2, "maxItems": 3, "items": { "type": ["string", "number"] }, "description": "The ids of the sets that share the items" },
          "size": { "type": "number", "minimum": 0, "description": "How many items all of them share (at most each set's size; a pair's includes what the third set shares too)" },
          "label": { "type": ["string", "number"], "description": "Text in the region, over its size" }
        }
      }
    },
    "axes": {
      "type": "array",
      "minItems": 3,
      "description": "Radar: the spokes, clockwise from 12 o'clock (3 to 8 read well); series values follow this order",
      "items": {
        "oneOf": [
          { "type": ["string", "number"], "description": "The spoke's name; it shares the chart's scale" },
          {
            "type": "object",
            "additionalProperties": false,
            "required": ["name"],
            "properties": {
              "name": { "type": ["string", "number"] },
              "max": { "type": "number", "exclusiveMinimum": 0, "description": "This spoke's own value at the rim (its own scale)" }
            }
          }
        ]
      }
    },
    "bins": { "type": "integer", "minimum": 1, "description": "Histograms: about this many bins, on round edges (default: Sturges' rule, ceil(log2 n) + 1)" },
    "bin_width": { "type": "number", "exclusiveMinimum": 0, "description": "Histograms: the width of every bin, edges on its multiples (instead of bins)" },
    "steps": {
      "type": "array",
      "description": "Waterfalls: the steps in order, each a change (+/-) or a total of everything before it. Funnels: the stages, widest first (instead of data)",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["label"],
        "properties": {
          "label": { "type": ["string", "number"] },
          "value": { "type": "number", "description": "The change, or the stage's count; a waterfall total's is optional (it must equal the running total; on the first step it sets the opening balance)" },
          "total": { "type": "boolean", "default": false, "description": "Waterfalls: a bar from zero to the running total, in the neutral colour" }
        }
      }
    },
"##;

const SCHEMA_REQUIRED: &str = r##"  "if": { "properties": { "diagram_type": { "enum": ["bar", "column", "line", "area", "pie", "donut", "gantt", "timeline", "mindmap", "sankey", "heatmap", "treemap", "scatter", "bubble", "quadrant", "tree", "orgchart", "gitgraph", "venn", "radar", "histogram", "waterfall", "funnel", "kanban", "journey"] } }, "required": ["diagram_type"] },
  "then": {
    "allOf": [
      { "if": { "properties": { "diagram_type": { "enum": ["bar", "column"] } } }, "then": { "anyOf": [{ "required": ["categories", "series"] }, { "required": ["data"] }] } },
      { "if": { "properties": { "diagram_type": { "enum": ["line", "area"] } } }, "then": { "anyOf": [{ "required": ["series"] }, { "required": ["data"] }] } },
      { "if": { "properties": { "diagram_type": { "enum": ["pie", "donut"] } } }, "then": { "anyOf": [{ "required": ["data"] }, { "required": ["slices"] }] } },
      { "if": { "properties": { "diagram_type": { "enum": ["mindmap"] } } }, "then": { "required": ["root"] } },
      { "if": { "properties": { "diagram_type": { "enum": ["gantt"] } } }, "then": { "anyOf": [{ "required": ["sections"] }, { "required": ["tasks"] }] } },
      { "if": { "properties": { "diagram_type": { "enum": ["timeline"] } } }, "then": { "required": ["events"] } },
      { "if": { "properties": { "diagram_type": { "enum": ["sankey"] } } }, "then": { "required": ["links"] } },
      { "if": { "properties": { "diagram_type": { "enum": ["heatmap"] } } }, "then": { "required": ["values"] } },
      { "if": { "properties": { "diagram_type": { "enum": ["treemap"] } } }, "then": { "required": ["items"] } },
      { "if": { "properties": { "diagram_type": { "enum": ["scatter", "bubble"] } } }, "then": { "anyOf": [{ "required": ["series"] }, { "required": ["points"] }] } },
      { "if": { "properties": { "diagram_type": { "enum": ["quadrant"] } } }, "then": { "required": ["points"] } },
      { "if": { "properties": { "diagram_type": { "enum": ["tree", "orgchart"] } } }, "then": { "anyOf": [{ "required": ["root"] }, { "required": ["people"] }] } },
      { "if": { "properties": { "diagram_type": { "enum": ["gitgraph"] } } }, "then": { "required": ["commits"] } },
      { "if": { "properties": { "diagram_type": { "enum": ["venn"] } } }, "then": { "required": ["sets"] } },
      { "if": { "properties": { "diagram_type": { "enum": ["radar"] } } }, "then": { "required": ["axes", "series"] } },
      { "if": { "properties": { "diagram_type": { "enum": ["histogram"] } } }, "then": { "required": ["values"] } },
      { "if": { "properties": { "diagram_type": { "enum": ["waterfall"] } } }, "then": { "required": ["steps"] } },
      { "if": { "properties": { "diagram_type": { "enum": ["funnel"] } } }, "then": { "anyOf": [{ "required": ["data"] }, { "required": ["steps"] }] } },
      { "if": { "properties": { "diagram_type": { "enum": ["kanban"] } } }, "then": { "required": ["columns"] } },
      { "if": { "properties": { "diagram_type": { "enum": ["journey"] } } }, "then": { "required": ["sections"] } }
    ]
  },
  "else": { "required": ["nodes", "edges"] },
"##;

const SCHEMA_DEFINITIONS: &str = r##"    "mindmap_node": {
      "oneOf": [
        { "type": ["string", "number"], "description": "A topic with no sub-topics" },
        {
          "type": "object",
          "additionalProperties": false,
          "required": ["label"],
          "properties": {
            "label": { "type": ["string", "number"] },
            "children": { "type": "array", "items": { "$ref": "#/definitions/mindmap_node" } },
            "color": { "type": "string", "description": "Branch colour (themes with custom_colors only)" },
            "detail": { "type": ["string", "number"], "description": "Trees: a muted second line under the label (a person's name)" }
          }
        }
      ]
    },
    "treemap_item": {
      "type": "object",
      "additionalProperties": false,
      "required": ["label"],
      "properties": {
        "label": { "type": ["string", "number"] },
        "value": { "type": "number", "minimum": 0, "description": "The item's size; a leaf needs one, a parent's (optional) must equal its children's sum" },
        "children": { "type": "array", "items": { "$ref": "#/definitions/treemap_item" } },
        "color": { "type": "string", "description": "Top-level items: block colour (themes with custom_colors only)" }
      }
    },
    "chart_axis": {
      "type": "object",
      "additionalProperties": false,
      "properties": {
        "title": { "type": "string" },
        "min": { "type": "number", "description": "Value axis start (bars and areas: at most 0; quadrant: default 0)" },
        "max": { "type": "number", "description": "Value axis end (bars and areas: at least 0; quadrant: default 1)" },
        "format": { "type": "string", "enum": ["auto", "~s", "s", "si", ",", "full"], "description": "auto: 1,234 under 10,000 and 12K above; ~s: always compact; , (full): always in full" },
        "log": { "type": "boolean", "default": false, "description": "Scatter: a log scale (every value above 0)" },
        "low": { "type": "string", "description": "Quadrant: the word at the axis' low end" },
        "high": { "type": "string", "description": "Quadrant: the word at the axis' high end" }
      }
    },
    "chart_point": {
      "oneOf": [
        { "type": "array", "minItems": 2, "maxItems": 2, "items": [{ "type": ["string", "number"] }, { "type": ["number", "null"] }], "description": "[x, y]" },
        {
          "type": "object",
          "additionalProperties": false,
          "required": ["x", "y"],
          "properties": {
            "x": { "type": ["string", "number"], "description": "A number (line and area: or an ISO date)" },
            "y": { "type": ["number", "null"], "description": "A number (line and area: null is a gap)" },
            "label": { "type": ["string", "number"], "description": "Scatter and quadrant: text beside the point (quadrant: required)" },
            "size": { "type": "number", "minimum": 0, "description": "Scatter: bubble size, proportional to the circle's area" },
            "color": { "type": "string", "description": "Scatter and quadrant: fill colour (themes with custom_colors only)" }
          }
        }
      ]
    },
    "gantt_task": {
      "type": "object",
      "additionalProperties": false,
      "required": ["label"],
      "properties": {
        "id": { "type": ["string", "number"], "description": "What after names it by (default: the label, slugged)" },
        "label": { "type": ["string", "number"] },
        "start": { "type": ["string", "number"], "description": "ISO date or date-time (else the latest end of after)" },
        "end": { "type": ["string", "number"], "description": "ISO date or date-time (or give duration)" },
        "duration": { "type": "string", "description": "<n>h, <n>d (calendar days) or <n>w" },
        "after": { "type": ["string", "array"], "items": { "type": "string" }, "description": "Id(s) this task starts after, finish to start" },
        "progress": { "type": "number", "minimum": 0, "maximum": 100, "description": "Percent done" },
        "milestone": { "type": "boolean", "description": "A diamond at the start, no duration" },
        "section": { "type": ["string", "number"], "description": "Flat tasks list: the section" }
      }
    },
    "git_commit": {
      "oneOf": [
        { "type": ["string", "number"], "description": "A commit on the current branch with this message" },
        {
          "type": "object",
          "additionalProperties": false,
          "properties": {
            "branch": { "type": ["string", "number"], "description": "The branch it lands on (default: the branch of the entry before); a new name starts a branch" },
            "from": { "type": ["string", "number"], "description": "A new branch's first commit: the branch it starts from (default: the branch of the entry before)" },
            "message": { "type": ["string", "number"], "description": "Text beside the commit" },
            "id": { "type": ["string", "number"], "description": "A short hash or name, shown muted before the message; what cherry_pick names" },
            "tag": { "type": ["string", "array"], "items": { "type": "string" }, "description": "One tag or a list, drawn as pills" },
            "type": { "type": "string", "enum": ["normal", "highlight", "reverse"], "default": "normal", "description": "As in Mermaid: a dot, a square (highlight) or a crossed dot (reverse)" },
            "merge": { "type": ["string", "number"], "description": "Makes the entry a merge commit of this branch's head" },
            "into": { "type": ["string", "number"], "description": "With merge: the branch the merge lands on (default: the branch of the entry before)" },
            "cherry_pick": { "type": ["string", "number"], "description": "Makes the entry a copy of the commit with this id, on `branch`" }
          }
        }
      ]
    },
"##;

/// The diagram JSON schema with the chart properties added and `nodes`/`edges` required
/// only of non-chart kinds.
pub(crate) fn extend_json_schema(base: &str) -> String {
    const PROPS: &str = "  \"properties\": {\n";
    const REQUIRED: &str = "  \"required\": [\"nodes\", \"edges\"],\n";
    const DEFS: &str = "  \"definitions\": {\n";
    assert!(base.contains(PROPS) && base.contains(REQUIRED) && base.contains(DEFS), "the diagram schema keeps its root anchors");
    base.replacen(PROPS, &format!("{PROPS}{SCHEMA_PROPERTIES}"), 1)
        .replacen(REQUIRED, SCHEMA_REQUIRED, 1)
        .replacen(DEFS, &format!("{DEFS}{SCHEMA_DEFINITIONS}"), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_chart_kind_is_in_the_json_schemas_enums_and_one_branch() {
        // JSON is YAML, and the crate already parses YAML.
        let schema: serde_yaml::Value = serde_yaml::from_str(crate::DiagramPayload::json_schema()).expect("the schema parses");
        let words = |v: &serde_yaml::Value| v.as_sequence().expect("an enum").iter().map(|k| k.as_str().expect("a word").to_owned()).collect::<Vec<_>>();
        let types = words(&schema["properties"]["diagram_type"]["enum"]);
        let charts = words(&schema["if"]["properties"]["diagram_type"]["enum"]);
        // Each kind's required fields: one conditional branch per group of kinds.
        let branches: Vec<Vec<String>> = schema["then"]["allOf"].as_sequence().expect("a branch per kind").iter().map(|b| words(&b["if"]["properties"]["diagram_type"]["enum"])).collect();
        for kind in CHART_KINDS {
            assert!(types.iter().any(|t| t == kind), "diagram_type lacks {kind}: {types:?}");
            assert!(charts.iter().any(|t| t == kind), "the chart branch lacks {kind}: {charts:?}");
            assert_eq!(branches.iter().filter(|b| b.iter().any(|t| t == kind)).count(), 1, "{kind} needs exactly one required-fields branch: {branches:?}");
        }
        let listed = branches.concat();
        assert!(listed.iter().all(|t| CHART_KINDS.contains(&t.as_str())), "a branch names a kind that is not a chart: {listed:?}");
        assert!(types.iter().chain(&charts).chain(&listed).all(|t| t.chars().all(|c| c.is_ascii_lowercase())), "one word per entry: {types:?} {charts:?} {listed:?}");
    }

    #[test]
    fn chart_kinds_are_detected_from_any_type_key() {
        assert!(is_chart_kind("diagram_type: bar\ncategories: [a]\n"));
        assert!(is_chart_kind("type: Column\n"));
        assert!(!is_chart_kind("diagram_type: flowchart\nnodes: []\n"));
        assert!(!is_chart_kind("nodes: [\n"));
    }

    #[test]
    fn a_bar_payload_parses_with_number_categories_and_short_data() {
        let p = ChartPayload::from_yaml("diagram_type: bar\ncategories: [2024, Q2]\nseries: [{name: 2025, values: [1, 2.5]}]\nlabels: true\nstack: grouped\n").unwrap();
        assert_eq!(p.categories, ["2024", "Q2"]);
        assert_eq!(p.series[0].name, "2025");
        assert_eq!(p.labels, Labels::On);
        assert_eq!(p.stack, Stack::None);
        let d = ChartPayload::from_yaml("type: bar\ndata: {b: 2, a: 1}\ny: {format: \"~s\"}\n").unwrap();
        let keys: Vec<&str> = d.data.as_ref().unwrap().keys().filter_map(serde_yaml::Value::as_str).collect();
        assert_eq!(keys, ["b", "a"], "author order is kept");
        assert_eq!(d.y.unwrap().format, Some(NumberFormat::Si));
    }

    #[test]
    fn a_line_payload_reads_gaps_and_points() {
        let p = ChartPayload::from_yaml("diagram_type: line\nmarkers: false\ncategories: [2026-01-05, 2026-01-12]\nseries:\n  - {name: p50, values: [120, null]}\n  - {name: p99, points: [[2026-01-05, 480], [2026-01-12, ~], [3, 1.5]]}\n").unwrap();
        assert_eq!(p.kind().unwrap(), ChartKind::Line);
        assert_eq!(p.markers, Labels::Off);
        assert_eq!(p.categories, ["2026-01-05", "2026-01-12"]);
        assert!(p.series[0].values[0] == 120.0 && p.series[0].values[1].is_nan());
        let pts = &p.series[1].points;
        assert_eq!((pts[0].x.as_str(), pts[0].y, pts[2].x.as_str()), ("2026-01-05", 480.0, "3"));
        assert!(pts[1].y.is_nan() && p.series[1].values.is_empty());
        assert!(is_chart_kind("diagram_type: area\n"));
    }

    #[test]
    fn gantt_and_timeline_payloads_parse() {
        let p = ChartPayload::from_yaml("diagram_type: gantt\ntoday: 2026-03-10\nsections:\n  - name: Build\n    tasks:\n      - {id: api, label: API, start: 2026-03-02, duration: 5d}\n      - {label: Beta, after: api, milestone: true}\n      - {label: UI, after: [api, beta], progress: 40}\n").unwrap();
        assert_eq!(p.kind().unwrap(), ChartKind::Gantt);
        assert_eq!(p.today.as_deref(), Some("2026-03-10"));
        let tasks = &p.sections[0].tasks;
        assert_eq!((tasks[0].id.as_deref(), tasks[0].duration.as_deref()), (Some("api"), Some("5d")));
        assert_eq!(tasks[1].after, ["api"]);
        assert_eq!(tasks[2].after, ["api", "beta"]);
        assert!(tasks[1].milestone && tasks[2].progress == Some(40.0));
        let t = ChartPayload::from_yaml("diagram_type: timeline\ndirection: vertical\nevents:\n  - {date: 2019, label: First}\n  - {date: 2022-01, end: 2022-09, label: Rewrite, section: Eng}\n").unwrap();
        assert_eq!(t.kind().unwrap(), ChartKind::Timeline);
        assert_eq!(t.orientation, Some(Orientation::Vertical));
        assert_eq!((t.events[0].date.as_str(), t.events[1].end.as_deref()), ("2019", Some("2022-09")));
        // One spelling for every kind, a diagram's: `direction: tb | lr`. The older key
        // and words still read.
        for (kind, rest) in [("timeline", "events: [{date: 2019, label: First}]"), ("bar", "data: {a: 1}"), ("gitgraph", "commits: [init]")] {
            let way = |line: &str| ChartPayload::from_yaml(&format!("diagram_type: {kind}\n{line}\n{rest}\n")).map(|p| p.orientation).map_err(|e| format!("{:#}", e.root_cause()));
            for line in ["direction: tb", "direction: TB", "direction: vertical", "orientation: vertical", "orientation: tb", "direction: top_to_bottom"] {
                assert_eq!(way(line), Ok(Some(Orientation::Vertical)), "{kind}: {line}");
            }
            for line in ["direction: lr", "direction: horizontal", "orientation: horizontal", "orientation: lr"] {
                assert_eq!(way(line), Ok(Some(Orientation::Horizontal)), "{kind}: {line}");
            }
            assert_eq!(way("title: none"), Ok(None));
            assert!(way("direction: sideways").unwrap_err().contains("direction: unknown direction `sideways`, expected `tb` or `lr`"), "{:?}", way("direction: sideways"));
        }
        assert_eq!((Orientation::Vertical.word(), Orientation::Horizontal.word()), ("tb", "lr"));
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: gantt\ntasks: [{label: a, durration: 2d}]\n").unwrap_err());
        assert!(e.contains("did you mean `duration`"), "{e}");
    }

    #[test]
    fn a_heatmap_payload_reads_its_matrix_with_nulls() {
        let p = ChartPayload::from_yaml("diagram_type: heatmap\nrows: [Mon, 2]\ncolumns: [\"00\", \"06\"]\nvalues: [[1, null], [2.5, 3]]\nscale: diverging\nmidpoint: 1\nformat: \"~s\"\nlegend_title: Deploys\n").unwrap();
        assert_eq!(p.kind().unwrap(), ChartKind::Heatmap);
        assert_eq!(p.rows, ["Mon", "2"]);
        assert_eq!(p.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["00", "06"]);
        assert_eq!(p.values, [vec![Some(1.0), None], vec![Some(2.5), Some(3.0)]]);
        assert_eq!((p.scale, p.midpoint, p.format), (ColorScale::Diverging, Some(1.0), Some(NumberFormat::Si)));
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: heatmap\nscale: divergng\n").unwrap_err());
        assert!(e.contains("did you mean `diverging`"), "{e}");
    }

    #[test]
    fn a_treemap_payload_reads_nested_items_with_values() {
        let p = ChartPayload::from_yaml("diagram_type: treemap\nunits: $K\ndepth: 2\nitems:\n  - {label: Compute, children: [{label: EC2, value: 40}, Lambda]}\n  - {label: 2026, value: 9, color: \"#257de0\"}\n").unwrap();
        assert_eq!(p.kind().unwrap(), ChartKind::Treemap);
        assert_eq!((p.depth, p.units.as_deref()), (Some(2), Some("$K")));
        let c = &p.items[0].children;
        assert_eq!((c[0].label.as_str(), c[0].value, c[1].value), ("EC2", Some(40.0), None));
        assert_eq!((p.items[1].label.as_str(), p.items[1].value), ("2026", Some(9.0)));
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: treemap\nitems: [{label: a, valu: 1}]\n").unwrap_err());
        assert!(e.contains("did you mean `value`"), "{e}");
    }

    #[test]
    fn a_tree_reads_nested_nodes_with_details_or_a_flat_people_list() {
        let p = ChartPayload::from_yaml("diagram_type: orgchart\nbranch_colors: true\nroot: {label: CEO, detail: Ada, children: [CTO, {label: CFO, detail: 42}]}\n").unwrap();
        assert_eq!(p.kind().unwrap(), ChartKind::Tree);
        let root = p.root.unwrap();
        assert_eq!((root.detail.as_deref(), root.children[0].detail.as_deref(), root.children[1].detail.as_deref()), (Some("Ada"), None, Some("42")));
        assert!(p.branch_colors);
        let q = ChartPayload::from_yaml("type: tree\npeople:\n  - {id: 1, role: CEO, detail: Ada}\n  - {title: CTO, manager: 1}\n").unwrap();
        assert_eq!(q.kind().unwrap(), ChartKind::Tree);
        assert_eq!(q.people[0], PersonDef { id: Some("1".into()), label: "CEO".into(), detail: Some("Ada".into()), parent: None, color: None });
        assert_eq!((q.people[1].label.as_str(), q.people[1].parent.as_deref()), ("CTO", Some("1")));
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: tree\npeople: [{label: a, parnt: b}]\n").unwrap_err());
        assert!(e.contains("did you mean `parent`"), "{e}");
    }

    #[test]
    fn a_venn_payload_reads_sets_in_long_and_short_form() {
        let p = ChartPayload::from_yaml("diagram_type: venn\nsets: [{id: fe, label: Frontend, size: 12}, {label: Backend, size: 15}, 2026]\noverlaps: [{sets: [fe, Backend], size: 5, label: Full-stack}]\n").unwrap();
        assert_eq!(p.kind().unwrap(), ChartKind::Venn);
        assert_eq!(p.sets[0], VennSet { id: "fe".into(), label: "Frontend".into(), size: Some(12.0), color: None });
        assert_eq!((p.sets[1].id.as_str(), p.sets[2].id.as_str(), p.sets[2].size), ("Backend", "2026", None));
        assert_eq!(p.overlaps[0], VennOverlap { sets: vec!["fe".into(), "Backend".into()], size: Some(5.0), label: Some("Full-stack".into()) });
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: venn\nsets: [{label: a, sise: 1}]\n").unwrap_err());
        assert!(e.contains("did you mean `size`"), "{e}");
        assert!(ChartPayload::from_yaml("diagram_type: venn\nsets: [{size: 1}]\n").is_err(), "a set needs an id or a label");
    }

    #[test]
    fn radar_axes_are_names_or_a_name_with_its_own_max() {
        let p = ChartPayload::from_yaml("diagram_type: radar\nmax: 5\naxes: [Speed, 2026, {name: Cost, max: 9000}]\nseries: [{name: A, values: [1, 2, 3000]}]\n").unwrap();
        assert_eq!(p.kind().unwrap(), ChartKind::Radar);
        assert_eq!(p.axes, [RadarAxis { name: "Speed".into(), max: None }, RadarAxis { name: "2026".into(), max: None }, RadarAxis { name: "Cost".into(), max: Some(9000.0) }]);
        assert_eq!(p.max, Some(5.0));
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: radar\naxes: [{name: a, mx: 1}]\n").unwrap_err());
        assert!(e.contains("did you mean `max`"), "{e}");
    }

    #[test]
    fn points_parse_in_long_and_short_form() {
        let p = ChartPayload::from_yaml("diagram_type: scatter\nseries:\n  - name: a\n    points: [{x: 1, y: 2, label: 2024, size: 30}, [3, 4.5]]\nx: {log: true}\n").unwrap();
        assert_eq!(p.kind().unwrap(), ChartKind::Scatter);
        assert_eq!(p.series[0].points[0], PointDef { x: "1".into(), y: 2.0, label: Some("2024".into()), size: Some(30.0), color: None });
        assert_eq!(p.series[0].points[1], PointDef { x: "3".into(), y: 4.5, ..PointDef::default() });
        assert_eq!(p.series[0].points[1].x_number(), Some(3.0));
        assert!(p.x.unwrap().log);
        let q = ChartPayload::from_yaml("type: quadrant\npoints: [{label: SSO, x: 0.2, y: 0.8}]\nsplit: {x: 0.4}\nquadrants: {top_left: Quick wins}\n").unwrap();
        assert_eq!(q.kind().unwrap(), ChartKind::Quadrant);
        assert_eq!(q.split.unwrap().x, Some(0.4));
        assert_eq!(q.points.unwrap()[0].x_number(), Some(0.2));
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: scatter\npoints: [{x: 1, y: 2, lable: a}]\n").unwrap_err());
        assert!(e.contains("did you mean `label`"), "{e}");
        assert!(ChartPayload::from_yaml("diagram_type: scatter\npoints: [[1, 2, 3]]\n").is_err());
        assert!(ChartPayload::from_yaml("diagram_type: scatter\npoints: [{x: 1}]\n").is_err(), "y is required");
    }

    #[test]
    fn git_commits_parse_as_maps_or_plain_messages() {
        let p = ChartPayload::from_yaml("diagram_type: gitGraph\norientation: vertical\ncommits:\n  - init\n  - {branch: develop, from: main, msg: start, id: a1, tags: [v1, latest], type: HIGHLIGHT}\n  - {merge: develop, into: main, tag: v2}\n  - {cherry-pick: a1, branch: main}\n").unwrap();
        assert_eq!(p.kind().unwrap(), ChartKind::Gitgraph);
        assert_eq!(p.orientation, Some(Orientation::Vertical));
        assert_eq!(p.commits[0], CommitDef { message: Some("init".into()), ..CommitDef::default() });
        let c = &p.commits[1];
        assert_eq!((c.branch.as_deref(), c.from.as_deref(), c.message.as_deref(), c.id.as_deref()), (Some("develop"), Some("main"), Some("start"), Some("a1")));
        assert_eq!((c.tags.clone(), c.kind), (vec!["v1".to_string(), "latest".into()], CommitType::Highlight));
        assert_eq!((p.commits[2].merge.as_deref(), p.commits[2].into.as_deref(), p.commits[2].tags.clone()), (Some("develop"), Some("main"), vec!["v2".to_string()]));
        assert_eq!(p.commits[3].cherry_pick.as_deref(), Some("a1"));
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: gitgraph\ncommits: [{brnch: x}]\n").unwrap_err());
        assert!(e.contains("did you mean `branch`"), "{e}");
    }

    #[test]
    fn an_unknown_value_names_the_closest_one() {
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: bar\nstack: stacke\n").unwrap_err());
        assert!(e.contains("did you mean `stacked`"), "{e}");
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: bar\ncategoris: [a]\n").unwrap_err());
        assert!(e.contains("did you mean `categories`"), "{e}");
    }

    #[test]
    fn the_schema_is_one_json_document_with_the_chart_fields() {
        let s = crate::DiagramPayload::json_schema();
        let v: serde_yaml::Value = serde_yaml::from_str(s).expect("the schema parses");
        let props = v.get("properties").unwrap();
        assert!(props.get("categories").is_some() && props.get("nodes").is_some());
        assert!(v.get("definitions").unwrap().get("chart_axis").is_some());
        assert!(v.get("else").is_some() && v.get("required").is_none());
        // YAML accepts what JSON does not: a trailing comma before a closing bracket.
        let squeezed: String = s.split_whitespace().collect();
        assert!(!squeezed.contains(",}") && !squeezed.contains(",]"), "no trailing commas");
    }

    #[test]
    fn values_are_rows_or_one_flat_list_and_steps_read_totals() {
        let p = ChartPayload::from_yaml("diagram_type: histogram
values: [3, 1.5, 4]
bins: 5
").unwrap();
        assert_eq!((p.kind().unwrap(), p.values.clone(), p.bins), (ChartKind::Histogram, vec![vec![Some(3.0), Some(1.5), Some(4.0)]], Some(5)));
        let p = ChartPayload::from_yaml("diagram_type: heatmap
values: [[1, null], [2, 3]]
").unwrap();
        assert_eq!(p.values.len(), 2);
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: histogram
values: [1, [2]]
").unwrap_err());
        assert!(e.contains("not both"), "{e}");
        let p = ChartPayload::from_yaml("diagram_type: waterfall
steps: [{label: Start, value: 10, total: true}, {label: 2026, value: -3}, {name: End, total: true}]
").unwrap();
        assert_eq!(p.kind().unwrap(), ChartKind::Waterfall);
        assert_eq!((p.steps[1].label.as_str(), p.steps[1].value, p.steps[2].value, p.steps[2].total), ("2026", Some(-3.0), None, true));
        assert_eq!(ChartPayload::from_yaml("diagram_type: funnel
data: {Visit: 10}
").unwrap().kind().unwrap(), ChartKind::Funnel);
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: waterfall
steps: [{label: a, totl: true}]
").unwrap_err());
        assert!(e.contains("did you mean `total`"), "{e}");
    }

    #[test]
    fn a_kanban_payload_reads_columns_and_cards_as_maps_or_bare_labels() {
        let p = ChartPayload::from_yaml("diagram_type: kanban\ncolumns:\n  - name: Doing\n    limit: 3\n    cards:\n      - Fix login\n      - {title: Ship, tags: [web, api], owner: Ana, priority: critical}\n  - Done\n").unwrap();
        assert_eq!(p.kind().unwrap(), ChartKind::Kanban);
        assert_eq!((p.columns[0].name.as_str(), p.columns[0].wip, p.columns[1].name.as_str()), ("Doing", Some(3.0), "Done"));
        let c = &p.columns[0].cards;
        assert_eq!((c[0].label.as_str(), c[0].tag.len(), c[0].priority), ("Fix login", 0, None));
        assert_eq!((c[1].tag.clone(), c[1].assignee.as_deref(), c[1].priority), (vec!["web".to_string(), "api".to_string()], Some("Ana"), Some(Priority::Urgent)));
        // A typo deep in a card keeps its path and line, with the hint.
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: kanban\ncolumns:\n  - name: A\n    cards:\n      - {label: x, asignee: Bo}\n").unwrap_err());
        assert!(e.contains("columns[0].cards[0]: unknown field `asignee` (at line 5") && e.contains("did you mean `assignee`"), "{e}");
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: kanban\ncolumns: [{name: A, wipp: 3}]\n").unwrap_err());
        assert!(e.contains("columns[0]: unknown field `wipp`") && e.contains("did you mean `wip`"), "{e}");
    }

    #[test]
    fn journey_steps_share_the_gantt_sections_and_keep_both_hints() {
        let p = ChartPayload::from_yaml("diagram_type: journey\nsections:\n  - name: Sign up\n    steps:\n      - {label: Find it, score: 4, actors: [Admin, IT]}\n      - {task: Pay, score: 2, actor: Admin}\n").unwrap();
        assert_eq!(p.kind().unwrap(), ChartKind::Journey);
        let st = &p.sections[0].steps;
        assert_eq!((st[0].score, st[0].actors.len(), st[1].label.as_str(), st[1].actors.clone()), (Some(4.0), 2, "Pay", vec!["Admin".to_string()]));
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: journey\nsections:\n  - name: A\n    steps: [{label: x, scroe: 3}]\n").unwrap_err());
        assert!(e.contains("sections[0].steps[0]: unknown field `scroe`") && e.contains("did you mean `score`"), "{e}");
        // A gantt's typo still points at `tasks`.
        let e = format!("{:#}", ChartPayload::from_yaml("diagram_type: gantt\nsections:\n  - name: A\n    taks: []\n").unwrap_err());
        assert!(e.contains("did you mean `tasks`"), "{e}");
    }
}
