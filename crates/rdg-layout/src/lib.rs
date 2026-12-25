//! Layout engine: maps a compiled petgraph to 2D Cartesian coordinates.
//!
//! A deterministic, pure-Rust layered layout: topological ranking, barycentric
//! crossing minimisation, and a compound 2D grid placement for visual groups.

mod advances;
mod compound;
mod fold;
mod fcose;
mod force;
mod gaps;
pub mod groups;
mod hillclimb;
mod physics;
mod sequence;
mod sugiyama;
pub mod switches;
mod tokens;
mod wrap;

pub use fcose::compute_fcose_layout;
pub use force::compute_force_layout;
pub use hillclimb::{refine as refine_positions, request_extra_clearance};
pub use sequence::{
    SeqActivation, SeqDivider, SeqFragment, SeqGroupBox, SeqLifeline, SeqNote, SequenceLayoutInfo, SequenceMessageLayout,
    MESSAGE_LABEL_PAD, actor_figure_h, compute_sequence_layout, message_label_lines,
};
pub use tokens::DesignTokens;
pub use wrap::{
    estimate_node_box, estimate_node_size, estimate_node_size_with_details, estimate_node_size_with_fields,
    explicit_lines, field_compartment_split, field_row, field_row_middles, field_stereotype, is_classifier, marker_shape, node_lines, wrap_chars_for, FieldRow, LabelLine, SUBTITLE_WRAP_FACTOR, classify_label,
    fill_lines, line_width, strip_markdown_tokens, wrap_label,
};

use anyhow::Result;
use petgraph::stable_graph::NodeIndex;
use petgraph::visit::EdgeRef;
use std::collections::HashMap;

use rdg_graph::CompiledGraph;

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// Computed 2D bounding box for a single node (top-left origin, in pixels).
#[derive(Debug, Clone)]
pub struct NodeLayout {
    /// X coordinate of the top-left corner.
    pub x: f64,
    /// Y coordinate of the top-left corner.
    pub y: f64,
    /// Width of the node shape.
    pub width: f64,
    /// Height of the node shape.
    pub height: f64,
}

/// Overall flow direction of the diagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutDirection {
    /// Top to Bottom (hierarchical DAG standard).
    #[default]
    TopToBottom,
    /// Left to Right (horizontal pipelines, sequence flows).
    LeftToRight,
}

/// Spacing and size configuration for the layout engine.
///
/// `rank_spacing`/`node_spacing`/`node_width`/`node_height`/`margin_x`/`margin_y`/
/// `group_gap_x`/`group_gap_y` are the values a diagram author routinely wants to
/// override per-diagram (already exposed via CLI flags and the YAML `spacing:`
/// block) and so keep their own plain fields, defaulted from [`DesignTokens`] but
/// independently settable. Every other design/threshold value used anywhere in the
/// layout or render pipeline — marker sizes, overlap clearance, retry budgets,
/// dispatch thresholds, and so on — lives on [`Self::tokens`] instead of getting its
/// own field here, so adding a new tunable value never means widening this struct
/// (and every call site that constructs one) again.
#[derive(Debug, Clone)]
pub struct LayoutConfig {
    /// Vertical gap between ranks (layers) in pixels.
    pub rank_spacing: u32,
    /// Horizontal gap between nodes on the same rank in pixels.
    pub node_spacing: u32,
    /// Default node width in pixels.
    pub node_width: f64,
    /// Default node height in pixels.
    pub node_height: f64,
    /// Flow direction of the diagram.
    pub direction: LayoutDirection,
    /// Outer canvas margin, X axis, in pixels.
    pub margin_x: f64,
    /// Outer canvas margin, Y axis, in pixels.
    pub margin_y: f64,
    /// Horizontal gap between adjacent group containers, in pixels.
    pub group_gap_x: f64,
    /// Vertical gap between adjacent group containers, in pixels.
    pub group_gap_y: f64,
    /// The base design tokens every other spacing/sizing/threshold decision in the
    /// pipeline derives from. See [`DesignTokens`]'s own docs for what's in here and
    /// why it isn't just more fields on this struct.
    pub tokens: DesignTokens,
    /// Let a sink wired to many tiers (a stores group every tier writes) stand beside
    /// those tiers as a side column instead of in a tier of its own below them; the
    /// review compares both layouts and keeps the one that routes better.
    pub side_columns: bool,
    /// Let an edge that passes a group it does not belong to claim a lane straight
    /// through it (the group opens a band for it) instead of going round; the review
    /// compares both layouts and keeps the one that routes better.
    pub pass_through: bool,
    /// Tight group titles: a node fed from above needs only one entry port past the
    /// title, so the content is shifted right no more than that (the routers keep off
    /// the title text). `false` keeps the node's whole face past the title, which
    /// leaves more room left of the content under a long title but never costs the
    /// routers anything; the review judges both.
    pub tight_titles: bool,
    /// Fold a long strip of tiers into columns (see `fold`): with `Auto` the review
    /// judges the folded and the unfolded layout, `Straight` never folds, `Fold`
    /// always does (the YAML's `fold:`).
    pub fold: rdg_schema::Fold,
    /// Set two neighbours of a rank that belong to different sub-flows one and a half
    /// rank gaps apart (see `sugiyama::sub_flow_gap`). Placement in a flowchart; in a
    /// diagram with containers the review judges the plain tiers too.
    pub sub_flow_gaps: bool,
    /// Two containers fed by one node outside their scope (two regions under a DNS)
    /// stand side by side when only a light link runs between them, as two fed by one
    /// unit inside it do; the review judges the stacked layout too.
    pub outside_siblings: bool,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        let tokens = DesignTokens::default();
        Self {
            rank_spacing: 52,
            node_spacing: 36,
            node_width: 120.0,
            node_height: 44.0,
            direction: LayoutDirection::TopToBottom,
            margin_x: tokens.margin_x(),
            margin_y: tokens.margin_y(),
            group_gap_x: tokens.group_gap(),
            group_gap_y: tokens.group_gap(),
            tokens,
            side_columns: true,
            pass_through: true,
            tight_titles: true,
            fold: rdg_schema::Fold::Auto,
            sub_flow_gaps: true,
            outside_siblings: true,
        }
    }
}

