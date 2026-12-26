//! Themes: every visual design value — colours, fonts, stroke widths, corner radii,
//! icon sizes, what each node type and edge style looks like — as data, not code.
//!
//! A theme is a YAML document (see `themes/*.yaml` for the built-ins). A diagram picks
//! one by name (`theme: dark`), or extends one and overrides any subset of its values:
//!
//! ```yaml
//! theme:
//!   extends: dark
//!   font: {family: "Inter, sans-serif"}
//!   categories: {security: {stroke: "#f43f5e"}}
//! ```
//!
//! Overrides are merged key by key into the base, and the result is checked strictly —
//! an unknown key is an error naming it, like everywhere else in rdg.
//!
//! **Colour carries meaning.** Nodes belong to a *category* (frontend, backend,
//! database, …); a category owns one hue, used for the node's tint and stroke, its
//! group, and the edges whose style points at it (`async` → the message-bus hue). Black
//! and white themes keep the same categories and tell them apart with glyphs instead.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_yaml::{Mapping, Value};

/// Built-in themes, by name.
pub const BUILTIN: &[(&str, &str)] = &[
    ("light", include_str!("../themes/light.yaml")),
    ("dark", include_str!("../themes/dark.yaml")),
    ("mono-light", include_str!("../themes/mono-light.yaml")),
    ("mono-dark", include_str!("../themes/mono-dark.yaml")),
    ("classic", include_str!("../themes/classic.yaml")),
];

/// The theme used when a diagram names none.
pub const DEFAULT_THEME: &str = "light";

/// Older theme names that still resolve.
fn alias(name: &str) -> &str {
    match name {
        "standard" => "light",
        "bw" | "mono" | "black-white" => "mono-light",
        other => other,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IconStyleName {
    /// Full-colour logos.
    Color,
    /// Single-colour glyphs in the theme's ink.
    Mono,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    /// Theme name (informational).
    pub name: String,
    /// Light or dark surface.
    pub mode: Mode,
    /// Honour colours a diagram sets on nodes, groups and edges (`color:`). Black and
    /// white themes turn this off so their output stays monochrome.
    pub custom_colors: bool,
    pub font: Fonts,
    pub canvas: Canvas,
    pub text: TextColors,
    pub title: Title,
    pub node: NodeStyle,
    pub group: GroupStyle,
    pub edge: EdgeBase,
    pub edge_label: EdgeLabel,
    pub badge: Badge,
    pub icon: IconTheme,
    pub legend: Legend,
    /// Semantic categories, by name.
    pub categories: BTreeMap<String, Category>,
    /// Node `type` → category name. Types not listed use `default_category`.
    pub type_categories: BTreeMap<String, String>,
    pub default_category: String,
    /// `edge_style` → look. Styles not listed use `edge` as is.
    pub edge_styles: BTreeMap<String, EdgeLook>,
    /// Node `type` → shape: `card`, `cylinder`, `ellipse`, `diamond`. Types not listed
    /// are cards. (Flowchart start/end/choice markers keep their own small shapes.)
    pub shapes: BTreeMap<String, String>,
    /// Sequence diagrams: lifelines, activations, notes, fragments, dividers.
    pub sequence: SequenceTheme,
    /// Charts (bar, …): palette, ramps, axes, gridlines, marks, labels, legend.
    pub chart: ChartTheme,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartTheme {
    /// Categorical series colours, in this fixed order (validated for colour-vision
    /// deficiencies as a sequence, so never reordered or cycled). A chart with more
    /// series than slots is an error.
    pub palette: Vec<String>,
    /// Sequential ramp, low to high.
    pub sequential: Vec<String>,
    /// Diverging ramp: low, mid (a neutral grey), high.
    pub diverging: Vec<String>,
    /// The neutral grey of an "Other" slice, outside the palette's order.
    pub other: String,
    /// Hatch marks per series (45°, 135°, both) so identity survives without colour.
    pub hatch: bool,
    /// Distance between hatch lines, px.
    pub hatch_spacing: f64,
    /// Width of a hatch line, px.
    pub hatch_width: f64,
    pub plot: ChartPlot,
    pub axis: ChartAxis,
    pub grid: ChartGrid,
    pub bar: ChartBar,
    pub line: ChartLine,
    pub pie: ChartPie,
    pub gantt: ChartGantt,
    pub timeline: ChartTimeline,
    pub value_label: ChartValueLabel,
    pub legend: ChartLegend,
    pub mindmap: ChartMindmap,
    pub sankey: ChartSankey,
    pub heatmap: ChartHeatmap,
    pub treemap: ChartTreemap,
    pub point: ChartPoint,
    pub quadrant: ChartQuadrant,
    pub tree: ChartTree,
    pub gitgraph: ChartGitgraph,
    pub venn: ChartVenn,
    pub radar: ChartRadar,
    pub waterfall: ChartWaterfall,
    pub funnel: ChartFunnel,
    pub kanban: ChartKanban,
    pub journey: ChartJourney,
}

/// The inner plot area; the canvas grows for the title, legend and axis labels.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartPlot {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartAxis {
    /// The zero baseline.
    pub color: String,
    pub width: f64,
    /// How far a value gridline runs past the plot toward its label, px.
    pub tick_length: f64,
    /// About one value tick per this many px of a horizontal value axis.
    pub tick_spacing_x: f64,
    /// About one value tick per this many px of a vertical value axis.
    pub tick_spacing_y: f64,
    pub label_size: f64,
    pub label_color: String,
    /// Space between an axis label and what it labels, px.
    pub label_gap: f64,
    pub title_size: f64,
    pub title_color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartGrid {
    pub color: String,
    pub width: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartBar {
    /// A guard against slabs, px: a bar fills its band less `padding` but is never
    /// thicker than this, which only charts of three or fewer categories reach.
    pub max_thickness: f64,
    /// Corner radius at the data end (the baseline end stays square), px.
    pub radius: f64,
    /// Surface gap between touching bars and between stack segments, px.
    pub gap: f64,
    /// Share of each category's band left empty between bands (outer padding: half).
    pub padding: f64,
}

/// Line and area charts.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartLine {
    /// Stroke of a line (and of an area's top edge), px.
    pub width: f64,
    /// Radius of a point marker, px.
    pub marker_radius: f64,
    /// Ring in the surface colour around a marker, px.
    pub marker_ring: f64,
    /// `markers: auto` draws them when no series has more points than this.
    pub max_markers: usize,
    /// Fill opacity of an unstacked area (stacked areas are opaque).
    pub area_opacity: f64,
    /// Surface-coloured line between stacked areas, px.
    pub gap: f64,
    /// Steps of space before the first and after the last category of a category x axis.
    pub point_padding: f64,
    /// Series are named at their line ends (instead of a legend) up to this many.
    pub end_labels: usize,
    /// Plot edge to an end label's key mark, px.
    pub end_gap: f64,
    /// Length of an end label's coloured key mark, px.
    pub key_length: f64,
    /// Key mark to its text, px.
    pub key_gap: f64,
    /// Leader from a line's end to its moved label, px.
    pub leader_width: f64,
}

/// Pie and donut charts. Slice labels use the value-label tokens; leaders the axis
/// colour, made to read 3:1; the donut's centre the title and description colours.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartPie {
    /// Outer radius, px.
    pub radius: f64,
    /// A donut's inner radius as a share of the outer one.
    pub inner: f64,
    /// Surface-coloured separator between slices (the wedge's stroke), px.
    pub separator: f64,
    /// How far an outside label's leader reaches past the arc before it bends, px.
    pub elbow: f64,
    /// The leader's shortest horizontal run to its label, px.
    pub run: f64,
    /// Space between a leader's end and its label, px.
    pub label_gap: f64,
    /// Air between two outside labels stacked on one side, px.
    pub label_spacing: f64,
    /// Size of the donut's centre text.
    pub center_size: f64,
    /// Size of the small text under it.
    pub center_label_size: f64,
}

/// Gantt charts. The time axis uses the axis tokens; bars the palette (a slot per
/// section) and the bar radius.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartGantt {
    /// Height of one task row (and of a section's name row), px.
    pub row_height: f64,
    /// A bar's (and a milestone's) height as a share of its row.
    pub bar: f64,
    pub label_size: f64,
    /// Task names, right-aligned against the chart.
    pub label_color: String,
    /// Section names, bold, left of the task names.
    pub section_color: String,
    /// Task names to the chart's left edge, px.
    pub label_gap: f64,
    /// How far task names stand in from their section's name at least, px.
    pub indent: f64,
    /// Fill of every other section's band.
    pub band: String,
    /// Fill of Saturdays and Sundays (`weekends: true`).
    pub weekend: String,
    /// Opacity of the part of a bar not yet done (`progress`).
    pub remainder: f64,
    /// A milestone diamond's fill: the primary ink.
    pub milestone: String,
    /// Dependency arrows: colour, width, head length and the shortest leg, px.
    pub arrow_color: String,
    pub arrow_width: f64,
    pub arrow_head: f64,
    pub arrow_stub: f64,
    /// Surface-coloured margin each side of an arrow where it must cross a mark.
    pub arrow_halo: f64,
    /// The dashed `today` line and its label.
    pub today_color: String,
    pub today_width: f64,
    pub today_dash: String,
}

/// Timelines. The axis uses the axis colour; dots and periods the palette (a slot per
/// section).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartTimeline {
    /// Width of the time axis line, px.
    pub axis_width: f64,
    pub dot_radius: f64,
    /// Ring in the surface colour around a dot, px.
    pub dot_ring: f64,
    /// The line from a dot to its label.
    pub stem_color: String,
    pub stem_width: f64,
    /// The shortest stem: the axis to the nearest labels, px.
    pub stem: f64,
    /// Stem to its text, px.
    pub flag_gap: f64,
    /// Between two label levels, px.
    pub level_gap: f64,
    /// Between two labels on one level (and two periods on one lane), px.
    pub label_spacing: f64,
    pub label_size: f64,
    pub label_color: String,
    /// The date line over each label.
    pub date_size: f64,
    pub date_color: String,
    /// The `detail` lines under it, wrapped at `wrap` characters.
    pub detail_size: f64,
    pub detail_color: String,
    pub wrap: usize,
    /// Thickness of a period's bar, px.
    pub period: f64,
    /// Between period lanes, px.
    pub lane_gap: f64,
    /// A vertical timeline's axis grows to at most this many plot heights to keep each
    /// label within a line of its date.
    pub stretch: f64,
}

