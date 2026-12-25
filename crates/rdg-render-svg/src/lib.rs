//! SVG rendering backend.
//!
//! Hand-rolled SVG (via `quick-xml`). Every colour, font, stroke and size comes from the
//! [`Theme`], through the looks resolved in `rdg_render_core::look` — the same ones the
//! draw.io backend uses, so both outputs agree.

mod chart;
mod interactive;
mod path;
mod readout;
mod sequence;

pub use chart::render_chart_svg;

use anyhow::Result;
use quick_xml::{
    Writer,
    events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event},
};
use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;

use petgraph::stable_graph::EdgeIndex;

use rdg_graph::{CompiledGraph, NodeData};
use rdg_layout::{DesignTokens, LayoutResult, NodeLayout};
use rdg_render_core::frame::Align;
use rdg_render_core::trunk;
use rdg_render_core::look::{LegendItem, NodeLook, edge_label_color, edge_look, group_look, legend_category, legend_heading_width, legend_row_width, legend_rows, legend_style, node_look};
use rdg_render_core::routing::EdgeRoutingPlan;
use rdg_render_core::theme::{ResolvedEdge, Theme};
use rdg_render_core::typography::{latex_to_unicode, parse_inline_spans, to_subscript, to_superscript};


use sequence::render_sequence_svg;

pub(crate) type W<'a> = Writer<Cursor<&'a mut Vec<u8>>>;

pub(crate) fn f1(v: f64) -> String {
    format!("{v:.1}")
}

pub(crate) fn el(w: &mut W, name: &str, attrs: &[(&str, String)]) -> Result<()> {
    let mut e = BytesStart::new(name);
    for (k, v) in attrs {
        e.push_attribute((*k, v.as_str()));
    }
    w.write_event(Event::Empty(e))?;
    Ok(())
}

pub(crate) fn open(w: &mut W, name: &str, attrs: &[(&str, String)]) -> Result<()> {
    let mut e = BytesStart::new(name);
    for (k, v) in attrs {
        e.push_attribute((*k, v.as_str()));
    }
    w.write_event(Event::Start(e))?;
    Ok(())
}

pub(crate) fn close(w: &mut W, name: &str) -> Result<()> {
    w.write_event(Event::End(BytesEnd::new(name)))?;
    Ok(())
}

pub(crate) fn text_el(w: &mut W, attrs: &[(&str, String)], content: &str) -> Result<()> {
    open(w, "text", attrs)?;
    w.write_event(Event::Text(BytesText::new(content)))?;
    close(w, "text")
}

/// Stroke dash attribute for a dash pattern.
pub(crate) fn dash_attr(dash: Option<&str>) -> Option<(&'static str, String)> {
    dash.map(|d| ("stroke-dasharray", d.to_string()))
}

/// A dash pattern fitted to a path `len` long that must start on a dash (`from`) and
/// end on one (`to`): with both, the pattern is stretched to the nearest whole number
/// of periods plus a dash; with only the end, it is laid back from there by an offset.
fn fit_dash(dash: &str, len: f64, from: bool, to: bool) -> (String, Option<f64>) {
    let marks: Vec<f64> = dash.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    // An odd list repeats to make an even one.
    let period = marks.iter().sum::<f64>() * if marks.len() % 2 == 1 { 2.0 } else { 1.0 };
    let Some(&first) = marks.first().filter(|_| to && period > 0.0) else {
        return (dash.to_string(), None);
    };
    if from {
        let k = ((len - first) / period).round().max(0.0);
        let scale = len / (k * period + first);
        return (marks.iter().map(|m| format!("{:.2}", m * scale)).collect::<Vec<_>>().join(" "), None);
    }
    let off = (first - len).rem_euclid(period);
    (dash.to_string(), (off > 0.05 && period - off > 0.05).then_some(off))
}

// ---------------------------------------------------------------------------
// Arrowhead markers
// ---------------------------------------------------------------------------

/// Arrowheads used, keyed by `(draw.io marker name, colour, filled)` → marker id. Ids are
/// stable per kind (`marker-er-many-…`, `marker-uml-triangle-…`) so they're greppable.
#[derive(Default)]
pub(crate) struct Markers(BTreeMap<(String, String, bool), String>);

impl Markers {
    pub(crate) fn id(&mut self, kind: &str, color: &str, filled: bool) -> Option<String> {
        let k = kind.to_ascii_lowercase();
        if k == "none" || k.is_empty() {
            return None;
        }
        let key = (k.clone(), color.to_string(), filled);
        let n = self.0.len();
        let family = match k.as_str() {
            "ermany" => "er-many",
            "erone" | "ermandone" => "er-one",
            "erzerotoone" => "er-zero-one",
            "block" | "blockthin" | "classic" | "classicthin" if !filled => "uml-triangle",
            "diamond" | "diamondthin" => "diamond",
            "oval" | "circle" => "circle",
            "open" | "openthin" => "open",
            _ => "arrow",
        };
        Some(self.0.entry(key).or_insert_with(|| format!("marker-{family}-{n}")).clone())
    }