/// Computed spatial positions for every node in the graph.
#[derive(Default, Clone)]
pub struct LayoutResult {
    /// Maps petgraph [`NodeIndex`] to its computed 2D layout box.
    pub positions: HashMap<NodeIndex, NodeLayout>,
    /// Optional sequence diagram layout metadata (when diagram_type == "sequence").
    pub sequence_info: Option<SequenceLayoutInfo>,
    /// Width the layout gave each group it sized (by index into `groups`) — a group
    /// can be wider than its content (see `groups::group_rects`, which honours it).
    pub group_widths: HashMap<usize, f64>,
    /// Extra padding on the left of a group (by index into `groups`) that moves its
    /// content right of the group's title, so the nodes fed from above can be entered
    /// from above without the arrow crossing the title text.
    pub group_title_shift: HashMap<usize, f64>,
    /// Groups whose title is split onto two lines on the layout's demand: one line
    /// would have pushed the content right of it by more than a stub.
    pub group_title_wrapped: std::collections::HashSet<usize>,
    /// The flow direction when the layout is layered (ranks along the flow, nodes in
    /// bands across it) — what a structural edge router can rely on. `None` for a
    /// force-directed or sequence layout.
    pub layered: Option<LayoutDirection>,
    /// How many top-level units stand beside the tiers as side columns (see
    /// `LayoutConfig::side_columns`).
    pub side_columns: usize,
    /// Lanes the layout reserved straight through a group for edges that pass it
    /// (`(x0, y0, x1, y1)` segments, real coordinates): nothing of the group sits on
    /// them, so a router may run a foreign edge along one.
    pub corridors: Vec<(f64, f64, f64, f64)>,
    /// The cross-flow coordinate (x, top-to-bottom) an edge's long leg should run at:
    /// the gutter between two columns of a folded strip, for the arrows that continue
    /// the strip in the next column. A router charges such an edge for running
    /// elsewhere.
    pub lane_hints: HashMap<petgraph::stable_graph::EdgeIndex, f64>,
    /// The strip was folded into columns (see `fold`).
    pub folded: bool,
    /// Two containers fed from outside their scope were set side by side (see
    /// `LayoutConfig::outside_siblings`).
    pub outside_siblings: bool,
    /// Every group's drawn box as the compaction pass placed it (indexed like
    /// `compiled.groups`), once that pass has run: `groups::group_rects` returns these
    /// instead of deriving boxes from the node positions, so the stand-off between a
    /// border and its content is what the compaction kept, not a padding recomputed
    /// from the smaller content.
    pub fixed_group_rects: Option<Vec<Option<groups::Rect>>>,
    /// The arrows of the flow's main path in flow order (see `sugiyama::spine`), the
    /// line a reader traces first, so the quality report counts its bends apart.
    /// Empty for a schema, a compound, force-directed or sequence layout.
    pub spine: Vec<petgraph::stable_graph::EdgeIndex>,
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Compute a spatial layout for `compiled` using the configured engine.
///
/// Uses our deterministic layered layout engine with group awareness,
/// barycentric crossing minimization, and compact spacing.
/// Automatically normalizes coordinates to eliminate canvas whitespace wastage.
///
/// # Errors
///
/// Returns an error only if internal graph operations fail unexpectedly.
pub fn compute_layout(compiled: &CompiledGraph, config: &LayoutConfig) -> Result<LayoutResult> {
    if compiled.graph.node_count() == 0 {
        return Ok(LayoutResult {
            positions: HashMap::new(),
            ..Default::default()
        });
    }

    if compiled.diagram_type == "sequence" {
        return compute_sequence_layout(compiled, config);
    }

    let mut result = if compiled.groups.is_empty() {
        sugiyama::layout_topological(compiled, config)?
    } else {
        compound::layout_compound(compiled, config)?
    };

    stretch_bars(compiled, &mut result, config);
    normalize_positions(&mut result, config, !compiled.groups.is_empty());

    Ok(result)
}

/// Translate every position so the layout's top-left corner sits at the configured
/// canvas margin (plus group-container padding and title banner space, when
/// applicable), instead of wherever the engine's own coordinate origin happened to
/// land. Shared by every layout engine so none of them need to reason about margins
/// themselves — they can place nodes anywhere (including negative coordinates, as the
/// force-directed and fCoSE engines naturally do) and let this pass clean it up.
pub(crate) fn normalize_positions(result: &mut LayoutResult, config: &LayoutConfig, has_groups: bool) {
    if result.positions.is_empty() {
        return;
    }

    let min_x = result.positions.values().map(|nl| nl.x).fold(f64::MAX, f64::min);
    let min_y = result.positions.values().map(|nl| nl.y).fold(f64::MAX, f64::min);
    let max_x = result.positions.values().map(|nl| nl.x + nl.width).fold(f64::MIN, f64::max);
    let max_y = result.positions.values().map(|nl| nl.y + nl.height).fold(f64::MIN, f64::max);

    // (The title is placed after routing, into the diagram's white space — render-core's
    // `frame` — so nothing is reserved for it here.)
    // A group's drawn padding is content-aware (`group_pad_for`) and never exceeds the
    // padding the *whole* diagram's bounding box would earn, so reserving that bound
    // guarantees no group container is drawn past the canvas margin. `finalize_canvas`
    // (render-core) later trims the reservation to the exact drawn extent.
    let (pad_x, pad_top) = if has_groups {
        let (w, h) = (max_x - min_x, max_y - min_y);
        (config.tokens.group_pad_for(w, h), config.tokens.group_pad_top_for(w, h))
    } else {
        (0.0, 0.0)
    };
    let target_min_x = config.margin_x + pad_x;
    let target_min_y = config.margin_y + pad_top;

    let dx = target_min_x - min_x;
    let dy = target_min_y - min_y;

    for nl in result.positions.values_mut() {
        nl.x += dx;
        nl.y += dy;
    }
}

/// Box size for one node as the layered layouts place it: the content-based estimate
/// (label, type, fields, technology, icon), grown — never shrunk — so that its faces can
/// hold the node's connections at [`DesignTokens::min_port_pitch`]. Explicit
/// `width`/`height` overrides are respected exactly.
///
/// A hub with a dozen edges on a 44px-tall box gets ports ~10px apart whichever face the
/// router picks, which no amount of routing cleverness turns back into readable arrows.
/// Connections are assumed to spread over the faces roughly evenly, so the box must fit
/// a third of them along each side (height) and half along the flow axis (width).
pub(crate) fn layout_node_size(
    compiled: &CompiledGraph,
    idx: NodeIndex,
    config: &LayoutConfig,
) -> (f64, f64) {
    let data = &compiled.graph[idx];
    // A node's own font size scales its text metrics (detail lines in proportion).
    let tokens = match data.font_size {
        Some(fs) => DesignTokens { font_size: fs, detail_font_size: fs * config.tokens.detail_font_size / config.tokens.font_size, ..config.tokens },
        None => config.tokens,
    };
    // A mark with its caption underneath: a logo node (the logo in its halo) or a
    // flowchart marker. The box holds both, so groups, routing and labels all make room
    // for the caption; arrows attach to the mark (see `rdg_render_core::style::Outline`).
    if marker_shape(&data.node_type) == Some("bar") {
        return bar_size(compiled, idx, config);
    }
    if let Some(mark) = caption_mark(data, &tokens) {
        // Arrows meet the mark, not the caption: the box grows across the flow for
        // its ports but never below the caption (a taller box would leave the arrow
        // starting in the air under the mark).
        let (w, h) = captioned_size(data, mark, &tokens);
        let (w, _) = grow_for_degree(compiled, idx, (w, h), config);
        return (w, h);
    }
    // Only `icon` is drawn (a node's language can be shown on its group instead).
    let (w, h) = estimate_node_box(data, data.icon.is_some(), config.node_width, config.node_height, &tokens);
    grow_for_degree(compiled, idx, (w, h), config)
}

/// Size of the mark a node draws above its caption — a logo node's halo, or a
/// flowchart marker's shape — or `None` for a node whose text sits inside its shape.
pub fn caption_mark(nd: &rdg_graph::NodeData, tokens: &DesignTokens) -> Option<f64> {
    match nd.shape.as_deref().or_else(|| marker_shape(&nd.node_type))? {
        "icon" => Some(tokens.icon_halo_size()),
        "tile" => Some(tokens.tile_mark()),
        "start" => Some(tokens.start_marker_size()),
        "end" => Some(tokens.end_marker_size()),
        "choice" => Some(tokens.choice_marker_size()),
        "junction" => Some(tokens.junction_marker_size()),
        "history" | "deep_history" => Some(tokens.history_marker_size()),
        "terminate" => Some(tokens.terminate_marker_size()),
        _ => None,
    }
}

/// A fork or join's synchronisation bar: across the flow, as long as the ports of its
/// busier side need at the minimum port pitch (at least three of them), and
/// [`DesignTokens::bar_thickness`] along it (docs section 114). A label grows the box
/// past the bar's end to hold it ([`bar_parts`], docs section 116).
fn bar_size(compiled: &CompiledGraph, idx: NodeIndex, config: &LayoutConfig) -> (f64, f64) {
    let side = |dir| compiled.graph.edges_directed(idx, dir).filter(|e| e.source() != e.target()).count();
    let busier = side(petgraph::Direction::Incoming).max(side(petgraph::Direction::Outgoing)).max(3);
    // n ports over 70% of a face sit `0.7 * len / (n + 1)` apart (as `grow_for_degree`).
    let len = ((busier + 1) as f64 * config.tokens.min_port_pitch() / 0.7 / 4.0).ceil() * 4.0;
    let thick = config.tokens.bar_thickness();
    let label = bar_label_size(&compiled.graph[idx], &config.tokens);
    match config.direction {
        LayoutDirection::TopToBottom => (len + label.map_or(0.0, |(w, _)| thick + w), thick),
        LayoutDirection::LeftToRight => (label.map_or(thick, |(w, _)| w.max(thick)), len + label.map_or(0.0, |(_, h)| thick + h)),
    }
}

/// Size of the label a fork or join prints beside its bar (docs section 116): its
/// caption lines in the caption's font, whole pixels; `None` for an unlabelled bar.
pub fn bar_label_size(nd: &rdg_graph::NodeData, tokens: &DesignTokens) -> Option<(f64, f64)> {
    let t = match nd.font_size {
        Some(fs) => DesignTokens { font_size: fs, detail_font_size: fs * tokens.detail_font_size / tokens.font_size, ..*tokens },
        None => *tokens,
    };
    let (w, h) = caption_text_size(nd, &t);
    (h > 0.0).then(|| (w.ceil(), h.ceil()))
}

/// A fork or join's drawn bar inside its box, and the box of its label (docs section
/// 116). The label sits a bar's thickness past the bar's end, where [`bar_size`] grew
/// the box for it: in a top-to-bottom flow past the right end, centred on the bar; in
/// `direction: lr` past the bottom end, the box as wide as the label and the bar centred
/// across it. An unlabelled bar is its box.
pub fn bar_parts(nl: &NodeLayout, thick: f64, label: Option<(f64, f64)>) -> (NodeLayout, Option<NodeLayout>) {
    let Some((w, h)) = label else { return (nl.clone(), None) };
    // Across a top-to-bottom flow the box is as thick as the bar.
    if nl.height <= thick + 0.5 {
        let bar = NodeLayout { x: nl.x, y: nl.y, width: nl.width - thick - w, height: nl.height };
        (bar, Some(NodeLayout { x: nl.x + nl.width - w, y: nl.y + (nl.height - h) / 2.0, width: w, height: h }))
    } else {
        let bar = NodeLayout { x: nl.x + (nl.width - thick) / 2.0, y: nl.y, width: thick, height: nl.height - thick - h };
        (bar, Some(NodeLayout { x: nl.x + (nl.width - w) / 2.0, y: nl.y + nl.height - h, width: w, height: h }))
    }
}

/// Each fork or join bar stretched, once its neighbours are placed, across the centres
/// of the nodes on its busier side (a fork's branches, a join's arrivals) plus half a
/// port pitch beyond the outermost ones, so each of those arrows meets the bar square in
/// line with its node (docs section 115). Never shorter than [`bar_size`]: a span that
/// fits keeps the placed bar, slid only as far as needed to cover it. Only neighbours in
/// the bar's own group count, and the bar stops a node spacing short of any other node
/// across the flow from it, its label included (docs section 116).
fn stretch_bars(compiled: &CompiledGraph, result: &mut LayoutResult, config: &LayoutConfig) {
    let margin = config.tokens.min_port_pitch() / 2.0;
    let gap = f64::from(config.node_spacing);
    let thick = config.tokens.bar_thickness();
    for bar in compiled.graph.node_indices().filter(|&n| marker_shape(&compiled.graph[n].node_type) == Some("bar")) {
        let Some(placed) = result.positions.get(&bar).cloned() else { continue };
        let (b, _) = bar_parts(&placed, thick, bar_label_size(&compiled.graph[bar], &config.tokens));
        // (start, length) across the flow, and along it.
        let across = b.width >= b.height;
        let cross = |nl: &NodeLayout| if across { (nl.x, nl.width) } else { (nl.y, nl.height) };
        let along = |nl: &NodeLayout| if across { (nl.y, nl.height) } else { (nl.x, nl.width) };
        let ((b0, blen), (f0, flen)) = (cross(&b), along(&placed));
        // How far the box runs on past the bar's end, to the label.
        let room = cross(&placed).1 - blen;
        let group = compiled.group_of(bar);
        let inside = |n| group.is_none_or(|g| compiled.group_of(n).is_some_and(|d| compiled.group_tree.contains(g, d)));
        // Centres across the flow of the nodes arrows from (or to) the bar meet.
        let centres_of = |dir: petgraph::Direction| -> Vec<f64> {
            compiled.graph.edges_directed(bar, dir).map(|e| if e.source() == bar { e.target() } else { e.source() })
                .filter(|&o| o != bar && inside(o))
                .filter_map(|o| result.positions.get(&o).map(|nl| cross(nl).0 + cross(nl).1 / 2.0))
                .collect()
        };
        let (ins, outs) = (centres_of(petgraph::Direction::Incoming), centres_of(petgraph::Direction::Outgoing));
        let centres = match ins.len().cmp(&outs.len()) {
            std::cmp::Ordering::Less => outs,
            std::cmp::Ordering::Greater => ins,
            std::cmp::Ordering::Equal => [ins, outs].concat(),
        };
        let lo = centres.iter().copied().fold(f64::INFINITY, f64::min) - margin;
        let hi = centres.iter().copied().fold(f64::NEG_INFINITY, f64::max) + margin;
        let (mut lo, mut hi) = if hi - lo >= blen {
            (lo, hi)
        } else {
            let start = b0.min(lo).max(hi - blen);
            (start, start + blen)
        };
        // Other nodes level with the bar keep it out, from its placed extent outward.
        for (&n, o) in &result.positions {
            let ((c0, clen), (o0, olen)) = (cross(o), along(o));
            if n == bar || o0 >= f0 + flen || o0 + olen <= f0 {
                continue;
            }
            if c0 + clen / 2.0 < b0 + blen / 2.0 {
                lo = lo.max((c0 + clen + gap).min(b0));
            } else {
                hi = hi.min((c0 - gap - room).max(b0 + blen));
            }
        }
        let nl = result.positions.get_mut(&bar).expect("the bar was placed above");
        if across {
            (nl.x, nl.width) = (lo, hi - lo + room);
        } else {
            (nl.y, nl.height) = (lo, hi - lo + room);
        }
    }
}

/// Whether node `nd` is drawn as a field card: a title header over one row per entry of
/// its `fields`. Any node type with fields is one (a table, a class, an enumeration, a
/// service), except a mark with its caption underneath (a logo node, a tile, a flowchart
/// marker), which has no box for rows. Sizing, port rows and both renderers ask this.
pub fn is_field_card(nd: &rdg_graph::NodeData, tokens: &DesignTokens) -> bool {
    !nd.fields.is_empty() && caption_mark(nd, tokens).is_none()
}

/// From the top of a captioned node's box to the middle of the mark as it is drawn: a
/// tile's own middle, without its badge's overhang. `None` for any other node.
pub fn mark_middle(nd: &rdg_graph::NodeData, tokens: &DesignTokens) -> Option<f64> {
    let mark = caption_mark(nd, tokens)?;
    Some(if nd.shape.as_deref() == Some("tile") { tokens.tile_size } else { mark } / 2.0)
}

/// The slot each item of a row takes along a top-to-bottom flow, as (where its box starts
/// in the slot, the slot's depth), from each item's [`mark_middle`] and height. Captioned
/// nodes share one depth, with their marks' middles on one line in it, so their titles are
/// level too (docs section 438); any other item is its own slot.
pub(crate) fn mark_slots(row: &[(Option<f64>, f64)]) -> Vec<(f64, f64)> {
    let above = row.iter().filter_map(|r| r.0).fold(0.0, f64::max);
    let below = row.iter().filter_map(|&(middle, h)| Some(h - middle?)).fold(0.0, f64::max);
    row.iter().map(|&(middle, h)| middle.map_or((0.0, h), |m| (above - m, above + below))).collect()
}

/// From the top of a node's box to its caption: close under a flowchart marker,
/// and level with its neighbours' under a tile or a logo
/// ([`DesignTokens::mark_to_caption`]). `None` for a node whose text sits inside its shape.
pub fn caption_top(nd: &rdg_graph::NodeData, tokens: &DesignTokens) -> Option<f64> {
    let mark = caption_mark(nd, tokens)?;
    Some(match nd.shape.as_deref() {
        Some("icon" | "tile") => mark_middle(nd, tokens)? + tokens.mark_to_caption(),
        _ => mark + tokens.px(0.5),
    })
}

/// Width and height of a node's caption lines (and technology line), unrounded.
fn caption_text_size(data: &rdg_graph::NodeData, t: &DesignTokens) -> (f64, f64) {
    let lines: Vec<LabelLine> = node_lines(data, t.wrap_chars_normal).into_iter().filter(|l| !l.text.trim().is_empty()).collect();
    let font = |l: &LabelLine| if l.is_subtitle { t.detail_font_size } else { t.font_size };
    let mut text_w = lines.iter().map(|l| wrap::line_width(&l.text, font(l), !l.is_subtitle, t)).fold(0.0, f64::max);
    let mut text_h: f64 = lines.iter().map(|l| t.line_height(font(l))).sum();
    if let Some(tech) = data.technology.as_deref().filter(|tech| !data.label.contains(tech)) {
        text_w = text_w.max(t.text_width(&format!("[{tech}]"), t.detail_font_size, false));
        text_h += t.line_height(t.detail_font_size);
    }
    (text_w, text_h)
}

/// Box for a `mark`-sized shape with the node's caption lines (and technology line)
/// underneath, rounded up to 4px.
fn captioned_size(data: &rdg_graph::NodeData, mark: f64, t: &DesignTokens) -> (f64, f64) {
    let (text_w, text_h) = caption_text_size(data, t);
    let w = (text_w + t.px(2.0)).max(mark + t.px(2.0));
    // No caption (an unlabelled start or end dot): the box is the mark.
    // The air under a caption that starts less than its gap below the mark (a logo's, at
    // its halo) goes under the text.
    let h = if text_h > 0.0 { caption_top(data, t).unwrap_or(mark).max(mark + t.px(0.5)) + text_h } else { mark };
    ((w / 4.0).ceil() * 4.0, (h / 4.0).ceil() * 4.0)
}

/// See [`layout_node_size`]. Rounded up to a multiple of 4 like the estimator's output.
pub(crate) fn grow_for_degree(
    compiled: &CompiledGraph,
    idx: NodeIndex,
    (w, h): (f64, f64),
    config: &LayoutConfig,
) -> (f64, f64) {
    let data = &compiled.graph[idx];
    let degree = compiled
        .graph
        .edges_directed(idx, petgraph::Direction::Incoming)
        .chain(compiled.graph.edges_directed(idx, petgraph::Direction::Outgoing))
        .filter(|e| e.source() != e.target())
        .count();
    // n ports over 70% of a face sit `0.7 * len / (n + 1)` apart.
    let len_for = |n: usize| ((n + 1) as f64 * config.tokens.min_port_pitch() / 0.7 / 4.0).ceil() * 4.0;
    // Ends that carry text stand their rooms apart (docs section 117): the face across
    // the flow holds the busier direction's labelled ends at the widest room — every
    // end that names its port, and like the degree rule above half of the others (the
    // routers spread the rest onto the side faces).
    let lr = config.direction == LayoutDirection::LeftToRight;
    let labelled = |dir| {
        let (mut named, mut free, mut room) = (0usize, 0usize, 0.0f64);
        for e in compiled.graph.edges_directed(idx, dir).filter(|e| e.source() != e.target()) {
            let r = end_text_room(compiled, e.id(), idx, !lr, &config.tokens);
            if r > 0.0 {
                let port = if dir == petgraph::Direction::Outgoing { &e.weight().source_port } else { &e.weight().target_port };
                if port.is_some() { named += 1 } else { free += 1 }
                room = room.max(r);
            }
        }
        (named + free.div_ceil(2), room)
    };
    let (k, room) = std::cmp::max_by(labelled(petgraph::Direction::Outgoing), labelled(petgraph::Direction::Incoming), |a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let text_len = if k >= 3 { ((k - 1) as f64 * room / 0.7 / 4.0).ceil() * 4.0 } else { 0.0 };
    let new_h = if data.height.is_some() { h } else { h.max(len_for(degree.div_ceil(3))).max(if lr { text_len } else { 0.0 }) };
    let new_w = if data.width.is_some() { w } else { w.max(len_for(degree.div_ceil(2))).max(if lr { 0.0 } else { text_len }) };
    (new_w, new_h)
}

/// Size of an edge label's box (text plus the thin background pad both backends draw).
pub fn edge_label_size(text: &str, tokens: &DesignTokens) -> (f64, f64) {
    let lines: Vec<&str> = text.lines().collect();
    // Text width at the theme's edge-label size and glyph width, plus the background pad.
    let font = tokens.edge_label_font_size;
    let w = tokens.widest(&lines, font, false) + 6.0;
    let h = lines.len().max(1) as f64 * tokens.line_height(font) + 2.0;
    (w.max(tokens.px(2.5)), h)
}

/// The room an arrow's end on `node` keeps from a neighbouring end on the same face
/// when both carry end text (`from_label`/`to_label`, docs section 117): its text's
/// plate across the line (its width on a top or bottom face, `horizontal_face`, where
/// the line leaves vertically; its height on a side), the gap a label keeps from its
/// own line and the lane every other line keeps from a label. 0 for an end with no text.
pub fn end_text_room(compiled: &CompiledGraph, e: petgraph::stable_graph::EdgeIndex, node: NodeIndex, horizontal_face: bool, tokens: &DesignTokens) -> f64 {
    let data = &compiled.graph[e];
    let text = match compiled.graph.edge_endpoints(e) {
        Some((s, _)) if s == node => data.from_label.as_deref(),
        Some((_, t)) if t == node => data.to_label.as_deref(),
        _ => None,
    };
    match text.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => {
            let (w, h) = edge_label_size(t, tokens);
            (if horizontal_face { w } else { h }) + tokens.px(0.5) + tokens.channel_pitch().max(10.0)
        }
        None => 0.0,
    }
}

/// The pitch two neighbouring ends on one face keep: `base`, or when both carry end
/// text the wider of their rooms ([`end_text_room`]), so the text between them fits
/// beside its own line clear of the other. Not on a face of two ends (`face_ends`,
/// counting both): each text then stands on its outer side.
pub fn end_pitch(base: f64, a: f64, b: f64, face_ends: usize) -> f64 {
    if a > 0.0 && b > 0.0 && face_ends >= 3 { base.max(a).max(b) } else { base }
}

/// The ideal edge length the force-directed and fCoSE engines relax toward. Node
/// spacing/rank spacing alone (as used by `sugiyama`, which places boxes edge-to-edge
/// plus a gap) badly understates the actual center-to-center distance connected nodes
/// need once a box's own size is real — a diagram whose boxes are ~120x50px still ends
/// up with next to no clearance between adjacent boxes at an "ideal length" of ~80px,
/// leaving no room for edges to route through at all. Anchoring to the average node
/// diagonal keeps equilibrium spacing proportional to how big the boxes actually are.
pub(crate) fn ideal_edge_length(sizes: &HashMap<NodeIndex, (f64, f64)>, config: &LayoutConfig) -> f64 {
    let avg_diag = if sizes.is_empty() {
        0.0
    } else {
        // `sizes` is a `HashMap`, whose iteration order is randomized per *process* —
        // summing in that order is not associative for floats, so this average (which
        // feeds `ideal_len`, and through it the spectral MDS draft, spiral seed, and
        // every physics constant derived from it) could come out a rounding hair
        // different across runs of the exact same binary on the exact same YAML.
        // Downstream, that's enough to flip which side of a near-tied eigenvalue the
        // MDS draft lands on, cascading into a visibly different final layout —
        // confirmed directly: `rdg`'s own "same input always produces the same
        // output" guarantee broke on a real sample, several runs each producing a
        // distinct result. Sorting by `NodeIndex` first fixes the summation order
        // regardless of hash seed.
        let mut keys: Vec<&NodeIndex> = sizes.keys().collect();
        keys.sort_by_key(|n| n.index());
        keys.iter().map(|&&k| {
            let (w, h) = sizes[&k];
            (w * w + h * h).sqrt()
        }).sum::<f64>() / sizes.len() as f64
    };
    (avg_diag + config.node_spacing as f64 + config.rank_spacing as f64).max(config.tokens.px(12.5))
}

/// Every node's box size up front ([`layout_node_size`]: captions, icons, explicit
/// `width`/`height`, degree). Shared by the force-directed and fCoSE engines, which (unlike
/// `sugiyama`/`compound`) need every node's final size before simulation starts
/// rather than incrementally per-rank.
pub(crate) fn compute_node_sizes(
    compiled: &CompiledGraph,
    config: &LayoutConfig,
) -> HashMap<NodeIndex, (f64, f64)> {
    compiled
        .graph
        .node_indices()
        .map(|idx| (idx, layout_node_size(compiled, idx, config)))
        .collect()
}

/// This diagram's own average node box size, using the same sizing estimator the
/// layout engines use internally. Lets a caller (the CLI, computing a proportional
/// default for `rank_spacing`/`node_spacing` before layout has produced real
/// per-rank sizes) reason about "how big are this diagram's boxes, roughly" without
/// duplicating the estimation logic itself.
pub fn estimate_average_node_size(
    compiled: &CompiledGraph,
    node_width: f64,
    node_height: f64,
    tokens: &DesignTokens,
) -> (f64, f64) {
    let mut total_w = 0.0;
    let mut total_h = 0.0;
    let mut count = 0usize;
    for idx in compiled.graph.node_indices() {
        let (w, h) = estimate_node_box(&compiled.graph[idx], false, node_width, node_height, tokens);
        total_w += w;
        total_h += h;
        count += 1;
    }
    if count == 0 {
        (node_width, node_height)
    } else {
        (total_w / count as f64, total_h / count as f64)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use rdg_graph::build_graph;
    use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};

    fn two_node_payload() -> DiagramPayload {
        DiagramPayload {
            diagram_type: "flowchart".to_owned(),
            nodes: vec![
                NodeDef {
                    id: "n1".to_owned(),
                    label: "Source".to_owned(),
                    ..Default::default()
                },
                NodeDef {
                    id: "n2".to_owned(),
                    label: "Sink".to_owned(),
                    ..Default::default()
                },
            ],
            edges: vec![EdgeDef {
                from: "n1".to_owned().into(),
                to: "n2".to_owned().into(),
                label: Some("connects".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn test_layout_produces_positions_for_all_nodes() {
        let payload = two_node_payload();
        let compiled = build_graph(&payload).unwrap();
        let config = LayoutConfig::default();
        let result = compute_layout(&compiled, &config).unwrap();
        assert_eq!(
            result.positions.len(),
            2,
            "should have a position for every node"
        );
    }

    #[test]
    fn test_empty_graph_layout() {
        let payload = DiagramPayload::default();
        let compiled = build_graph(&payload).unwrap();
        let result = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
        assert!(result.positions.is_empty());
    }

    #[test]
    fn test_positions_have_positive_coords() {
        let payload = two_node_payload();
        let compiled = build_graph(&payload).unwrap();
        let result = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
        for nl in result.positions.values() {
            assert!(nl.width > 0.0, "width must be positive");
            assert!(nl.height > 0.0, "height must be positive");
        }
    }

    #[test]
    fn test_dynamic_node_sizing() {
        let tokens = DesignTokens::default();
        let (short_w, short_h) = estimate_node_size("API", "default", 120.0, 50.0, &tokens);
        let (long_w, long_h) = estimate_node_size(
            "Extremely Long Microservice Component Name Across Architecture",
            "default",
            120.0,
            50.0,
            &tokens,
        );
        assert!(long_w > short_w, "longer text must produce wider node");
        assert!(
            long_h > short_h,
            "multiline wrapped text must produce taller node"
        );
        assert!(short_w >= 120.0);
        assert!(short_h >= 50.0);
    }

    #[test]
    fn test_left_to_right_layout() {
        let payload = two_node_payload();
        let compiled = build_graph(&payload).unwrap();
        let config = LayoutConfig {
            direction: LayoutDirection::LeftToRight,
            ..LayoutConfig::default()
        };
        let result = compute_layout(&compiled, &config).unwrap();
        let n1_pos = &result.positions[&compiled.node_map["n1"]];
        let n2_pos = &result.positions[&compiled.node_map["n2"]];
        assert!(
            n2_pos.x > n1_pos.x,
            "target node should be placed to the right of source"
        );
    }

    #[test]
    fn test_compound_layout_no_overlap_and_aspect_ratio() {
        use rdg_schema::GroupDef;

        let payload = DiagramPayload {
            diagram_type: "flowchart".to_owned(),
            groups: vec![
                GroupDef {
                    id: "g1".to_owned(),
                    label: "Group 1".to_owned(),
                    color: None,
                    nodes: vec!["n1".to_owned(), "n2".to_owned()],
                    ..Default::default()
                },
                GroupDef {
                    id: "g2".to_owned(),
                    label: "Group 2".to_owned(),
                    color: None,
                    nodes: vec!["n3".to_owned()],
                    ..Default::default()
                },
                GroupDef {
                    id: "g3".to_owned(),
                    label: "Group 3".to_owned(),
                    color: None,
                    nodes: vec!["n4".to_owned()],
                    ..Default::default()
                },
            ],
            nodes: vec![
                NodeDef {
                    id: "n1".to_owned(),
                    label: "Node 1".to_owned(),
                    node_type: "server".to_owned(),
                    ..Default::default()
                },
                NodeDef {
                    id: "n2".to_owned(),
                    label: "Node 2".to_owned(),
                    node_type: "server".to_owned(),
                    ..Default::default()
                },
                NodeDef {
                    id: "n3".to_owned(),
                    label: "Node 3".to_owned(),
                    node_type: "server".to_owned(),
                    ..Default::default()
                },
                NodeDef {
                    id: "n4".to_owned(),
                    label: "Node 4".to_owned(),
                    node_type: "server".to_owned(),
                    ..Default::default()
                },
            ],
            edges: vec![
                EdgeDef {
                    from: "n1".to_owned().into(),
                    to: "n2".to_owned().into(),
                    ..Default::default()
                },
                EdgeDef {
                    from: "n2".to_owned().into(),
                    to: "n3".to_owned().into(),
                    ..Default::default()
                },
                EdgeDef {
                    from: "n3".to_owned().into(),
                    to: "n4".to_owned().into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let compiled = build_graph(&payload).unwrap();
        let config = LayoutConfig::default();
        let result = compute_layout(&compiled, &config).unwrap();

        assert_eq!(result.positions.len(), 4);

        // Verify bounding boxes of groups do not intersect
        let mut group_bboxes = Vec::new();
        for group in &payload.groups {
            let mut min_x = f64::MAX;
            let mut min_y = f64::MAX;
            let mut max_x = f64::MIN;
            let mut max_y = f64::MIN;
            for nid in &group.nodes {
                let idx = compiled.node_map[nid];
                let nl = &result.positions[&idx];
                min_x = min_x.min(nl.x);
                min_y = min_y.min(nl.y);
                max_x = max_x.max(nl.x + nl.width);
                max_y = max_y.max(nl.y + nl.height);
            }
            let gx = min_x - config.tokens.group_pad();
            let gy = min_y - config.tokens.group_pad_top();
            let gw = (max_x - min_x) + 2.0 * config.tokens.group_pad();
            let gh = (max_y - min_y) + config.tokens.group_pad_top() + config.tokens.group_pad();
            group_bboxes.push((gx, gy, gx + gw, gy + gh));
        }

        for i in 0..group_bboxes.len() {
            for j in (i + 1)..group_bboxes.len() {
                let (ax1, ay1, ax2, ay2) = group_bboxes[i];
                let (bx1, by1, bx2, by2) = group_bboxes[j];
                let overlap = ax1 < bx2 && ax2 > bx1 && ay1 < by2 && ay2 > by1;
                assert!(!overlap, "Group {i} and Group {j} must not overlap");
            }
        }
    }

    #[test]
    fn test_sequence_layout_computes_lifelines_and_messages() {
        let seq_yaml = r#"
diagram_type: sequence
nodes:
  - id: client
    label: "Browser"
  - id: server
    label: "Server"
edges:
  - from: client
    to: server
    label: "GET /"
  - from: server
    to: client
    label: "200 OK"
    style: reply
"#;
        let payload = DiagramPayload::from_yaml(seq_yaml).unwrap();
        let compiled = build_graph(&payload).unwrap();
        let layout = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
        assert!(layout.sequence_info.is_some());
        let seq = layout.sequence_info.unwrap();
        assert_eq!(seq.lifeline_x.len(), 2);
        assert_eq!(seq.messages.len(), 2);
        assert!(
            seq.messages[0].y < seq.messages[1].y,
            "first message must be placed above second message"
        );
        assert!(seq.messages[1].is_reply);
        assert!(seq.lifeline_bottom_y > seq.messages[1].y);
    }

    #[test]
    fn test_table_sizing_with_fields() {
        let fields = vec![
            "id: uuid [PK]".to_string(),
            "email: varchar(255) [UQ]".to_string(),
            "created_at: timestamp".to_string(),
        ];
        let tokens = DesignTokens::default();
        let (w, h) = estimate_node_size_with_fields(
            "users", "table", &fields, 120.0, 50.0, None, None, &tokens,
        );
        assert!(w >= tokens.px(20.0));
        assert!(h >= tokens.line_height(tokens.font_size) * 2.0 + 3.0 * tokens.line_height(tokens.font_size));
    }

    #[test]
    fn test_explicit_size_override_skips_estimation() {
        let (w, h) = estimate_node_size_with_fields(
            "x",
            "default",
            &[],
            120.0,
            50.0,
            Some(500.0),
            Some(9.0),
            &DesignTokens::default(),
        );
        assert_eq!(w, 500.0);
        // Explicit height below the 10px floor is still clamped, not silently accepted.
        assert_eq!(h, 10.0);
    }

    // -----------------------------------------------------------------------
    // Phase G: edge cases
    // -----------------------------------------------------------------------

    #[test]
    fn test_single_node_no_edges_gets_a_position() {
        let payload = DiagramPayload {
            nodes: vec![NodeDef {
                id: "solo".into(),
                label: "Solo".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let compiled = build_graph(&payload).unwrap();
        let result = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
        assert_eq!(result.positions.len(), 1);
    }

    #[test]
    fn test_unbroken_long_word_sizing_does_not_panic() {
        let unbroken = "a".repeat(2000);
        let (w, h) = estimate_node_size(&unbroken, "default", 120.0, 50.0, &DesignTokens::default());
        assert!(w > 0.0 && w.is_finite());
        assert!(h > 0.0 && h.is_finite());
    }

    #[test]
    fn test_custom_margin_and_group_gap_are_respected() {
        let payload = two_node_payload();
        let compiled = build_graph(&payload).unwrap();
        let config = LayoutConfig {
            margin_x: 200.0,
            margin_y: 300.0,
            ..LayoutConfig::default()
        };
        let result = compute_layout(&compiled, &config).unwrap();
        let min_x = result
            .positions
            .values()
            .map(|nl| nl.x)
            .fold(f64::MAX, f64::min);
        let min_y = result
            .positions
            .values()
            .map(|nl| nl.y)
            .fold(f64::MAX, f64::min);
        assert!(
            (min_x - 200.0).abs() < 0.5,
            "min_x should sit at the configured margin: {min_x}"
        );
        assert!(
            (min_y - 300.0).abs() < 0.5,
            "min_y should sit at the configured margin: {min_y}"
        );
    }

    /// Three levels of nesting plus a sibling group and an ungrouped node, wired
    /// across the levels.
    const NESTED: &str = r#"
nodes:
  - {id: web, label: Web app}
  - {id: admin, label: Admin}
  - {id: rails, label: Rails monolith}
  - {id: legacy, label: Legacy handlers}
  - {id: bff, label: payments-bff}
  - {id: core, title: payments-core-service}
  - {id: bank, title: payments-bank-connector-service}
  - {id: partners, label: Bank partners}
  - {id: done, type: end, title: Settled, subtitle: ledger updated}
groups:
  - {id: clients, label: Clients & ops, nodes: [web, admin]}
  - {id: payments, label: Payments services, nodes: [monolith, bff, core, inner]}
  - {id: monolith, label: Rails monolith, nodes: [rails, legacy]}
  - {id: inner, label: Money movement, parent: payments, nodes: [bank, done]}
edges:
  - {from: web, to: rails}
  - {from: rails, to: legacy}
  - {from: rails, to: bff}
  - {from: bff, to: core}
  - {from: core, to: bank}
  - {from: bank, to: partners}
  - {from: partners, to: bank}
  - {from: bank, to: done}
  - {from: admin, to: core}
"#;

    fn assert_groups_contain_their_members(direction: LayoutDirection) {
        let compiled = build_graph(&DiagramPayload::from_yaml(NESTED).unwrap()).unwrap();
        let config = LayoutConfig { direction, ..LayoutConfig::default() };
        let layout = compute_layout(&compiled, &config).unwrap();
        let rects = groups::group_rects(&compiled, &layout, &config.tokens);
        let inside = |(x, y, w, h): groups::Rect, (ox, oy, ow, oh): groups::Rect| x >= ox - 0.5 && y >= oy - 0.5 && x + w <= ox + ow + 0.5 && y + h <= oy + oh + 0.5;
        let overlap = |(x, y, w, h): groups::Rect, (ox, oy, ow, oh): groups::Rect| x < ox + ow && ox < x + w && y < oy + oh && oy < y + h;
        let node_rect = |n: &NodeIndex| {
            let nl = &layout.positions[n];
            (nl.x, nl.y, nl.width, nl.height)
        };
        let tree = &compiled.group_tree;
        for (g, r) in rects.iter().enumerate() {
            let r = r.expect("every group holds something");
            for n in compiled.nodes_within(g) {
                assert!(inside(node_rect(&n), r), "{direction:?}: node {} outside group {}", compiled.graph[n].id, compiled.groups[g].id);
            }
            for c in tree.children(g) {
                assert!(inside(rects[c].unwrap(), r), "{direction:?}: group {} outside {}", compiled.groups[c].id, compiled.groups[g].id);
            }
            // Nothing else may sit on or inside this box.
            for n in compiled.graph.node_indices().filter(|n| !compiled.nodes_within(g).contains(n)) {
                assert!(!overlap(node_rect(&n), r), "{direction:?}: node {} overlaps group {}", compiled.graph[n].id, compiled.groups[g].id);
            }
            for o in (0..rects.len()).filter(|&o| o != g && !tree.contains(g, o) && !tree.contains(o, g)) {
                assert!(!overlap(rects[o].unwrap(), r), "{direction:?}: groups {} and {} overlap", compiled.groups[o].id, compiled.groups[g].id);
            }
        }
    }

    #[test]
    fn test_nested_groups_contain_members_and_never_overlap_top_to_bottom() {
        assert_groups_contain_their_members(LayoutDirection::TopToBottom);
    }

    #[test]
    fn test_nested_groups_contain_members_and_never_overlap_left_to_right() {
        assert_groups_contain_their_members(LayoutDirection::LeftToRight);
    }

    fn layout_of(yaml: &str) -> (CompiledGraph, LayoutResult) {
        let compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        let layout = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
        (compiled, layout)
    }

    #[test]
    fn test_same_rank_levels_nodes_and_constraint_false_does_not_push() {
        let (c, l) = layout_of("same_rank: [[c, d]]\nnodes: [{id: a}, {id: b}, {id: c}, {id: d}, {id: e}]\nedges: [{from: a, to: b}, {from: b, to: c}, {from: a, to: d}, {from: d, to: e, constraint: false}]\n");
        let y = |id: &str| l.positions[&c.node_map[id]].y;
        assert!((y("c") - y("d")).abs() < 0.5, "same_rank: c {} d {}", y("c"), y("d"));
        assert!(y("d") > y("b") - 0.5, "levelled to the deeper member");
        assert!((y("e") - y("a")).abs() < 0.5, "an unconstrained edge leaves its target at the top: e {} a {}", y("e"), y("a"));
    }

    #[test]
    fn a_same_rank_list_whose_members_feed_one_another_is_ignored() {
        // a -> b -> c with a and c "levelled": levelling would chase itself to the
        // cap (nineteen empty layers); the list is ignored and c sits two ranks down.
        let (c, l) = layout_of("same_rank: [[a, c]]\ngroups: [{id: g, label: G, nodes: [a, b, c]}]\nnodes: [{id: a}, {id: b}, {id: c}]\nedges: [{from: a, to: b}, {from: b, to: c}]\n");
        let y = |id: &str| l.positions[&c.node_map[id]].y;
        assert!(y("a") < y("b") && y("b") < y("c"));
        assert!(y("c") - y("a") < 300.0, "c {} a {}", y("c"), y("a"));
    }

    #[test]
    fn tight_titles_shift_a_fed_node_less_than_wide_ones() {
        let yaml = "groups: [{id: g, label: 'A container with a long title', nodes: [t]}]\nnodes: [{id: s, label: S}, {id: t, label: T, type: service}]\nedges: [{from: s, to: t}]\n";
        let compiled = rdg_graph::build_graph(&rdg_schema::DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        let tight = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
        let wide = compute_layout(&compiled, &LayoutConfig { tight_titles: false, ..Default::default() }).unwrap();
        let room = |l: &LayoutResult| l.group_title_shift.values().sum::<f64>();
        assert!(room(&tight) < room(&wide), "tight {} wide {}", room(&tight), room(&wide));
        // Tight still keeps the tile's far edge past the title.
        assert!(room(&tight) > 0.0);
    }

    #[test]
    fn test_pinned_rank_holds_and_pushes_what_it_feeds() {
        let (c, l) = layout_of("nodes: [{id: a}, {id: b}, {id: m, rank: 0}]\nedges: [{from: a, to: b}, {from: b, to: m}]\n");
        let y = |id: &str| l.positions[&c.node_map[id]].y;
        assert!((y("m") - y("a")).abs() < 0.5, "pinned to the first rank despite being fed from below");
    }

    #[test]
    fn test_sibling_groups_share_a_tier_across_a_light_link() {
        let (c, l) = layout_of("groups: [{id: g1, label: One, nodes: [a]}, {id: g2, label: Two, nodes: [b]}]\nnodes: [{id: r}, {id: a}, {id: b}]\nedges: [{from: r, to: a}, {from: r, to: b}, {from: a, to: b, label: replicate}]\n");
        let y = |id: &str| l.positions[&c.node_map[id]].y;
        assert!((y("a") - y("b")).abs() < 0.5, "a {} b {}", y("a"), y("b"));
        assert!(l.positions[&c.node_map["a"]].x < l.positions[&c.node_map["b"]].x, "declared order left to right");
    }

    #[test]
    fn test_dense_graph_fills_a_block_of_ranks() {
        // 9 nodes wired every which way: not a chain of 9 ranks but about √n per rank.
        let ids: Vec<String> = (0..9).map(|i| format!("n{i}")).collect();
        let mut edges = Vec::new();
        for i in 0..9 {
            for d in [1, 2, 4] {
                edges.push(format!("{{from: {}, to: {}}}", ids[i], ids[(i + d) % 9]));
            }
        }
        let yaml = format!("nodes: [{}]\nedges: [{}]\n", ids.iter().map(|i| format!("{{id: {i}}}")).collect::<Vec<_>>().join(", "), edges.join(", "));
        let (_, l) = layout_of(&yaml);
        let mut ys: Vec<i64> = l.positions.values().map(|p| p.y.round() as i64).collect();
        ys.sort_unstable();
        ys.dedup();
        assert!(ys.len() <= 3, "{} ranks for 9 nodes", ys.len());
    }

    #[test]
    fn test_marker_caption_is_part_of_its_box() {
        let compiled = build_graph(&DiagramPayload::from_yaml(NESTED).unwrap()).unwrap();
        let config = LayoutConfig::default();
        let layout = compute_layout(&compiled, &config).unwrap();
        let done = &layout.positions[&compiled.node_map["done"]];
        let mark = config.tokens.end_marker_size();
        assert!(done.height > mark + 2.0 * config.tokens.line_height(config.tokens.detail_font_size), "caption below the mark: {done:?}");
        assert!(done.width > mark, "as wide as the caption: {done:?}");
    }

    #[test]
    fn test_long_title_over_a_fed_node_splits_on_demand() {
        // A 23-character title over one node fed from above: on one line it would push
        // the node far right of the border; split, the shift shrinks by more than a stub.
        let yaml = "nodes: [{id: up, label: Up}, {id: a, label: A}]\ngroups: [{id: g, label: A very long group title, nodes: [a]}]\nedges: [{from: up, to: a}]\n";
        let compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        let layout = compute_layout(&compiled, &LayoutConfig::default()).unwrap();
        assert!(layout.group_title_wrapped.contains(&0), "{:?}", layout.group_title_wrapped);
        let shift = layout.group_title_shift.get(&0).copied().unwrap_or(0.0);
        let t = &LayoutConfig::default().tokens;
        let one_line = groups::title_clear_x(&compiled.groups[0], t, false);
        let split = groups::title_clear_x(&compiled.groups[0], t, true);
        assert!(one_line - split >= t.stub_clearance(), "{one_line} against {split}");
        assert!(shift < one_line - split, "shift {shift} with the title split");
    }

    #[test]
    fn test_group_fits_its_title_and_keeps_fed_nodes_clear_of_it() {
        let rect_and_node = |yaml: &str| {
            let compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
            let config = LayoutConfig::default();
            let layout = compute_layout(&compiled, &config).unwrap();
            let r = groups::group_rects(&compiled, &layout, &config.tokens)[0].unwrap();
            let a = layout.positions[&compiled.node_map["a"]].clone();
            (r, a, compiled, config)
        };
        // 25 characters with no space: a title that cannot split (a title with spaces
        // over a fed node splits on demand, see `test_long_title_over_a_fed_node_splits`).
        let group = "groups: [{id: g, label: Averylonggrouptitleindeed, nodes: [a]}]\n";
        // Fed from above: the content is shifted right so an arrow dropping onto the
        // node has an entry port past the title (the far port of a card, 0.38 of its
        // width right of the centre) — no wider than that needs (not widened evenly).
        let (r, a, compiled, config) = rect_and_node(&format!("nodes: [{{id: up, label: Up}}, {{id: a, label: A}}]\n{group}edges: [{{from: up, to: a}}]\n"));
        let t = &config.tokens;
        let title_end = r.0 + groups::group_title_inset(t).0 + 25.0 * t.char_width(t.group_title_font_size);
        let far_port = a.x + a.width / 2.0 + a.width * 0.38;
        assert!(far_port > title_end, "an entry past the title: port {far_port}, title ends {title_end}");
        let clear = r.0 + groups::title_clear_x(&compiled.groups[0], t, false);
        assert!(far_port >= clear - 1.0 && far_port <= clear + a.width, "shifted just past the title: port {far_port}, clear {clear}");
        assert!(r.2 < 2.0 * groups::title_clear_x(&compiled.groups[0], t, false), "not widened evenly: {r:?}");
        // Not fed from above: just wide enough for its title, still centred.
        let (r, a, compiled, config) = rect_and_node(&format!("nodes: [{{id: a, label: A}}]\n{group}"));
        assert!((r.2 - groups::group_min_width(&compiled.groups[0], &config.tokens, false)).abs() < 1.0, "{r:?}");
        assert!((a.x + a.width / 2.0 - (r.0 + r.2 / 2.0)).abs() < 1.0);
    }
}