/// Scatter and quadrant points, bubbles, their labels and trend lines.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartPoint {
    /// A plain point's radius, px.
    pub radius: f64,
    /// Ring in the surface colour around every point, px, so overlaps stay apart.
    pub ring: f64,
    /// Fill opacity of a plain point.
    pub opacity: f64,
    /// Radius of the largest bubble, px (radius grows with the square root of size).
    pub bubble_max: f64,
    /// Fill opacity of a bubble.
    pub bubble_opacity: f64,
    /// At most this many series (the palette's slots that stay apart all pairwise).
    pub max_series: usize,
    /// Point to label, px.
    pub label_gap: f64,
    /// Trend line width, px, and dash pattern.
    pub trend_width: f64,
    pub trend_dash: String,
}

/// Quadrant charts: the square plot, its tints, dividers and quadrant names.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartQuadrant {
    /// Side of the square plot, px.
    pub size: f64,
    /// Opacity of each quadrant's tint (palette slots 1–4).
    pub tint: f64,
    /// Divider width, px (drawn in the axis colour).
    pub divider_width: f64,
    pub name_size: f64,
    pub name_color: String,
    /// Quadrant name to the plot's edge, px.
    pub name_inset: f64,
}

/// Trees and org charts: cards in one neutral fill (or a tint of their branch's
/// colour), joined by square elbows in a neutral line.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartTree {
    /// A card's neutral fill.
    pub fill: String,
    /// Share of the branch colour in a coloured card (the rest: background).
    pub tint: f64,
    pub radius: f64,
    /// Text inset from a card's sides, px.
    pub padding_x: f64,
    /// Text inset from a card's top and bottom, px.
    pub padding_y: f64,
    /// Least card width, px.
    pub min_width: f64,
    /// A label or detail wider than this goes on two lines, px.
    pub wrap_width: f64,
    pub label_size: f64,
    pub detail_size: f64,
    /// Connector colour and width.
    pub line_color: String,
    pub line_width: f64,
    /// Between a card's bottom and its children's tops, px (the bus runs halfway).
    pub level_gap: f64,
    /// Between cards with one parent, px.
    pub sibling_gap: f64,
    /// Between neighbouring subtrees' deeper cards, px.
    pub cousin_gap: f64,
    /// Stacked leaves: the trunk's inset from the parent's left edge, and again from
    /// the trunk to the leaves, px.
    pub indent: f64,
    /// Between stacked leaves, px.
    pub stack_gap: f64,
    /// A tree wider than this stacks children in columns under their parents, px.
    pub max_width: f64,
    /// In a theme that hatches, a coloured card's strip across its top in the full
    /// colour and its branch's hatch, the text below it, px tall.
    pub band: f64,
}

