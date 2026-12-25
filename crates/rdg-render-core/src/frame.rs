//! Framing: where the title (with its description) and the legend go, and how big the
//! canvas is.
//!
//! The diagram is laid out and routed first, with no band reserved for either block.
//! Then everything drawn — node boxes, containers, arrow paths, edge labels, flow
//! badges — becomes an obstacle, and the blocks go into a **corner** of the diagram's
//! extent, flush to its two edges: as far from the diagram as the canvas allows, where
//! a reader looks for a title, never in a gap between groups. Corners are tried in
//! reading order — top-left, bottom-left (a caption), top-right, bottom-right — first
//! for the title with the legend stacked under it, then for each block on its own; a
//! spot counts only if it clears every obstacle by [`separation`]. A block no corner can
//! hold goes outside the diagram: the title above it, the legend below it. The canvas
//! margin is then applied evenly around everything, blocks included.
//!
//! Placement is translation-invariant (the scan is anchored to the content's own
//! corner), so [`place_frame`] can shift the scene onto the margin and the renderers
//! recompute the very same frame with [`compute_frame`].

use std::collections::HashMap;

use petgraph::stable_graph::EdgeIndex;

use rdg_graph::CompiledGraph;
use rdg_layout::{DesignTokens, LayoutResult, SequenceLayoutInfo, fill_lines};

use crate::look::{LegendItem, legend_enabled, legend_items, legend_size};
use crate::routing::EdgeRoutingPlan;
use crate::theme::Theme;

/// An axis-aligned rectangle `(x0, y0, x1, y1)`.
type Rect = (f64, f64, f64, f64);

/// How a block's lines line up inside it — matched to where it sits on the canvas
/// (see [`align_to_canvas`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Align {
    /// x of a `line_w`-wide line inside a block spanning `[x, x + w]`.
    pub fn line_x(self, x: f64, w: f64, line_w: f64) -> f64 {
        match self {
            Align::Left => x,
            Align::Center => x + (w - line_w) / 2.0,
            Align::Right => x + w - line_w,
        }
    }
}

/// The title block: bold title line(s), then the description's lines.
#[derive(Debug, Clone, PartialEq)]
pub struct TitleBlock {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub align: Align,
    pub title_lines: Vec<String>,
    pub description_lines: Vec<String>,
    /// Line heights: title lines, description lines, and the gap between the two.
    pub title_lh: f64,
    pub description_lh: f64,
    pub gap: f64,
}