    pub(crate) fn write_defs(&self, w: &mut W, size: f64) -> Result<()> {
        for ((kind, color, filled), id) in &self.0 {
            let s = size;
            let fill = if *filled { color.as_str() } else { "none" };
            // Drawn pointing right, tip at (s, s/2); `auto-start-reverse` flips tails.
            let (vw, vh, body) = match kind.as_str() {
                // Crow's foot: three prongs fanning out *onto* the entity (tip side), from a
                // point one head back along the line.
                "ermany" => (s * 1.6, s * 1.6, format!(
                    r#"<path d="M{x} {h} L{a} 0 M{x} {h} L{a} {b} M0 {h} L{a} {h}" fill="none" stroke="{color}" stroke-width="1.2"/>"#,
                    x = s * 0.3, a = s * 1.6, h = s * 0.8, b = s * 1.6
                )),
                "erone" | "ermandone" => (s * 1.6, s * 1.6, format!(
                    r#"<path d="M{a} 0 V{b} M{c} 0 V{b}" fill="none" stroke="{color}" stroke-width="1.2"/>"#,
                    a = s * 0.7, b = s * 1.6, c = s * 1.1
                )),
                "erzerotoone" => (s * 2.0, s * 1.6, format!(
                    r#"<circle cx="{cx}" cy="{cy}" r="{r}" fill="none" stroke="{color}" stroke-width="1.2"/><path d="M{x} 0 V{b}" stroke="{color}" stroke-width="1.2"/>"#,
                    cx = s * 0.6, cy = s * 0.8, r = s * 0.45, x = s * 1.5, b = s * 1.6
                )),
                "diamond" | "diamondthin" => (s * 2.0, s, format!(
                    r#"<path d="M0 {h} L{m} 0 L{e} {h} L{m} {s} Z" fill="{fill}" stroke="{color}" stroke-width="1"/>"#,
                    h = s / 2.0, m = s, e = s * 2.0
                )),
                "oval" | "circle" => (s, s, format!(r#"<circle cx="{h}" cy="{h}" r="{r}" fill="{fill}" stroke="{color}"/>"#, h = s / 2.0, r = s / 2.0 - 0.5)),
                "open" | "openthin" => (s, s, format!(
                    r#"<path d="M0 0 L{s} {h} L0 {s}" fill="none" stroke="{color}" stroke-width="1.3" stroke-linejoin="round"/>"#,
                    h = s / 2.0
                )),
                _ => (s, s, format!(
                    r#"<path d="M0 0 L{s} {h} L0 {s} Z" fill="{fill}" stroke="{color}" stroke-width="1" stroke-linejoin="round"/>"#,
                    h = s / 2.0
                )),
            };
            let markup = format!(
                r#"<marker id="{id}" viewBox="-1 -1 {a} {b}" refX="{vw}" refY="{ry}" markerWidth="{a}" markerHeight="{b}" markerUnits="userSpaceOnUse" orient="auto-start-reverse">{body}</marker>"#,
                a = vw + 2.0,
                b = vh + 2.0,
                ry = vh / 2.0,
            );
            w.write_event(Event::Text(BytesText::from_escaped(markup)))?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

/// Render the compiled, laid-out graph to an SVG string.
///
/// `edge_plans` is the output of [`rdg_render_core::review::compute_reviewed_layout`] for
/// this exact `layout` (see `rdg_render_drawio::render_drawio`). Ignored for sequence
/// diagrams, which never route edges.
///
/// # Errors
///
/// Returns an error if XML serialization fails (practically infallible).
pub fn render_svg(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    edge_plans: &HashMap<EdgeIndex, EdgeRoutingPlan>,
    theme: &Theme,
    background: Option<&str>,
    tokens: &DesignTokens,
) -> Result<String> {
    if let Some(seq) = &layout.sequence_info {
        return render_sequence_svg(compiled, layout, seq, theme, background, tokens);
    }
    let f = &theme.font;

    // Canvas = everything drawn — title and legend blocks included, each placed in the
    // diagram's largest white patch — plus a margin mirroring the left/top one.
    let frame = rdg_render_core::frame::compute_frame(compiled, layout, edge_plans, theme, tokens);
    let (canvas_w, canvas_h) = frame.as_ref().map_or((0.0, 0.0), |f| f.canvas_size());
    let canvas_w = canvas_w.max(tokens.px(15.0));
    let canvas_h = canvas_h.max(tokens.px(12.5));

    // --- Resolve edges first: their looks decide which markers exist -------------
    let mut markers = Markers::default();
    struct EdgeDraw {
        pts: Vec<(f64, f64)>,
        look: ResolvedEdge,
        head: Option<String>,
        tail: Option<String>,
    }
    let mut edges: Vec<(EdgeIndex, EdgeDraw)> = Vec::new();
    for edge_idx in compiled.graph.edge_indices() {
        let edge_data = &compiled.graph[edge_idx];
        let Some(plan) = edge_plans.get(&edge_idx) else { continue };
        let Some(pts) = rdg_render_core::annotate::edge_polyline(compiled, layout, edge_idx, Some(plan), tokens) else {
            continue;
        };
        let look = edge_look(theme, edge_data);
        // An arrow that joins a bundle's trunk ends at a junction dot, not an arrowhead.
        let head = if plan.junction.is_some() { None } else { markers.id(&look.head, &look.color, look.head_fill) };
        let tail = if plan.start.is_some() { None } else { look.tail.as_deref().and_then(|t| markers.id(t, &look.color, look.tail_fill)) };
        edges.push((edge_idx, EdgeDraw { pts, look, head, tail }));
    }

    // The interactive structure (docs section 300): ids, layers and item groups, only
    // when highlight, tooltips or steps (on a diagram that has steps, section 303) is on;
    // flow alone needs only the root id and its style (section 302). Off, nothing below
    // writes a byte of it.
    let fx = compiled.interactive;
    let drawn: Vec<EdgeIndex> = edges.iter().map(|(i, _)| *i).collect();
    let step_order = if fx.steps { interactive::step_order(compiled, &drawn) } else { Vec::new() };
    let steps = !step_order.is_empty();
    let on = fx.highlight || fx.tooltips || steps;
    let root = (on || fx.flow).then(|| interactive::root_id(compiled));
    let legend_keys = (fx.highlight || steps) && frame.as_ref().is_some_and(|f| f.legend.is_some());
    let layer = |w: &mut W, class: &str| if on { open(w, "g", &[("class", class.into())]) } else { Ok(()) };
    let end_layer = |w: &mut W| if on { close(w, "g") } else { Ok(()) };

    let mut buf = Vec::with_capacity(16384);
    let mut w = Writer::new_with_indent(Cursor::new(&mut buf), b' ', 2);
    w.write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))?;
    let mut root_attrs = vec![
        ("xmlns", "http://www.w3.org/2000/svg".into()),
        ("xmlns:xlink", "http://www.w3.org/1999/xlink".into()),
        ("version", "1.1".into()),
        ("width", format!("{}", canvas_w.round())),
        ("height", format!("{}", canvas_h.round())),
        ("viewBox", format!("0 0 {} {}", canvas_w.round(), canvas_h.round())),
        ("font-family", f.family.clone()),
    ];
    interactive::root_attrs(&mut root_attrs, root.as_deref(), on, &step_order);
    open(&mut w, "svg", &root_attrs)?;

    // --- Background, grid, defs ------------------------------------------------------
    let bg = background.unwrap_or(&theme.canvas.background).to_string();
    open(&mut w, "defs", &[])?;
    if theme.node.shadow {
        let shadow = if theme.mode == rdg_render_core::theme::Mode::Dark { "0.35" } else { "0.10" };
        w.write_event(Event::Text(BytesText::from_escaped(format!(
            r##"<filter id="card-shadow" x="-10%" y="-10%" width="120%" height="140%"><feDropShadow dx="0" dy="2" stdDeviation="2.5" flood-color="#000000" flood-opacity="{shadow}"/></filter>"##
        ))))?;
    }
    if let Some(grid) = &theme.canvas.grid {
        let g = theme.canvas.grid_spacing;
        w.write_event(Event::Text(BytesText::from_escaped(format!(
            r#"<pattern id="canvas-grid" width="{g}" height="{g}" patternUnits="userSpaceOnUse"><circle cx="1" cy="1" r="1" fill="{grid}"/></pattern>"#
        ))))?;
    }
    markers.write_defs(&mut w, theme.edge.head_size)?;
    if let Some(id) = &root {
        interactive::write_effects(&mut w, id, theme, &bg, fx.highlight, fx.flow, steps)?;
    }
    close(&mut w, "defs")?;
    el(&mut w, "rect", &[("width", "100%".into()), ("height", "100%".into()), ("fill", bg.clone())])?;
    if theme.canvas.grid.is_some() {
        el(&mut w, "rect", &[("width", "100%".into()), ("height", "100%".into()), ("fill", "url(#canvas-grid)".into())])?;
    }
    let shadow_attr = || theme.node.shadow.then(|| ("filter", "url(#card-shadow)".to_string()));

    // --- Title -----------------------------------------------------------------------
    if let Some(t) = frame.as_ref().and_then(|f| f.title.as_ref()) {
        // Lines anchored to the side the block is aligned to.
        let (ax, anchor) = match t.align {
            Align::Left => (t.x, "start"),
            Align::Center => (t.x + t.w / 2.0, "middle"),
            Align::Right => (t.x + t.w, "end"),
        };
        let mut y = t.y;
        for line in &t.title_lines {
            text_el(
                &mut w,
                &[("x", f1(ax)), ("y", f1(y + t.title_lh * 0.78)), ("text-anchor", anchor.into()), ("font-size", format!("{}", f.title_size)), ("font-weight", "bold".into()), ("fill", theme.title.color.clone())],
                line,
            )?;
            y += t.title_lh;
        }
        if !t.description_lines.is_empty() {
            y += t.gap;
        }
        for line in &t.description_lines {
            text_el(
                &mut w,
                &[("x", f1(ax)), ("y", f1(y + t.description_lh * 0.78)), ("text-anchor", anchor.into()), ("font-size", format!("{}", f.description_size)), ("fill", theme.title.description_color.clone())],
                line,
            )?;
            y += t.description_lh;
        }
    }

    // --- Groups: outer boxes first, so inner ones are drawn over them ---------------------
    let rects = rdg_layout::groups::group_rects(compiled, layout, tokens);
    let (inset_x, inset_y) = rdg_layout::groups::group_title_inset(tokens);
    let (icon_size, icon_gap) = rdg_layout::groups::group_icon_size(tokens);
    layer(&mut w, "rdg-groups")?;
    for gi in compiled.group_tree.outer_first() {
        let (group, Some((gx, gy, gw, gh))) = (&compiled.groups[gi], rects[gi]) else { continue };
        let look = group_look(theme, group);
        if let Some(id) = root.as_deref().filter(|_| on) {
            let mut attrs = vec![("class", "rdg-group".into()), ("data-group", group.id.clone())];
            if fx.highlight {
                attrs.push(("id", format!("{id}-g{gi}")));
            }
            open(&mut w, "g", &attrs)?;
        }
        let mut attrs = vec![
            ("x", f1(gx)),
            ("y", f1(gy)),
            ("width", f1(gw)),
            ("height", f1(gh)),
            ("rx", f1(look.corner_radius)),
            ("fill", look.fill.clone()),
            ("fill-opacity", format!("{:.3}", look.fill_opacity)),
            ("stroke", look.stroke.clone()),
            ("stroke-width", f1(look.stroke_width)),
        ];
        attrs.extend(dash_attr(look.dash.as_deref()));
        el(&mut w, "rect", &attrs)?;
        let mut tx = gx + inset_x;
        let ty = gy + inset_y + tokens.line_height(f.group_title_size) * 0.8;
        let title_lines: Vec<String> = rdg_layout::groups::group_title_lines(group, tokens, layout.group_title_wrapped.contains(&gi))
            .into_iter()
            .map(|l| if theme.group.title_uppercase { l.to_uppercase() } else { l })
            .collect();
        // The title (and its icon) is the group's hit target, so a pointer crossing the
        // box between its nodes does not flip to the group (docs section 301).
        let titled = fx.highlight && !title_lines.is_empty();
        if titled {
            let key = |prefix: char, mut ks: Vec<usize>| {
                ks.sort_unstable();
                ks.iter().map(|k| format!("{prefix}{k}")).collect::<Vec<_>>().join(" ")
            };
            let inner: Vec<usize> = (0..compiled.groups.len()).filter(|&d| compiled.group_tree.contains(gi, d)).collect();
            open(
                &mut w,
                "g",
                &[
                    ("class", "rdg-group-title".into()),
                    ("data-group", group.id.clone()),
                    ("data-nodes", key('n', compiled.nodes_within(gi).iter().map(|n| n.index()).collect())),
                    ("data-groups", key('g', inner)),
                    ("tabindex", "0".into()),
                    ("aria-label", format!("Group {}", interactive::plain(&group.label))),
                ],
            )?;
        }
        if let Some(icon) = group.resolved_icon() {
            if let Some(m) = rdg_icons::render_icon_svg(&icon, theme.icon_style(), tx, ty - icon_size * 0.8, icon_size, &format!("g{gi}-")) {
                w.write_event(Event::Text(BytesText::from_escaped(m)))?;
                tx += icon_size + icon_gap;
            }
        }
        for (li, line) in title_lines.iter().enumerate() {
            let mut title_attrs = vec![
                ("x", f1(tx)),
                ("y", f1(ty + li as f64 * tokens.line_height(f.group_title_size))),
                ("font-size", format!("{}", look.title_size)),
                ("font-weight", if look.title_bold { "bold" } else { "normal" }.into()),
                ("fill", look.title_color.clone()),
            ];
            if let Some(font) = &look.font {
                title_attrs.push(("font-family", font.clone()));
            }
            text_el(&mut w, &title_attrs, line)?;
        }
        if titled {
            close(&mut w, "g")?;
        }
        if on {
            close(&mut w, "g")?;
        }
    }
    end_layer(&mut w)?;

    // --- Edges (under nodes) -----------------------------------------------------------
    // Line jumps: when the diagram has crossings to spare (or the theme asks), a
    // horizontal leg hops over every vertical one it crosses, so no crossing can be read
    // as a junction.
    let listed: Vec<(EdgeIndex, &[(f64, f64)])> = edges.iter().map(|(i, e)| (*i, e.pts.as_slice())).collect();
    let crossing_count = trunk::crossings_once(&listed, &trunk::bus_points(compiled, layout, edge_plans)).len();
    let jumps_on = theme.edge.line_jumps || crossing_count >= rdg_render_core::routing::JUMPS_FROM_CROSSINGS;
    // A bundle's members meet at one dot on the trunk (docs section 64); a corner that
    // holds the dot is drawn square (section 56). One dot per point, drawn over the lines.
    let mut dots: Vec<((f64, f64), &EdgeDraw)> = Vec::new();
    for (e_idx, e) in &edges {
        let Some(p) = edge_plans.get(e_idx) else { continue };
        for j in [p.start.map(|_| e.pts[0]), p.junction.map(|_| e.pts[e.pts.len() - 1])].into_iter().flatten() {
            if !dots.iter().any(|(d, _)| (d.0 - j.0).abs() < 0.5 && (d.1 - j.1).abs() < 0.5) {
                dots.push((j, e));
            }
        }
    }
    let tees: Vec<(f64, f64)> = dots.iter().map(|d| d.0).collect();
    let paths: Vec<(EdgeIndex, &[(f64, f64)])> = edges.iter().map(|(i, e)| (*i, e.pts.as_slice())).collect();
    let head_len = |e: &EdgeDraw| (if e.tail.is_some() { theme.edge.head_size } else { 0.0 }, if e.head.is_some() { theme.edge.head_size } else { 0.0 });
    let strokes = trunk::strokes(&paths, edge_plans, |i| edges.iter().find(|(o, _)| *o == i).map_or((0.0, 0.0), |(_, e)| head_len(e)));
    // Where each drawn stroke starts and ends: a junction dot belongs to every arrow
    // with a stroke ending at it.
    let mut stroke_ends: Vec<(EdgeIndex, (f64, f64))> = Vec::new();
    layer(&mut w, "rdg-edges")?;
    for (k, (e_idx, e)) in edges.iter().enumerate() {
        let e_idx = *e_idx;
        if let Some(id) = root.as_deref().filter(|_| on) {
            let mut attrs = edge_attrs(compiled, e_idx, id, compiled.graph[e_idx].step.clone());
            attrs.extend(legend_style(theme, &compiled.graph[e_idx]).filter(|_| legend_keys).map(|k| ("data-style", k)));
            open(&mut w, "g", &attrs)?;
            if fx.tooltips {
                tooltip(&mut w, &edge_words(compiled, e_idx, " → "))?;
            }
        }
        let jumps: Vec<(f64, f64)> = if jumps_on {
            edges.iter().enumerate().filter(|(o, _)| *o != k).flat_map(|(_, (_, other))| rdg_render_core::polish::crossing_points(&e.pts, &other.pts)).collect()
        } else {
            Vec::new()
        };
        // The line is drawn once, stroke by stroke: heavier where its bundle shares it
        // (docs section 58), each stroke's dashes anchored where members meet it
        // (section 62).
        let total: f64 = e.pts.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
        let whole = [trunk::Stroke { from: 0.0, to: total, heavy: false, dash_from: false, dash_to: false }];
        let own = strokes.get(&e_idx).map_or(&whole[..], Vec::as_slice);
        // Corners as the whole line takes them, so a stroke cut near one keeps its curve.
        let line = &e.pts;
        let last = line.len() - 1;
        let radii = path::fillet_radii(line, &tees);
        let radius_at = |p: (f64, f64)| line[1..last].iter().position(|q| (q.0 - p.0).abs() < 1e-6 && (q.1 - p.1).abs() < 1e-6).map_or(0.0, |i| radii[i]);
        for s in own {
            let (at_start, at_end) = (s.from <= 0.0, s.to >= total);
            let pts = if own.len() == 1 { e.pts.clone() } else { trunk::sub_path(&e.pts, s.from, s.to) };
            if pts.len() < 2 {
                continue;
            }
            let n = pts.len();
            stroke_ends.extend([(e_idx, pts[0]), (e_idx, pts[n - 1])]);
            let corners: Vec<f64> = if own.len() == 1 { radii.clone() } else { pts[1..n - 1].iter().map(|&p| radius_at(p)).collect() };
            let d = path::build_with_radii(&pts, &corners, &jumps, tokens.px(path::JUMP_RADIUS));
            let weight = if s.heavy { theme.edge.trunk_width } else { 1.0 };
            let len = path::path_length(&d);
            // One pattern at every weight, so lines that end at one bus point and overlap
            // there keep one dash phase (docs section 64).
            let (dash, offset) = e.look.dash.as_deref().map_or((None, None), |p| {
                let (p, o) = fit_dash(p, len, s.dash_from, s.dash_to);
                (Some(p), o)
            });
            let mut attrs = vec![("d", d), ("fill", "none".into()), ("stroke", e.look.color.clone()), ("stroke-width", f1(e.look.width * weight))];
            attrs.extend(dash_attr(dash.as_deref()));
            attrs.extend(offset.map(|o| ("stroke-dashoffset", f1(o))));
            // A stroke its bus shares lights with every member (docs sections 300, 303).
            if fx.highlight || steps {
                let riders = trunk::riders(e_idx, &e.pts, edge_plans, s);
                if !riders.is_empty() {
                    let mut all: Vec<usize> = riders.iter().chain([&e_idx]).map(|i| i.index()).collect();
                    all.sort_unstable();
                    attrs.push(("data-edges", all.iter().map(|k| format!("e{k}")).collect::<Vec<_>>().join(" ")));
                }
            }
            // Marching dashes towards the head: forward unless the head is drawn at the
            // path's start only (docs section 302).
            if let Some(style) = dash.as_deref().filter(|_| fx.flow).and_then(|d| interactive::flow_style(d, offset, e.head.is_some() || e.tail.is_none())) {
                attrs.extend([("class", "rdg-flow".into()), ("style", style)]);
            }
            if let Some(m) = e.head.as_ref().filter(|_| at_end) {
                attrs.push(("marker-end", format!("url(#{m})")));
            }
            if let Some(m) = e.tail.as_ref().filter(|_| at_start) {
                attrs.push(("marker-start", format!("url(#{m})")));
            }
            el(&mut w, "path", &attrs)?;
        }
        if on {
            close(&mut w, "g")?;
        }
    }
    end_layer(&mut w)?;
    layer(&mut w, "rdg-dots")?;
    for (j, e) in &dots {
        let mut attrs = vec![("cx", f1(j.0)), ("cy", f1(j.1)), ("r", f1(e.look.width + 2.0)), ("fill", e.look.color.clone())];
        if on {
            let mut at: Vec<usize> = stroke_ends.iter().filter(|(_, p)| (p.0 - j.0).abs() < 0.5 && (p.1 - j.1).abs() < 0.5).map(|(i, _)| i.index()).collect();
            at.sort_unstable();
            at.dedup();
            attrs.extend([("class", "rdg-dot".into()), ("data-edges", at.iter().map(|k| format!("e{k}")).collect::<Vec<_>>().join(" "))]);
        }
        el(&mut w, "circle", &attrs)?;
    }
    end_layer(&mut w)?;

    // --- Nodes ---------------------------------------------------------------------------
    let mut icon_n = 0usize;
    layer(&mut w, "rdg-nodes")?;
    for node_idx in compiled.graph.node_indices() {
        let nd = &compiled.graph[node_idx];
        let Some(nl) = layout.positions.get(&node_idx) else { continue };
        let look = node_look(theme, nd);
        icon_n += 1;
        if let Some(id) = root.as_deref().filter(|_| on) {
            let mut attrs = vec![("class", "rdg-node".into()), ("id", format!("{id}-n{}", node_idx.index())), ("data-id", nd.id.clone())];
            attrs.extend(legend_category(theme, nd).filter(|_| legend_keys).map(|c| ("data-category", c)));
            attrs.extend([("tabindex", "0".into()), ("aria-label", interactive::plain(nd.heading()))]);
            open(&mut w, "g", &attrs)?;
            if fx.tooltips {
                tooltip(&mut w, &node_tip(nd))?;
            }
        }
        draw_node(&mut w, theme, tokens, nd, nl, &look, icon_n, &shadow_attr)?;
        if on {
            close(&mut w, "g")?;
        }
    }
    end_layer(&mut w)?;

    // --- Edge labels and flow badges, on top ---------------------------------------------
    let annotations = rdg_render_core::annotate::place_edge_annotations(compiled, layout, edge_plans, tokens, rdg_render_core::annotate::Seat::OnLine);
    layer(&mut w, "rdg-labels")?;
    for (edge_idx, e) in &edges {
        let Some(spot) = annotations.labels.get(edge_idx) else { continue };
        if annotations.folded.contains(edge_idx) {
            continue;
        }
        if on {
            open(&mut w, "g", &[("class", "rdg-label".into()), ("data-edge", interactive::owners(compiled, *edge_idx, &drawn, Some(&annotations.folded)))])?;
        }
        let (x, y, pw, ph) = spot.rect();
        let leader = e.look.label_color.clone().unwrap_or_else(|| if theme.edge_label.use_edge_color { e.look.color.clone() } else { theme.edge_label.color.clone() });
        let color = edge_label_color(theme, &e.look);
        // A label standing off its line is tied to it by a thin leader, from the point
        // on the line to the nearest point of the box.
        if spot.leader {
            let (ax, ay) = spot.anchor;
            let (bx, by) = (ax.clamp(x, x + pw), ay.clamp(y, y + ph));
            el(&mut w, "line", &[("x1", f1(ax)), ("y1", f1(ay)), ("x2", f1(bx)), ("y2", f1(by)), ("stroke", leader), ("stroke-width", "0.8".into()), ("stroke-opacity", "0.8".into())])?;
        }
        el(
            &mut w,
            "rect",
            &[("x", f1(x)), ("y", f1(y)), ("width", f1(pw)), ("height", f1(ph)), ("rx", "2".into()), ("fill", theme.edge_label.background.clone())],
        )?;
        let lines: Vec<&str> = spot.text.lines().collect();
        let line_h = ph / lines.len().max(1) as f64;
        for (i, line) in lines.iter().enumerate() {
            let baseline = y + line_h * (i as f64 + 0.5) + e.look.label_size * 0.35;
            let mut attrs = vec![
                ("x", f1(spot.cx)),
                ("y", f1(baseline)),
                ("text-anchor", "middle".into()),
                ("font-size", format!("{}", e.look.label_size)),
                ("fill", color.clone()),
            ];
            if let Some(font) = &e.look.font {
                attrs.push(("font-family", font.clone()));
            }
            text_el(&mut w, &attrs, line)?;
        }
        if on {
            close(&mut w, "g")?;
        }
    }
    for edge_idx in compiled.graph.edge_indices() {
        let Some(step) = compiled.graph[edge_idx].step.as_deref() else { continue };
        // The badge at the source and, on a long arrow, a smaller one before the head.
        // A circle, or a pill for a longer step (`16a`): same height, rounded ends.
        // The far-end badge is hollow (the badge colour as a ring and the number, the
        // canvas behind), an echo of the one at the source rather than a second step.
        let spots = [
            (annotations.badges.get(&edge_idx), rdg_render_core::annotate::badge_size(step, tokens), f.badge_size, false),
            (annotations.end_badges.get(&edge_idx), rdg_render_core::annotate::end_badge_size(step, tokens), f.badge_size * rdg_render_core::annotate::END_BADGE_SCALE, true),
        ];
        for (spot, (bw, bh), font, hollow) in spots {
            let Some(&(bx, by)) = spot else { continue };
            if on {
                open(&mut w, "g", &[("class", "rdg-badge".into()), ("data-edge", interactive::owners(compiled, edge_idx, &drawn, None))])?;
            }
            let (fill, text_fill) = if hollow { (theme.canvas.background.clone(), theme.badge.fill.clone()) } else { (theme.badge.fill.clone(), theme.badge.text.clone()) };
            let mut attrs = vec![("x", f1(bx - bw / 2.0)), ("y", f1(by - bh / 2.0)), ("width", f1(bw)), ("height", f1(bh)), ("rx", f1(bh / 2.0)), ("fill", fill)];
            if hollow {
                attrs.push(("stroke", theme.badge.fill.clone()));
                attrs.push(("stroke-width", "1.5".into()));
            }
            el(&mut w, "rect", &attrs)?;
            text_el(
                &mut w,
                &[
                    ("x", f1(bx)),
                    ("y", f1(by + font * 0.35)),
                    ("text-anchor", "middle".into()),
                    ("font-size", format!("{font}")),
                    ("font-weight", "bold".into()),
                    ("fill", text_fill),
                ],
                step,
            )?;
            if on {
                close(&mut w, "g")?;
            }
        }
    }
    end_layer(&mut w)?;

    // --- Legend ------------------------------------------------------------------------
    if let Some(l) = frame.as_ref().and_then(|f| f.legend.as_ref()) {
        layer(&mut w, "rdg-legend")?;
        draw_legend(&mut w, theme, tokens, &l.items, l.x, l.y, l.max_w, l.w, l.align, legend_keys)?;
        end_layer(&mut w)?;
    }
    if let Some((x0, x1, y)) = frame.as_ref().and_then(|f| f.rule) {
        el(&mut w, "line", &[("x1", f1(x0)), ("y1", f1(y)), ("x2", f1(x1)), ("y2", f1(y)), ("stroke", theme.title.rule_color.clone()), ("stroke-width", "1".into())])?;
    }

    close(&mut w, "svg")?;
    Ok(String::from_utf8(buf)?)
}

/// `<title>` as the first child of an item group: its tooltip (docs section 300).
pub(crate) fn tooltip(w: &mut W, text: &str) -> Result<()> {
    open(w, "title", &[])?;
    w.write_event(Event::Text(BytesText::new(text)))?;
    close(w, "title")
}

/// A node's tooltip: the heading, then the technology and the `metadata` note, one per line.
pub(crate) fn node_tip(nd: &rdg_graph::NodeData) -> String {
    let lines: Vec<String> = [Some(interactive::plain(nd.heading())), nd.technology.as_deref().map(interactive::plain), nd.metadata.as_deref().map(str::trim).map(String::from)]
        .into_iter()
        .flatten()
        .filter(|l| !l.is_empty())
        .collect();
    lines.join("\n")
}

/// An arrow in words, its ends joined by `join`: `Web app to api-gateway: HTTPS`.
pub(crate) fn edge_words(compiled: &CompiledGraph, e: EdgeIndex, join: &str) -> String {
    let name = |n: petgraph::stable_graph::NodeIndex| interactive::plain(compiled.graph[n].heading());
    let mut s = interactive::user_ends(compiled, e).map_or_else(String::new, |(a, b)| format!("{}{join}{}", name(a), name(b)));
    if let Some(label) = compiled.graph[e].label.as_deref().map(interactive::plain).filter(|l| !l.is_empty()) {
        s = format!("{s}: {label}");
    }
    s
}

/// Attributes of an arrow's group (docs section 300); `step` is its `data-step`.
pub(crate) fn edge_attrs(compiled: &CompiledGraph, e: EdgeIndex, root: &str, step: Option<String>) -> Vec<(&'static str, String)> {
    let k = e.index();
    let mut a = vec![("class", "rdg-edge".into()), ("id", format!("{root}-e{k}")), ("data-edge", format!("e{k}"))];
    if let Some((s, t)) = interactive::user_ends(compiled, e) {
        a.extend([("data-from", compiled.graph[s].id.clone()), ("data-to", compiled.graph[t].id.clone())]);
    }
    a.extend(step.map(|s| ("data-step", s)));
    a.extend([("tabindex", "0".into()), ("aria-label", edge_words(compiled, e, " to "))]);
    a
}

// ---------------------------------------------------------------------------
// Nodes
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_node(
    w: &mut W,
    theme: &Theme,
    tokens: &DesignTokens,
    nd: &NodeData,
    nl: &NodeLayout,
    look: &NodeLook,
    n: usize,
    shadow_attr: &dyn Fn() -> Option<(&'static str, String)>,
) -> Result<()> {
    let (cx, cy) = (nl.x + nl.width / 2.0, nl.y + nl.height / 2.0);
    let paint = |extra: &[(&'static str, String)]| {
        let mut a = vec![
            ("fill", look.fill.clone()),
            ("fill-opacity", format!("{:.3}", look.fill_opacity)),
            ("stroke", look.stroke.clone()),
            ("stroke-width", f1(look.stroke_width)),
        ];
        a.extend_from_slice(extra);
        a.extend(shadow_attr());
        a
    };

    // A flowchart marker: its shape centred at the top of the box, the caption under it.
    if let Some(mark) = rdg_layout::caption_mark(nd, tokens).filter(|_| !matches!(look.shape.as_str(), "icon" | "tile")) {
        let (mcx, mcy, r) = (cx, nl.y + mark / 2.0, mark / 2.0);
        match look.shape.as_str() {
            "start" => el(w, "circle", &[("cx", f1(mcx)), ("cy", f1(mcy)), ("r", f1(r - 2.0)), ("fill", look.fill.clone())])?,
            "end" => {
                el(w, "circle", &[("cx", f1(mcx)), ("cy", f1(mcy)), ("r", f1(r - 1.0)), ("fill", "none".into()), ("stroke", look.stroke.clone()), ("stroke-width", "2".into())])?;
                el(w, "circle", &[("cx", f1(mcx)), ("cy", f1(mcy)), ("r", f1(r - 6.0)), ("fill", look.fill.clone())])?;
            }
            _ => {
                let d = format!("M {mcx:.1} {t:.1} L {rx:.1} {mcy:.1} L {mcx:.1} {b:.1} L {lx:.1} {mcy:.1} Z", t = nl.y, rx = mcx + r, b = nl.y + mark, lx = mcx - r);
                el(w, "path", &paint(&[("d", d)]))?;
            }
        }
        let top = nl.y + mark + rdg_layout::caption_gap(tokens);
        return node_text(w, theme, tokens, nd, look, cx, top, None, None);
    }
    match look.shape.as_str() {
        "diamond" => {
            let d = format!(
                "M {cx:.1} {t:.1} L {r:.1} {cy:.1} L {cx:.1} {b:.1} L {l:.1} {cy:.1} Z",
                t = nl.y,
                r = nl.x + nl.width,
                b = nl.y + nl.height,
                l = nl.x
            );
            el(w, "path", &paint(&[("d", d)]))?;
        }
        "ellipse" => {
            el(w, "ellipse", &paint(&[("cx", f1(cx)), ("cy", f1(cy)), ("rx", f1(nl.width / 2.0)), ("ry", f1(nl.height / 2.0))]))?;
        }
        "cylinder" => {
            let (rx, rh) = (nl.width / 2.0, theme.node.cylinder_cap);
            let body = format!(
                "M {x:.1} {t:.1} L {x:.1} {b:.1} A {rx:.1} {rh:.1} 0 0 0 {r:.1} {b:.1} L {r:.1} {t:.1} Z",
                x = nl.x,
                t = nl.y + rh,
                b = nl.y + nl.height - rh,
                r = nl.x + nl.width
            );
            el(w, "path", &paint(&[("d", body)]))?;
            let mut cap = vec![("cx", f1(cx)), ("cy", f1(nl.y + rh)), ("rx", f1(rx)), ("ry", f1(rh))];
            cap.extend([("fill", look.fill.clone()), ("fill-opacity", format!("{:.3}", look.fill_opacity)), ("stroke", look.stroke.clone()), ("stroke-width", f1(look.stroke_width))]);
            el(w, "ellipse", &cap)?;
        }
        "tile" => {
            let size = tokens.tile_size;
            let x0 = cx - size / 2.0;
            let radius = theme.icon.tile.radius;
            el(w, "rect", &[("x", f1(x0)), ("y", f1(nl.y)), ("width", f1(size)), ("height", f1(size)), ("rx", f1(radius)), ("fill", look.stroke.clone())])?;
            // The category glyph in the canvas colour on the category's colour.
            let g = size * theme.icon.tile.glyph_scale;
            if let Some(m) = rdg_icons::render_icon_svg(&look.glyph, rdg_icons::IconStyle::Mono(&theme.canvas.background), x0 + (size - g) / 2.0, nl.y + (size - g) / 2.0, g, &format!("n{n}-")) {
                w.write_event(Event::Text(BytesText::from_escaped(m)))?;
            }
            // Brand badge (the language, the product) straddling the bottom-right corner.
            let b = tokens.tile_badge_size;
            if let Some(key) = nd.icon.as_deref().filter(|_| b > 0.0) {
                let (bx, by) = (x0 + size - b * 0.35, nl.y + size - b * 0.35);
                el(w, "circle", &[("cx", f1(bx)), ("cy", f1(by)), ("r", f1(b / 2.0 + 1.5)), ("fill", theme.canvas.background.clone()), ("stroke", look.stroke.clone()), ("stroke-width", "1".into())])?;
                if let Some(m) = rdg_icons::render_icon_svg(key, theme.icon_style(), bx - b * 0.36, by - b * 0.36, b * 0.72, &format!("n{n}b-")) {
                    w.write_event(Event::Text(BytesText::from_escaped(m)))?;
                }
            }
            let top = nl.y + tokens.tile_mark() + rdg_layout::caption_gap(tokens);
            return node_text(w, theme, tokens, nd, look, cx, top, None, None);
        }
        "rounded" => {
            // A pill: the UML state shape.
            el(
                w,
                "rect",
                &paint(&[("x", f1(nl.x)), ("y", f1(nl.y)), ("width", f1(nl.width)), ("height", f1(nl.height)), ("rx", f1((nl.height * 0.4).min(nl.width / 2.0)))]),
            )?;
        }
        "icon" => {
            let halo = tokens.icon_halo_size();
            if let Some(plate) = &theme.icon.backdrop {
                // The halo filled with a light plate, so dark marks stay visible.
                if tokens.icon_halo_circle {
                    el(w, "circle", &[("cx", f1(cx)), ("cy", f1(nl.y + halo / 2.0)), ("r", f1(halo / 2.0)), ("fill", plate.clone())])?;
                } else {
                    el(
                        w,
                        "rect",
                        &[("x", f1(cx - halo / 2.0)), ("y", f1(nl.y)), ("width", f1(halo)), ("height", f1(halo)), ("rx", f1(look.corner_radius + 2.0)), ("fill", plate.clone())],
                    )?;
                }
            }
            if let Some(key) = nd.icon.as_deref() {
                let size = tokens.icon_node_size;
                let (dx, dy) = rdg_render_core::style::logo_offset(nl.width, size, halo);
                if let Some(m) = rdg_icons::render_icon_svg(key, theme.icon_style(), nl.x + dx, nl.y + dy, size, &format!("n{n}-")) {
                    w.write_event(Event::Text(BytesText::from_escaped(m)))?;
                }
            }
            let top = nl.y + halo + rdg_layout::caption_gap(tokens);
            return node_text(w, theme, tokens, nd, look, cx, top, None, None);
        }
        _ => {
            el(
                w,
                "rect",
                &paint(&[("x", f1(nl.x)), ("y", f1(nl.y)), ("width", f1(nl.width)), ("height", f1(nl.height)), ("rx", f1(look.corner_radius))]),
            )?;
        }
    }

    if !nd.fields.is_empty() {
        return field_card(w, theme, tokens, nd, nl, look);
    }
    // Vertically centred in the box (a cylinder's body, below its cap); the icon sits
    // inline before the first line, the pair centred together.
    let lines = rdg_layout::node_lines(nd, rdg_layout::wrap_chars_for(nd, tokens));
    let tech = nd.technology.as_deref().filter(|t| !nd.label.contains(*t));
    let inline_icon = nd.icon.as_deref().filter(|k| rdg_icons::icon_document(k, theme.icon_style()).is_some());
    let text_h: f64 = lines
        .iter()
        .enumerate()
        .map(|(i, l)| if i == 0 { first_line_height(tokens, look, l.is_subtitle, inline_icon.is_some()) } else { tokens.line_height(if l.is_subtitle { look.detail_size } else { look.title_size }) })
        .sum::<f64>()
        + tech.map_or(0.0, |_| tokens.line_height(look.detail_size));
    let (top, bottom) = if look.shape == "cylinder" { (nl.y + 2.0 * theme.node.cylinder_cap, nl.y + nl.height - theme.node.cylinder_cap) } else { (nl.y, nl.y + nl.height) };
    let start = top + ((bottom - top) - text_h) / 2.0;
    node_text(w, theme, tokens, nd, look, cx, start, Some(lines), inline_icon.map(|k| (k, n)))
}

/// Height of a label's first line: its text, or the inline icon beside it if taller.
fn first_line_height(tokens: &DesignTokens, look: &NodeLook, is_subtitle: bool, has_icon: bool) -> f64 {
    let lh = tokens.line_height(if is_subtitle { look.detail_size } else { look.title_size });
    if has_icon { lh.max(tokens.icon_size + 4.0) } else { lh }
}

/// A node's label lines starting at `top`, centred on `cx`.
#[allow(clippy::too_many_arguments)]
fn node_text(
    w: &mut W,
    theme: &Theme,
    tokens: &DesignTokens,
    nd: &NodeData,
    look: &NodeLook,
    cx: f64,
    top: f64,
    lines: Option<Vec<rdg_layout::LabelLine>>,
    inline_icon: Option<(&str, usize)>,
) -> Result<()> {
    let f = &theme.font;
    let lines = lines.unwrap_or_else(|| rdg_layout::node_lines(nd, tokens.wrap_chars_normal));
    let mut y = top;
    for (i, pl) in lines.iter().enumerate() {
        let size = if pl.is_subtitle { look.detail_size } else { look.title_size };
        let lh = if i == 0 { first_line_height(tokens, look, pl.is_subtitle, inline_icon.is_some()) } else { tokens.line_height(size) };
        // Text sits centred in its line box (the line box is taller beside an icon).
        let baseline = y + lh / 2.0 + size * 0.35;
        let mut cx = cx;
        if let (0, Some((key, n))) = (i, inline_icon) {
            let plain: String = parse_inline_spans(&pl.text).into_iter().map(|s| s.text).collect();
            let text_w = plain.chars().count() as f64 * tokens.char_width(size);
            let (s, gap) = (tokens.icon_size, tokens.icon_reserve - tokens.icon_size);
            let x0 = cx - (s + gap + text_w) / 2.0;
            if let Some(plate) = theme.icon.backdrop.as_ref().filter(|_| !rdg_icons::is_glyph(key)) {
                el(w, "rect", &[("x", f1(x0 - 1.0)), ("y", f1(y + (lh - s) / 2.0 - 1.0)), ("width", f1(s + 2.0)), ("height", f1(s + 2.0)), ("rx", "3".into()), ("fill", plate.clone())])?;
            }
            if let Some(m) = rdg_icons::render_icon_svg(key, theme.icon_style(), x0, y + (lh - s) / 2.0, s, &format!("n{n}-")) {
                w.write_event(Event::Text(BytesText::from_escaped(m)))?;
            }
            cx = x0 + s + gap + text_w / 2.0;
        }
        y += lh;
        let color = if pl.is_subtitle { &look.detail_color } else { &look.title_color };
        let weight = if !pl.is_subtitle && theme.node.title_bold { "bold" } else { "normal" };
        let mut text_attrs = vec![("x", f1(cx)), ("y", f1(baseline)), ("text-anchor", "middle".into()), ("font-size", format!("{size}")), ("font-weight", weight.into()), ("fill", color.clone())];
        if let Some(font) = &look.font {
            text_attrs.push(("font-family", font.clone()));
        }
        open(w, "text", &text_attrs)?;
        for span in parse_inline_spans(&pl.text) {
            let t = if span.style.is_math {
                latex_to_unicode(&span.text)
            } else if span.style.is_subscript {
                to_subscript(&span.text)
            } else if span.style.is_superscript {
                to_superscript(&span.text)
            } else {
                span.text
            };
            let mut attrs: Vec<(&str, String)> = Vec::new();
            if span.style.is_code {
                attrs.push(("font-family", f.code_family.clone()));
            }
            if span.style.is_bold {
                attrs.push(("font-weight", "bold".into()));
            }
            if span.style.is_italic || span.style.is_math {
                attrs.push(("font-style", "italic".into()));
            }
            if span.style.is_underline {
                attrs.push(("text-decoration", "underline".into()));
            }
            if span.style.is_strikethrough {
                attrs.push(("text-decoration", "line-through".into()));
            }
            open(w, "tspan", &attrs)?;
            w.write_event(Event::Text(BytesText::new(&t)))?;
            close(w, "tspan")?;
        }
        close(w, "text")?;
    }
    if let Some(t) = nd.technology.as_deref().filter(|t| !nd.label.contains(*t)) {
        let lh = tokens.line_height(look.detail_size);
        let mut attrs = vec![("x", f1(cx)), ("y", f1(y + lh * 0.75)), ("text-anchor", "middle".into()), ("font-size", format!("{}", look.detail_size)), ("fill", look.detail_color.clone())];
        if let Some(font) = &look.font {
            attrs.push(("font-family", font.clone()));
        }
        text_el(w, &attrs, &format!("[{t}]"))?;
    }
    let _ = f;
    Ok(())
}

/// Table / class card body: name header, divider, one row per field — laid out with the
/// same `field_*` tokens the size estimator used, so the rows fill the card exactly.
fn field_card(w: &mut W, theme: &Theme, tokens: &DesignTokens, nd: &NodeData, nl: &NodeLayout, look: &NodeLook) -> Result<()> {
    let f = &theme.font;
    let lower = nd.node_type.to_ascii_lowercase();
    let is_class = matches!(lower.as_str(), "class" | "interface" | "abstract_class" | "struct");
    let cx = nl.x + nl.width / 2.0;
    let (x_left, x_right) = (nl.x + tokens.field_side_pad(), nl.x + nl.width - tokens.field_side_pad());
    let divider = |w: &mut W, y: f64| {
        el(w, "line", &[("x1", f1(nl.x)), ("y1", f1(y)), ("x2", f1(nl.x + nl.width)), ("y2", f1(y)), ("stroke", look.stroke.clone()), ("stroke-opacity", "0.4".into())])
    };
    let mut y = nl.y;
    if let Some(st) = match lower.as_str() {
        "interface" => Some("«interface»"),
        "abstract_class" => Some("«abstract»"),
        _ => None,
    } {
        let sh = tokens.field_stereotype_height();
        text_el(w, &[("x", f1(cx)), ("y", f1(y + sh * 0.85)), ("text-anchor", "middle".into()), ("font-size", format!("{}", f.node_detail_size)), ("font-style", "italic".into()), ("fill", look.detail_color.clone())], st)?;
        y += sh;
    }
    let header_h = tokens.field_header_height();
    let mut title = vec![("x", f1(cx)), ("y", f1(y + header_h / 2.0 + f.node_title_size * 0.35)), ("text-anchor", "middle".into()), ("font-size", format!("{}", f.node_title_size)), ("font-weight", "bold".into()), ("fill", look.title_color.clone())];
    if lower == "abstract_class" {
        title.push(("font-style", "italic".into()));
    }
    text_el(w, &title, nd.heading())?;
    y += header_h;
    divider(w, y)?;
    let cleaned: Vec<String> = nd.fields.iter().map(|f| rdg_layout::strip_markdown_tokens(f)).collect();
    let rows: Vec<rdg_layout::FieldRow> = cleaned.iter().map(|c| rdg_layout::field_row(c)).collect();
    let split = if is_class { rdg_layout::field_compartment_split(&rows) } else { None };
    let row_h = tokens.field_row_height();
    for (i, row) in rows.iter().enumerate() {
        if split == Some(i) {
            let dh = tokens.field_divider_height();
            divider(w, y + dh / 2.0)?;
            y += dh;
        }
        let baseline = y + row_h / 2.0 + f.node_detail_size * 0.35;
        let text = |w: &mut W, x: f64, anchor: &str, bold: bool, color: &str, s: &str| {
            let mut a = vec![("x", f1(x)), ("y", f1(baseline)), ("text-anchor", anchor.into()), ("font-family", f.code_family.clone()), ("font-size", format!("{}", f.node_detail_size)), ("fill", color.into())];
            if bold {
                a.push(("font-weight", "bold".into()));
            }
            text_el(w, &a, s)
        };
        match row {
            rdg_layout::FieldRow::Attribute { name, ty } => {
                let is_pk = cleaned[i].to_ascii_uppercase().contains("[PK]");
                text(w, x_left, "start", is_pk, if is_pk { &look.stroke } else { &look.title_color }, name)?;
                if !ty.is_empty() {
                    text(w, x_right, "end", false, &look.detail_color, ty)?;
                }
            }
            rdg_layout::FieldRow::Operation(sig) => text(w, x_left, "start", false, &look.title_color, sig)?,
        }
        y += row_h;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Legend
// ---------------------------------------------------------------------------

/// The legend at `(x0, y0)`: rows wrapped at `max_w`, each row (and the heading) lined
/// up inside the `block_w`-wide block per `align`. With `keys`, each item is a focusable
/// group naming the category or arrow style it stands for (docs section 301).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_legend(w: &mut W, theme: &Theme, tokens: &DesignTokens, items: &[LegendItem], x0: f64, y0: f64, max_w: f64, block_w: f64, align: Align, keys: bool) -> Result<()> {
    let f = &theme.font;
    text_el(
        w,
        &[("x", f1(align.line_x(x0, block_w, legend_heading_width(theme)))), ("y", f1(y0 + tokens.line_height(f.group_title_size) * 0.8)), ("font-size", format!("{}", f.group_title_size)), ("font-weight", "bold".into()), ("fill", theme.text.primary.clone())],
        "Legend",
    )?;
    let row_h = f.edge_label_size * 1.35 + 10.0;
    let mut y = y0 + f.group_title_size * 1.35 + 6.0;
    for row in legend_rows(items, theme, tokens, max_w).iter() {
        let mut x = align.line_x(x0, block_w, legend_row_width(row, tokens));
        for (it, width) in row {
            let mid = y + row_h / 2.0;
            if keys {
                let (attr, key, label) = match it {
                    LegendItem::Category { key, label, .. } => ("data-category", key, label),
                    LegendItem::Edge { label, .. } => ("data-style", label, label),
                };
                open(w, "g", &[("class", "rdg-legend-item".into()), (attr, key.clone()), ("tabindex", "0".into()), ("aria-label", format!("Legend: {label}"))])?;
            }
            let label = match it {
                LegendItem::Category { label, fill, fill_opacity, stroke, solid, .. } => {
                    if *solid {
                        el(w, "rect", &[("x", f1(x + 4.0)), ("y", f1(mid - 7.0)), ("width", "14".into()), ("height", "14".into()), ("rx", "4".into()), ("fill", stroke.clone())])?;
                    } else {
                        el(
                            w,
                            "rect",
                            &[("x", f1(x)), ("y", f1(mid - 7.0)), ("width", "22".into()), ("height", "14".into()), ("rx", "3".into()), ("fill", fill.clone()), ("fill-opacity", format!("{fill_opacity:.3}")), ("stroke", stroke.clone()), ("stroke-width", "1.25".into())],
                        )?;
                    }
                    label
                }
                LegendItem::Edge { label, look } => {
                    let mut a = vec![("x1", f1(x)), ("y1", f1(mid)), ("x2", f1(x + 22.0)), ("y2", f1(mid)), ("stroke", look.color.clone()), ("stroke-width", f1(look.width))];
                    a.extend(dash_attr(look.dash.as_deref()));
                    el(w, "line", &a)?;
                    label
                }
            };
            text_el(
                w,
                &[("x", f1(x + 30.0)), ("y", f1(mid + f.edge_label_size * 0.35)), ("font-size", format!("{}", f.edge_label_size)), ("fill", theme.text.muted.clone())],
                label,
            )?;
            if keys {
                close(w, "g")?;
            }
            x += width;
        }
        y += row_h;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use rdg_graph::build_graph;
    use rdg_layout::{LayoutConfig, compute_layout};
    use rdg_schema::{DiagramPayload, EdgeDef, NodeDef};

    fn payload_with_types(types: &[(&str, &str)]) -> DiagramPayload {
        DiagramPayload {
            // Boxes (cards, cylinders): what these tests assert on. Architecture
            // diagrams draw tiles — see `test_architecture_components_are_tiles`.
            diagram_type: "flowchart".to_owned(),
            nodes: types
                .iter()
                .map(|(id, ty)| NodeDef {
                    id: id.to_string(),
                    label: id.to_string(),
                    node_type: ty.to_string(),
                    ..Default::default()
                })
                .collect(),
            edges: (0..types.len().saturating_sub(1))
                .map(|i| EdgeDef {
                    from: types[i].0.to_string().into(),
                    to: types[i + 1].0.to_string().into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    fn render(payload: &DiagramPayload, theme: &str) -> String {
        let theme = rdg_render_core::theme::Theme::builtin(theme).unwrap();
        let mut tokens = DesignTokens::default();
        theme.apply_to_tokens(&mut tokens);
        let mut compiled = build_graph(payload).unwrap();
        rdg_render_core::look::prepare_graph(&theme, &mut compiled);
        let config = LayoutConfig { tokens, ..LayoutConfig::default() };
        let layout = compute_layout(&compiled, &config).unwrap();
        let edge_plans = rdg_render_core::routing::plan_all_edge_routes(
            &compiled,
            &layout,
            rdg_render_core::routing::RoutingAlgorithm::CornerHeuristic,
            &tokens,
            0.0,
        );
        render_svg(&compiled, &layout, &edge_plans, &theme, None, &tokens).unwrap()
    }

    #[test]
    fn a_dashed_bus_meets_at_one_dot_with_its_dashes_in_phase() {
        // Three services publishing to one queue: one trunk, two members joining it at
        // one junction dot (docs section 64).
        let mut p = payload_with_types(&[("a", "service"), ("b", "service"), ("c", "service"), ("bus", "queue")]);
        p.edges = vec![EdgeDef { from: vec!["a".to_string(), "b".into(), "c".into()].into(), to: "bus".into(), edge_style: Some("async".into()), ..Default::default() }];
        let svg = render(&p, "light");
        let paths: Vec<&str> = svg.split("<path d=\"").skip(1).filter(|c| c.contains("stroke-dasharray")).collect();
        let ends = |c: &str| {
            let d: Vec<f64> = c.split('"').next().unwrap_or("").split_whitespace().filter_map(|t| t.parse().ok()).collect();
            ((d[0], d[1]), (d[d.len() - 2], d[d.len() - 1]))
        };
        let heavy: Vec<&&str> = paths.iter().filter(|c| c.contains("stroke-width=\"2.0\"")).collect();
        assert!(!heavy.is_empty(), "{svg}");
        // The heavy line starts at the bus point, where the trunk's thin stretch and both
        // members end, each on a whole dash, under one dot.
        let (start, _) = ends(heavy[0]);
        let thin_into = paths.iter().filter(|c| !c.contains("stroke-width=\"2.0\"") && ends(c).1 == start).count();
        assert_eq!(thin_into, 3, "{svg}");
        let dots = svg.split("<circle ").skip(1).filter(|c| c.starts_with(&format!("cx=\"{:.1}\" cy=\"{:.1}\"", start.0, start.1))).count();
        assert_eq!(dots, 1, "{svg}");
        assert!(svg.contains("stroke-dashoffset"), "{svg}");
    }

    #[test]
    fn test_svg_output_is_valid_xml() {
        let xml = render(&payload_with_types(&[("n1", "default")]), "standard");
        assert!(xml.starts_with("<?xml"));
        assert!(xml.contains("<svg"));
        assert!(xml.contains("</svg>"));
    }

    #[test]
    fn test_logos_using_xlink_are_namespaced() {
        // Some devicon logos (go, grpc, …) use `xlink:href`; strict parsers reject the file
        // unless the root declares the prefix.
        let mut p = payload_with_types(&[("n1", "service")]);
        p.nodes[0].language = Some("go".into());
        let xml = render(&p, "light");
        if xml.contains("xlink:") {
            assert!(xml.contains("xmlns:xlink=\"http://www.w3.org/1999/xlink\""));
        }
    }

    #[test]
    fn test_database_and_table_share_accent_color_in_svg() {
        let db = render(&payload_with_types(&[("n1", "database")]), "standard");
        let table = render(&payload_with_types(&[("n1", "table")]), "standard");
        let t = rdg_render_core::theme::Theme::builtin("light").unwrap();
        let want = format!("stroke=\"{}\"", t.category("database").stroke);
        assert!(db.contains(&want) && table.contains(&want));
    }

    #[test]
    fn test_card_shadow_and_cylinder_paths_present() {
        // Shadows are a theme choice: on in `classic`, off in the flat themes.
        let xml = render(&payload_with_types(&[("n1", "database")]), "classic");
        assert!(xml.contains("url(#card-shadow)"));
        assert!(!render(&payload_with_types(&[("n1", "database")]), "light").contains("url(#card-shadow)"));
        assert!(xml.contains("<ellipse"));
    }

    #[test]
    fn test_architecture_components_are_tiles_with_a_badge_and_a_solid_legend() {
        let payload = DiagramPayload::from_yaml("nodes: [{id: api, title: orders-api, type: service, language: go}, {id: web, title: Web, type: client}]\nedges: [{from: web, to: api}]\n").unwrap();
        let xml = render(&payload, "light");
        // Two tiles filled in their category colours, the Go badge on the service, no card.
        assert!(xml.contains("fill=\"#059669\"") && xml.contains("fill=\"#2563eb\""), "{xml}");
        assert!(xml.matches("<circle").count() >= 1, "badge ring");
        assert!(!xml.contains("fill-opacity=\"0.122\""), "no tinted card");
        assert!(xml.contains("rx=\"4\""), "solid legend swatch");
        // The classic theme keeps boxes.
        let classic = render(&payload, "classic");
        assert!(classic.contains("fill-opacity"), "{classic}");
    }

    #[test]
    fn test_per_component_fonts_colours_and_shapes_reach_the_svg() {
        let payload = DiagramPayload::from_yaml(
            "diagram_type: flowchart\ngroups: [{id: g, label: Core, nodes: [a], fill: '#eef2ff', font: Georgia, font_size: 14, line_style: solid}]\n\
             nodes: [{id: a, title: Bridge, type: service, fill: '#fef3c7', text_color: '#78350f', font: Georgia, font_size: 15, stroke_width: 3, shape: rounded}, {id: s, title: Idle, type: state}]\n\
             edges: [{from: a, to: s, label: go, label_color: '#dc2626', font_size: 12, font: Georgia}]\n",
        )
        .unwrap();
        let xml = render(&payload, "light");
        assert!(xml.contains("fill=\"#fef3c7\"") && xml.contains("fill=\"#78350f\"") && xml.contains("stroke-width=\"3.0\""), "{xml}");
        assert!(xml.contains("font-family=\"Georgia\"") && xml.contains("font-size=\"15\"") && xml.contains("font-size=\"14\"") && xml.contains("font-size=\"12\""));
        assert!(xml.contains("fill=\"#dc2626\""), "edge label colour");
        assert!(xml.contains("fill=\"#eef2ff\""), "group fill");
        // Two pills: the overridden shape and the `state` type's theme shape.
        assert!(xml.matches("rx=\"20.0\"").count() + xml.matches("rx=\"24.0\"").count() >= 1, "{xml}");
        let mono = render(&payload, "mono-light");
        assert!(!mono.contains("#fef3c7"), "a monochrome theme ignores custom colours");
    }

    #[test]
    fn test_erd_markers_and_table_cylinder() {
        let payload = DiagramPayload {
            nodes: vec![
                NodeDef {
                    id: "users".to_owned(),
                    label: "users".to_owned(),
                    node_type: "table".to_owned(),
                    fields: vec!["id: uuid [PK]".to_owned()],
                    ..Default::default()
                },
                NodeDef {
                    id: "orders".to_owned(),
                    label: "orders".to_owned(),
                    node_type: "table".to_owned(),
                    ..Default::default()
                },
            ],
            edges: vec![EdgeDef {
                from: "users".to_owned().into(),
                to: "orders".to_owned().into(),
                edge_style: Some("one_to_many".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let xml = render(&payload, "standard");
        assert!(xml.contains("marker-er-one"));
        assert!(xml.contains("marker-er-many"));
        assert!(xml.contains("[PK]") || xml.contains("id"));
    }

    #[test]
    fn test_uml_markers_and_class_render() {
        let payload = DiagramPayload {
            nodes: vec![
                NodeDef {
                    id: "a".to_owned(),
                    label: "Base".to_owned(),
                    node_type: "class".to_owned(),
                    ..Default::default()
                },
                NodeDef {
                    id: "b".to_owned(),
                    label: "Derived".to_owned(),
                    node_type: "class".to_owned(),
                    ..Default::default()
                },
            ],
            edges: vec![EdgeDef {
                from: "b".to_owned().into(),
                to: "a".to_owned().into(),
                edge_style: Some("inheritance".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let xml = render(&payload, "standard");
        assert!(xml.contains("marker-uml-triangle"));
    }

    #[test]
    fn test_start_and_end_state_render_as_circles() {
        let xml = render(
            &payload_with_types(&[("s", "start"), ("e", "end")]),
            "standard",
        );
        assert!(xml.contains("<circle"));
    }

    // -----------------------------------------------------------------------
    // Phase G: edge cases + Phase F feature coverage
    // -----------------------------------------------------------------------

    #[test]
    fn test_unicode_labels_produce_valid_escaped_xml() {
        let payload = DiagramPayload {
            nodes: vec![
                NodeDef {
                    id: "n1".to_owned(),
                    label: "支付服务 <script>".to_owned(),
                    ..Default::default()
                },
                NodeDef {
                    id: "n2".to_owned(),
                    label: "B".to_owned(),
                    ..Default::default()
                },
            ],
            edges: vec![EdgeDef {
                from: "n1".to_owned().into(),
                to: "n2".to_owned().into(),
                label: Some("é & ü".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let xml = render(&payload, "standard");
        assert!(!xml.contains("<script>"));
        assert!(xml.contains("支付服务"));
    }

    #[test]
    fn test_explicit_node_color_overrides_semantic_type_color() {
        let payload = DiagramPayload {
            diagram_type: "flowchart".to_owned(),
            nodes: vec![NodeDef {
                id: "n1".to_owned(),
                label: "A".to_owned(),
                node_type: "server".to_owned(), // would normally be emerald (#34d399)
                color: Some("#ef4444".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let xml = render(&payload, "standard");
        assert!(xml.contains("stroke=\"#ef4444\""));
        assert!(!xml.contains("stroke=\"#34d399\""));
    }

    #[test]
    fn test_class_preset_resolution_reflected_in_svg_stroke() {
        let payload = DiagramPayload::from_yaml(
            r##"
diagram_type: flowchart
node_styles:
  critical:
    color: "#ef4444"
nodes:
  - id: n1
    label: "A"
    class: critical
edges: []
"##,
        )
        .unwrap();
        let xml = render(&payload, "standard");
        assert!(xml.contains("stroke=\"#ef4444\""));
    }

    #[test]
    fn test_numbered_edges_render_step_badge_circles_and_text() {
        let payload = DiagramPayload::from_yaml(
            r#"
numbered: true
nodes:
  - id: n1
    label: "A"
  - id: n2
    label: "B"
edges:
  - from: n1
    to: n2
"#,
        )
        .unwrap();
        let xml = render(&payload, "standard");
        assert!(xml.contains(">1</text>"));
    }

    #[test]
    fn a_long_numbered_arrow_has_a_hollow_badge_before_its_head() {
        // The CI pipeline's failure arrows run over 600 px: a second, hollow badge (a
        // ring, no fill of the badge colour) sits before each arrowhead.
        let yaml = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/ci_pipeline_retries/ci_pipeline_retries.yaml")).unwrap();
        let xml = render(&DiagramPayload::from_yaml(&yaml).unwrap(), "standard");
        let rings = xml.matches("stroke-width=\"1.5\"").count();
        assert!(rings >= 2, "{rings} hollow badges");
    }

    // --- Interactive structure (docs section 300) ------------------------------------

    const INTERACTIVE_YAML: &str = "title: Shop\nnumbered: true\n\
        groups: [{id: core, label: Core, nodes: [orders, users, billing]}]\n\
        nodes:\n\
        - {id: web, label: Web app, type: client, metadata: The storefront}\n\
        - {id: gw, title: api-gateway, type: gateway, technology: Envoy}\n\
        - {id: orders, label: orders, type: service}\n\
        - {id: users, label: users, type: service}\n\
        - {id: billing, label: billing, type: service}\n\
        - {id: bus, label: events, type: queue}\n\
        edges:\n\
        - {from: web, to: gw, label: HTTPS}\n\
        - {from: gw, to: [orders, users, billing], label: gRPC}\n\
        - {from: [orders, users, billing], to: bus, label: publish, edge_style: async}\n";

    /// Every start or empty element of an SVG as (name, attributes), in document order;
    /// panics when the text is not well-formed XML.
    pub(crate) fn elements(svg: &str) -> Vec<(String, HashMap<String, String>)> {
        let mut reader = quick_xml::Reader::from_str(svg);
        reader.config_mut().trim_text(true);
        let mut out = Vec::new();
        loop {
            match reader.read_event().expect("well-formed XML") {
                Event::Start(e) | Event::Empty(e) => {
                    let attrs = e.attributes().map(|a| a.expect("attribute")).map(|a| (String::from_utf8_lossy(a.key.as_ref()).into_owned(), a.unescape_value().unwrap().into_owned())).collect();
                    out.push((String::from_utf8_lossy(e.name().as_ref()).into_owned(), attrs));
                }
                Event::Eof => return out,
                _ => {}
            }
        }
    }

    pub(crate) fn with_class<'a>(els: &'a [(String, HashMap<String, String>)], class: &str) -> Vec<&'a HashMap<String, String>> {
        els.iter().filter(|(_, a)| a.get("class").is_some_and(|c| c == class)).map(|(_, a)| a).collect()
    }

    #[test]
    fn interactive_off_writes_no_structure() {
        let plain = render(&DiagramPayload::from_yaml(INTERACTIVE_YAML).unwrap(), "light");
        let off = render(&DiagramPayload::from_yaml(&format!("interactive: false\n{INTERACTIVE_YAML}")).unwrap(), "light");
        assert_eq!(plain, off);
        assert!(!plain.contains("class=\"rdg") && !plain.contains("<script") && !plain.contains("<style") && !plain.contains("tabindex"), "{plain}");
    }

    #[test]
    fn interactive_on_wraps_every_node_arrow_label_and_badge() {
        let payload = DiagramPayload::from_yaml(&format!("interactive: true\n{INTERACTIVE_YAML}")).unwrap();
        let svg = render(&payload, "light");
        let els = elements(&svg);
        let root = &els[0].1;
        assert_eq!(root.get("class").map(String::as_str), Some("rdg"));
        assert_eq!(root.get("role").map(String::as_str), Some("graphics-document"));
        let id = root.get("id").expect("root id");
        assert!(id.len() == 12 && id.starts_with("rdg-") && id[4..].chars().all(|c| c.is_ascii_hexdigit()), "{id}");
        assert_eq!(&render(&payload, "light"), &svg, "deterministic");

        // One group per node, carrying its id.
        let nodes = with_class(&els, "rdg-node");
        let mut ids: Vec<&str> = nodes.iter().map(|a| a["data-id"].as_str()).collect();
        ids.sort_unstable();
        let mut want: Vec<&str> = payload.nodes.iter().map(|n| n.id.as_str()).collect();
        want.sort_unstable();
        assert_eq!(ids, want);
        // Arrows name real nodes; labels, badges and dots name real arrows.
        let edges = with_class(&els, "rdg-edge");
        assert_eq!(edges.len(), 7, "{svg}");
        for e in &edges {
            assert!(want.contains(&e["data-from"].as_str()) && want.contains(&e["data-to"].as_str()), "{e:?}");
            assert!(e["aria-label"].contains(" to "), "{e:?}");
        }
        let arrows: Vec<&str> = edges.iter().map(|e| e["data-edge"].as_str()).collect();
        let (labels, badges, dots) = (with_class(&els, "rdg-label"), with_class(&els, "rdg-badge"), with_class(&els, "rdg-dot"));
        assert!(!labels.is_empty() && !badges.is_empty() && !dots.is_empty(), "{svg}");
        for (a, key) in labels.iter().chain(&badges).map(|a| (a, "data-edge")).chain(dots.iter().map(|a| (a, "data-edges"))) {
            let names: Vec<&str> = a[key].split(' ').collect();
            assert!(!names.is_empty() && names.iter().all(|n| arrows.contains(n)), "{a:?}");
        }
        // The fan's one label speaks for its three arrows.
        assert!(labels.iter().any(|l| l["data-edge"].split(' ').count() == 3), "{labels:?}");
        assert_eq!(with_class(&els, "rdg-group").len(), 1);
        for layer in ["rdg-groups", "rdg-edges", "rdg-dots", "rdg-nodes", "rdg-labels"] {
            assert_eq!(with_class(&els, layer).len(), 1, "{layer}");
        }
        // Every id is unique.
        let mut all: Vec<&str> = els.iter().filter_map(|(_, a)| a.get("id").map(String::as_str)).collect();
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n, "duplicate ids");
        // Tooltips: a node's `<title>` comes first and holds heading, technology, note.
        let gw = els.iter().position(|(_, a)| a.get("data-id").is_some_and(|i| i == "gw")).unwrap();
        assert_eq!(els[gw + 1].0, "title");
        assert!(svg.contains("<title>api-gateway\nEnvoy</title>") && svg.contains("<title>Web app\nThe storefront</title>"), "{svg}");
        assert!(svg.contains("<title>Web app → api-gateway: HTTPS</title>"), "{svg}");
        // The style and script fetch nothing and are scoped by the root id.
        let defs = &svg[svg.find("<defs>").unwrap()..svg.find("</defs>").unwrap()];
        let (style, script) = (&defs[defs.find("<style>").unwrap()..], &defs[defs.find("<script>").unwrap()..]);
        for part in [style, script] {
            assert!(!part.contains("http") && !part.contains("url(") && !part.contains("eval") && !part.contains("import"), "{part}");
        }
        let css = &style["<style>".len()..style.find("</style>").unwrap()];
        for rule in css.split('}').filter(|r| r.contains('{')) {
            let selector = rule.rsplit_once('{').unwrap().0.rsplit('{').next().unwrap();
            assert!(selector.starts_with(&format!("#{id}")), "{selector}");
        }
    }

    #[test]
    fn interactive_picks_one_effect_at_a_time() {
        let tips = render(&DiagramPayload::from_yaml(&format!("interactive: {{tooltips: true}}\n{INTERACTIVE_YAML}")).unwrap(), "light");
        assert!(tips.contains("class=\"rdg-node\"") && tips.contains("<title>") && !tips.contains("<script"), "{tips}");
        let hl = render(&DiagramPayload::from_yaml(&format!("interactive: {{highlight: true}}\n{INTERACTIVE_YAML}")).unwrap(), "light");
        assert!(hl.contains("<script>") && !hl.contains("<title>") && hl.contains("aria-label=\"Web app\""), "{hl}");
    }

    /// Every stroke of every arrow: its arrow's `data-edge` and its attributes.
    fn arrow_paths(svg: &str) -> Vec<(String, HashMap<String, String>)> {
        let mut reader = quick_xml::Reader::from_str(svg);
        let mut stack: Vec<Option<String>> = Vec::new();
        let mut out = Vec::new();
        let attrs = |e: &BytesStart| -> HashMap<String, String> { e.attributes().map(|a| a.unwrap()).map(|a| (String::from_utf8_lossy(a.key.as_ref()).into_owned(), a.unescape_value().unwrap().into_owned())).collect() };
        loop {
            match reader.read_event().unwrap() {
                Event::Start(e) => {
                    let a = attrs(&e);
                    stack.push(a.get("class").filter(|c| *c == "rdg-edge").map(|_| a["data-edge"].clone()));
                }
                Event::End(_) => {
                    stack.pop();
                }
                Event::Empty(e) if e.name().as_ref() == b"path" => {
                    if let Some(owner) = stack.iter().rev().flatten().next() {
                        out.push((owner.clone(), attrs(&e)));
                    }
                }
                Event::Eof => return out,
                _ => {}
            }
        }
    }

    #[test]
    fn interactive_a_shared_trunk_stroke_names_every_member_of_its_bus() {
        let svg = render(&DiagramPayload::from_yaml(&format!("interactive: {{highlight: true}}\n{INTERACTIVE_YAML}")).unwrap(), "light");
        let els = elements(&svg);
        let paths = arrow_paths(&svg);
        let shared: Vec<&(String, HashMap<String, String>)> = paths.iter().filter(|(_, a)| a.contains_key("data-edges")).collect();
        // Each bus (the fan-out of gRPC, the fan-in of publish) meets at a dot, and the
        // trunk's strokes past it name the same arrows the dot does: all its members.
        let dots = with_class(&els, "rdg-dot");
        assert!(dots.len() >= 2, "{svg}");
        for dot in &dots {
            let members = &dot["data-edges"];
            assert!(members.split(' ').count() >= 3, "{dot:?}");
            assert!(shared.iter().any(|(_, a)| &a["data-edges"] == members), "no shared stroke names {members}: {shared:?}");
        }
        for (owner, a) in &shared {
            assert!(a["data-edges"].split(' ').any(|e| e == owner), "{owner}: {a:?}");
        }
        // The trunk's arrowhead stroke is shared too, so the arrow reaches its node.
        assert!(shared.iter().any(|(_, a)| a.contains_key("marker-end")), "{shared:?}");
        // A member's own branch is its own.
        assert!(paths.iter().any(|(_, a)| !a.contains_key("data-edges")));
        // Tooltips alone carry no highlight keys.
        let tips = render(&DiagramPayload::from_yaml(&format!("interactive: {{tooltips: true}}\nlegend: true\n{INTERACTIVE_YAML}")).unwrap(), "light");
        assert!(!arrow_paths(&tips).iter().any(|(_, a)| a.contains_key("data-edges")), "{tips}");
        assert!(!tips.contains("rdg-legend-item") && !tips.contains("rdg-group-title") && !tips.contains("data-category"), "{tips}");
    }

    #[test]
    fn interactive_legend_rows_and_their_members_share_keys() {
        let payload = DiagramPayload::from_yaml(&format!("interactive: true\nlegend: true\n{INTERACTIVE_YAML}")).unwrap();
        let svg = render(&payload, "light");
        let els = elements(&svg);
        let rows = with_class(&els, "rdg-legend-item");
        let (nodes, edges) = (with_class(&els, "rdg-node"), with_class(&els, "rdg-edge"));
        let (mut cats, mut styles) = (0, 0);
        for row in &rows {
            assert!(row["aria-label"].starts_with("Legend: ") && row["tabindex"] == "0", "{row:?}");
            match (row.get("data-category"), row.get("data-style")) {
                (Some(c), None) => {
                    cats += 1;
                    assert!(nodes.iter().any(|n| n.get("data-category") == Some(c)), "no node of {c}");
                }
                (None, Some(s)) => {
                    styles += 1;
                    assert!(edges.iter().any(|e| e.get("data-style") == Some(s)), "no arrow of {s}");
                }
                _ => panic!("{row:?}"),
            }
        }
        assert!(cats >= 2 && styles >= 1, "{rows:?}");
        // Every key an item carries names a row.
        for (item, key) in nodes.iter().map(|n| (n, "data-category")).chain(edges.iter().map(|e| (e, "data-style"))) {
            if let Some(k) = item.get(key) {
                assert!(rows.iter().any(|r| r.get(key) == Some(k)), "{key}={k} has no row");
            }
        }
        // The async arrows all carry their style's row.
        assert_eq!(edges.iter().filter(|e| e.get("data-style").is_some_and(|s| s == "Async / event")).count(), 3, "{edges:?}");
    }

    #[test]
    fn interactive_a_group_title_names_its_members() {
        let yaml = format!("interactive: true\n{}", INTERACTIVE_YAML.replace("groups: [{id: core, label: Core, nodes: [orders, users, billing]}]", "groups: [{id: core, label: Core, nodes: [orders, users]}, {id: pay, label: Pay, parent: core, nodes: [billing]}]"));
        let svg = render(&DiagramPayload::from_yaml(&yaml).unwrap(), "light");
        let els = elements(&svg);
        let root = els[0].1["id"].clone();
        let key_of = |id: &str| els.iter().find(|(_, a)| a.get("data-id").is_some_and(|i| i == id)).map(|(_, a)| a["id"].trim_start_matches(&format!("{root}-")).to_string()).unwrap();
        let titles = with_class(&els, "rdg-group-title");
        assert_eq!(titles.len(), 2, "{svg}");
        let core = titles.iter().find(|t| t["data-group"] == "core").unwrap();
        let mut want: Vec<String> = ["orders", "users", "billing"].iter().map(|n| key_of(n)).collect();
        want.sort_unstable();
        let mut got: Vec<&str> = core["data-nodes"].split(' ').collect();
        got.sort_unstable();
        assert_eq!(got, want, "nested groups' nodes count");
        assert_eq!(core["aria-label"], "Group Core");
        assert_eq!(core["tabindex"], "0");
        // `data-groups` names the group and the groups inside it, by their box ids.
        let boxes = with_class(&els, "rdg-group");
        for g in core["data-groups"].split(' ') {
            assert!(boxes.iter().any(|b| b.get("id").is_some_and(|i| *i == format!("{root}-{g}"))), "{g}");
        }
        assert_eq!(core["data-groups"].split(' ').count(), 2);
        let pay = titles.iter().find(|t| t["data-group"] == "pay").unwrap();
        assert_eq!((pay["data-nodes"].as_str(), pay["data-groups"].split(' ').count()), (key_of("billing").as_str(), 1));
        // The title, not the box, is the target: the box group itself is not focusable.
        assert!(boxes.iter().all(|b| !b.contains_key("tabindex")));
    }

    #[test]
    fn interactive_flow_marches_every_dashed_stroke_towards_its_head() {
        // One arrow drawn with its head at its start: its dashes march back to it.
        let yaml = format!("{INTERACTIVE_YAML}- {{from: web, to: bus, edge_style: async, head: none, tail: open}}\n");
        let both = render(&DiagramPayload::from_yaml(&format!("interactive: {{highlight: true, flow: true}}\n{yaml}")).unwrap(), "light");
        let id = elements(&both)[0].1["id"].clone();
        let style = &both[both.find("<style>").unwrap()..both.find("</style>").unwrap()];
        assert!(style.contains(&format!("@keyframes {id}-flow")) && style.contains("@media (prefers-reduced-motion:no-preference){#"), "{style}");
        let paths = arrow_paths(&both);
        let mut flowing = 0;
        let (mut forward, mut back) = (0, 0);
        for (_, a) in &paths {
            let dashed = a.contains_key("stroke-dasharray");
            assert_eq!(dashed, a.get("class").is_some_and(|c| c == "rdg-flow"), "{a:?}");
            if !dashed {
                assert!(!a.contains_key("style"), "{a:?}");
                continue;
            }
            flowing += 1;
            let props: HashMap<&str, f64> = a["style"].split(';').map(|kv| kv.split_once(':').unwrap()).map(|(k, v)| (k, v.parse().unwrap())).collect();
            let period: f64 = a["stroke-dasharray"].split(' ').map(|v| v.parse::<f64>().unwrap()).sum();
            assert!((props["--p"].abs() - period).abs() < 0.01, "{a:?}");
            assert!((props.get("--o").copied().unwrap_or(0.0) - a.get("stroke-dashoffset").map_or(0.0, |o| o.parse().unwrap())).abs() < 1e-9, "{a:?}");
            if a.contains_key("marker-end") {
                assert!(props["--p"] > 0.0, "{a:?}");
                forward += 1;
            } else if a.contains_key("marker-start") {
                assert!(props["--p"] < 0.0, "{a:?}");
                back += 1;
            }
        }
        assert!(flowing >= 4 && forward >= 1 && back == 1, "{flowing} {forward} {back}");
        // Flow alone: the root id, the style and the same strokes; no layers, no script.
        let alone = render(&DiagramPayload::from_yaml(&format!("interactive: {{flow: true}}\n{yaml}")).unwrap(), "light");
        assert!(alone.contains(&format!("id=\"{id}\"")) && alone.contains("@keyframes") && !alone.contains("<script") && !alone.contains("class=\"rdg\"") && !alone.contains("rdg-edges") && !alone.contains("tabindex"), "{alone}");
        // With highlight the script moves the dashes, those of the lit arrows only, and the
        // style's own march stands down; without the script a faded arrow's march is paused.
        let still = render(&DiagramPayload::from_yaml(&format!("interactive: {{highlight: true}}\n{yaml}")).unwrap(), "light");
        assert!(!both.contains("function streak("), "no control, no streaks: {both}");
        for part in ["function tick(", ".rdg-still .rdg-flow{animation:none}", ".rdg-edge:not(:hover,:focus) .rdg-flow{animation-play-state:paused}"] {
            assert_eq!([&both, &alone, &still].map(|svg| svg.matches(part).count()), [1, 0, 0], "{part}: {both}");
        }
        let d_of = |svg: &str| {
            let mut v: Vec<String> = elements(svg).into_iter().filter(|(_, a)| a.get("class").is_some_and(|c| c == "rdg-flow")).map(|(_, a)| a["d"].clone()).collect();
            v.sort();
            v
        };
        assert_eq!(d_of(&alone), d_of(&both));
        // Flow off: no animation.
        let off = render(&DiagramPayload::from_yaml(&format!("interactive: true\n{yaml}")).unwrap(), "light");
        assert!(!off.contains("@keyframes") && !off.contains("rdg-flow") && !off.contains("--p:"), "{off}");
    }

    // Steps declared out of reading order (`16a` before `16`) and a set whose members
    // share one step.
    const STEPS_YAML: &str = "numbered: true\n\
        nodes: [{id: a, label: A}, {id: b, label: B}, {id: c, label: C}, {id: d, label: D}, {id: e, label: E}, {id: f, label: F}]\n\
        edges:\n\
        - {from: a, to: b}\n\
        - {from: b, to: [c, d], label: fan}\n\
        - {from: d, to: e, step: 16a}\n\
        - {from: c, to: e, step: 16}\n\
        - {from: e, to: f}\n";

    #[test]
    fn interactive_steps_play_the_badges_in_reading_order() {
        let svg = render(&DiagramPayload::from_yaml(&format!("interactive: true\n{STEPS_YAML}")).unwrap(), "light");
        let els = elements(&svg);
        let order: Vec<&str> = els[0].1["data-steps"].split(' ').collect();
        assert_eq!(order, ["1", "2", "16", "16a", "17"], "16a after 16, the set's members one step");
        let edges = with_class(&els, "rdg-edge");
        assert_eq!(edges.len(), 6);
        for e in &edges {
            assert!(order.contains(&e["data-step"].as_str()), "{e:?}");
        }
        assert!(edges.iter().filter(|e| e["data-from"] == "b").all(|e| e["data-step"] == "2"));
        let defs = &svg[svg.find("<defs>").unwrap()..svg.find("</defs>").unwrap()];
        assert!(defs.contains(".rdg-step") && defs.contains("--rdg-cbg:") && defs.contains("rdg-ctl") && defs.contains("data-steps"), "{defs}");
        // Steps alone: the structure and the steps script, no highlight, no tooltips.
        let alone = render(&DiagramPayload::from_yaml(&format!("interactive: {{steps: true}}\n{STEPS_YAML}")).unwrap(), "light");
        assert!(alone.contains("data-steps=\"1 2 16 16a 17\"") && alone.contains("class=\"rdg-edge\"") && alone.contains("rdg-ctl"), "{alone}");
        assert!(!alone.contains("rdg-js") && !alone.contains("<title>"), "{alone}");
        // The arrows start still, and marching where the file has flow; the script then moves them.
        let flow = render(&DiagramPayload::from_yaml(&format!("interactive: {{steps: true, flow: true}}\n{STEPS_YAML}")).unwrap(), "light");
        assert!(alone.contains("mode=0&&") && !alone.contains("%flow%") && flow.contains("mode=1&&") && flow.contains(".rdg-still .rdg-flow{animation:none}"), "{flow}");
        assert_eq!((alone.matches("function tick(").count(), flow.matches("function tick(").count()), (1, 1), "one animator");
        // The streaks are the script's own strokes: the file has none, and no arrow is redrawn.
        assert!(alone.contains("function streak(") && !alone.contains("setAttribute('d',u") && elements(&alone).iter().all(|(_, a)| a.get("class").is_none_or(|c| c != "rdg-streak")), "{alone}");
        // The control's switch: highlight looks for items only while it is on.
        assert!(alone.contains("setAttribute('role','switch')") && defs.contains("closest('.rdg:not(.rdg-off) :is("), "{defs}");
    }

    #[test]
    fn interactive_steps_write_nothing_when_off_or_without_steps() {
        let off = render(&DiagramPayload::from_yaml(&format!("interactive: {{highlight: true, tooltips: true}}\n{STEPS_YAML}")).unwrap(), "light");
        assert!(off.contains("data-step=") && !off.contains("data-steps") && !off.contains("rdg-step") && !off.contains("rdg-ctl"), "{off}");
        let unnumbered = STEPS_YAML.replace("numbered: true\n", "").replace(", step: 16a", "").replace(", step: 16", "");
        let plain = render(&DiagramPayload::from_yaml(&unnumbered).unwrap(), "light");
        assert_eq!(render(&DiagramPayload::from_yaml(&format!("interactive: {{steps: true}}\n{unnumbered}")).unwrap(), "light"), plain);
        let on = render(&DiagramPayload::from_yaml(&format!("interactive: true\n{unnumbered}")).unwrap(), "light");
        assert!(on.contains("rdg-js") && !on.contains("data-step") && !on.contains("rdg-step") && !on.contains("rdg-ctl"), "{on}");
    }

    // A reply and a self-call, a note over two participants, an actor, a fragment.
    const SEQUENCE_YAML: &str = "participants: [{id: a, label: Alice, technology: Web}, {id: b, label: Bob}, {id: c, label: Carol, type: actor}]\n\
        sequence:\n\
        - {from: a, to: b, label: ask}\n\
        - {note: thinking, over: [a, b]}\n\
        - alt: ok\n  steps:\n    - {from: b, to: c, label: forward}\n    - {from: c, to: b, label: done, style: reply}\n  else:\n    label: busy\n    steps:\n      - {from: b, to: b, label: wait}\n\
        - {from: b, to: a, label: answer, style: reply}\n";

    #[test]
    fn interactive_sequence_lights_participants_and_steps_through_messages() {
        let svg = render(&DiagramPayload::from_yaml(&format!("interactive: true\n{SEQUENCE_YAML}")).unwrap(), "light");
        let els = elements(&svg);
        let ids: Vec<&str> = els.iter().filter_map(|(_, a)| a.get("id").map(String::as_str)).collect();
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len(), "ids unique: {ids:?}");
        let people = ["a", "b", "c"];
        // Every part of a participant names it; one part per participant takes focus.
        let nodes = with_class(&els, "rdg-node");
        assert!(nodes.iter().all(|n| people.contains(&n["data-id"].as_str())), "{nodes:?}");
        let focus: Vec<&str> = nodes.iter().filter(|n| n.contains_key("tabindex")).map(|n| n["data-id"].as_str()).collect();
        assert_eq!(focus, people, "one focusable box per participant");
        assert!(nodes.len() > 2 * people.len(), "lifelines and bars are parts too: {}", nodes.len());
        assert!(svg.contains("<title>Alice\nWeb</title>"), "{svg}");
        // Every message names real participants and is the next step of the script.
        let edges = with_class(&els, "rdg-edge");
        assert_eq!(edges.len(), 5);
        for (k, e) in edges.iter().enumerate() {
            assert!(people.contains(&e["data-from"].as_str()) && people.contains(&e["data-to"].as_str()), "{e:?}");
            assert_eq!(e["data-step"], (k + 1).to_string(), "{e:?}");
        }
        assert_eq!(els[0].1["data-steps"], "1 2 3 4 5");
        assert!(svg.contains("<title>Bob → Alice: answer</title>"), "{svg}");
        let edge_keys: HashSet<&str> = edges.iter().map(|e| e["data-edge"].as_str()).collect();
        let labels = with_class(&els, "rdg-label");
        assert_eq!(labels.len(), 5);
        assert!(labels.iter().all(|l| edge_keys.contains(l["data-edge"].as_str())), "{labels:?}");
        let notes = with_class(&els, "rdg-note");
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0]["data-over"], "a b");
        assert_eq!(with_class(&els, "rdg-fragment").len(), 1);
        for layer in ["rdg-frames", "rdg-lifelines", "rdg-edges", "rdg-notes", "rdg-nodes"] {
            assert_eq!(with_class(&els, layer).len(), 1, "{layer}");
        }
        let defs = &svg[svg.find("<defs>").unwrap()..svg.find("</defs>").unwrap()];
        assert!(defs.contains(".rdg-up *{fill-opacity:0;stroke-opacity:0}") && defs.contains("rdg-ctl") && defs.contains("rdg-js"), "{defs}");
        // A numbered diagram steps by its own numbers.
        let numbered = render(&DiagramPayload::from_yaml(&format!("interactive: {{steps: true}}\nnumbered: true\n{SEQUENCE_YAML}")).unwrap(), "light");
        let steps: Vec<String> = with_class(&elements(&numbered), "rdg-edge").iter().map(|e| e["data-step"].clone()).collect();
        assert_eq!(steps, ["1", "2", "3", "4", "5"]);
        assert!(numbered.contains("data-steps=\"1 2 3 4 5\"") && !numbered.contains("<title>") && !numbered.contains("rdg-js"), "{numbered}");
    }

    #[test]
    fn interactive_a_raised_copy_never_takes_the_pointer() {
        // `<use>` copies inherit `pointer-events: none` from their layer; a hit path that
        // set its own would take the pointer from the original and flicker.
        let svg = render(&DiagramPayload::from_yaml(&format!("interactive: true\n{STEPS_YAML}")).unwrap(), "light");
        assert!(svg.contains("rdg-hit"), "{svg}");
        assert_eq!(svg.matches("pointer-events").count(), 2, "the two raise layers only");
        assert_eq!(svg.matches("'pointer-events':'none'").count(), 2, "{svg}");
    }

    #[test]
    fn interactive_scripts_key_nodes_without_inherited_names() {
        // A node id may be `constructor` or `toString`, which a plain `{}` already has.
        let svg = render(&DiagramPayload::from_yaml(&format!("interactive: true\n{STEPS_YAML}")).unwrap(), "light");
        assert_eq!(svg.matches("N=Object.create(null)").count(), 2, "highlight and steps");
        assert!(!svg.contains("N={}"), "{svg}");
    }

    #[test]
    fn interactive_sequence_legend_rows_and_their_members_share_keys() {
        let yaml = SEQUENCE_YAML.replace("label: forward", "label: forward, style: async").replace("label: Bob", "label: Bob, type: service");
        for fx in ["true", "{steps: true}"] {
            let els = elements(&render(&DiagramPayload::from_yaml(&format!("interactive: {fx}\nlegend: true\n{yaml}")).unwrap(), "light"));
            let rows = with_class(&els, "rdg-legend-item");
            for (class, key) in [("rdg-node", "data-category"), ("rdg-edge", "data-style")] {
                let of_rows: HashSet<&String> = rows.iter().filter_map(|r| r.get(key)).collect();
                let of_items: HashSet<&String> = with_class(&els, class).into_iter().filter_map(|i| i.get(key)).collect();
                assert!(!of_rows.is_empty(), "{fx}: no {key} row in {rows:?}");
                assert_eq!(of_rows, of_items, "{fx}: {key}");
            }
        }
    }

    #[test]
    fn interactive_sequence_notes_name_the_message_they_follow() {
        let yaml = SEQUENCE_YAML
            .replace("sequence:\n", "sequence:\n- {note: before, over: [a]}\n")
            .replace("    label: busy\n    steps:\n", "    label: busy\n    steps:\n      - {note: in a branch, over: [b]}\n");
        let els = elements(&render(&DiagramPayload::from_yaml(&format!("interactive: true\n{yaml}")).unwrap(), "light"));
        let after: Vec<&str> = with_class(&els, "rdg-note").iter().map(|n| n["data-after"].as_str()).collect();
        // Before any message: the first. In the else branch: the last one written above it.
        assert_eq!(after, ["e0", "e0", "e2"]);
    }

    #[test]
    fn interactive_frames_and_legend_rows_fade_like_the_rest() {
        let svg = render(&DiagramPayload::from_yaml(&format!("interactive: true\n{SEQUENCE_YAML}")).unwrap(), "light");
        let css = &svg[svg.find("<style>").unwrap() + "<style>".len()..svg.find("</style>").unwrap()];
        for state in [".rdg-focus ", ".rdg-step ", ":not(.rdg-js):has("] {
            let faded = |class: &str| css.split('}').any(|r| r.contains(state) && r.contains(class) && r.ends_with("{opacity:.18"));
            assert!(faded(".rdg-frames"), "{state}: {css}");
            assert!(state.starts_with(":not") || faded(".rdg-legend-item"), "{state}: {css}");
        }
        assert!(!css.split('}').any(|r| r.contains(".rdg-frames") && r.ends_with("{opacity:.5")), "{css}");
        let heading = |r: &str| r.contains(".rdg-legend>text") || r.contains(".rdg-legend)");
        assert!(!css.split('}').any(|r| r.contains("{opacity:") && heading(r)), "the legend's heading stays: {css}");
    }

    #[test]
    fn interactive_sequence_off_writes_no_structure_and_flow_marches_only_dashed_messages() {
        let plain = render(&DiagramPayload::from_yaml(SEQUENCE_YAML).unwrap(), "light");
        assert_eq!(render(&DiagramPayload::from_yaml(&format!("interactive: false\n{SEQUENCE_YAML}")).unwrap(), "light"), plain);
        assert!(!plain.contains("rdg-") && !plain.contains("tabindex"), "{plain}");
        let flow = render(&DiagramPayload::from_yaml(&format!("interactive: {{flow: true}}\n{SEQUENCE_YAML}")).unwrap(), "light");
        assert!(flow.contains("@keyframes") && !flow.contains("class=\"rdg\"") && !flow.contains("<script"), "{flow}");
        let paths: Vec<HashMap<String, String>> = elements(&flow).into_iter().filter(|(n, a)| n == "path" && a.contains_key("marker-end")).map(|(_, a)| a).collect();
        assert_eq!(paths.len(), 5);
        for p in &paths {
            assert_eq!(p.contains_key("stroke-dasharray"), p.get("class").is_some_and(|c| c == "rdg-flow"), "{p:?}");
            assert_eq!(p.contains_key("stroke-dasharray"), p.get("style").is_some_and(|s| s.starts_with("--p:")), "{p:?}");
        }
        assert_eq!(paths.iter().filter(|p| p.contains_key("stroke-dasharray")).count(), 2, "the two replies");
        // Lifelines are dashed too, but they do not march.
        assert_eq!(flow.matches("rdg-flow").count(), 3, "two strokes and the rule");
    }

    #[test]
    fn test_unnumbered_diagram_has_no_step_text() {
        let xml = render(
            &payload_with_types(&[("n1", "default"), ("n2", "default")]),
            "standard",
        );
        assert!(!xml.contains(">1</text>"));
    }
}