/// Git graphs: commit dots on branch lanes, the connectors between them, and the labels
/// (branch-name and tag pills, an id, the message) beside each commit. Lines and dots
/// take the branch's palette slot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartGitgraph {
    /// Radius of a commit dot, px (a highlight's square is as wide).
    pub dot: f64,
    /// Ring in the surface colour around a dot, px.
    pub ring: f64,
    /// Width of a branch's line and of every connector, px.
    pub line_width: f64,
    /// Radius of a connector's rounded corner, px.
    pub corner: f64,
    /// Across: between two commits along the time axis at least, px.
    pub commit_gap: f64,
    /// Across: between two lanes at least, px (a lane's labels stand in the gap above it).
    pub lane_gap: f64,
    /// Down: between two lanes, px.
    pub lane_width: f64,
    /// Down: one commit's row, px.
    pub row_height: f64,
    /// A dot to its label, px.
    pub label_gap: f64,
    /// Between two labels on one lane, px.
    pub label_spacing: f64,
    /// Across: messages wrap at this many characters.
    pub wrap: usize,
    pub label_size: f64,
    pub label_color: String,
    /// The muted `id` before a message.
    pub id_color: String,
    /// Branch-name and tag pills: text size, inner padding and the gap after each.
    pub pill_size: f64,
    pub pill_pad_x: f64,
    pub pill_pad_y: f64,
    pub pill_gap: f64,
    /// Share of the branch colour in a branch-name pill (the rest: background).
    pub branch_tint: f64,
    /// A tag pill's fill and text.
    pub tag_fill: String,
    pub tag_color: String,
    /// The dashed line from a cherry-picked commit to its copy.
    pub pick_color: String,
    pub pick_width: f64,
    pub pick_dash: String,
    /// Dash of the lines of branches past the fourth when the theme hatches (its greys
    /// repeat there).
    pub hatch_dash: String,
}

/// Venn diagrams: translucent circles, each outlined in its set's ink over every fill, set
/// names outside them and region labels inside their regions (text in the value-label
/// and axis inks).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartVenn {
    /// Fill opacity of a circle (palette slots 1–3), so overlaps read through.
    pub opacity: f64,
    /// Outline of every circle, px, in its set's colour moved toward the text ink until
    /// it clears 3:1 on the surface (in a theme that hatches, one grey for every set that
    /// clears 3:1 on the surface and on every fill); drawn after every fill, so no fill
    /// covers a rim.
    pub ring: f64,
    /// A set's name (bold) and, under it, its size.
    pub name_size: f64,
    /// A region's label and size.
    pub region_size: f64,
    /// Circle to set name, and region label to its leader's box, px.
    pub gap: f64,
    /// Room a region label keeps from every circle edge, px.
    pub padding: f64,
    /// Dashes of the second and later sets' outlines when the theme hatches, where
    /// greys alone may not tell the sets apart; the first set's outline is solid.
    pub hatch_dashes: Vec<String>,
}

/// Radar charts: spokes from one centre, polygon rings, a polygon per series. Outlines
/// and dots take the line tokens (`line.width`, `marker_radius`, `marker_ring`), tick
/// labels the axis tokens, spoke names the value-label colour.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartRadar {
    /// Centre to rim, px.
    pub radius: f64,
    /// About one ring per this many px of radius.
    pub ring_spacing: f64,
    /// Fill opacity of a series' polygon.
    pub fill_opacity: f64,
    pub label_size: f64,
    /// Rim to a spoke's name, px.
    pub label_gap: f64,
    /// A spoke name wider than this goes on two lines, px.
    pub wrap_width: f64,
    /// A ring value's chip to the reach of a dot on either spoke beside it, px; a chip
    /// with less room is left out.
    pub tick_gap: f64,
}

/// Waterfalls: a change floats from the running total in its direction's colour,
/// a total stands on zero in a neutral one. The pair is the diverging pair's poles,
/// blue for a rise and the accounting red for a fall: polarity, not good or bad.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartWaterfall {
    pub increase: String,
    pub decrease: String,
    pub total: String,
}

/// Funnels: one row per stage, centred bars parted by the bar gap, coloured along the
/// sequential ramp (an ordinal job: darkest first in light themes).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartFunnel {
    /// Row height, px.
    pub row: f64,
    /// Where the first and the last stage sit on the sequential ramp (0 low, 1 high).
    pub first: f64,
    pub last: f64,
    /// The widest stage's width, px: narrower than other charts' plots, so the share
    /// column stays near the bars as they narrow.
    pub width: f64,
    /// Space between the plot and the share column, px.
    pub column_gap: f64,
}

/// Kanban boards: equal columns on a light surface, white cards stacked in them; text
/// in the theme's text inks.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartKanban {
    /// A column's surface.
    pub lane: String,
    pub lane_radius: f64,
    /// A column's width (every column alike), px.
    pub width: f64,
    /// Between columns, px.
    pub gap: f64,
    /// Inset of the header and the cards from a column's edges, px.
    pub padding: f64,
    pub name_size: f64,
    /// The card count (`3 / 4` with a limit).
    pub count_size: f64,
    /// A card's fill.
    pub card: String,
    pub card_radius: f64,
    /// Between stacked cards, px.
    pub card_gap: f64,
    /// Text inset from a card's sides, px.
    pub padding_x: f64,
    /// Text inset from a card's top and bottom, px.
    pub padding_y: f64,
    pub label_size: f64,
    /// The assignee and priority line.
    pub meta_size: f64,
    /// Between a card's rows (tags, label, assignee), px.
    pub row_gap: f64,
    pub tag_size: f64,
    pub tag_height: f64,
    /// Text inset from a tag pill's ends, px.
    pub tag_padding: f64,
    /// Between tag pills, px.
    pub tag_gap: f64,
    /// Share of a tag's palette colour in its pill (the rest: the card).
    pub tag_tint: f64,
    /// The priority bar along a card's left edge.
    pub bar_width: f64,
    /// The bar's inset from the card's left, top and bottom edges, px.
    pub bar_inset: f64,
    pub priority: ChartKanbanPriority,
    /// The fill of a column's "over limit" cue (the status palette's critical).
    pub over: String,
}

/// Priority bar colours: the status palette for the priorities that carry its meaning
/// (urgent critical, high serious, medium warning), a neutral grey for low.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartKanbanPriority {
    pub urgent: String,
    pub high: String,
    pub medium: String,
    pub low: String,
}