/// The legend block: drawn at `(x, y)`, its rows wrapped at `max_w`.
#[derive(Debug, Clone)]
pub struct LegendBlock {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub align: Align,
    pub max_w: f64,
    pub items: Vec<LegendItem>,
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub title: Option<TitleBlock>,
    pub legend: Option<LegendBlock>,
    /// The rule under the header band: `(x0, x1, y)`.
    pub rule: Option<(f64, f64, f64)>,
    /// Extent of everything drawn, blocks included.
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl Frame {
    /// Canvas size: the content plus a right/bottom margin equal to the left/top one.
    pub fn canvas_size(&self) -> (f64, f64) {
        (self.max_x + self.min_x.max(0.0), self.max_y + self.min_y.max(0.0))
    }
}

/// The frame of a sequence diagram: the canvas size, the legend's place (beside the title
/// when one row of it fits in the header, else under the lifelines) and the rule under the
/// header. Computed once so the two backends cannot drift apart on it.
#[derive(Debug, Clone)]
pub struct SequenceFrame {
    pub canvas_w: f64,
    pub canvas_h: f64,
    pub legend: Option<LegendBlock>,
    /// The rule under the header band: `(x0, x1, y)`.
    pub rule: Option<(f64, f64, f64)>,
}

pub fn sequence_frame(compiled: &CompiledGraph, layout: &LayoutResult, seq: &SequenceLayoutInfo, theme: &Theme, tokens: &DesignTokens) -> SequenceFrame {
    let f = &theme.font;
    let title_w = compiled.title.as_deref().map_or(0.0, |t| 24.0 + tokens.text_width(t, f.title_size, true));
    let desc_w = compiled.description.as_deref().map_or(0.0, |d| 24.0 + tokens.text_width(d, f.description_size, false));
    let mut canvas_w = (seq.max_x + tokens.px(3.0)).max(title_w.max(desc_w) + tokens.px(3.0));
    // Under the lifelines, or under the heads repeated at their feet.
    let bottom = seq.foot.iter().map(|(_, nl)| nl.y + nl.height).fold(seq.lifeline_bottom_y, f64::max);
    let mut canvas_h = bottom + tokens.px(3.0);
    let items = legend_enabled(theme, compiled).then(|| legend_items(theme, compiled)).filter(|v| !v.is_empty());
    let legend = items.map(|items| {
        let (row_w, row_h) = legend_size(&items, theme, tokens, f64::INFINITY);
        if title_w.max(desc_w) + tokens.px(4.0) + row_w + tokens.px(3.0) <= canvas_w {
            LegendBlock { x: canvas_w - tokens.px(3.0) - row_w, y: 12.0, w: row_w, h: row_h, align: Align::Right, max_w: f64::INFINITY, items }
        } else {
            let max_w = (seq.max_x - seq.min_x).max(tokens.px(40.0));
            let (w, h) = legend_size(&items, theme, tokens, max_w);
            canvas_h += h + tokens.px(1.0);
            canvas_w = canvas_w.max(seq.min_x + w + tokens.px(3.0));
            LegendBlock { x: seq.min_x, y: bottom + tokens.px(2.0), w, h, align: Align::Left, max_w, items }
        }
    });
    // The rule under the header: just above the first thing drawn.
    let content_top = sequence_content_top(layout, seq);
    let rule_y = (content_top - tokens.px(1.5)).round();
    let rule = (content_top.is_finite() && rule_y > 20.0).then_some((24.0, canvas_w - 24.0, rule_y));
    SequenceFrame { canvas_w, canvas_h, legend, rule }
}

/// Top of the first thing drawn under a sequence diagram's header.
fn sequence_content_top(layout: &LayoutResult, seq: &SequenceLayoutInfo) -> f64 {
    seq.groups.iter().map(|g| g.y).chain(layout.positions.values().map(|n| n.y)).fold(f64::INFINITY, f64::min)
}

/// Moves a sequence diagram down when the legend in its header would meet the rule: the
/// layout keeps room for the title and description only, as it knows no legend.
fn make_room_for_sequence_legend(compiled: &CompiledGraph, layout: &mut LayoutResult, theme: &Theme, tokens: &DesignTokens, margin_y: f64) {
    let Some(seq) = &layout.sequence_info else { return };
    let top = sequence_content_top(layout, seq);
    let Some(l) = sequence_frame(compiled, layout, seq, &theme.for_sequence(), tokens).legend.filter(|l| l.y < top) else { return };
    // The rule sits half way: `px(1.5)` under the legend, `px(1.5)` over the content.
    let least = l.y + l.h + tokens.px(3.0);
    if top >= least {
        return;
    }
    // As tall as a header with a description, so the rule stands as clear of either; whole
    // pixels, as the scene is snapped to them.
    let described = margin_y + tokens.title_band_for(true);
    let dy = (least - top).ceil().max((described - top).floor());
    for nl in layout.positions.values_mut() {
        nl.y += dy;
    }
    if let Some(seq) = &mut layout.sequence_info {
        seq.shift_down(dy);
    }
}

/// Minimum clear space between a block and anything drawn.
pub fn separation(tokens: &DesignTokens) -> f64 {
    tokens.px(3.0)
}








/// The narrowest a legend may make the description beside it, in average characters.
const LEAST_DESCRIPTION_CHARS: f64 = 40.0;

/// The title block with its description filling `width`, or the title where that is wider.
fn title_shape(title: &str, description: Option<&str>, width: f64, theme: &Theme, tokens: &DesignTokens) -> TitleBlock {
    let f = &theme.font;
    let title_lines: Vec<String> = title.lines().map(str::to_string).collect();
    let title_w = tokens.widest(&title_lines, f.title_size, true);
    let (title_lh, description_lh) = (tokens.line_height(f.title_size), tokens.line_height(f.description_size));
    let gap = tokens.px(0.25);
    let description_lines = description.map_or(Vec::new(), |d| fill_lines(d, width.max(title_w), |l| tokens.text_width(l, f.description_size, false)));
    let desc_w = tokens.widest(&description_lines, f.description_size, false);
    let h = title_lines.len() as f64 * title_lh + if description_lines.is_empty() { 0.0 } else { gap + description_lines.len() as f64 * description_lh };
    TitleBlock { x: 0.0, y: 0.0, w: title_w.max(desc_w), h, align: Align::Left, title_lines, description_lines, title_lh, description_lh, gap }
}

/// Where the title and legend go, and the resulting extent. Pure: no geometry moves.
pub fn compute_frame(compiled: &CompiledGraph, layout: &LayoutResult, plans: &HashMap<EdgeIndex, EdgeRoutingPlan>, theme: &Theme, tokens: &DesignTokens) -> Option<Frame> {
    let b = crate::canvas::content_bounds(compiled, layout, plans, tokens)?;
    let sep = separation(tokens);
    let area: Rect = (b.min_x, b.min_y, b.max_x, b.max_y);

    let items = legend_enabled(theme, compiled).then(|| legend_items(theme, compiled)).filter(|v| !v.is_empty());
    // --- A header band above the diagram: title left, legend right, a rule below ----
    // The band spans the diagram's width. Title and legend share a row when both fit;
    // otherwise the legend wraps onto its own row under the title. The rule separates
    // the band from the drawing, and the drawing starts `separation` below it.
    let width = (area.2 - area.0).max(tokens.px(40.0));
    let gap = tokens.px(2.0);
    let legend_shape = items.as_ref().map(|items| {
        let (w, h) = legend_size(items, theme, tokens, width);
        (width, w, h)
    });
    let shape = |width: f64| compiled.title.as_deref().map(|t| title_shape(t, compiled.description.as_deref(), width, theme, tokens));
    let mut title_shape = shape(width);
    // A description too long for one line wraps beside the legend, unless that would squeeze
    // it into a column: then it has the whole width, and the legend goes under it.
    let wraps = |t: &TitleBlock| t.description_lines.len() > compiled.description.as_deref().map_or(0, |d| d.lines().count());
    if let Some(l) = legend_shape.as_ref().filter(|_| title_shape.as_ref().is_some_and(wraps)) {
        let room = width - 2.0 * gap - l.1;
        if room >= LEAST_DESCRIPTION_CHARS * tokens.char_width(theme.font.description_size) {
            title_shape = shape(room).filter(|t| t.w <= room).or(title_shape);
        }
    }
    let title_w = title_shape.as_ref().map_or(0.0, |t| t.w);
    let title_h = title_shape.as_ref().map_or(0.0, |t| t.h);
    let same_row = match (&title_shape, &legend_shape) {
        (Some(_), Some(l)) => title_w + 2.0 * gap + l.1 <= width,
        _ => false,
    };
    let legend_h = legend_shape.as_ref().map_or(0.0, |l| l.2);
    let band_h = if title_shape.is_some() && legend_shape.is_some() {
        if same_row { title_h.max(legend_h) } else { title_h + gap + legend_h }
    } else {
        title_h + legend_h
    };
    let (mut title, mut legend, mut rule) = (None, None, None);
    if band_h > 0.0 {
        let rule_y = (area.1 - sep).round();
        let band_top = (rule_y - tokens.px(1.5) - band_h).round();
        let band_right = area.0 + width.max(title_w);
        if let Some(t) = &title_shape {
            title = Some(TitleBlock { x: area.0.round(), y: band_top, align: Align::Left, ..t.clone() });
        }
        if let Some(&(max_w, w, h)) = legend_shape.as_ref() {
            let (x, y, align) = if title_shape.is_none() {
                (area.0, band_top, Align::Left)
            } else if same_row {
                (band_right - w, band_top, Align::Right)
            } else {
                (area.0, band_top + title_h + gap, Align::Left)
            };
            legend = Some(LegendBlock { x: x.round(), y: y.round(), w, h, align, max_w, items: items.clone().unwrap_or_default() });
        }
        rule = Some((area.0.round(), band_right.round(), rule_y));
    }

    let (mut min_x, mut min_y, mut max_x, mut max_y) = area;
    for (x, y, w, h) in title.iter().map(|t| (t.x, t.y, t.w, t.h)).chain(legend.iter().map(|l| (l.x, l.y, l.w, l.h))) {
        (min_x, min_y, max_x, max_y) = (min_x.min(x), min_y.min(y), max_x.max(x + w), max_y.max(y + h));
    }
    if let Some((x0, x1, _)) = rule {
        (min_x, max_x) = (min_x.min(x0), max_x.max(x1));
    }
    Some(Frame { title, legend, rule, min_x, min_y, max_x, max_y })
}

/// Place the blocks, then translate the scene so everything — blocks included — starts
/// at `(margin_x, margin_y)`; the canvas mirrors that margin on the right and bottom.
/// A sequence diagram has its place already; it only makes room for its legend.
pub fn place_frame(
    compiled: &CompiledGraph,
    layout: &mut LayoutResult,
    plans: &mut HashMap<EdgeIndex, EdgeRoutingPlan>,
    theme: &Theme,
    tokens: &DesignTokens,
    margin_x: f64,
    margin_y: f64,
) -> Option<Frame> {
    if layout.sequence_info.is_some() {
        make_room_for_sequence_legend(compiled, layout, theme, tokens, margin_y);
        return None;
    }
    let f = compute_frame(compiled, layout, plans, theme, tokens)?;
    let (dx, dy) = ((margin_x - f.min_x).round(), (margin_y - f.min_y).round());
    for nl in layout.positions.values_mut() {
        nl.x += dx;
        nl.y += dy;
    }
    for r in layout.fixed_group_rects.iter_mut().flatten().flatten() {
        r.0 += dx;
        r.1 += dy;
    }
    for plan in plans.values_mut() {
        for p in plan.waypoints.iter_mut().chain(plan.junction.iter_mut()).chain(plan.start.iter_mut()) {
            p.0 += dx;
            p.1 += dy;
        }
        plan.channel_y += dy;
        plan.corridor_x += dx;
    }
    compute_frame(compiled, layout, plans, theme, tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_band_sits_above_the_diagram_with_a_rule_between() {
        use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};
        let node = |id: &str| NodeDef { id: id.into(), label: id.to_uppercase(), node_type: "service".into(), ..Default::default() };
        let compiled = rdg_graph::build_graph(&DiagramPayload {
            title: Some("Checkout".into()),
            description: Some("Orders and payments".into()),
            nodes: vec![node("a"), node("b")],
            edges: vec![EdgeDef { from: "a".into(), to: "b".into(), ..Default::default() }],
            ..Default::default()
        })
        .unwrap();
        let config = rdg_layout::LayoutConfig::default();
        let layout = rdg_layout::compute_layout(&compiled, &config).unwrap();
        let plans = crate::routing::plan_all_edge_routes(&compiled, &layout, rdg_dispatch::RoutingAlgorithm::VisibilityGraphAStar, &config.tokens, 0.0);
        let theme = Theme::builtin("light").unwrap();
        let f = compute_frame(&compiled, &layout, &plans, &theme, &config.tokens).unwrap();
        let t = f.title.as_ref().unwrap();
        let (_, _, rule_y) = f.rule.unwrap();
        let top = layout.positions.values().map(|n| n.y).fold(f64::INFINITY, f64::min);
        assert!(t.y + t.h <= rule_y && rule_y < top, "title {}, rule {rule_y}, diagram {top}", t.y + t.h);
        if let Some(l) = &f.legend {
            assert!(l.y + l.h <= rule_y + 0.5);
        }
    }

    /// A sequence of three kinds of participant under `header`: its content top as laid
    /// out and once framed, and the frame drawn.
    fn framed_sequence(header: &str) -> (f64, f64, SequenceFrame) {
        let yaml = format!(
            "{header}\nparticipants: [{{id: web, label: Web App, type: client}}, {{id: api, label: Orders API, type: service}}, {{id: db, label: Orders DB, type: database}}]\n\
             sequence: [{{from: web, to: api, label: place the order}}, {{from: api, to: db, label: insert the order row}}]\n"
        );
        let mut compiled = rdg_graph::build_graph(&rdg_schema::DiagramPayload::from_yaml(&yaml).unwrap()).unwrap();
        let theme = Theme::builtin("light").unwrap();
        crate::look::prepare_graph(&theme, &mut compiled);
        let config = rdg_layout::LayoutConfig::default();
        let mut layout = rdg_layout::compute_sequence_layout(&compiled, &config).unwrap();
        let before = sequence_content_top(&layout, layout.sequence_info.as_ref().unwrap());
        place_frame(&compiled, &mut layout, &mut HashMap::new(), &theme, &config.tokens, config.margin_x, config.margin_y);
        let seq = layout.sequence_info.as_ref().unwrap();
        let frame = sequence_frame(&compiled, &layout, seq, &theme.for_sequence(), &config.tokens);
        (before, sequence_content_top(&layout, seq), frame)
    }

    #[test]
    fn a_sequences_header_rule_clears_the_legend_beside_its_title() {
        let gap = DesignTokens::default().px(1.5);
        for header in ["title: Orders", ""] {
            let (_, top, frame) = framed_sequence(header);
            let (l, (_, _, rule_y)) = (frame.legend.unwrap(), frame.rule.expect("a rule under the header"));
            assert!(l.y < rule_y, "the legend is in the header");
            assert!(l.y + l.h + gap <= rule_y && rule_y < top, "`{header}`: legend to {}, rule {rule_y}, content {top}", l.y + l.h);
        }
    }

    #[test]
    fn a_sequence_with_a_description_stays_where_it_was_laid_out() {
        let (before, top, frame) = framed_sequence("title: Orders\ndescription: How an order is stored");
        let l = frame.legend.unwrap();
        assert!(l.y < top, "the legend is in the header");
        assert_eq!(before, top);
    }

    /// The frame of `n` nodes in a row under one, a short title over a long description.
    fn framed_row(n: usize, legend: bool) -> (Frame, DesignTokens) {
        let nodes: String = (0..=n).map(|i| format!("  - {{id: n{i}, label: box {i}, type: {}}}\n", ["service", "database"][i % 2])).collect();
        let edges: String = (1..=n).map(|i| format!("  - {{from: n0, to: n{i}}}\n")).collect();
        let description = "Every order is written once, sent on to whoever asked for it and kept until the last reader has seen it, so a slow reader loses nothing and a new reader can start from the first order ever placed";
        let yaml = format!("title: Orders\ndescription: {description}\nlegend: {legend}\nnodes:\n{nodes}edges:\n{edges}");
        let theme = Theme::builtin("light").unwrap();
        let mut compiled = rdg_graph::build_graph(&rdg_schema::DiagramPayload::from_yaml(&yaml).unwrap()).unwrap();
        crate::look::prepare_graph(&theme, &mut compiled);
        let config = rdg_layout::LayoutConfig::default();
        let layout = rdg_layout::compute_layout(&compiled, &config).unwrap();
        let plans = crate::routing::plan_all_edge_routes(&compiled, &layout, rdg_dispatch::RoutingAlgorithm::VisibilityGraphAStar, &config.tokens, 0.0);
        (compute_frame(&compiled, &layout, &plans, &theme, &config.tokens).unwrap(), config.tokens)
    }

    #[test]
    fn a_description_fills_its_header_and_not_the_width_of_its_title() {
        let (f, tokens) = framed_row(6, false);
        let (t, (x0, x1, _)) = (f.title.unwrap(), f.rule.unwrap());
        let size = Theme::builtin("light").unwrap().font.description_size;
        let (first, next) = (&t.description_lines[0], t.description_lines[1].split(' ').next().unwrap());
        assert!(t.w <= x1 - x0 + 0.5, "the text is {} wide under a rule of {}", t.w, x1 - x0);
        assert!(tokens.text_width(&format!("{first} {next}"), size, false) > x1 - x0 - 0.5, "`{next}` fits after `{first}`");
    }

    #[test]
    fn a_long_description_stops_short_of_the_legend_or_has_the_header_to_itself() {
        let (mut beside, mut under) = (0, 0);
        for n in 2..=8 {
            let (f, tokens) = framed_row(n, true);
            let (t, l, (x0, x1, _)) = (f.title.unwrap(), f.legend.unwrap(), f.rule.unwrap());
            let least = LEAST_DESCRIPTION_CHARS * tokens.char_width(Theme::builtin("light").unwrap().font.description_size);
            if l.y < t.y + t.h {
                beside += 1;
                let gap = l.x - (t.x + t.w);
                assert!(gap >= tokens.px(4.0) - 1.0, "{n} nodes: the description ends {gap} before the legend");
                assert!(l.x - tokens.px(4.0) - t.x >= least - 1.0, "{n} nodes: squeezed beside the legend");
            } else {
                under += 1;
                assert!(x1 - x0 - tokens.px(4.0) - l.w < least + 1.0, "{n} nodes: the legend had room beside the description");
            }
        }
        assert!(beside > 0 && under > 0, "{beside} beside, {under} under");
    }
}