/// User journeys: section bands over a score track over step cards; text in the theme's
/// text inks.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartJourney {
    /// One step's column (its card's width), px.
    pub step_width: f64,
    /// Between steps, px.
    pub step_gap: f64,
    /// Between sections, beyond `step_gap`, px.
    pub section_gap: f64,
    /// A section band's fill: neutral, since the palette's colours name the actors.
    pub band: String,
    /// Text inset in a section band, px.
    pub band_padding: f64,
    pub name_size: f64,
    /// Between score levels on the track, px.
    pub level_gap: f64,
    /// Above and below the track, px.
    pub track_gap: f64,
    /// Five colours for scores 1 to 5: a diverging ramp, negative to positive, its
    /// neutral grey at 3.
    pub ramp: Vec<String>,
    pub dot_radius: f64,
    /// The surface-coloured ring around a dot, px.
    pub dot_ring: f64,
    pub score_size: f64,
    /// The line through the scores.
    pub line_color: String,
    pub line_width: f64,
    /// A step card's fill.
    pub card: String,
    pub card_radius: f64,
    pub padding_x: f64,
    pub padding_y: f64,
    pub label_size: f64,
    /// An actor chip's side, px.
    pub chip: f64,
    pub chip_gap: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartValueLabel {
    pub size: f64,
    /// Text colour of a label outside its bar.
    pub color: String,
    /// Space between a bar's end and its label, px.
    pub gap: f64,
    /// A label goes inside a stack segment only with this much room on every side, px.
    pub padding: f64,
    /// Text on a dark fill (inside a segment); whichever of the two contrasts more wins.
    pub on_dark: String,
    /// Text on a light fill.
    pub on_light: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartLegend {
    /// Side of a series swatch, px.
    pub swatch: f64,
    pub radius: f64,
    /// Swatch to text, px.
    pub gap: f64,
    /// Between items, px.
    pub item_gap: f64,
    pub size: f64,
    pub color: String,
}

/// Mindmaps: the root pill (in the primary text ink), first-level topics on a tint of
/// their branch colour, deeper topics on an underline, and the branches between them.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartMindmap {
    pub root: MindmapBox,
    /// First-level topics: bold, on a tint of their branch colour.
    pub branch: MindmapBox,
    /// Deeper topics: plain text over an underline (`padding_y`: text to underline).
    pub topic: MindmapBox,
    /// Share of the branch colour in a first-level topic's tint (the rest: background).
    pub tint: f64,
    /// Branch stroke widths into levels 1, 2, 3…; deeper levels take the last.
    pub stroke_widths: Vec<f64>,
    /// Between one level's column and the next, px.
    pub level_gap: f64,
    /// Between topics with one parent, px.
    pub sibling_gap: f64,
    /// Between neighbouring subtrees' deeper topics, px.
    pub cousin_gap: f64,
    /// Between first-level branches, at every level, px.
    pub branch_gap: f64,
    /// A label wider than this goes on two lines, px.
    pub wrap_width: f64,
}

/// Sankey diagrams: node bars in their palette colour, bands beneath them in a tint of
/// one end's colour, labels in the value-label tokens.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartSankey {
    /// Width of a node bar, px (d3-sankey's `nodeWidth`).
    pub node_width: f64,
    /// Least space between two nodes of a column, px (d3-sankey's `nodePadding`).
    pub node_padding: f64,
    /// Opacity of a band's fill.
    pub link_opacity: f64,
    /// Space between a node and its label, px.
    pub label_gap: f64,
    /// Air between two labels stacked in one column, px.
    pub label_spacing: f64,
    /// When the theme hatches: a band's outline, px, in a grey that clears 3:1 on the
    /// surface (its tint alone may not), over its end's hatch.
    pub link_edge: f64,
}

/// Heatmaps: square cells parted by a surface gap, values printed in the cells that
/// hold them, and a gradient legend over the matrix.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartHeatmap {
    /// Largest cell side, px; a column widens past it only for its label.
    pub max_cell: f64,
    /// Surface gap between cells, px.
    pub gap: f64,
    /// Cell corner radius, px.
    pub radius: f64,
    /// `labels: auto` prints values only in cells at least this big, px…
    pub label_min_cell: f64,
    /// …and only in matrices of at most this many cells.
    pub label_max_cells: usize,
    /// Dash pattern of a no-data cell's outline (drawn like the axis line).
    pub empty_dash: String,
    /// Gradient legend bar, px.
    pub legend_width: f64,
    pub legend_height: f64,
    /// Most ticks under the legend bar.
    pub legend_ticks: usize,
    /// Tick mark end to tick label, px.
    pub legend_label_gap: f64,
}

/// Treemaps: cells parted by a surface gap, a parent's name on a header strip in its
/// group's colour, its children under it in a tint of that colour.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartTreemap {
    /// Height of a parent's header strip, px.
    pub header: f64,
    /// Surface gap between cells, px.
    pub gap: f64,
    /// From a cell's edges to its text's start and to its capitals' top, px.
    pub padding: f64,
    /// Leaf labels (name, then value), px.
    pub label_size: f64,
    /// Header names (bold), px.
    pub header_size: f64,
    /// Share of the group colour in a leaf (the rest: background).
    pub leaf_tint: f64,
    /// Share of the group colour in a header below the top level.
    pub inner_tint: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MindmapBox {
    pub size: f64,
    pub bold: bool,
    pub padding_x: f64,
    pub padding_y: f64,
    pub radius: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SequenceTheme {
    /// Minimum gap between neighbouring participant boxes, px.
    pub participant_gap: f64,
    /// Vertical room between consecutive messages, beyond their labels, px.
    pub message_gap: f64,
    /// Repeat each participant's head under the end of its lifeline (not under a
    /// destroyed one's ✕), so the bottom of a long diagram still says whose lines they are:
    /// absent, only when the lifelines are long; `true` always; `false` never.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foot_heads: Option<bool>,
    /// Participant types drawn as a stick figure.
    pub actor_types: Vec<String>,
    pub lifeline: SeqLine,
    pub activation: SeqActivationStyle,
    pub note: SeqNoteStyle,
    pub fragment: SeqFragmentStyle,
    pub divider: SeqLine,
    /// Message styles: in sequence diagrams each overrides the fields it sets of the
    /// `edge_styles` entry of the same name (UML: an async message is a solid line with
    /// an open head, a dashed line is a reply). Kept as written, so `dash: null` (solid)
    /// differs from no `dash` (the edge style's).
    #[serde(default)]
    pub message_styles: BTreeMap<String, Mapping>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeqLine {
    pub color: String,
    pub width: f64,
    /// Dash pattern, e.g. `"6 6"`; null for solid.
    pub dash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeqActivationStyle {
    pub width: f64,
    pub fill: String,
    /// Outline in the participant's category colour (else `stroke`).
    pub category_stroke: bool,
    pub stroke: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeqNoteStyle {
    pub fill: String,
    pub stroke: String,
    pub text: String,
    /// Note text wraps at this many characters.
    pub wrap_chars: usize,
    /// Colours per note kind (`info`, `warning`, `error`, `success`); a kind not listed
    /// here takes a built-in light pastel palette (so every built-in theme that is not
    /// light lists all four), and `note` takes the colours above.
    #[serde(default)]
    pub kinds: std::collections::HashMap<String, NoteKindStyle>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteKindStyle {
    pub fill: String,
    pub stroke: String,
    pub text: String,
}

impl SeqNoteStyle {
    /// `(fill, stroke, text)` for a note of `kind`.
    pub fn colours(&self, kind: &str) -> (String, String, String) {
        if let Some(k) = self.kinds.get(kind) {
            return (k.fill.clone(), k.stroke.clone(), k.text.clone());
        }
        let s = |f: &str, st: &str, t: &str| (f.to_string(), st.to_string(), t.to_string());
        match kind {
            "info" => s("#dbeafe", "#3b82f6", "#1e3a8a"),
            "warning" => s("#fef3c7", "#f59e0b", "#78350f"),
            "error" => s("#fee2e2", "#ef4444", "#7f1d1d"),
            "success" => s("#dcfce7", "#22c55e", "#14532d"),
            _ => (self.fill.clone(), self.stroke.clone(), self.text.clone()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeqFragmentStyle {
    pub stroke: String,
    pub width: f64,
    /// Fill of the keyword tab (`alt`, `loop`, …).
    pub tab_fill: String,
    pub tab_text: String,
    /// Guard text (`[valid token]`).
    pub guard_color: String,
    /// Dash of the `else` / `and` separators.
    pub separator_dash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fonts {
    /// CSS font stack for everything.
    pub family: String,
    /// Font stack for `code` spans.
    pub code_family: String,
    pub title_size: f64,
    pub description_size: f64,
    pub node_title_size: f64,
    pub node_detail_size: f64,
    pub edge_label_size: f64,
    pub group_title_size: f64,
    pub badge_size: f64,
    /// Average glyph width as a fraction of the font size: 0.6 for monospace, 0.55 for a
    /// Helvetica-class sans (a proportional `family` is measured glyph by glyph, wider
    /// or narrower as this is above or below 0.55).
    pub char_width_ratio: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Canvas {
    pub background: String,
    /// Dot grid colour, or null for none (SVG output; draw.io uses its own editor grid).
    pub grid: Option<String>,
    pub grid_spacing: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextColors {
    pub primary: String,
    pub muted: String,
    pub dim: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Title {
    pub color: String,
    pub description_color: String,
    /// The rule under the header band (title, description, legend).
    #[serde(default = "default_rule_color")]
    pub rule_color: String,
}

fn default_rule_color() -> String {
    "#d0d5de".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeStyle {
    /// How a component (service, database, client, …) is drawn in an architecture
    /// diagram: `tile` — a small category-coloured square with the type's glyph and
    /// the caption underneath (colour says what kind, the glyph says what it is, no box
    /// around the text) — or `card`, a box with the text inside. Flowcharts, state
    /// machines, tables and classes always draw boxes.
    pub style: NodeDrawStyle,
    pub corner_radius: f64,
    /// Depth of a database cylinder's elliptical top/bottom cap, px.
    pub cylinder_cap: f64,
    pub stroke_width: f64,
    pub shadow: bool,
    /// Detail lines under the title.
    pub detail_color: String,
    /// Title weight: true = bold.
    pub title_bold: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeDrawStyle {
    Tile,
    Card,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupStyle {
    pub stroke_width: f64,
    /// Dash pattern (e.g. "6 4"), or null for a solid border.
    pub dash: Option<String>,
    /// Opacity of the group's tint (its category's stroke colour), 0–1.
    pub fill_opacity: f64,
    pub corner_radius: f64,
    pub title_uppercase: bool,
    pub title_bold: bool,
    /// Title colour of a group that sets no `text_color` (a category's `text` wins when
    /// it has one): one muted ink, dark enough to read on any group's tint, nested or
    /// coloured, so a caption never takes the border's faint grey or a light hue.
    #[serde(default = "default_group_title_color")]
    pub title_color: String,
    /// Category for groups that don't name one.
    pub default_category: String,
}

fn default_group_title_color() -> String {
    "#525f73".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeBase {
    pub color: String,
    pub width: f64,
    /// draw.io marker name for the arrowhead (SVG draws the matching shape).
    pub head: String,
    pub head_size: f64,
    /// Round the corners of routed edges.
    pub rounded: bool,
    /// Draw a hop where edges cross.
    pub line_jumps: bool,
    /// Stroke of the stretch of a bundle's line its members share (the trunk between
    /// the source and the last branch, or the first join and the target), as a
    /// multiple of the edge's width.
    pub trunk_width: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeLabel {
    pub color: String,
    /// Background behind label text (usually the canvas colour).
    pub background: String,
    /// Draw labels in the colour of their edge instead of `color`.
    pub use_edge_color: bool,
    /// Labels longer than this many characters are wrapped onto two lines (an
    /// explicit `\n` in the label always wins).
    pub wrap_chars: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Badge {
    pub fill: String,
    pub text: String,
    pub radius: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IconTheme {
    /// `color` (full-colour logos) or `mono` (glyphs in `mono_color`).
    pub style: IconStyleName,
    pub mono_color: String,
    /// Icon drawn inside a card, inline before its title, px.
    pub size: f64,
    /// Space between that icon and the title text, px.
    pub gap: f64,
    /// A node drawn *as* its logo (no box), px.
    pub node_size: f64,
    /// The invisible boundary around a logo node's logo that arrows start and end on.
    pub halo: Halo,
    /// Node types drawn as their logo when they have one (e.g. `database` with
    /// `db_type: postgres`). A node's own `display:` wins.
    pub node_types: Vec<String>,
    /// Put the category glyph in cards that have no brand icon.
    pub category_glyphs: bool,
    /// Plate drawn behind a brand logo (an icon node's halo, a tile's badge disc, the
    /// logo before a card or group title), or null for the canvas — dark themes use a
    /// light one so dark brand marks (Rust, Kafka, GitHub, …) stay visible.
    pub backdrop: Option<String>,
    /// The tile a component is drawn as (see `node.style: tile`).
    pub tile: Tile,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tile {
    /// Side of the square, px.
    pub size: f64,
    /// The category glyph's size as a fraction of the tile.
    pub glyph_scale: f64,
    /// Corner radius, px.
    pub radius: f64,
    /// Diameter of the brand badge at the tile's bottom-right corner (a service's
    /// language, a client's product), px; 0 hides badges.
    pub badge_size: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Halo {
    /// `circle` or `square`.
    pub shape: HaloShape,
    /// Gap between the logo and the halo, px.
    pub padding: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HaloShape {
    Circle,
    Square,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Legend {
    /// Draw a legend of the categories and edge styles used (a diagram's `legend:` wins).
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Category {
    /// Legend label.
    pub label: String,
    /// Tint fill; `#rrggbbaa` for transparency.
    pub fill: String,
    pub stroke: String,
    /// Title text colour inside the node (default: theme text).
    #[serde(default)]
    pub text: Option<String>,
    /// Glyph key (see `rdg --list-icons`) marking this category.
    pub glyph: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeLook {
    /// Hex colour, or `@<category>` for that category's stroke.
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub width: Option<f64>,
    #[serde(default)]
    pub dash: Option<String>,
    /// draw.io marker name (`blockThin`, `open`, `block`, `ERmany`, `diamond`, `none`, …).
    #[serde(default)]
    pub head: Option<String>,
    #[serde(default)]
    pub head_fill: Option<bool>,
    #[serde(default)]
    pub tail: Option<String>,
    #[serde(default)]
    pub tail_fill: Option<bool>,
    /// Legend label (styles without one stay out of the legend).
    #[serde(default)]
    pub label: Option<String>,
}

/// A colour split for renderers: `#rrggbb` plus opacity 0–1 (from `#rrggbbaa`).
pub fn split_alpha(c: &str) -> (String, f64) {
    let h = c.trim();
    if h.len() == 9 && h.starts_with('#') {
        let a = u8::from_str_radix(&h[7..9], 16).map_or(1.0, |v| v as f64 / 255.0);
        (h[..7].to_string(), a)
    } else {
        (h.to_string(), 1.0)
    }
}

/// The channels 0–255 of a `#rrggbb` colour; `None` for any other form.
pub(crate) fn hex_rgb(c: &str) -> Option<[f64; 3]> {
    let h = c.strip_prefix('#').filter(|h| h.len() == 6)?;
    let ch = |i: usize| h.get(i..i + 2).and_then(|s| u8::from_str_radix(s, 16).ok()).map(f64::from);
    Some([ch(0)?, ch(2)?, ch(4)?])
}

/// `fg` laid at opacity `alpha` over `bg`, as the solid `#rrggbb` it shows, so what lies
/// behind (a lifeline) cannot show through. A colour that is not `#rrggbb[aa]` cannot be
/// mixed: `fg` is then returned as written, solid.
pub fn tint_over(fg: &str, alpha: f64, bg: &str) -> String {
    let (fg_hex, fg_alpha) = split_alpha(fg);
    let (Some(f), Some(b)) = (hex_rgb(&fg_hex), hex_rgb(&split_alpha(bg).0)) else { return fg.to_string() };
    let a = alpha * fg_alpha;
    let c = |i: usize| (f[i] * a + b[i] * (1.0 - a)).round() as u8;
    format!("#{:02x}{:02x}{:02x}", c(0), c(1), c(2))
}

/// Recursively merges `over` into `base` (maps merge key by key; anything else replaces).
fn merge(base: &mut Value, over: Value) {
    match (base, over) {
        (Value::Mapping(b), Value::Mapping(o)) => {
            for (k, v) in o {
                match b.get_mut(&k) {
                    Some(slot) => merge(slot, v),
                    None => {
                        b.insert(k, v);
                    }
                }
            }
        }
        (slot, v) => *slot = v,
    }
}

fn builtin_value(name: &str) -> Result<Value> {
    let key = alias(name);
    let Some((_, src)) = BUILTIN.iter().find(|(n, _)| *n == key) else {
        let names: Vec<&str> = BUILTIN.iter().map(|(n, _)| *n).collect();
        bail!("unknown theme `{name}` (built-in: {})", names.join(", "));
    };
    Ok(serde_yaml::from_str(src).expect("built-in theme parses"))
}

/// Resolves a theme value: a mapping with an optional `extends` (default: the default
/// theme, or `fallback` when given) plus overrides; a base theme may itself extend
/// another.
fn resolve_value(spec: Value, fallback: &str, depth: usize) -> Result<Value> {
    if depth > 8 {
        bail!("theme `extends` chain is too deep (a cycle?)");
    }
    let Value::Mapping(mut m) = spec else { bail!("a theme must be a mapping") };
    let parent = m.remove(Value::from("extends"));
    let mut base = match parent {
        Some(Value::String(p)) => resolve_value(builtin_value(&p)?, fallback, depth + 1)?,
        Some(_) => bail!("theme `extends` must be a theme name"),
        None if m.contains_key(Value::from("categories")) && m.contains_key(Value::from("font")) => {
            Value::Mapping(Mapping::new()) // a complete theme on its own
        }
        None => resolve_value(builtin_value(fallback)?, fallback, depth + 1)?,
    };
    merge(&mut base, Value::Mapping(m));
    Ok(base)
}

impl Theme {
    /// A built-in theme by name.
    pub fn builtin(name: &str) -> Result<Theme> {
        Self::from_value(builtin_value(name)?, alias(name))
    }

    /// A theme from YAML text: a full theme, or `extends: <name>` plus overrides.
    pub fn from_yaml(src: &str) -> Result<Theme> {
        let v: Value = serde_yaml::from_str(src).context("theme is not valid YAML")?;
        Self::from_value(v, DEFAULT_THEME)
    }

    /// A theme from a parsed YAML value — a theme name string, or a mapping as in
    /// [`Theme::from_yaml`]; `fallback` is what a mapping without `extends` builds on.
    pub fn from_value(v: Value, fallback: &str) -> Result<Theme> {
        let v = match v {
            Value::String(name) => builtin_value(&name)?,
            other => other,
        };
        let resolved = resolve_value(v, fallback, 0)?;
        let theme: Theme = serde_yaml::from_value(resolved).context("invalid theme")?;
        theme.check()?;
        Ok(theme)
    }

    /// Cross-references: every category a type, group default or edge style names exists.
    fn check(&self) -> Result<()> {
        let known = |c: &str| self.categories.contains_key(c);
        for (t, c) in &self.type_categories {
            if !known(c) {
                bail!("type_categories.{t}: unknown category `{c}`");
            }
        }
        for c in [&self.default_category, &self.group.default_category] {
            if !known(c) {
                bail!("unknown default category `{c}`");
            }
        }
        for (t, sh) in &self.shapes {
            if !["card", "rounded", "cylinder", "ellipse", "diamond"].contains(&sh.as_str()) {
                bail!("shapes.{t}: unknown shape `{sh}` (card, rounded, cylinder, ellipse, diamond)");
            }
        }
        let messages = self.sequence.message_styles.iter().map(|(s, over)| self.message_look(s, over).map(|l| (s, l))).collect::<Result<Vec<_>>>()?;
        let styles = self.edge_styles.iter().map(|(s, l)| ("edge_styles", s, l)).chain(messages.iter().map(|(s, l)| ("sequence.message_styles", *s, l)));
        for (section, s, l) in styles {
            if let Some(cat) = l.color.as_deref().and_then(|c| c.strip_prefix('@')) {
                if !known(cat) {
                    bail!("{section}.{s}.color: unknown category `@{cat}`");
                }
            }
        }
        Ok(())
    }

    /// This theme serialised back to YAML — a starting point for a custom theme.
    pub fn to_yaml(&self) -> String {
        serde_yaml::to_string(self).unwrap_or_default()
    }

    /// Category name for a node: its explicit `category`, else its type's, else the default.
    pub fn category_of<'a>(&'a self, node_type: &str, explicit: Option<&'a str>) -> &'a str {
        if let Some(c) = explicit.filter(|c| self.categories.contains_key(*c)) {
            return c;
        }
        self.type_categories
            .get(&node_type.to_ascii_lowercase())
            .map_or(self.default_category.as_str(), String::as_str)
    }

    pub fn category(&self, name: &str) -> &Category {
        self.categories.get(name).unwrap_or_else(|| &self.categories[&self.default_category])
    }

    /// A colour reference: `@category` → that category's stroke, else as written.
    pub fn color_ref(&self, c: &str) -> String {
        match c.strip_prefix('@') {
            Some(cat) => self.category(cat).stroke.clone(),
            None => c.to_string(),
        }
    }

    /// The `edge_styles` entry `name` with the fields `over` sets laid over it.
    fn message_look(&self, name: &str, over: &Mapping) -> Result<EdgeLook> {
        let mut look = serde_yaml::to_value(self.edge_styles.get(name).cloned().unwrap_or_default())?;
        merge(&mut look, Value::Mapping(over.clone()));
        serde_yaml::from_value(look).with_context(|| format!("sequence.message_styles.{name}"))
    }

    /// This theme as sequence diagrams draw it: each `sequence.message_styles` entry
    /// overrides the fields it sets of the `edge_styles` entry of the same name.
    pub fn for_sequence(&self) -> Theme {
        let mut t = self.clone();
        for (name, over) in &self.sequence.message_styles {
            t.edge_styles.insert(name.clone(), self.message_look(name, over).expect("message styles are checked when a theme loads"));
        }
        t
    }

    /// The fully resolved look of an edge style (theme base + that style's overrides).
    pub fn edge_look(&self, style: Option<&str>) -> ResolvedEdge {
        let key = style.map(str::to_ascii_lowercase);
        let look = key.as_deref().and_then(|k| self.edge_styles.get(k)).cloned().unwrap_or_default();
        ResolvedEdge {
            color: look.color.as_deref().map_or_else(|| self.edge.color.clone(), |c| self.color_ref(c)),
            width: look.width.unwrap_or(self.edge.width),
            dash: look.dash.clone(),
            head: look.head.clone().unwrap_or_else(|| self.edge.head.clone()),
            head_fill: look.head_fill.unwrap_or(true),
            tail: look.tail.clone(),
            tail_fill: look.tail_fill.unwrap_or(true),
            label_color: None,
            font: None,
            label_size: self.font.edge_label_size,
        }
    }

    /// The icon style renderers pass to `rdg_icons`.
    pub fn icon_style(&self) -> rdg_icons::IconStyle<'_> {
        match self.icon.style {
            IconStyleName::Color => rdg_icons::IconStyle::Color,
            IconStyleName::Mono => rdg_icons::IconStyle::Mono(&self.icon.mono_color),
        }
    }

    /// Copies the theme values that change geometry (text sizes, icon sizes, badge
    /// size) into the layout's design tokens, so boxes are sized for what's drawn.
    pub fn apply_to_tokens(&self, t: &mut rdg_layout::DesignTokens) {
        t.font_size = self.font.node_title_size;
        t.char_width_ratio = self.font.char_width_ratio;
        t.proportional = !is_monospace(&self.font.family);
        t.detail_font_size = self.font.node_detail_size;
        t.edge_label_font_size = self.font.edge_label_size;
        t.title_font_size = self.font.title_size;
        t.group_title_font_size = self.font.group_title_size;
        t.icon_size = self.icon.size;
        t.icon_reserve = self.icon.size + self.icon.gap;
        t.icon_node_size = self.icon.node_size;
        t.icon_halo_padding = self.icon.halo.padding;
        t.icon_halo_circle = self.icon.halo.shape == HaloShape::Circle;
        t.icon_halo_drawn = self.icon.backdrop.is_some();
        t.tile_size = self.icon.tile.size;
        t.tile_badge_size = self.icon.tile.badge_size;
        t.edge_label_wrap_chars = self.edge_label.wrap_chars;
        t.seq_participant_gap = self.sequence.participant_gap;
        t.seq_message_gap = self.sequence.message_gap;
        t.seq_foot_heads = self.sequence.foot_heads;
        t.seq_activation_width = self.sequence.activation.width;
        t.seq_note_wrap_chars = self.sequence.note.wrap_chars;
        t.badge_radius = self.badge.radius;
        t.badge_font_size = self.font.badge_size;
        t.cylinder_cap = self.node.cylinder_cap;
        t.node_corner_radius = self.node.corner_radius;
    }
}

/// Whether a CSS font stack names a monospace family: the generic `monospace`, or a face
/// whose name says so.
fn is_monospace(stack: &str) -> bool {
    let stack = stack.to_ascii_lowercase();
    ["mono", "courier", "consolas", "menlo", " code"].iter().any(|name| stack.contains(name))
}

impl Default for Theme {
    fn default() -> Self {
        Theme::builtin(DEFAULT_THEME).expect("default theme")
    }
}

/// An edge's final look.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedEdge {
    pub color: String,
    pub width: f64,
    pub dash: Option<String>,
    pub head: String,
    pub head_fill: bool,
    pub tail: Option<String>,
    pub tail_fill: bool,
    /// Label colour override (else the line's colour or the theme's label colour).
    pub label_color: Option<String>,
    /// Label font overrides.
    pub font: Option<String>,
    pub label_size: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_measured_by_its_letters_only_in_a_proportional_family() {
        // Docs section 413.
        let by_letters = |theme: &Theme| {
            let mut t = rdg_layout::DesignTokens::default();
            theme.apply_to_tokens(&mut t);
            t.text_width("WWW", 10.0, false) > t.text_width("iii", 10.0, false)
        };
        for (name, want) in [("light", false), ("dark", false), ("mono-light", false), ("mono-dark", false), ("classic", true)] {
            assert_eq!(by_letters(&Theme::builtin(name).unwrap()), want, "{name}");
        }
        for (family, want) in [("Inter", true), ("Lucida Sans Unicode, sans-serif", true), ("Courier New, Courier", false), ("Fira Code", false)] {
            assert_eq!(by_letters(&Theme::from_yaml(&format!("extends: dark\nfont: {{family: \"{family}\"}}\n")).unwrap()), want, "{family}");
        }
    }

    #[test]
    fn every_builtin_theme_loads() {
        for (name, _) in BUILTIN {
            let t = Theme::builtin(name).unwrap_or_else(|e| panic!("{name}: {e:#}"));
            assert_eq!(&t.name, name);
        }
    }

    #[test]
    fn the_component_types_are_the_types_with_a_category() {
        let light = Theme::builtin("light").unwrap();
        let themed: Vec<&str> = light.type_categories.keys().map(String::as_str).collect();
        let mut listed = rdg_schema::COMPONENT_TYPES.to_vec();
        listed.sort_unstable();
        assert_eq!(themed, listed);
    }

    #[test]
    fn overrides_merge_into_the_extended_theme() {
        let t = Theme::from_yaml("extends: dark\nfont: {family: Inter}\ncategories: {backend: {stroke: \"#ff0000\"}}\n").unwrap();
        assert_eq!(t.mode, Mode::Dark);
        assert_eq!(t.font.family, "Inter");
        assert_eq!(t.category("backend").stroke, "#ff0000");
        // Untouched values come from `dark`.
        assert_eq!(t.category("backend").fill, Theme::builtin("dark").unwrap().category("backend").fill);
    }

    #[test]
    fn unknown_keys_and_categories_are_errors() {
        assert!(format!("{:#}", Theme::from_yaml("extends: light\nfont: {famliy: x}\n").unwrap_err()).contains("famliy"));
        assert!(Theme::from_yaml("extends: light\ntype_categories: {service: nope}\n").is_err());
        assert!(format!("{:#}", Theme::from_yaml("extends: light\nsequence: {message_styles: {async: {colr: red}}}\n").unwrap_err()).contains("colr"));
        assert!(Theme::builtin("nope").is_err());
    }

    #[test]
    fn edge_styles_resolve_category_colours() {
        let t = Theme::builtin("light").unwrap();
        let a = t.edge_look(Some("async"));
        assert_eq!(a.color, t.category("messagebus").stroke);
        assert!(a.dash.is_some());
        assert_eq!(t.edge_look(None).color, t.edge.color);
    }

    #[test]
    fn every_theme_draws_an_async_message_solid_and_a_reply_dashed() {
        for (name, _) in BUILTIN {
            let t = Theme::builtin(name).unwrap();
            let seq = t.for_sequence();
            assert!(seq.edge_look(Some("async")).dash.is_none(), "{name}: async message dashed");
            assert!(seq.edge_look(Some("reply")).dash.is_some(), "{name}: reply solid");
            assert!(t.edge_look(Some("async")).dash.is_some(), "{name}: async edge outside sequences solid");
        }
        assert!(Theme::from_yaml("extends: light\nsequence: {message_styles: {async: {color: \"@nope\"}}}\n").is_err());
    }

    /// Docs section 136: every built-in theme gives each note kind colours of its own
    /// mode: text readable on the fill, the fill on the canvas's side of mid-grey, and
    /// greys only in a theme that turns colour off.
    #[test]
    fn every_theme_gives_note_kinds_colours_of_its_own_mode() {
        use crate::look::luminance;
        for (name, _) in BUILTIN {
            let t = Theme::builtin(name).unwrap();
            for kind in ["info", "warning", "error", "success"] {
                let (fill, stroke, text) = t.sequence.note.colours(kind);
                let rgb = |c: &str| hex_rgb(c).unwrap_or_else(|| panic!("{name} {kind}: {c} is not #rrggbb"));
                let (lf, lt) = (luminance(rgb(&fill)), luminance(rgb(&text)));
                let contrast = (lf.max(lt) + 0.05) / (lf.min(lt) + 0.05);
                assert!(contrast >= 4.5, "{name} {kind}: text {text} on {fill} is {contrast:.2}:1");
                // Black and white tie at luminance 0.179: a dark theme's fill is below it.
                assert_eq!(lf < 0.179, t.mode == Mode::Dark, "{name} {kind}: fill {fill} (luminance {lf:.3}) is off the {:?} canvas's side", t.mode);
                if !t.custom_colors {
                    for c in [&fill, &stroke, &text] {
                        let [r, g, b] = rgb(c);
                        assert!(r == g && g == b, "{name} {kind}: {c} is not a grey");
                    }
                }
            }
        }
    }

    #[test]
    fn a_label_on_the_open_canvas_sits_on_a_plate_of_the_canvas_colour() {
        for (name, _) in BUILTIN {
            let t = Theme::builtin(name).unwrap();
            let rgb = |c: &str| hex_rgb(c).unwrap_or_else(|| panic!("{name}: {c} is not #rrggbb"));
            let (plate, canvas) = (&t.edge_label.background, &t.canvas.background);
            assert_eq!(rgb(plate), rgb(canvas), "{name}: label plate {plate} on canvas {canvas}");
        }
    }

    #[test]
    fn alpha_colours_split() {
        assert_eq!(split_alpha("#ff000080"), ("#ff0000".into(), 128.0 / 255.0));
        assert_eq!(split_alpha("#123456"), ("#123456".into(), 1.0));
    }

    #[test]
    fn a_tint_over_a_background_is_solid() {
        assert_eq!(tint_over("#ff0000", 0.25, "#ffffff"), "#ffbfbf");
        assert_eq!(tint_over("#ff000080", 0.5, "#000000"), "#400000");
        assert_eq!(tint_over("red", 0.25, "#ffffff"), "red");
    }
}
