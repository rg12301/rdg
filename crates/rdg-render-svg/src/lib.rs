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
use rdg_render_core::annotate::End;
use rdg_render_core::trunk;
use rdg_render_core::look::{FIELD_RULE_OPACITY, LEGEND_WORD_GAP, LegendItem, NodeLook, edge_label_color, group_look, legend_category, legend_heading_width, legend_row_width, legend_rows, legend_style, node_look};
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
/// Where a label's plate hides the path (`plate`, lengths along it), the pattern stretches
/// a little more, until no piece of a dash shorter than a gap shows beside the plate.
fn fit_dash(dash: &str, len: f64, from: bool, to: bool, plate: Option<(f64, f64)>) -> (String, Option<f64>) {
    let marks: Vec<f64> = dash.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    // An odd list repeats to make an even one.
    let whole = if marks.len() % 2 == 1 { marks.repeat(2) } else { marks.clone() };
    let period = whole.iter().sum::<f64>();
    let Some(&first) = marks.first().filter(|_| (to || plate.is_some()) && period > 0.0) else {
        return (dash.to_string(), None);
    };
    let laid = |scale: f64| {
        let text = if scale == 1.0 { dash.to_string() } else { marks.iter().map(|m| format!("{:.2}", m * scale)).collect::<Vec<_>>().join(" ") };
        let off = if to && !from { (first * scale - len).rem_euclid(period * scale) } else { 0.0 };
        (text, (off > 0.05 && period * scale - off > 0.05).then_some(off))
    };
    let k = ((len - first) / period).round().max(0.0);
    let periods = |k: f64| len / (k * period + first);
    let scale = if from && to { periods(k) } else { 1.0 };
    let Some((into, out)) = plate else { return laid(scale) };
    // The shortest piece of a dash that shows at an edge of the plate, in gaps.
    let shortest = |scale: f64| {
        let off = laid(scale).1.unwrap_or(0.0);
        let piece = |at: f64, after: bool| {
            let mut pos = ((at + off) / scale).rem_euclid(period);
            for d in whole.chunks(2) {
                if pos < d[0] {
                    return if after { d[0] - pos } else { pos } / d[1];
                }
                pos -= d[0] + d[1];
                if pos < 0.0 {
                    break;
                }
            }
            1.0
        };
        piece(into, false).min(piece(out, true)).min(1.0)
    };
    let steps = (1..=DASH_STEPS).flat_map(|n| [f64::from(n), -f64::from(n)]);
    let others: Vec<f64> = if from && to {
        steps.map(|n| k + n).filter(|&k| k >= 0.0).map(periods).filter(|s| (s - 1.0).abs() <= DASH_STRETCH).collect()
    } else {
        steps.map(|n| 1.0 + n * DASH_STRETCH / f64::from(DASH_STEPS)).collect()
    };
    let mut best = (scale, shortest(scale));
    for s in others {
        if best.1 >= 1.0 {
            break;
        }
        let p = shortest(s);
        if p > best.1 + 1e-6 {
            best = (s, p);
        }
    }
    laid(best.0)
}

/// How far a dash pattern stretches or shrinks to clear a label's plate, and in how many
/// steps it tries.
const DASH_STRETCH: f64 = 0.12;
const DASH_STEPS: i32 = 24;

// ---------------------------------------------------------------------------
// Arrowhead markers
// ---------------------------------------------------------------------------

/// One mark of a crow's-foot end.
#[derive(Clone, Copy, PartialEq, Debug)]
enum ErMark {
    Ring,
    Bar,
    Crow,
}

/// The six draw.io ER end markers, drawn as draw.io draws them: `(maximum, minimum,
/// family)`, the maximum at the entity and the minimum further out along the line
/// (docs section 100).
fn er_end(kind: &str) -> Option<(ErMark, Option<ErMark>, &'static str)> {
    use ErMark::{Bar, Crow, Ring};
    Some(match kind {
        "ermandone" => (Bar, Some(Bar), "er-mand-one"),
        "erone" => (Bar, None, "er-one"),
        "erzerotoone" => (Bar, Some(Ring), "er-zero-one"),
        "ermany" => (Crow, None, "er-many"),
        "eronetomany" => (Crow, Some(Bar), "er-one-many"),
        "erzerotomany" => (Crow, Some(Ring), "er-zero-many"),
        _ => return None,
    })
}

/// Where an ER end's max mark ends and its min mark sits, in head sizes from the entity.
fn er_reach(max: ErMark, min: Option<ErMark>) -> (f64, f64) {
    let outer = if max == ErMark::Crow { 1.3 } else { 0.5 };
    (outer, outer + if min == Some(ErMark::Ring) { 0.9 } else { 0.4 })
}

/// The radius of an ER end's ring, in head sizes.
const ER_RING: f64 = 0.45;

/// An ER end's marker `(width, height, body)` for head size `s`, drawn pointing right
/// with the entity at the right edge.
fn er_marker(max: ErMark, min: Option<ErMark>, s: f64, color: &str) -> (f64, f64, String) {
    let (outer, min_at) = er_reach(max, min);
    // How far the marker reaches.
    let far = match min {
        Some(ErMark::Ring) => min_at + 0.6,
        Some(_) => min_at + 0.15,
        None => 0.0,
    }
    .max(1.6);
    let px = |v: f64| (v * s * 100.0).round() / 100.0;
    let (w, h, b) = (px(far), px(0.8), px(1.6));
    // The line ends at a ring's back (`hollow_len`), so the marker carries it on from the
    // ring's front to the entity.
    let front = if min == Some(ErMark::Ring) { px(far - min_at + ER_RING) } else { 0.0 };
    let mark = |m: ErMark, d: f64| match m {
        // Three prongs fanning out *onto* the entity from a point one head back.
        ErMark::Crow => format!(
            r#"<path d="M{r} {h} L{w} 0 M{r} {h} L{w} {b} M{front} {h} L{w} {h}" fill="none" stroke="{color}" stroke-width="1.2"/>"#,
            r = px(far - outer)
        ),
        ErMark::Bar if front > 0.0 => format!(r#"<path d="M{x} 0 V{b} M{front} {h} H{w}" fill="none" stroke="{color}" stroke-width="1.2"/>"#, x = px(far - d)),
        ErMark::Bar => format!(r#"<path d="M{x} 0 V{b}" fill="none" stroke="{color}" stroke-width="1.2"/>"#, x = px(far - d)),
        ErMark::Ring => format!(
            r#"<circle cx="{x}" cy="{h}" r="{r}" fill="none" stroke="{color}" stroke-width="1.2"/>"#,
            x = px(far - d),
            r = px(ER_RING)
        ),
    };
    let body = mark(max, 0.5) + &min.map_or_else(String::new, |m| mark(m, min_at));
    (w, b, body)
}

/// How far a hollow head reaches back from its tip for head size `s`: the line ends there,
/// at the head's back, not inside it (docs section 425). 0 for a head with no inside.
pub(crate) fn hollow_len(kind: &str, filled: bool, s: f64) -> f64 {
    let k = kind.to_ascii_lowercase();
    match (er_end(&k), k.as_str()) {
        (Some((max, min @ Some(ErMark::Ring), _)), _) => (er_reach(max, min).1 + ER_RING) * s,
        (Some(_), _) | (_, "" | "none" | "open" | "openthin") => 0.0,
        _ if filled => 0.0,
        (_, "diamond" | "diamondthin") => s * 2.0,
        (_, "oval" | "circle") => s - 0.5,
        _ => s,
    }
}

/// Arrowheads used, keyed by `(draw.io marker name, colour, filled, how much of the line
/// the head stands in for, in 1/100 px)` → marker id. Ids are
/// stable per kind (`marker-er-many-…`, `marker-uml-triangle-…`) so they're greppable.
#[derive(Default)]
pub(crate) struct Markers(BTreeMap<(String, String, bool, u32), String>);

impl Markers {
    /// The marker of a head whose line ends `cut` short of its tip ([`path::cut_end`]).
    pub(crate) fn id(&mut self, kind: &str, color: &str, filled: bool, cut: f64) -> Option<String> {
        let k = kind.to_ascii_lowercase();
        if k == "none" || k.is_empty() {
            return None;
        }
        let key = (k.clone(), color.to_string(), filled, (cut * 100.0).round() as u32);
        let n = self.0.len();
        let family = er_end(&k).map(|(.., family)| family).unwrap_or_else(|| match k.as_str() {
            "block" | "blockthin" | "classic" | "classicthin" if !filled => "uml-triangle",
            "diamond" | "diamondthin" => "diamond",
            "oval" | "circle" => "circle",
            "open" | "openthin" => "open",
            _ => "arrow",
        });
        Some(self.0.entry(key).or_insert_with(|| format!("marker-{family}-{n}")).clone())
    }

    pub(crate) fn write_defs(&self, w: &mut W, size: f64) -> Result<()> {
        for ((kind, color, filled, cut), id) in &self.0 {
            let s = size;
            let fill = if *filled { color.as_str() } else { "none" };
            // Drawn pointing right, tip at (s, s/2); `auto-start-reverse` flips tails.
            let er = er_end(kind).map(|(max, min, _)| er_marker(max, min, s, color));
            let (vw, vh, body) = er.unwrap_or_else(|| match kind.as_str() {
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
            });
            let markup = format!(
                r#"<marker id="{id}" viewBox="-1 -1 {a} {b}" refX="{rx}" refY="{ry}" markerWidth="{a}" markerHeight="{b}" markerUnits="userSpaceOnUse" orient="auto-start-reverse">{body}</marker>"#,
                a = vw + 2.0,
                b = vh + 2.0,
                rx = ((vw * 100.0).round() - f64::from(*cut)) / 100.0,
                ry = vh / 2.0,
            );
            w.write_event(Event::Text(BytesText::from_escaped(markup)))?;
        }
        Ok(())
    }
}

/// The icon drawings of one file, each written once as a `<symbol>` in its `<defs>`
/// (first use first) and shown by a `<use>` wherever it stands.
#[derive(Default)]
pub(crate) struct Icons(Vec<(String, String)>);

impl Icons {
    /// The attributes of the `<use>` that shows `key` at `(x, y)`, `size` px square; `None`
    /// for an unknown key. The symbol's id hashes the drawing (what key and style come to),
    /// so two files inlined in one page only share an id for the same drawing.
    fn place(&mut self, key: &str, style: rdg_icons::IconStyle, x: f64, y: f64, size: f64) -> Option<[(&'static str, String); 6]> {
        Some(self.place_doc(&rdg_icons::icon_document(key, style)?, x, y, size))
    }

    /// [`Icons::place`] for a drawing already at hand (a logo on its rounded square).
    fn place_doc(&mut self, doc: &str, x: f64, y: f64, size: f64) -> [(&'static str, String); 6] {
        let id = interactive::hashed_id(doc);
        let href = format!("#{id}");
        if self.0.iter().all(|(known, _)| *known != id) {
            let symbol = rdg_icons::icon_symbol(doc, &id);
            self.0.push((id, symbol));
        }
        [("class", "node-tech-icon".into()), ("x", f1(x)), ("y", f1(y)), ("width", f1(size)), ("height", f1(size)), ("xlink:href", href)]
    }

    /// The finished file: `svg` with the symbols written at `defs_end`, the end of its
    /// `<defs>`, which goes out before the icons are known.
    pub(crate) fn finish(self, svg: Vec<u8>, defs_end: u64) -> Result<String> {
        let mut svg = String::from_utf8(svg)?;
        let symbols: String = self.0.into_iter().map(|(_, symbol)| symbol).collect();
        svg.insert_str(usize::try_from(defs_end)?, &symbols);
        Ok(svg)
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

    let rects = rdg_layout::groups::group_rects(compiled, layout, tokens);
    let fills = rdg_render_core::surface::Fills::new(theme, compiled, &rects);
    let mut looks = fills.edge_looks(theme, compiled, layout, edge_plans, tokens);
    // --- Resolve edges first: their looks decide which markers exist -------------
    let mut markers = Markers::default();
    struct EdgeDraw {
        pts: Vec<(f64, f64)>,
        /// `pts` with each end that has a hollow head cut back to the head's base, and by how much.
        drawn: Vec<(f64, f64)>,
        cuts: (f64, f64),
        look: ResolvedEdge,
        head: Option<String>,
        tail: Option<String>,
    }
    let mut edges: Vec<(EdgeIndex, EdgeDraw)> = Vec::new();
    for edge_idx in compiled.graph.edge_indices() {
        let Some(plan) = edge_plans.get(&edge_idx) else { continue };
        let Some(mut pts) = rdg_render_core::annotate::edge_polyline(compiled, layout, edge_idx, Some(plan), tokens) else {
            continue;
        };
        let Some(look) = looks.remove(&edge_idx) else { continue };
        // An arrow that joins a bundle's trunk ends at a junction dot, not an arrowhead.
        let head = Some(look.head.as_str()).filter(|k| plan.junction.is_none() && !k.is_empty() && !k.eq_ignore_ascii_case("none"));
        let tail = look.tail.as_deref().filter(|k| plan.start.is_none() && !k.is_empty() && !k.eq_ignore_ascii_case("none"));
        // An end on a logo with no plate, a tile or a marker runs on to the drawing itself
        // (docs sections 133, 414, 418 and 419).
        if let (Some((s_idx, d_idx, snl, dnl)), n @ 2..) = (rdg_render_core::routing::resolve_edge_layout(compiled, layout, edge_idx), pts.len()) {
            if plan.start.is_none() {
                pts[0] = rdg_render_core::routing::run_on_to_logo(&compiled.graph[s_idx], snl, plan.src_side, (pts[1], pts[0], tail.is_some()), true, theme, tokens);
            }
            if plan.junction.is_none() {
                pts[n - 1] = rdg_render_core::routing::run_on_to_logo(&compiled.graph[d_idx], dnl, plan.dst_side, (pts[n - 2], pts[n - 1], head.is_some()), true, theme, tokens);
            }
        }
        let mut drawn = pts.clone();
        let mut cuts = (0.0, 0.0);
        if let n @ 2.. = drawn.len() {
            let len = |kind: Option<&str>, filled| kind.map_or(0.0, |k| hollow_len(k, filled, theme.edge.head_size));
            cuts.1 = path::cut_end(&mut drawn, n - 1, n - 2, len(head, look.head_fill));
            cuts.0 = path::cut_end(&mut drawn, 0, 1, len(tail, look.tail_fill));
        }
        let head = head.and_then(|k| markers.id(k, &look.color, look.head_fill, cuts.1));
        let tail = tail.and_then(|k| markers.id(k, &look.color, look.tail_fill, cuts.0));
        edges.push((edge_idx, EdgeDraw { pts, drawn, cuts, look, head, tail }));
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
    // The key's rows, which nodes and arrows name to be lit with them (docs section 301).
    let legend: &[LegendItem] = frame.as_ref().and_then(|f| f.legend.as_ref()).filter(|_| legend_keys).map_or(&[], |l| &l.items);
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
        interactive::write_effects(&mut w, id, theme, &bg, fx.highlight, fx.flow, frame.as_ref().filter(|_| steps).map(|f| (f.min_x, f.min_y)))?;
    }
    let (mut icons, defs_end) = (Icons::default(), w.get_ref().position());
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
    let (inset_x, inset_y) = rdg_layout::groups::group_title_inset(tokens);
    let (icon_size, icon_gap) = rdg_layout::groups::group_icon_size(tokens);
    let backdrops = rdg_render_core::look::fill_backdrops(theme, compiled);
    layer(&mut w, "rdg-groups")?;
    for gi in compiled.group_tree.outer_first() {
        let (group, Some((gx, gy, gw, gh))) = (&compiled.groups[gi], rects[gi]) else { continue };
        let look = group_look(theme, group).on_fill(theme, group, backdrops[gi].as_deref());
        let title_lines: Vec<String> = rdg_layout::groups::group_title_lines(group, tokens, layout.group_title_wrapped.contains(&gi))
            .into_iter()
            .map(|l| if theme.group.title_uppercase { l.to_uppercase() } else { l })
            .collect();
        // The title (and its icon) is the group's hit target, so a pointer crossing the
        // box between its nodes does not flip to the group (docs section 301).
        let titled = fx.highlight && !title_lines.is_empty();
        if let Some(id) = root.as_deref().filter(|_| on) {
            let mut attrs = vec![("class", "rdg-group".into()), ("data-group", group.id.clone())];
            if fx.highlight {
                attrs.push(("id", format!("{id}-g{gi}")));
            }
            // Else the title names them.
            if !titled && (fx.highlight || steps) {
                attrs.push(("data-nodes", interactive::keys('n', compiled.nodes_within(gi).iter().map(|n| n.index()))));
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
        if titled {
            let inner = (0..compiled.groups.len()).filter(|&d| compiled.group_tree.contains(gi, d));
            open(
                &mut w,
                "g",
                &[
                    ("class", "rdg-group-title".into()),
                    ("data-group", group.id.clone()),
                    ("data-nodes", interactive::keys('n', compiled.nodes_within(gi).iter().map(|n| n.index()))),
                    ("data-groups", interactive::keys('g', inner)),
                    ("tabindex", "0".into()),
                    ("aria-label", format!("Group {}", interactive::plain(&group.label))),
                ],
            )?;
        }
        if let Some(icon) = group.resolved_icon() {
            if let Some(shown) = icons.place(&icon, theme.icon_style(), tx, ty - icon_size * 0.8, icon_size) {
                // The same light plate as a card's inline logo, so dark marks show.
                if let Some(plate) = theme.icon.backdrop.as_ref().filter(|_| !rdg_icons::is_glyph(&icon)) {
                    let y = ty - icon_size * 0.8;
                    el(&mut w, "rect", &[("x", f1(tx - 1.0)), ("y", f1(y - 1.0)), ("width", f1(icon_size + 2.0)), ("height", f1(icon_size + 2.0)), ("rx", "3".into()), ("fill", plate.clone())])?;
                }
                el(&mut w, "use", &shown)?;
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
    let paths: Vec<(EdgeIndex, &[(f64, f64)])> = edges.iter().map(|(i, e)| (*i, e.drawn.as_slice())).collect();
    // A hollow head has no line under it to be thin.
    let under = |m: &Option<String>, cut: f64| if m.is_some() && cut <= 0.0 { theme.edge.head_size } else { 0.0 };
    let head_len = |e: &EdgeDraw| (under(&e.tail, e.cuts.0), under(&e.head, e.cuts.1));
    let strokes = trunk::strokes(&paths, edge_plans, |i| edges.iter().find(|(o, _)| *o == i).map_or((0.0, 0.0), |(_, e)| head_len(e)));
    // Where each drawn stroke starts and ends: a junction dot belongs to every arrow
    // with a stroke ending at it.
    let mut stroke_ends: Vec<(EdgeIndex, (f64, f64))> = Vec::new();
    let annotations = rdg_render_core::annotate::place_edge_annotations(compiled, layout, edge_plans, tokens, rdg_render_core::annotate::Seat::OnLine);
    layer(&mut w, "rdg-edges")?;
    for (k, (e_idx, e)) in edges.iter().enumerate() {
        let e_idx = *e_idx;
        if let Some(id) = root.as_deref().filter(|_| on) {
            let mut attrs = edge_attrs(compiled, e_idx, id, compiled.graph[e_idx].step.clone());
            attrs.extend(legend_style(theme, &compiled.graph[e_idx], legend).map(|k| ("data-style", k)));
            open(&mut w, "g", &attrs)?;
            if fx.tooltips {
                tooltip(&mut w, &edge_words(compiled, e_idx, " → "))?;
            }
        }
        let jump_radius = tokens.px(trunk::JUMP_RADIUS);
        let jumps = if jumps_on { trunk::hop_points(k, &listed, jump_radius) } else { Vec::new() };
        // The line is drawn once, stroke by stroke: heavier where its bundle shares it
        // (docs section 58), each stroke's dashes anchored where members meet it
        // (section 62).
        let total: f64 = e.drawn.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
        let whole = [trunk::Stroke { from: 0.0, to: total, heavy: false, dash_from: false, dash_to: false }];
        let own = strokes.get(&e_idx).map_or(&whole[..], Vec::as_slice);
        // Corners as the whole line takes them, so a stroke cut near one keeps its curve.
        let line = &e.drawn;
        let last = line.len() - 1;
        let radii = trunk::corner_radii(line, &tees, &jumps, jump_radius);
        let radius_at = |p: (f64, f64)| line[1..last].iter().position(|q| (q.0 - p.0).abs() < 1e-6 && (q.1 - p.1).abs() < 1e-6).map_or(0.0, |i| radii[i]);
        for s in own {
            let (at_start, at_end) = (s.from <= 0.0, s.to >= total);
            let pts = if own.len() == 1 { line.clone() } else { trunk::sub_path(line, s.from, s.to) };
            if pts.len() < 2 {
                continue;
            }
            let n = pts.len();
            stroke_ends.extend([(e_idx, pts[0]), (e_idx, pts[n - 1])]);
            let corners: Vec<f64> = if own.len() == 1 { radii.clone() } else { pts[1..n - 1].iter().map(|&p| radius_at(p)).collect() };
            let d = path::build_with_radii(&pts, &corners, &jumps, jump_radius);
            let weight = if s.heavy { theme.edge.trunk_width } else { 1.0 };
            let len = path::path_length(&d);
            // One pattern at every weight, so lines that end at one bus point and overlap
            // there keep one dash phase (docs section 64). At a hollow head's back the line
            // ends on a whole dash.
            let (cut_from, cut_to) = (at_start && e.cuts.0 > 0.0, at_end && e.cuts.1 > 0.0);
            let (dash, offset) = e.look.dash.as_deref().map_or((None, None), |p| {
                // A label on this stroke hides a stretch of it.
                let label = annotations.labels.get(&e_idx).filter(|l| l.on_line && !annotations.folded.contains(&e_idx));
                let plate = label.and_then(|l| path::under(&d, l.rect()));
                let (p, o) = fit_dash(p, len, s.dash_from || cut_from || cut_to, s.dash_to || cut_to, plate);
                (Some(p), o)
            });
            let mut attrs = vec![("d", d), ("fill", "none".into()), ("stroke", e.look.color.clone()), ("stroke-width", f1(e.look.width * weight))];
            attrs.extend(dash_attr(dash.as_deref()));
            attrs.extend(offset.map(|o| ("stroke-dashoffset", f1(o))));
            // A stroke its bus shares lights with every member (docs sections 300, 303).
            if fx.highlight || steps {
                let riders = trunk::riders(e_idx, line, edge_plans, s);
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
            // The pointer meets a path, never its marker: an unseen one stands in for the
            // line under a hollow head.
            for (_, tip, base) in [(cut_from, e.pts[0], pts[0]), (cut_to, e.pts[e.pts.len() - 1], pts[n - 1])].into_iter().filter(|c| on && c.0) {
                let mut unseen = vec![("d", format!("M {:.1} {:.1} L {:.1} {:.1}", base.0, base.1, tip.0, tip.1)), ("fill", "transparent".into())];
                unseen.extend(attrs.iter().filter(|a| a.0 == "data-edges").cloned());
                el(&mut w, "path", &unseen)?;
            }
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
    layer(&mut w, "rdg-nodes")?;
    for node_idx in compiled.graph.node_indices() {
        let nd = &compiled.graph[node_idx];
        let Some(nl) = layout.positions.get(&node_idx) else { continue };
        let look = node_look(theme, nd).on_fill(theme, nd, tokens, compiled.group_of(node_idx).and_then(|g| backdrops[g].as_deref()));
        if let Some(id) = root.as_deref().filter(|_| on) {
            let mut attrs = vec![("class", "rdg-node".into()), ("id", format!("{id}-n{}", node_idx.index())), ("data-id", nd.id.clone())];
            attrs.extend(legend_category(theme, nd, legend).map(|c| ("data-category", c)));
            attrs.extend([("tabindex", "0".into()), ("aria-label", interactive::plain(nd.heading()))]);
            open(&mut w, "g", &attrs)?;
            if fx.tooltips {
                tooltip(&mut w, &node_tip(nd))?;
            }
        }
        draw_node(&mut w, theme, tokens, nd, nl, &look, &mut icons, &shadow_attr)?;
        if on {
            close(&mut w, "g")?;
        }
    }
    end_layer(&mut w)?;

    // --- Edge labels and flow badges, on top ---------------------------------------------
    layer(&mut w, "rdg-labels")?;
    for (edge_idx, e) in &edges {
        let own = annotations.labels.get(edge_idx).filter(|_| !annotations.folded.contains(edge_idx));
        let ends = [End::Tail, End::Head].into_iter().filter_map(|end| annotations.end_labels.get(&(*edge_idx, end)));
        let spots: Vec<_> = own.into_iter().chain(ends).collect();
        if spots.is_empty() {
            continue;
        }
        if on {
            open(&mut w, "g", &[("class", "rdg-label".into()), ("data-edge", interactive::owners(compiled, *edge_idx, &drawn, Some(&annotations.folded)))])?;
        }
        let leader = e.look.label_color.clone().unwrap_or_else(|| if theme.edge_label.use_edge_color { e.look.color.clone() } else { theme.edge_label.color.clone() });
        for spot in spots {
            let plate = fills.plate(theme, (spot.cx, spot.cy));
            let color = edge_label_color(theme, &e.look, plate);
            let (x, y, pw, ph) = spot.rect();
            // A label standing off its line is tied to it by a thin leader, from the point
            // on the line to the nearest point of the box.
            if spot.leader {
                let (ax, ay) = spot.anchor;
                let (bx, by) = (ax.clamp(x, x + pw), ay.clamp(y, y + ph));
                el(&mut w, "line", &[("x1", f1(ax)), ("y1", f1(ay)), ("x2", f1(bx)), ("y2", f1(by)), ("stroke", leader.clone()), ("stroke-width", "0.8".into()), ("stroke-opacity", "0.8".into())])?;
            }
            el(
                &mut w,
                "rect",
                &[("x", f1(x)), ("y", f1(y)), ("width", f1(pw)), ("height", f1(ph)), ("rx", "2".into()), ("fill", plate.to_string())],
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
        draw_legend(&mut w, &mut icons, theme, tokens, &l.items, l.x, l.y, l.max_w, l.w, l.align, legend_keys)?;
        end_layer(&mut w)?;
    }
    if let Some((x0, x1, y)) = frame.as_ref().and_then(|f| f.rule) {
        el(&mut w, "line", &[("x1", f1(x0)), ("y1", f1(y)), ("x2", f1(x1)), ("y2", f1(y)), ("stroke", theme.title.rule_color.clone()), ("stroke-width", "1".into())])?;
    }

    close(&mut w, "svg")?;
    icons.finish(buf, defs_end)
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
    icons: &mut Icons,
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
            "junction" => el(w, "circle", &[("cx", f1(mcx)), ("cy", f1(mcy)), ("r", f1(r - 2.0)), ("fill", look.fill.clone())])?,
            // A ring with the letter H (shallow) or H* (deep) inside.
            "history" | "deep_history" => {
                let ring = [("cx", f1(mcx)), ("cy", f1(mcy)), ("r", f1(r - 1.0)), ("fill", theme.canvas.background.clone()), ("stroke", look.stroke.clone()), ("stroke-width", "1.5".into())];
                el(w, "circle", &ring)?;
                let font = (mark * 0.45).round();
                let attrs = [
                    ("x", f1(mcx)),
                    ("y", f1(mcy + font * 0.35)),
                    ("text-anchor", "middle".into()),
                    ("font-size", format!("{font}")),
                    ("font-weight", "bold".into()),
                    ("fill", look.stroke.clone()),
                ];
                text_el(w, &attrs, if look.shape == "history" { "H" } else { "H*" })?;
            }
            // A cross over the mark.
            "terminate" => {
                let (a, b) = (r * 0.7, look.stroke.clone());
                let d = format!("M {:.1} {:.1} L {:.1} {:.1} M {:.1} {:.1} L {:.1} {:.1}", mcx - a, mcy - a, mcx + a, mcy + a, mcx + a, mcy - a, mcx - a, mcy + a);
                el(w, "path", &[("d", d), ("stroke", b), ("stroke-width", "2".into()), ("fill", "none".into())])?;
            }
            _ => {
                let d = format!("M {mcx:.1} {t:.1} L {rx:.1} {mcy:.1} L {mcx:.1} {b:.1} L {lx:.1} {mcy:.1} Z", t = nl.y, rx = mcx + r, b = nl.y + mark, lx = mcx - r);
                el(w, "path", &paint(&[("d", d)]))?;
            }
        }
        let top = nl.y + rdg_layout::caption_top(nd, tokens).unwrap_or(mark);
        return node_text(w, theme, tokens, nd, look, cx, top, None, None, icons);
    }
    match look.shape.as_str() {
        // A fork or join: the bar, filled (docs section 114), and its label, if any,
        // in the box past the bar's end (docs section 116).
        "bar" => {
            let (bar, label) = rdg_layout::bar_parts(nl, tokens.bar_thickness(), rdg_layout::bar_label_size(nd, tokens));
            let rx = bar.width.min(bar.height) / 2.0;
            let attrs = [("x", f1(bar.x)), ("y", f1(bar.y)), ("width", f1(bar.width)), ("height", f1(bar.height)), ("rx", f1(rx)), ("fill", look.fill.clone())];
            el(w, "rect", &attrs)?;
            return match label {
                Some(l) => node_text(w, theme, tokens, nd, look, l.x + l.width / 2.0, l.y, None, None, icons),
                None => Ok(()),
            };
        }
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
            let (x, r, t, b) = (nl.x, nl.x + nl.width, nl.y + rh, nl.y + nl.height - rh);
            // The body closes along the lid's back edge, so one fill covers lid and body and
            // no stroke crosses the lid.
            let body = format!("M {x:.1} {t:.1} L {x:.1} {b:.1} A {rx:.1} {rh:.1} 0 0 0 {r:.1} {b:.1} L {r:.1} {t:.1} A {rx:.1} {rh:.1} 0 0 0 {x:.1} {t:.1} Z");
            el(w, "path", &paint(&[("d", body)]))?;
            let front = format!("M {x:.1} {t:.1} A {rx:.1} {rh:.1} 0 0 0 {r:.1} {t:.1}");
            el(w, "path", &[("d", front), ("fill", "none".into()), ("stroke", look.stroke.clone()), ("stroke-width", f1(look.stroke_width))])?;
        }
        "tile" => {
            let size = tokens.tile_size;
            let x0 = cx - size / 2.0;
            let radius = theme.icon.tile.radius;
            el(w, "rect", &[("x", f1(x0)), ("y", f1(nl.y)), ("width", f1(size)), ("height", f1(size)), ("rx", f1(radius)), ("fill", look.stroke.clone())])?;
            // The category glyph in the canvas colour on the category's colour.
            let g = size * theme.icon.tile.glyph_scale;
            if let Some(icon) = icons.place(&look.glyph, rdg_icons::IconStyle::Mono(&theme.canvas.background), x0 + (size - g) / 2.0, nl.y + (size - g) / 2.0, g) {
                el(w, "use", &icon)?;
            }
            // Brand badge (the language, the product) straddling the bottom-right corner,
            // on the theme's light plate where the canvas is dark (logos are drawn for light).
            let b = tokens.tile_badge_size;
            if let Some(key) = nd.icon.as_deref().filter(|_| b > 0.0) {
                let (bx, by) = (x0 + size - b * 0.35, nl.y + size - b * 0.35);
                let disc = theme.icon.backdrop.as_ref().unwrap_or(&theme.canvas.background);
                el(w, "circle", &[("cx", f1(bx)), ("cy", f1(by)), ("r", f1(b / 2.0 + 1.5)), ("fill", disc.clone()), ("stroke", look.stroke.clone()), ("stroke-width", "1".into())])?;
                if let Some(icon) = icons.place(key, theme.icon_style(), bx - b * 0.36, by - b * 0.36, b * 0.72) {
                    el(w, "use", &icon)?;
                }
            }
            let top = nl.y + size / 2.0 + tokens.mark_to_caption();
            return node_text(w, theme, tokens, nd, look, cx, top, None, None, icons);
        }
        "rounded" => {
            // A pill: the UML state shape.
            el(
                w,
                "rect",
                &paint(&[("x", f1(nl.x)), ("y", f1(nl.y)), ("width", f1(nl.width)), ("height", f1(nl.height)), ("rx", f1(rdg_render_core::style::pill_radius(nl)))]),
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
                if let Some(doc) = rdg_icons::logo_document(key, theme.icon_style(), rdg_render_core::style::logo_corner(theme, tokens) / size) {
                    let icon = icons.place_doc(&doc, nl.x + dx, nl.y + dy, size);
                    el(w, "use", &icon)?;
                }
            }
            let top = nl.y + halo / 2.0 + tokens.mark_to_caption();
            return node_text(w, theme, tokens, nd, look, cx, top, None, None, icons);
        }
        _ => {
            el(
                w,
                "rect",
                &paint(&[("x", f1(nl.x)), ("y", f1(nl.y)), ("width", f1(nl.width)), ("height", f1(nl.height)), ("rx", f1(look.corner_radius))]),
            )?;
        }
    }

    if rdg_layout::is_field_card(nd, tokens) {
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
    node_text(w, theme, tokens, nd, look, cx, start, Some(lines), inline_icon, icons)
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
    inline_icon: Option<&str>,
    icons: &mut Icons,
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
        if let (0, Some(key)) = (i, inline_icon) {
            let spans = parse_inline_spans(&pl.text);
            let (code, prose): (Vec<_>, Vec<_>) = spans.iter().partition(|s| s.style.is_code);
            let prose: String = prose.iter().map(|s| s.text.as_str()).collect();
            let text_w = tokens.mixed_width(&prose, code.iter().map(|s| s.text.chars().count()).sum(), size, !pl.is_subtitle && theme.node.title_bold);
            let (s, gap) = (tokens.icon_size, tokens.icon_reserve - tokens.icon_size);
            let x0 = cx - (s + gap + text_w) / 2.0;
            let (style, plate) = look.card_icon(theme, key);
            let mut logo = s;
            if let Some(plate) = plate {
                let (side, on_plate, r) = rdg_render_core::style::card_plate(s, tokens.icon_halo_circle);
                el(w, "rect", &[("x", f1(x0 + (s - side) / 2.0)), ("y", f1(y + (lh - side) / 2.0)), ("width", f1(side)), ("height", f1(side)), ("rx", f1(r)), ("fill", plate.to_string())])?;
                logo = on_plate;
            }
            if let Some(icon) = icons.place(key, style, x0 + (s - logo) / 2.0, y + (lh - logo) / 2.0, logo) {
                el(w, "use", &icon)?;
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
        // The spans go out as one run, each space between tspans rather than at a tspan's
        // edge: the indenting writer would put a line break between two tspans (drawn as
        // a space), and librsvg drops a space at the edge of an element (docs section 132).
        let mut run = Vec::new();
        let rw = &mut Writer::new(Cursor::new(&mut run));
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
            let core = t.trim();
            if core.is_empty() {
                rw.write_event(Event::Text(BytesText::new(&t)))?;
                continue;
            }
            rw.write_event(Event::Text(BytesText::new(&t[..t.len() - t.trim_start().len()])))?;
            open(rw, "tspan", &attrs)?;
            rw.write_event(Event::Text(BytesText::new(core)))?;
            close(rw, "tspan")?;
            rw.write_event(Event::Text(BytesText::new(&t[t.trim_end().len()..])))?;
        }
        w.write_event(Event::Text(BytesText::from_escaped(String::from_utf8(run)?)))?;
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
    let cx = nl.x + nl.width / 2.0;
    let (x_left, x_right) = (nl.x + tokens.field_side_pad(), nl.x + nl.width - tokens.field_side_pad());
    let divider = |w: &mut W, y: f64| {
        el(w, "line", &[("x1", f1(nl.x)), ("y1", f1(y)), ("x2", f1(nl.x + nl.width)), ("y2", f1(y)), ("stroke", look.stroke.clone()), ("stroke-opacity", format!("{FIELD_RULE_OPACITY}"))])
    };
    let mut header_h = tokens.field_header_height();
    let mut title_y = nl.y + header_h / 2.0 + f.node_title_size * 0.35;
    if let Some(st) = rdg_layout::field_stereotype(&lower) {
        let (stereotype_y, below) = tokens.field_stereotype_baselines();
        header_h += tokens.field_stereotype_height();
        title_y = nl.y + below;
        text_el(w, &[("x", f1(cx)), ("y", f1(nl.y + stereotype_y)), ("text-anchor", "middle".into()), ("font-size", format!("{}", f.node_detail_size)), ("font-style", "italic".into()), ("fill", look.detail_color.clone())], &format!("«{st}»"))?;
    }
    let mut title = vec![("x", f1(cx)), ("y", f1(title_y)), ("text-anchor", "middle".into()), ("font-size", format!("{}", f.node_title_size)), ("font-weight", "bold".into()), ("fill", look.title_color.clone())];
    if lower == "abstract_class" {
        title.push(("font-style", "italic".into()));
    }
    text_el(w, &title, nd.heading())?;
    divider(w, nl.y + header_h)?;
    let cleaned: Vec<String> = nd.fields.iter().map(|f| rdg_layout::strip_markdown_tokens(f)).collect();
    let rows: Vec<rdg_layout::FieldRow> = cleaned.iter().map(|c| rdg_layout::field_row(c)).collect();
    let split = if rdg_layout::is_classifier(&lower) { rdg_layout::field_compartment_split(&rows) } else { None };
    let row_top = tokens.field_row_height() / 2.0 + tokens.field_compartment_pad(split.is_some());
    let key_color = look.key_color();
    for (i, (row, middle)) in rows.iter().zip(rdg_layout::field_row_middles(nd, tokens)).enumerate() {
        if split == Some(i) {
            divider(w, nl.y + middle - row_top)?;
        }
        let baseline = nl.y + middle + f.node_detail_size * 0.35;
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
                text(w, x_left, "start", is_pk, if is_pk { &key_color } else { &look.title_color }, name)?;
                if !ty.is_empty() {
                    text(w, x_right, "end", false, &look.detail_color, ty)?;
                }
            }
            rdg_layout::FieldRow::Operation(sig) => text(w, x_left, "start", false, &look.title_color, sig)?,
        }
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
pub(crate) fn draw_legend(w: &mut W, icons: &mut Icons, theme: &Theme, tokens: &DesignTokens, items: &[LegendItem], x0: f64, y0: f64, max_w: f64, block_w: f64, align: Align, keys: bool) -> Result<()> {
    let f = &theme.font;
    text_el(
        w,
        &[("x", f1(align.line_x(x0, block_w, legend_heading_width(theme, tokens)))), ("y", f1(y0 + tokens.line_height(f.group_title_size) * 0.8)), ("font-size", format!("{}", f.group_title_size)), ("font-weight", "bold".into()), ("fill", theme.text.primary.clone())],
        "Legend",
    )?;
    let row_h = f.edge_label_size * 1.35 + 10.0;
    let mut y = y0 + f.group_title_size * 1.35 + 6.0;
    for row in &legend_rows(items, theme, tokens, max_w) {
        let mut x = align.line_x(x0, block_w, legend_row_width(row, tokens));
        for (it, width) in row {
            let mid = y + row_h / 2.0;
            let (ink_x, ink_w) = it.mark_ink();
            // Where the mark's shape goes for its ink to start at `x`.
            let mx = x - ink_x;
            if keys {
                let (attr, key, label) = match it {
                    LegendItem::Category { key, label, .. } => ("data-category", key, label),
                    LegendItem::Edge { label, .. } => ("data-style", label, label),
                };
                open(w, "g", &[("class", "rdg-legend-item".into()), (attr, key.clone()), ("tabindex", "0".into()), ("aria-label", format!("Legend: {label}"))])?;
            }
            let label = match it {
                LegendItem::Category { label, fill, fill_opacity, stroke, solid, glyph, diamond, .. } => {
                    if let Some(key) = glyph {
                        // Colours alone would not tell the swatches apart: a small tile
                        // with its glyph, or the glyph in the category's ink.
                        let (ink, gx, gs) = if *solid {
                            el(w, "rect", &[("x", f1(mx)), ("y", f1(mid - 9.0)), ("width", "18".into()), ("height", "18".into()), ("rx", "4".into()), ("fill", stroke.clone())])?;
                            (theme.canvas.background.as_str(), mx + 3.0, 12.0)
                        } else {
                            (stroke.as_str(), mx, 16.0)
                        };
                        if let Some(icon) = icons.place(key, rdg_icons::IconStyle::Mono(ink), gx, mid - gs / 2.0, gs) {
                            el(w, "use", &icon)?;
                        }
                    } else if *solid {
                        el(w, "rect", &[("x", f1(mx)), ("y", f1(mid - 7.0)), ("width", "14".into()), ("height", "14".into()), ("rx", "4".into()), ("fill", stroke.clone())])?;
                    } else if *diamond {
                        // The category's nodes are decisions that show no glyph: their shape.
                        let points = format!("{},{} {},{} {},{} {},{}", f1(mx + 9.0), f1(mid - 8.0), f1(mx + 18.0), f1(mid), f1(mx + 9.0), f1(mid + 8.0), f1(mx), f1(mid));
                        el(w, "polygon", &[("points", points), ("fill", fill.clone()), ("fill-opacity", format!("{fill_opacity:.3}")), ("stroke", stroke.clone()), ("stroke-width", "1.25".into())])?;
                    } else {
                        el(
                            w,
                            "rect",
                            &[("x", f1(mx)), ("y", f1(mid - 6.375)), ("width", "12.75".into()), ("height", "12.75".into()), ("rx", "3".into()), ("fill", fill.clone()), ("fill-opacity", format!("{fill_opacity:.3}")), ("stroke", stroke.clone()), ("stroke-width", "1.25".into())],
                        )?;
                    }
                    label
                }
                LegendItem::Edge { label, look } => {
                    let mut a = vec![("x1", f1(mx)), ("y1", f1(mid)), ("x2", f1(mx + 22.0)), ("y2", f1(mid)), ("stroke", look.color.clone()), ("stroke-width", f1(look.width))];
                    a.extend(dash_attr(look.dash.as_deref()));
                    el(w, "line", &a)?;
                    label
                }
            };
            text_el(
                w,
                &[("x", f1(x + ink_w + LEGEND_WORD_GAP)), ("y", f1(mid + f.edge_label_size * 0.35)), ("font-size", format!("{}", f.edge_label_size)), ("fill", theme.text.muted.clone())],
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
    fn a_decision_diamond_is_the_rhombus_its_question_needs() {
        // Docs section 121: a diamond holds its padded text box, is no larger (on the fit
        // line, within the 10 px grid), no flatter than 2:1, and is drawn on its box.
        let payload = DiagramPayload::from_yaml(
            "diagram_type: flowchart\nnodes: [{id: s, label: Submit, type: service}, {id: ok, label: ok?, type: decision}, \
             {id: gate, label: approval gate, type: decision}, {id: y, label: Ship, type: service}, {id: n, label: Fix, type: service}]\n\
             edges: [{from: s, to: ok}, {from: ok, to: gate, label: \"yes\"}, {from: ok, to: n, label: \"no\"}, \
             {from: gate, to: y, label: approved}, {from: gate, to: n, label: rejected}]\n",
        )
        .unwrap();
        let theme = rdg_render_core::theme::Theme::builtin("light").unwrap();
        let mut tokens = DesignTokens::default();
        theme.apply_to_tokens(&mut tokens);
        let mut compiled = build_graph(&payload).unwrap();
        rdg_render_core::look::prepare_graph(&theme, &mut compiled);
        let layout = compute_layout(&compiled, &LayoutConfig { tokens, ..LayoutConfig::default() }).unwrap();
        let plans = rdg_render_core::routing::plan_all_edge_routes(&compiled, &layout, rdg_render_core::routing::RoutingAlgorithm::CornerHeuristic, &tokens, 0.0);
        let svg = render_svg(&compiled, &layout, &plans, &theme, None, &tokens).unwrap();
        for id in ["ok", "gate"] {
            let idx = compiled.node_map[id];
            let (nd, nl) = (&compiled.graph[idx], &layout.positions[&idx]);
            // The padded text box, as a card pads it.
            let reserve = if nd.icon.is_some() { tokens.icon_reserve } else { 0.0 };
            let w = nd.label.chars().count() as f64 * tokens.char_width(tokens.font_size) + reserve + tokens.px(3.5);
            let h = tokens.title_line_height(nd.icon.is_some()) + tokens.px(2.5);
            let (a, b) = (nl.width / 2.0, nl.height / 2.0);
            let fit = w / (2.0 * a) + h / (2.0 * b);
            assert!(fit <= 1.0, "{id}: the text box fits the rhombus: {}x{} for {w}x{h}", nl.width, nl.height);
            assert!(fit >= 0.9, "{id}: no larger than the text needs: {}x{} for {w}x{h} (fit {fit:.2})", nl.width, nl.height);
            assert!(nl.width <= 2.0 * nl.height + 10.0, "{id}: no flatter than 2:1: {}x{}", nl.width, nl.height);
            let (cx, cy) = (nl.x + a, nl.y + b);
            let d = format!("M {cx:.1} {:.1} L {:.1} {cy:.1} L {cx:.1} {:.1} L {:.1} {cy:.1} Z", nl.y, nl.x + nl.width, nl.y + nl.height, nl.x);
            assert!(svg.contains(&d), "{id}: the drawn diamond is its box `{d}`: {svg}");
        }
    }

    /// Docs section 434.
    #[test]
    fn a_key_fields_name_is_drawn_in_a_step_of_the_accent_that_reads() {
        let mut payload = payload_with_types(&[("books", "table")]);
        payload.nodes[0].fields = vec!["isbn: TEXT [PK]".into(), "title: TEXT".into()];
        let svg = render(&payload, "classic");
        let (_, key) = elements(&svg).into_iter().find(|(n, a)| n == "text" && a.get("font-weight").is_some_and(|w| w == "bold") && a.get("text-anchor").is_some_and(|t| t == "start")).unwrap();
        assert!(contrast(&key["fill"], "#ffffff") >= 4.5, "{}", key["fill"]);
    }

    #[test]
    fn a_cards_rows_and_its_stereotype_stand_centred_between_their_rules() {
        // Docs section 409. Each card alone: its texts and its rules, top to bottom.
        for (node_type, fields, compartments, stereotype) in [
            ("table", vec!["id: UUID [PK]", "title: TEXT", "isbn: TEXT"], vec![3], false),
            ("abstract_class", vec!["- id: UUID", "- amount: Money", "+ render(): String", "+ print()"], vec![2, 2], true),
        ] {
            let mut payload = payload_with_types(&[("books", node_type)]);
            payload.nodes[0].fields = fields.iter().map(|f| f.to_string()).collect();
            let theme = rdg_render_core::theme::Theme::builtin("light").unwrap();
            let mut tokens = DesignTokens::default();
            theme.apply_to_tokens(&mut tokens);
            let mut compiled = build_graph(&payload).unwrap();
            rdg_render_core::look::prepare_graph(&theme, &mut compiled);
            let layout = compute_layout(&compiled, &LayoutConfig { tokens, ..LayoutConfig::default() }).unwrap();
            let svg = render_svg(&compiled, &layout, &HashMap::new(), &theme, None, &tokens).unwrap();
            let idx = compiled.node_map["books"];
            let (nd, nl) = (&compiled.graph[idx], &layout.positions[&idx]);
            let els = elements(&svg);
            let num = |a: &HashMap<String, String>, k: &str| a[k].parse::<f64>().unwrap();
            let in_card = |y: f64| y > nl.y && y < nl.y + nl.height;
            let mut rules: Vec<f64> = els.iter().filter(|(n, a)| n == "line" && in_card(num(a, "y1"))).map(|(_, a)| num(a, "y1")).collect();
            rules.push(nl.y + nl.height);
            // (baseline, font size) of the header's lines and of each row's name.
            let texts = |anchor: &str| -> Vec<(f64, f64)> {
                els.iter().filter(|(n, a)| n == "text" && a.get("text-anchor").is_some_and(|t| t == anchor) && in_card(num(a, "y"))).map(|(_, a)| (num(a, "y"), num(a, "font-size"))).collect()
            };
            let (header, rows) = (texts("middle"), texts("start"));
            assert_eq!((header.len(), rows.len(), rules.len()), (1 + usize::from(stereotype), fields.len(), compartments.len() + 1), "{node_type}");
            let (first, last) = (header[0], header[header.len() - 1]);
            let (above, under) = (first.0 - 0.7 * first.1 - nl.y, rules[0] - last.0);
            assert!((above - under).abs() <= 1.0, "{node_type}: {above:.1} over the header's text, {under:.1} under it");
            assert!(!stereotype || last.0 - first.0 < tokens.field_row_height(), "{node_type}: the stereotype and the name are {:.1} apart", last.0 - first.0);
            let mut from = 0;
            let mut starts = Vec::new();
            for (c, n) in compartments.iter().enumerate() {
                let part = &rows[from..from + n];
                let (above, under) = (part[0].0 - 0.7 * part[0].1 - rules[c], rules[c + 1] - part[n - 1].0);
                assert!((above - under).abs() <= 1.0, "{node_type}: {above:.1} over compartment {c}'s rows, {under:.1} under them");
                starts.push(above);
                from += n;
            }
            assert!(starts.iter().all(|s| (s - starts[0]).abs() <= 0.2), "{node_type}: the compartments start at {starts:?}");
            // The arrows are given the rows' drawn middles.
            for (row, middle) in rows.iter().zip(rdg_layout::field_row_middles(nd, &tokens)) {
                assert!((row.0 - 0.35 * row.1 - (nl.y + middle)).abs() <= 0.1, "{node_type}: row at {row:?}, its port at {}", nl.y + middle);
            }
        }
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
    fn a_fork_is_a_bar_whose_branches_leave_its_long_face_square_and_spread() {
        let payload = DiagramPayload::from_yaml(
            "diagram_type: state\nnodes: [{id: p, label: Paid, type: state}, {id: f, type: fork}, {id: a, label: Packing, type: state}, \
             {id: b, label: Invoicing, type: state}, {id: c, label: Billing, type: state}, {id: h, type: history}]\n\
             edges: [{from: p, to: f}, {from: f, to: a}, {from: f, to: b}, {from: f, to: c}, {from: c, to: h}]\n",
        )
        .unwrap();
        let svg = render(&payload, "light");
        let num = |c: &str, k: &str| -> f64 { c.split(&format!(" {k}=\"")).nth(1).and_then(|v| v.split('"').next()).and_then(|v| v.parse().ok()).unwrap_or(f64::NAN) };
        // The bar: one filled rect across the flow, a few px thick.
        let bars: Vec<&str> = svg.split("<rect").skip(1).filter(|c| num(c, "height") < 8.0 && num(c, "width") > 40.0).collect();
        assert_eq!(bars.len(), 1, "{svg}");
        let (x, y, w, h) = (num(bars[0], "x"), num(bars[0], "y"), num(bars[0], "width"), num(bars[0], "height"));
        // Each branch starts on the bar's bottom face and leaves it straight down; no two
        // share a point.
        let mut starts = Vec::new();
        for d in svg.split("<path d=\"M ").skip(1).map(|c| c.split('"').next().unwrap_or("")) {
            let v: Vec<f64> = d.split_whitespace().filter_map(|t| t.parse().ok()).collect();
            if (v[1] - (y + h)).abs() < 0.5 && v[0] > x && v[0] < x + w {
                assert!((v[2] - v[0]).abs() < 0.5 && v[3] > v[1], "a branch leaves the bar square: {d}");
                starts.push(v[0]);
            }
            // Nothing meets the bar's short ends.
            let (ex, ey) = (v[v.len() - 2], v[v.len() - 1]);
            for (px, py) in [(v[0], v[1]), (ex, ey)] {
                assert!(!(((px - x).abs() < 0.5 || (px - x - w).abs() < 0.5) && py > y - 0.5 && py < y + h + 0.5), "an arrow on the bar's end: {d}");
            }
        }
        starts.sort_by(f64::total_cmp);
        starts.dedup();
        assert_eq!(starts.len(), 3, "three branches from three points: {svg}");
        assert!(svg.contains(">H</text>"), "the history marker shows H: {svg}");
    }

    #[test]
    fn a_labelled_fork_and_join_print_their_labels_beside_their_bars_clear_of_the_arrows() {
        let yaml = |dir: &str| {
            format!(
                "diagram_type: state\ndirection: {dir}\nnodes: [{{id: r, label: Received, type: state}}, {{id: f, label: split order into parallel work, type: fork}}, \
                 {{id: a, label: Check stock, type: state}}, {{id: b, label: Charge card, type: state}}, {{id: c, label: Notify customer, type: state}}, \
                 {{id: d, label: Log audit, type: state}}, {{id: j, label: all done, type: join}}, {{id: z, label: Done, type: state}}]\n\
                 edges: [{{from: r, to: f}}, {{from: f, to: a}}, {{from: f, to: b}}, {{from: f, to: c}}, {{from: f, to: d}}, \
                 {{from: a, to: j}}, {{from: b, to: j}}, {{from: c, to: j}}, {{from: d, to: j}}, {{from: j, to: z}}]\n"
            )
        };
        // Through the review, as the command line draws it, in each direction.
        let theme = rdg_render_core::theme::Theme::builtin("light").unwrap();
        let mut tokens = DesignTokens::default();
        theme.apply_to_tokens(&mut tokens);
        for (dir, direction) in [("tb", rdg_layout::LayoutDirection::TopToBottom), ("lr", rdg_layout::LayoutDirection::LeftToRight)] {
            let mut compiled = build_graph(&DiagramPayload::from_yaml(&yaml(dir)).unwrap()).unwrap();
            rdg_render_core::look::prepare_graph(&theme, &mut compiled);
            let config = LayoutConfig { tokens, direction, ..LayoutConfig::default() };
            let decision = rdg_dispatch::dispatch(&rdg_dispatch::analyze(&compiled, &tokens), &tokens);
            let r = rdg_render_core::review::compute_reviewed_layout(&compiled, &config, tokens.max_review_passes, &decision).unwrap();
            let svg = render_svg(&compiled, &r.layout, &r.edge_plans, &theme, None, &tokens).unwrap();
            let num = |c: &str, k: &str| -> f64 { c.split(&format!(" {k}=\"")).nth(1).and_then(|v| v.split('"').next()).and_then(|v| v.parse().ok()).unwrap_or(f64::NAN) };
            let tb = dir == "tb";
            // The two bars, each a few px thick across the flow.
            let bars: Vec<(f64, f64, f64, f64)> = svg
                .split("<rect")
                .skip(1)
                .map(|c| (num(c, "x"), num(c, "y"), num(c, "width"), num(c, "height")))
                .filter(|&(_, _, w, h)| if tb { h < 8.0 && w > 40.0 } else { w < 8.0 && h > 40.0 })
                .collect();
            assert_eq!(bars.len(), 2, "{dir}: {svg}");
            // Each printed line's box: (x0, y0, x1, y1) around its text.
            let line = |text: &str| -> (f64, f64, f64, f64) {
                let c = svg.split("<text ").find(|c| c.contains(&format!("<tspan>{text}</tspan>"))).unwrap_or_else(|| panic!("{dir}: `{text}` is printed: {svg}"));
                let (x, y, size) = (num(&format!(" {c}"), "x"), num(&format!(" {c}"), "y"), num(&format!(" {c}"), "font-size"));
                let w = text.chars().count() as f64 * tokens.char_width(size);
                (x - w / 2.0, y - size, x + w / 2.0, y + 0.35 * size)
            };
            // Every arrow's segments, control points included.
            let segments: Vec<((f64, f64), (f64, f64))> = svg
                .split("<path d=\"M ")
                .skip(1)
                .flat_map(|c| {
                    let v: Vec<f64> = c.split('"').next().unwrap_or("").split_whitespace().filter_map(|t| t.parse().ok()).collect();
                    let pts: Vec<(f64, f64)> = v.chunks_exact(2).map(|p| (p[0], p[1])).collect();
                    pts.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()
                })
                .collect();
            let crosses = |(x0, y0, x1, y1): (f64, f64, f64, f64)| {
                segments.iter().any(|&((ax, ay), (bx, by))| ax.min(bx) <= x1 && ax.max(bx) >= x0 && ay.min(by) <= y1 && ay.max(by) >= y0)
            };
            for (lines, bar) in [(&["split order into", "parallel work"][..], bars[0]), (&["all done"][..], bars[1])] {
                let (bx, by, bw, bh) = bar;
                let boxes: Vec<_> = lines.iter().map(|t| line(t)).collect();
                let (x0, y0) = boxes.iter().fold((f64::MAX, f64::MAX), |(x, y), b| (x.min(b.0), y.min(b.1)));
                let (x1, y1) = boxes.iter().fold((f64::MIN, f64::MIN), |(x, y), b| (x.max(b.2), y.max(b.3)));
                if tb {
                    // Past the bar's right end, a few px off it, centred on the bar.
                    assert!(x0 >= bx + bw && x0 <= bx + bw + 3.0 * bh, "{dir} {lines:?}: {x0} vs the bar's end {}", bx + bw);
                    assert!(((y0 + y1) / 2.0 - (by + bh / 2.0)).abs() < 4.0, "{dir} {lines:?}: centred on the bar");
                } else {
                    // Past the bar's bottom end, a few px off it, centred across it.
                    assert!(y0 >= by + bh && y0 <= by + bh + 3.0 * bw, "{dir} {lines:?}: {y0} vs the bar's end {}", by + bh);
                    assert!(((x0 + x1) / 2.0 - (bx + bw / 2.0)).abs() < 1.0, "{dir} {lines:?}: centred across the bar");
                }
                for b in &boxes {
                    assert!(!crosses(*b), "{dir} {lines:?}: no arrow runs through the label: {svg}");
                }
            }
        }
    }

    #[test]
    fn code_in_a_label_keeps_its_own_spacing() {
        // Docs section 132: each printed line's characters are its source without the
        // backticks, and no tspan starts or ends with a space (librsvg drops those).
        let mut p = payload_with_types(&[("n1", "service"), ("n2", "service"), ("n3", "service")]);
        p.nodes[0].label = "Schema Parser\n(`serde_yaml`)".into();
        p.nodes[1].label = "a `b` c".into();
        p.nodes[2].label = "(`petgraph` + FAS)".into();
        let svg = render(&p, "light");
        let lines: Vec<String> = svg
            .split("<text ")
            .skip(1)
            .map(|c| {
                let inner = c.split_once('>').map_or("", |(_, r)| r).split("</text>").next().unwrap_or("");
                inner.split('<').map(|s| s.split_once('>').map_or(s, |(_, t)| t)).collect()
            })
            .collect();
        for want in ["(serde_yaml)", "a b c", "(petgraph + FAS)"] {
            assert!(lines.iter().any(|l| l == want), "`{want}` is printed as written: {lines:?}");
        }
        for t in svg.split("<tspan").skip(1).filter_map(|c| c.split_once('>')?.1.split("</tspan>").next()) {
            assert_eq!(t, t.trim(), "a tspan's text has no space at its edge: {svg}");
        }
    }

    #[test]
    fn test_svg_output_is_valid_xml() {
        let xml = render(&payload_with_types(&[("n1", "default")]), "standard");
        assert!(xml.starts_with("<?xml"));
        assert!(xml.contains("<svg"));
        assert!(xml.contains("</svg>"));
    }

    #[test]
    fn an_icon_is_drawn_once_and_shown_by_reference() {
        // Three nodes with one logo and one with another, in either order.
        let svg = |languages: [&str; 4]| {
            let nodes: String = languages.iter().enumerate().map(|(i, l)| format!("  - {{id: n{i}, label: n{i}, type: service, language: {l}}}\n")).collect();
            render(&DiagramPayload::from_yaml(&format!("diagram_type: flowchart\nnodes:\n{nodes}edges: [{{from: n0, to: n1}}]\n")).unwrap(), "light")
        };
        let ids = |svg: &str| -> Vec<String> { svg.split("<symbol").skip(1).map(|s| attr(s, "id").unwrap().to_string()).collect() };
        let shown = |svg: &str| -> Vec<String> { svg.split("<use class=\"node-tech-icon\"").skip(1).map(|s| attr(s, "xlink:href").unwrap().trim_start_matches('#').to_string()).collect() };
        let (a, b) = (svg(["java", "go", "go", "go"]), svg(["go", "go", "go", "java"]));
        let (first, second) = (ids(&a), ids(&b));
        assert_eq!(first.len(), 2, "one symbol per drawing: {a}");
        assert_eq!(shown(&a), [&first[0], &first[1], &first[1], &first[1]].map(String::clone));
        // First use first, under ids that do not depend on the order.
        assert_eq!(second, [first[1].clone(), first[0].clone()]);
        assert_eq!(shown(&b), [&first[1], &first[1], &first[1], &first[0]].map(String::clone));
        assert!(a.find("<symbol").unwrap() > a.find("<defs>").unwrap() && a.rfind("</symbol>").unwrap() < a.rfind("</defs>").unwrap(), "{a}");
    }

    #[test]
    fn no_two_icon_drawings_share_an_id() {
        let mut drawings = BTreeMap::new();
        for key in rdg_icons::icon_keys() {
            for style in [rdg_icons::IconStyle::Color, rdg_icons::IconStyle::Mono("#111827"), rdg_icons::IconStyle::Mono("#ffffff")] {
                let doc = rdg_icons::icon_document(key, style).unwrap();
                let known = drawings.entry(interactive::hashed_id(&doc)).or_insert_with(|| doc.clone());
                assert_eq!(*known, doc, "{key}");
            }
        }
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
        assert!(xml.contains(" A "), "the cylinder's curves");
    }

    #[test]
    fn a_cylinders_lid_is_a_whole_ellipse_with_no_line_across_it() {
        // The mono themes draw a plain database as a bare logo, so the shape is asked for.
        let mut payload = payload_with_types(&[("n1", "database")]);
        payload.nodes[0].shape = Some("cylinder".into());
        for theme in ["light", "dark", "mono-light", "mono-dark", "classic"] {
            let svg = render(&payload, theme);
            // Every stroked path with a curve, as (is a line, from, to), a `Z` as the line it draws.
            let mut segments = Vec::new();
            for tag in svg.split("<path").skip(1).filter_map(|c| c.split("/>").next()) {
                let d = attr(tag, "d").unwrap();
                if !d.contains(" A ") || attr(tag, "stroke").is_none_or(|s| s == "none") {
                    continue;
                }
                let (mut words, mut start, mut at) = (d.split_whitespace(), (0.0, 0.0), (0.0, 0.0));
                while let Some(cmd) = words.next() {
                    let mut take = |n: usize| -> Vec<f64> { words.by_ref().take(n).map(|v| v.parse().unwrap()).collect() };
                    let to = match cmd {
                        "M" | "L" => take(2),
                        "A" => take(7)[5..].to_vec(),
                        "Z" => vec![start.0, start.1],
                        other => panic!("path command {other}: {d}"),
                    };
                    let to = (to[0], to[1]);
                    if cmd == "M" {
                        start = to;
                    } else if to != at {
                        segments.push((cmd != "A", at, to));
                    }
                    at = to;
                }
            }
            // The lid's centre line is where the sides end at the top.
            let lid = segments.iter().map(|s| s.1.1).fold(f64::INFINITY, f64::min);
            let on_lid = |line: bool| segments.iter().filter(|(l, a, b)| *l == line && a.1 == lid && b.1 == lid).count();
            assert_eq!(on_lid(true), 0, "{theme}: a line crosses the lid: {segments:?}");
            assert_eq!(on_lid(false), 2, "{theme}: the lid's back and front edges: {segments:?}");
            assert_eq!(svg.matches("fill-opacity=").count(), 1, "{theme}: one fill, so no tint step at the lid: {svg}");
        }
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

    /// WCAG relative luminance of `#rgb` / `#rrggbb`.
    fn luminance(hex: &str) -> f64 {
        let h = hex.trim_start_matches('#');
        let h: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
        let ch = |i: usize| {
            let c = f64::from(u8::from_str_radix(&h[i..i + 2], 16).unwrap_or_else(|_| panic!("colour {hex}"))) / 255.0;
            if c <= 0.039_28 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(0) + 0.7152 * ch(2) + 0.0722 * ch(4)
    }

    fn contrast(a: &str, b: &str) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
        tag.split(&format!(" {name}=\"")).nth(1).and_then(|r| r.split('"').next())
    }

    #[test]
    fn a_group_title_reads_on_its_own_tint() {
        // A caption stands on its group's tint drawn over every enclosing group's (fill at
        // fill-opacity, inner over outer), four deep in the bundled drawings. On that stack,
        // and on one more group tinted by a category or a saturated `color:`, every built-in
        // theme's caption reads at least 4.5:1. (A `fill:` of the author's own is theirs.)
        let rgb = |h: &str| -> [f64; 3] { [1, 3, 5].map(|i| f64::from(u8::from_str_radix(&h[i..i + 2], 16).unwrap())) };
        let over = |fg: &str, bg: &str, a: f64| {
            let (f, under) = (rgb(fg), rgb(bg));
            let [r, g, b] = [0, 1, 2].map(|i| (a * f[i] + (1.0 - a) * under[i]).round() as u8);
            format!("#{r:02x}{g:02x}{b:02x}")
        };
        // (id, the group's colour keys): a plain group first, then the coloured ones.
        let mut specs = vec![("n".to_string(), String::new())];
        specs.extend(["frontend", "backend", "database", "messagebus", "cloud", "security", "external"].map(|c| (c.to_string(), format!(", category: {c}"))));
        specs.extend(["#dc2626", "#16a34a", "#ca8a04", "#0891b2", "#4338ca", "#db2777", "#7c3aed", "#ea580c"].iter().enumerate().map(|(i, c)| (format!("c{i}"), format!(", color: '{c}'"))));
        let nodes: Vec<String> = specs.iter().map(|(id, _)| format!("{{id: {id}}}")).collect();
        let groups: Vec<String> = specs.iter().map(|(id, keys)| format!("{{id: {id}, label: {id}, nodes: [{id}]{keys}}}")).collect();
        let payload = DiagramPayload::from_yaml(&format!("nodes: [{}]\ngroups: [{}]\n", nodes.join(", "), groups.join(", "))).unwrap();
        for (name, _) in rdg_render_core::theme::BUILTIN {
            let theme = rdg_render_core::theme::Theme::builtin(name).unwrap();
            let neutral = group_look(&theme, &payload.groups[0]);
            let mut deep = theme.canvas.background.clone();
            for depth in 1..=4 {
                deep = over(&neutral.fill, &deep, neutral.fill_opacity);
                let r = contrast(&neutral.title_color, &deep);
                assert!(r >= 4.5, "{name}: a caption {depth} deep, {} on {deep}: {r:.2}:1", neutral.title_color);
            }
            for g in &payload.groups[1..] {
                let look = group_look(&theme, g);
                let bg = over(&look.fill, &deep, look.fill_opacity);
                let r = contrast(&look.title_color, &bg);
                assert!(r >= 4.5, "{name}: group `{}` inside four, {} on {bg}: {r:.2}:1", g.id, look.title_color);
            }
        }
    }

    #[test]
    fn text_on_an_authors_group_fill_reads_on_that_fill() {
        // A pale `fill:` in `dark` (custom_style's) and a dark one in `light`: the group's
        // title, a tile's caption and its detail line, drawn straight on the fill, read at
        // least 4.5:1 on it; a `text_color` of the author's own stays as written.
        let text_fill = |svg: &str, content: &str| -> String {
            let at = svg.find(&format!(">{content}<")).unwrap_or_else(|| panic!("`{content}` drawn: {svg}"));
            let tag = &svg[svg[..at].rfind("<text ").unwrap()..at];
            attr(tag, "fill").unwrap().to_string()
        };
        for (theme, fill) in [("dark", "#eef2ff"), ("light", "#1e293b")] {
            let yaml = format!(
                "nodes: [{{id: api, title: orders-api, type: service, language: go}}, {{id: web, title: Web, type: client}}]\nedges: [{{from: web, to: api}}]\ngroups: [{{id: core, label: Core, nodes: [api], fill: '{fill}', color: '#4338ca'}}]\n"
            );
            let svg = render(&DiagramPayload::from_yaml(&yaml).unwrap(), theme);
            for content in ["Core", "orders-api", "[Go]"] {
                let ink = text_fill(&svg, content);
                let r = contrast(&ink, fill);
                assert!(r >= 4.5, "{theme}: `{content}` in {ink} on the group's {fill}: {r:.2}:1");
            }
            let own = yaml.replace("color: '#4338ca'", "color: '#4338ca', text_color: '#4338ca'");
            assert_eq!(text_fill(&render(&DiagramPayload::from_yaml(&own).unwrap(), theme), "Core"), "#4338ca", "{theme}: the author's text_color");
        }
    }

    #[test]
    fn what_is_drawn_on_an_authors_fill_takes_its_colours_for_that_fill() {
        // Docs section 417: a pale `fill:` in `dark`, a dark one in `light`, on a group and
        // on a card of its own. A label on the group's has it for a plate, the lines over it
        // read on it, and so do a start mark and the text of both cards.
        for (theme, fill) in [("dark", "#eef2ff"), ("light", "#1e293b")] {
            let yaml = format!(
                "nodes: [{{id: s, label: Begin, type: start}}, {{id: a, label: Alpha, type: service, display: card}}, {{id: b, label: Beta, type: service}}, {{id: own, label: Own, type: service, display: card, fill: '{fill}'}}]\n\
                 edges: [{{from: s, to: a, label: opens}}, {{from: a, to: b, label: emits, edge_style: async}}, {{from: b, to: own, edge_style: data}}]\n\
                 groups: [{{id: core, label: Core, nodes: [s, a, b], fill: '{fill}'}}]\n"
            );
            let svg = render(&DiagramPayload::from_yaml(&yaml).unwrap(), theme);
            let before = |content: &str, tag: &str| {
                let at = svg.find(&format!(">{content}<")).unwrap_or_else(|| panic!("`{content}` drawn: {svg}"));
                let start = svg[..at].rfind(tag).unwrap();
                attr(&svg[start..at], "fill").unwrap().to_string()
            };
            for label in ["opens", "emits"] {
                assert_eq!(before(label, "<rect "), fill, "{theme}: the plate of `{label}`");
                let ink = before(label, "<text ");
                assert!(contrast(&ink, fill) >= 4.5, "{theme}: `{label}` in {ink}: {:.2}:1", contrast(&ink, fill));
            }
            let own = before("Own", "<text ");
            assert!(contrast(&own, fill) >= 4.5, "{theme}: a card's own fill under {own}");
            let t = rdg_render_core::theme::Theme::builtin(theme).unwrap();
            let tint = &t.category("backend").fill;
            let (tint, alpha) = rdg_render_core::theme::split_alpha(tint);
            let card = rdg_render_core::theme::tint_over(&tint, alpha, fill);
            let ink = before("Alpha", "<text ");
            assert!(contrast(&ink, &card) >= 4.5, "{theme}: `Alpha` in {ink} on the card's {card}: {:.2}:1", contrast(&ink, &card));
            let mark = before("Begin", "<circle ");
            assert!(contrast(&mark, fill) >= 4.5, "{theme}: the start mark in {mark}");
            let lines: Vec<&str> = svg.split("<path d=\"").skip(1).filter(|p| p.contains("fill=\"none\"") && p.contains("marker-end")).collect();
            assert_eq!(lines.len(), 3, "{svg}");
            for l in lines {
                let c = attr(&l[..l.find("/>").unwrap()], "stroke").unwrap();
                // No line is fainter on the fill than the theme's faintest of these on its canvas.
                assert!(contrast(c, fill) >= contrast(&t.edge.color, &t.canvas.background).min(3.0), "{theme}: a line in {c} on {fill}: {:.2}:1", contrast(c, fill));
            }
        }
    }

    #[test]
    fn a_labels_plate_is_the_colour_of_the_groups_behind_it() {
        // Docs section 423: the plate of a label on the theme's tints is the canvas under
        // every group its centre lies in, and its ink reads there. A theme with no tint
        // keeps the canvas colour.
        let flow = "nodes: [{id: a, label: Alpha, type: service}, {id: b, label: Beta, type: service}, {id: c, label: Gamma, type: service}]\n\
                    edges: [{from: a, to: b, label: deep, from_label: one}, {from: a, to: c, label: async, edge_style: async}]\n\
                    groups: [{id: out, label: Outer, nodes: [mid]}, {id: mid, label: Middle, nodes: [in], category: security}, {id: in, label: Inner, nodes: [a, b, c]}]\n";
        let sequence = "participants: [{id: a, label: A}, {id: b, label: B}]\nsequence: [{from: a, to: b, label: deep}, {alt: one, steps: [{from: b, to: a, label: async, style: async}]}]\ngroups: [{id: g, label: G, nodes: [a, b]}]\n";
        for (yaml, one) in [(flow, "one"), (sequence, "[one]")] {
            for theme in ["light", "dark", "classic", "mono-light", "mono-dark"] {
                let svg = render(&DiagramPayload::from_yaml(yaml).unwrap(), theme);
                let canvas = rdg_render_core::theme::Theme::builtin(theme).unwrap().canvas.background;
                let num = |tag: &str, name: &str| attr(tag, name).unwrap().parse::<f64>().unwrap();
                let ch = |hex: &str| [1, 3, 5].map(|i| f64::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap()));
                for label in ["deep", "async", one] {
                    let at = svg.find(&format!(">{label}<")).unwrap_or_else(|| panic!("`{label}` drawn: {svg}"));
                    let plate = &svg[svg[..at].rfind("<rect ").unwrap()..at];
                    let (cx, cy) = (num(plate, "x") + num(plate, "width") / 2.0, num(plate, "y") + num(plate, "height") / 2.0);
                    let mut behind = ch(&canvas);
                    let mut groups = 0;
                    for g in svg.split("<rect ").skip(1).map(|r| format!(" {}", &r[..r.find('>').unwrap()])).filter(|r| attr(r, "rx") == Some("10.0") && attr(r, "fill-opacity").is_some()) {
                        if (num(&g, "x")..=num(&g, "x") + num(&g, "width")).contains(&cx) && (num(&g, "y")..=num(&g, "y") + num(&g, "height")).contains(&cy) {
                            let (f, a) = (ch(attr(&g, "fill").unwrap()), num(&g, "fill-opacity"));
                            behind = std::array::from_fn(|i| behind[i] + (f[i] - behind[i]) * a);
                            groups += 1;
                        }
                    }
                    assert_eq!(groups, if yaml == flow { 3 } else { 1 }, "{theme}: groups round `{label}`");
                    let fill = attr(plate, "fill").unwrap();
                    assert!(ch(fill).iter().zip(behind).all(|(p, b)| (p - b).abs() <= 1.0), "{theme}: the plate of `{label}` is {fill}, behind it is {behind:?}");
                    let ink = attr(&svg[svg[..at].rfind("<text ").unwrap()..at], "fill").unwrap();
                    assert!(contrast(ink, fill) >= 4.5, "{theme}: `{label}` in {ink} on {fill}: {:.2}:1", contrast(ink, fill));
                    assert_eq!(theme.starts_with("mono"), fill == canvas, "{theme}: `{label}` on {fill}");
                }
            }
        }
    }

    #[test]
    fn an_arrow_keeps_off_a_tiles_badge() {
        // Docs section 131: four badged tiles and a database. Through the review, as the
        // command line draws it: no arrow starts or ends within a badge's disc, nor 2 px of
        // it. On HEAD the straight arrow from n0 to n1 left from under n0's badge (at the
        // badge's height, 5 px below its centre); it now runs level with the tile's middle.
        let yaml = "direction: lr\nnodes: [{id: n0, label: n0, type: service, language: java}, {id: n1, label: n1 worker, type: database, db_type: postgres}, \
                    {id: n2, label: n2 worker, type: service, language: kotlin}, {id: n3, label: node-3-service, type: function, language: go}, \
                    {id: n4, label: node-4-service, type: function, language: go}]\n\
                    edges: [{from: n0, to: n1}, {from: n0, to: n2}, {from: n0, to: n3}, {from: n1, to: n3}, {from: n1, to: n4}, {from: n3, to: n4}, {from: n4, to: n0}]\n";
        let theme = rdg_render_core::theme::Theme::builtin("light").unwrap();
        let mut tokens = DesignTokens::default();
        theme.apply_to_tokens(&mut tokens);
        let mut compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        rdg_render_core::look::prepare_graph(&theme, &mut compiled);
        let config = LayoutConfig { tokens, direction: rdg_layout::LayoutDirection::LeftToRight, ..LayoutConfig::default() };
        let decision = rdg_dispatch::dispatch(&rdg_dispatch::analyze(&compiled, &tokens), &tokens);
        let r = rdg_render_core::review::compute_reviewed_layout(&compiled, &config, tokens.max_review_passes, &decision).unwrap();
        let svg = render_svg(&compiled, &r.layout, &r.edge_plans, &theme, None, &tokens).unwrap();
        // Each badge: the disc drawn just before its logo.
        let badges: Vec<(f64, f64, f64)> = svg
            .match_indices("<use class=\"node-tech-icon\"")
            .filter_map(|(i, _)| svg[..i].rfind("<circle").map(|c| svg[c..i].trim_end()).filter(|c| c.ends_with("/>") && !c[1..].contains('<')))
            .map(|c| ["cx", "cy", "r"].map(|k| attr(c, k).and_then(|v| v.parse::<f64>().ok()).expect("disc geometry")))
            .map(|[x, y, r]| (x, y, r))
            .collect();
        assert_eq!(badges.len(), 4, "{svg}");
        // Each arrow's two ends: the first and last coordinates of its path.
        let arrows: Vec<&str> = svg.split("<path d=\"").skip(1).filter_map(|p| p.split_once('"')).filter(|(d, rest)| d.starts_with("M ") && rest.starts_with(" fill=\"none\"")).map(|(d, _)| d).collect();
        assert_eq!(arrows.len(), 7, "{svg}");
        for d in arrows {
            let nums: Vec<f64> = d.split(' ').filter_map(|t| t.parse().ok()).collect();
            for (x, y) in [(nums[0], nums[1]), (nums[nums.len() - 2], nums[nums.len() - 1])] {
                for &(cx, cy, r) in &badges {
                    assert!((x - cx).hypot(y - cy) > r + 2.0, "the arrow {d} ends at ({x}, {y}), within the badge at ({cx}, {cy})");
                }
            }
        }
    }

    #[test]
    fn an_arrow_reaches_the_logo_it_points_at() {
        // Docs section 133: a store drawn as its logo with no plate (a `postgres` icon node in
        // `light`, a database in `mono-light`). Through the review, as the command line draws
        // it: every arrow end on the logo, head and tail, lies within 1 px of the logo's
        // drawn square, or in it (docs section 419). They ended on the empty halo, 8 px short.
        for (name, display) in [("light", ", display: icon"), ("mono-light", "")] {
            let yaml = format!(
                "direction: lr\nnodes: [{{id: api, label: api, type: service}}, {{id: db, label: orders, type: database, db_type: postgres{display}}}, {{id: report, label: report, type: service}}]\n\
                 edges: [{{from: api, to: db}}, {{from: db, to: report}}]\n"
            );
            let theme = rdg_render_core::theme::Theme::builtin(name).unwrap();
            let mut tokens = DesignTokens::default();
            theme.apply_to_tokens(&mut tokens);
            let mut compiled = build_graph(&DiagramPayload::from_yaml(&yaml).unwrap()).unwrap();
            rdg_render_core::look::prepare_graph(&theme, &mut compiled);
            let config = LayoutConfig { tokens, direction: rdg_layout::LayoutDirection::LeftToRight, ..LayoutConfig::default() };
            let decision = rdg_dispatch::dispatch(&rdg_dispatch::analyze(&compiled, &tokens), &tokens);
            let r = rdg_render_core::review::compute_reviewed_layout(&compiled, &config, tokens.max_review_passes, &decision).unwrap();
            let svg = render_svg(&compiled, &r.layout, &r.edge_plans, &theme, None, &tokens).unwrap();
            let size = tokens.icon_node_size;
            let logos: Vec<(f64, f64)> = svg
                .split("<use class=\"node-tech-icon\"")
                .skip(1)
                .filter_map(|t| t.split_once('>').map(|(head, _)| head))
                .filter(|head| attr(head, "width").and_then(|w| w.parse::<f64>().ok()) == Some(size))
                .map(|head| (attr(head, "x").unwrap().parse().unwrap(), attr(head, "y").unwrap().parse().unwrap()))
                .collect();
            assert_eq!(logos.len(), 1, "{name}: the store is drawn as its logo\n{svg}");
            let (lx, ly) = logos[0];
            let arrows: Vec<&str> = svg.split("<path d=\"").skip(1).filter_map(|p| p.split_once('"')).filter(|(d, rest)| d.starts_with("M ") && rest.starts_with(" fill=\"none\"")).map(|(d, _)| d).collect();
            let mut met = 0;
            for d in arrows {
                let nums: Vec<f64> = d.split(' ').filter_map(|t| t.parse().ok()).collect();
                for (x, y) in [(nums[0], nums[1]), (nums[nums.len() - 2], nums[nums.len() - 1])] {
                    let gap = (lx - x).max(x - lx - size).max(0.0).hypot((ly - y).max(y - ly - size).max(0.0));
                    if gap < 14.0 {
                        met += 1;
                        assert!(gap <= 1.0, "{name}: the arrow {d} ends at ({x}, {y}), {gap:.1} px from the logo at ({lx}, {ly})");
                    }
                }
            }
            assert_eq!(met, 2, "{name}: an arrow in and an arrow out meet the logo\n{svg}");
        }
    }

    #[test]
    fn a_rows_tiles_and_logos_stand_on_one_line_and_so_do_their_titles() {
        // Docs section 438: two tiles (one with a language line) and a logo, in one row of a
        // group and in one tier with no group.
        let nodes = "nodes: [{id: r, type: service}, {id: files, type: storage}, {id: orders, type: database, db_type: elasticsearch}, {id: worker, type: service, language: go}]\nedges: [{from: r, to: files}, {from: r, to: orders}, {from: r, to: worker}]\n";
        for groups in ["", "groups: [{id: g, label: G, nodes: [files, orders, worker]}]\n"] {
            for theme in ["light", "mono-light"] {
                let svg = render(&DiagramPayload::from_yaml(&format!("{groups}{nodes}")).unwrap(), theme);
                let num = |tag: &str, key: &str| tag.split_once(&format!(" {key}=\"")).and_then(|(_, r)| r.split_once('"')).and_then(|(v, _)| v.parse::<f64>().ok());
                let lines = ["files", "orders", "worker"].map(|id| {
                    let before = svg.split_once(&format!("<tspan>{id}</tspan>")).unwrap().0;
                    let title = num(&before[before.rfind("<text").unwrap()..], "y").unwrap();
                    // The last tile or logo drawn before the title.
                    let (y, size) = before.rsplit('<').find_map(|t| num(t, "width").filter(|w| matches!(w, 44.0 | 48.0)).and_then(|w| Some((num(t, "y")?, w)))).unwrap();
                    (y + size / 2.0, title, size)
                });
                assert!(lines[1].2 == 48.0 && lines[2].2 == 44.0, "a logo and a tile: {lines:?}");
                assert!(lines.iter().all(|l| (l.0 - lines[0].0).abs() < 0.11 && (l.1 - lines[0].1).abs() < 0.11), "{theme} {groups}(mark's middle, title, size): {lines:?}");
            }
        }
    }

    #[test]
    fn an_arrow_meets_the_ink_of_a_logo() {
        // Docs section 419: b is a logo in a 48 px square at (308, 208): a disc of radius 12 in
        // the middle, and two bars 4 px apart by the right edge. From the left, one arrow at the
        // disc's middle and one 9 px above it end on the disc; one 15 px above passes over it and
        // stops level with its nearest part under the head. From the right, a head too wide for
        // the gap stops between the bars instead of driving through to the disc. With a plate
        // behind the logo (dark), every arrow still ends on the plate, a disc of radius 32.
        use rdg_render_core::routing::{EdgeRoutingPlan, Side};
        rdg_icons::register_icon(
            "disc-and-bars",
            r##"<svg viewBox="0 0 24 24"><g transform="scale(.5)" fill="#000"><circle cx="24" cy="24" r="12"/><path d="M40 14h8v8h-8zM40 26h8v8h-8z"/></g></svg>"##,
        )
        .unwrap();
        let yaml = "nodes: [{id: a, label: a, type: service}, {id: b, label: b, type: database, icon: disc-and-bars, display: icon}]\nedges: [{from: a, to: b}, {from: a, to: b}, {from: a, to: b}, {from: a, to: b}]\n";
        let ends = [(Side::Left, 232.0), (Side::Left, 223.0), (Side::Left, 217.0), (Side::Right, 232.0)];
        for (name, tips) in [("light", [320.0, 324.1, 328.7, 352.0]), ("dark", [300.0, 301.3, 303.7, 364.0])] {
            let theme = rdg_render_core::theme::Theme::builtin(name).unwrap();
            let mut tokens = DesignTokens::default();
            theme.apply_to_tokens(&mut tokens);
            let mut compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
            rdg_render_core::look::prepare_graph(&theme, &mut compiled);
            let nl = |x, y, width, height| rdg_layout::NodeLayout { x, y, width, height };
            let layout = LayoutResult { positions: [(compiled.node_map["a"], nl(0.0, 0.0, 50.0, 80.0)), (compiled.node_map["b"], nl(300.0, 200.0, 64.0, 100.0))].into_iter().collect(), ..Default::default() };
            let plan = |(dst_side, y): (Side, f64)| EdgeRoutingPlan {
                src_side: Side::Bottom,
                dst_side,
                exit_port: 0.5,
                entry_port: (y - 200.0) / 100.0,
                channel_y: 0.0,
                corridor_x: 0.0,
                waypoints: if dst_side == Side::Left { vec![(25.0, y)] } else { vec![(25.0, 400.0), (450.0, 400.0), (450.0, y)] },
                corridor_bucket_size: 1,
                searched: true,
                junction: None,
                start: None,
            };
            let plans: HashMap<EdgeIndex, EdgeRoutingPlan> = compiled.edge_order.iter().copied().zip(ends.map(plan)).collect();
            let svg = render_svg(&compiled, &layout, &plans, &theme, None, &tokens).unwrap();
            for ((_, y), tip) in ends.into_iter().zip(tips) {
                let met = svg.split("<path d=\"").skip(1).filter_map(|p| p.split_once('"')).filter(|(_, rest)| rest.starts_with(" fill=\"none\"")).any(|(d, _)| {
                    let n: Vec<f64> = d.split(' ').filter_map(|t| t.parse().ok()).collect();
                    (n[n.len() - 2] - tip).abs() < 0.15 && n[n.len() - 1] == y
                });
                assert!(met, "{name}: no arrow ends at ({tip}, {y})\n{svg}");
            }
        }
    }

    #[test]
    fn an_arrow_meets_the_rounded_corner_of_a_tile() {
        // Docs section 414: b is a badged 44 px tile at x 303..347, y 200..244, with corners
        // of radius 10. One arrow drops 3 px in from its left edge, one enters its left face
        // 5 px under its top, one its right face at the badge. Each tip lies on what is drawn:
        // the tile's rounded outline, or the ring of the badge over it. A fourth drops 1 px in
        // from the left edge, where the arc is nearly upright: it stops level with the top. A fifth
        // is its mirror, leaving b: its bare tail, with no head to bury, runs on to the arc.
        use rdg_render_core::routing::{EdgeRoutingPlan, Side};
        let theme = rdg_render_core::theme::Theme::builtin("light").unwrap();
        let mut tokens = DesignTokens::default();
        theme.apply_to_tokens(&mut tokens);
        let yaml = "nodes: [{id: a, label: a, type: service}, {id: b, label: b, type: service, language: java}]\nedges: [{from: a, to: b}, {from: a, to: b}, {from: a, to: b}, {from: a, to: b}, {from: b, to: a}]\n";
        let mut compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        rdg_render_core::look::prepare_graph(&theme, &mut compiled);
        let nl = |x, y| rdg_layout::NodeLayout { x, y, width: 50.0, height: 80.0 };
        let layout = LayoutResult { positions: [(compiled.node_map["a"], nl(0.0, 0.0)), (compiled.node_map["b"], nl(300.0, 200.0))].into_iter().collect(), ..Default::default() };
        let ends = [(Side::Top, 6.0 / 50.0, (306.0, 25.0)), (Side::Left, 5.0 / 80.0, (200.0, 205.0)), (Side::Right, 30.0 / 80.0, (400.0, 230.0)), (Side::Top, 4.0 / 50.0, (304.0, 25.0))];
        let plan = |(dst_side, entry_port, corner): (Side, f64, (f64, f64))| EdgeRoutingPlan {
            src_side: Side::Right,
            dst_side,
            exit_port: 25.0 / 80.0,
            entry_port,
            channel_y: 0.0,
            corridor_x: 0.0,
            waypoints: if corner.1 == 25.0 { vec![corner] } else { vec![(corner.0, 25.0), corner] },
            corridor_bucket_size: 1,
            searched: true,
            junction: None,
            start: None,
        };
        let mut plans: HashMap<EdgeIndex, EdgeRoutingPlan> = compiled.edge_order.iter().copied().zip(ends.map(plan)).collect();
        let back = EdgeRoutingPlan { src_side: Side::Top, exit_port: 46.0 / 50.0, dst_side: Side::Right, entry_port: 40.0 / 80.0, waypoints: vec![(346.0, 40.0)], ..plan(ends[3]) };
        plans.insert(compiled.edge_order[4], back);
        let svg = render_svg(&compiled, &layout, &plans, &theme, None, &tokens).unwrap();
        assert!(svg.contains("<path d=\"M 346.0 205.6 L"), "the bare tail starts on the arc\n{svg}");
        let tips: Vec<(f64, f64)> = svg
            .split("<path d=\"")
            .skip(1)
            .filter_map(|p| p.split_once('"'))
            .filter(|(_, rest)| rest.contains("marker-end") && rest.find("marker-end") < rest.find("/>"))
            .map(|(d, _)| d.split(' ').filter_map(|t| t.parse().ok()).collect::<Vec<f64>>())
            .map(|n| (n[n.len() - 2], n[n.len() - 1]))
            .collect();
        assert_eq!(tips.len(), 5, "{svg}");
        assert_eq!(tips[3], (304.0, 200.0), "the grazing arrow stops level with the tile's top");
        for &(x, y) in &tips[..3] {
            // From the outline of the 44 px square with corners of radius 10, and from the ring.
            let (qx, qy) = ((x - 325.0_f64).abs() - 12.0, (y - 222.0_f64).abs() - 12.0);
            let tile = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 10.0;
            let ring = (x - 340.7).hypot(y - 237.7) - 11.0;
            assert!(tile.min(ring).abs() < 0.2, "the tip ({x}, {y}) stands {:.1} px off the tile", tile.min(ring));
        }
    }

    #[test]
    fn a_logo_on_a_solid_square_has_a_tiles_corners_and_an_arrow_meets_them() {
        // Docs section 435: b is DynamoDB's logo, a blue square at (308, 208), 48 px wide. A
        // tile's radius of 10 on 44 px is 10.9 on it. An arrow into its left face 5 px under its
        // top ends on the corner's arc, as it does on a tile; one at its middle on the side.
        use rdg_render_core::routing::{EdgeRoutingPlan, Side};
        let theme = rdg_render_core::theme::Theme::builtin("light").unwrap();
        let mut tokens = DesignTokens::default();
        theme.apply_to_tokens(&mut tokens);
        let yaml = "nodes: [{id: a, label: a, type: service}, {id: b, label: b, type: database, icon: dynamodb, display: icon}]\nedges: [{from: a, to: b}, {from: a, to: b}]\n";
        let mut compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        rdg_render_core::look::prepare_graph(&theme, &mut compiled);
        let nl = |x, y, width, height| rdg_layout::NodeLayout { x, y, width, height };
        let layout = LayoutResult { positions: [(compiled.node_map["a"], nl(0.0, 0.0, 50.0, 80.0)), (compiled.node_map["b"], nl(300.0, 200.0, 64.0, 100.0))].into_iter().collect(), ..Default::default() };
        let plan = |y: f64| EdgeRoutingPlan {
            src_side: Side::Bottom,
            dst_side: Side::Left,
            exit_port: 0.5,
            entry_port: (y - 200.0) / 100.0,
            channel_y: 0.0,
            corridor_x: 0.0,
            waypoints: vec![(25.0, y)],
            corridor_bucket_size: 1,
            searched: true,
            junction: None,
            start: None,
        };
        let plans: HashMap<EdgeIndex, EdgeRoutingPlan> = compiled.edge_order.iter().copied().zip([213.0, 232.0].map(plan)).collect();
        let svg = render_svg(&compiled, &layout, &plans, &theme, None, &tokens).unwrap();
        // The logo is drawn in 128 units: 10.9 px is 29.1 of them.
        assert!(svg.contains(r#"<rect x="0.000" y="0.000" width="128.000" height="128.000" rx="29.091"/>"#), "{svg}");
        // 5.9 px above the corner's centre on a radius of 10.9: 1.7 px in from the side.
        for end in ["309.7 213.0\"", "308.0 232.0\""] {
            assert!(svg.contains(end), "no arrow ends at {end}\n{svg}");
        }
    }

    #[test]
    fn a_dashed_line_leaves_no_dot_beside_its_labels_plate() {
        // A plate 72 px long anywhere along a line dashed 6 4: what shows of a dash beside it
        // is a gap long or more, whichever ends of the line must meet a dash.
        for (from, to) in [(false, false), (true, false), (false, true), (true, true)] {
            for into in (60..90).map(f64::from) {
                let (len, out) = (300.0, into + 72.0);
                let (dash, off) = fit_dash("6 4", len, from, to, Some((into, out)));
                let m: Vec<f64> = dash.split(' ').map(|v| v.parse().unwrap()).collect();
                let at = |s: f64| (s + off.unwrap_or(0.0)).rem_euclid(m[0] + m[1]);
                let shows = [at(into), m[0] - at(out)].into_iter().filter(|p| *p > 0.0 && *p < m[0]).fold(f64::MAX, f64::min);
                assert!(shows > 3.0, "{shows:.1} px of a dash beside a plate at {into} ({from}, {to}): {dash} {off:?}");
                assert!((m[0] - 6.0).abs() < 0.8, "{dash}");
            }
        }
        // The plate is found on the straight run it hides, past a corner's curve and a hop.
        let d = "M 0.0 0.0 L 0.0 86.0 Q 0.0 100.0 14.0 100.0 L 40.0 100.0 A 5.0 5.0 0 0 1 50.0 100.0 L 200.0 100.0";
        let (into, out) = path::under(d, (80.0, 92.0, 60.0, 16.0)).unwrap();
        let before = path::path_length("M 0.0 0.0 L 0.0 86.0 Q 0.0 100.0 14.0 100.0 L 40.0 100.0 A 5.0 5.0 0 0 1 50.0 100.0");
        assert!((into - before - 30.0).abs() < 1e-6 && (out - into - 60.0).abs() < 1e-6, "{into} {out}");
        assert_eq!(path::under(d, (80.0, 20.0, 60.0, 16.0)), None);
    }

    #[test]
    fn an_arrow_leaves_the_start_dot_and_the_choice_diamond_themselves() {
        // Docs section 418: an unnamed marker has no caption to keep clear of, so the arrow
        // out of its bottom starts on the dot (its drawn radius, 2 px inside its box) and on
        // the diamond's corner. A named choice's arrow still starts under the name.
        let yaml = "diagram_type: state\nnodes: [{id: s, type: start}, {id: c, type: choice}, {id: b, label: Paid, type: state}, {id: n, label: Named, type: choice}, {id: d, label: Done, type: state}]\n\
                    edges: [{from: s, to: c}, {from: c, to: b}, {from: n, to: d}]\n";
        let svg = render(&DiagramPayload::from_yaml(yaml).unwrap(), "light");
        let after = |s: &str, key: &str| s.split(key).nth(1).unwrap_or_else(|| panic!("no {key}: {svg}")).to_string();
        let dot = after(&svg, "r=\"12.0\"");
        let circle = &svg[svg[..svg.len() - dot.len()].rfind("<circle").unwrap()..];
        let num = |k: &str| attr(circle, k).unwrap().parse::<f64>().unwrap();
        assert!(svg.contains(&format!("<path d=\"M {:.1} {:.1} L", num("cx"), num("cy") + 12.0)), "no line starts on the dot\n{svg}");
        let corners: Vec<String> = svg
            .split("<path fill=")
            .skip(1)
            .filter_map(|p| attr(p, "d"))
            .map(|d| d.split(" L ").nth(2).unwrap().to_string())
            .collect();
        let leaves: Vec<bool> = corners.iter().map(|c| svg.contains(&format!("<path d=\"M {c} L"))).collect();
        assert_eq!(leaves, [true, false], "an arrow leaves the bottom corner of the unnamed diamond only\n{svg}");
    }

    #[test]
    fn a_one_colour_icon_in_a_dark_card_has_no_plate_and_a_dark_logo_a_disc() {
        // Docs section 420: the person took a pale square, the brightest thing in its card.
        let payload = DiagramPayload::from_yaml("diagram_type: flowchart\nnodes: [{id: a, title: Ann, type: user}, {id: k, title: events, type: service, icon: kafka}, {id: t, title: web, type: service, icon: typescript}]\n").unwrap();
        let xml = render(&payload, "dark");
        assert_eq!(xml.matches("fill=\"#e2e8f0\"").count(), 1, "one plate, under kafka's near-black mark: {xml}");
        let plate = xml.split('<').find(|t| t.contains("fill=\"#e2e8f0\"")).unwrap();
        let logo = &xml[xml.find(plate).unwrap()..].split('<').nth(1).unwrap();
        let num = |tag: &str, k: &str| attr(tag, k).unwrap().parse::<f64>().unwrap();
        assert!((num(plate, "rx") * 2.0 - num(plate, "width")).abs() < 0.11, "a disc, as behind a bare logo: {plate}");
        for (at, side) in [("x", "width"), ("y", "height")] {
            let (before, after) = (num(logo, at) - num(plate, at), num(plate, at) + num(plate, side) - num(logo, at) - num(logo, side));
            assert!((before - after).abs() < 0.21 && before > 2.0, "even padding along {at}: {before} and {after}");
        }
        assert!(xml.contains("<circle cx=\"12\" cy=\"7\" r=\"4\" fill=\"#f8fafc\"/>"), "the person in the title's ink: {xml}");
    }

    #[test]
    fn a_brand_logo_stands_on_a_badge_it_shows_against() {
        // Rust's mark sets no fill (black by default) and AWS's wordmark is near black: on
        // the dark theme's canvas-coloured disc both vanished, and the one-ink theme
        // painted AWS's backing tile in its ink, a solid square. For every badge (the disc
        // and the logo drawn straight after it): each shape carries its own paint (its
        // `fill`, or an enclosing group's); the paint of the shape with the most path data
        // (the bulk of the mark) has a contrast ratio of at least 3:1 with the disc; and no
        // filled straight-edged shape covers half the logo's box.
        let payload = DiagramPayload::from_yaml("nodes: [{id: api, title: api, type: service, language: rust}, {id: dns, title: dns, type: proxy, provider: aws}]\nedges: [{from: api, to: dns}]\n").unwrap();
        for theme in ["dark", "mono-light"] {
            let xml = render(&payload, theme);
            let starts: Vec<usize> = xml.match_indices("<use class=\"node-tech-icon\"").map(|(i, _)| i).collect();
            let mut badges = 0;
            for start in starts {
                let Some(circle) = xml[..start].rfind("<circle").map(|c| xml[c..start].trim_end()).filter(|c| c.ends_with("/>") && !c[1..].contains('<')) else { continue };
                badges += 1;
                let disc = attr(circle, "fill").expect("disc fill");
                let id = attr(&xml[start..], "xlink:href").unwrap().trim_start_matches('#');
                let logo = &xml[xml.find(&format!("<symbol id=\"{id}\"")).unwrap()..];
                let logo = &logo[..logo.find("</symbol>").unwrap()];
                let vb: Vec<f64> = attr(logo, "viewBox").unwrap().split(' ').map(|v| v.parse().unwrap()).collect();
                let (mut groups, mut skip, mut bulk) = (Vec::<Option<String>>::new(), 0, (0, String::new()));
                for tag in logo.split('<').skip(2) {
                    let tag = tag.split('>').next().unwrap();
                    let name = tag.trim_start_matches('/').split([' ', '/']).next().unwrap();
                    if ["defs", "clipPath", "linearGradient", "radialGradient", "mask", "filter"].contains(&name) {
                        if tag.starts_with('/') { skip -= 1 } else if !tag.ends_with('/') { skip += 1 }
                        continue;
                    }
                    if skip > 0 { continue }
                    if name == "g" {
                        if tag.starts_with('/') { groups.pop(); } else { groups.push(attr(tag, "fill").map(str::to_string)) }
                        continue;
                    }
                    if !["path", "circle", "rect", "polygon", "ellipse"].contains(&name) { continue }
                    let fill = attr(tag, "fill").map(str::to_string).or_else(|| groups.iter().rev().find_map(Clone::clone));
                    // A shape with no fill paints SVG's default black.
                    let fill = fill.unwrap_or_else(|| "#000000".to_string());
                    let paint = if fill == "none" { attr(tag, "stroke").expect("stroke").to_string() } else { fill.clone() };
                    let d = attr(tag, "d").unwrap_or("");
                    if fill != "none" && d.chars().all(|c| !c.is_ascii_alphabetic() || "MmHhVvLlZz".contains(c)) {
                        let nums: Vec<f64> = d.split(|c: char| c.is_ascii_alphabetic() || c == ' ' || c == ',').filter_map(|v| v.parse().ok()).collect();
                        // Only absolute `M x y h w v h H x z`-style boxes need measuring here.
                        if let [_, _, w, h, ..] = nums[..] {
                            assert!(w.abs() * h.abs() < vb[2] * vb[3] / 2.0, "{theme}: a filled tile covers the logo: <{tag}>");
                        }
                    }
                    if d.len() >= bulk.0 { bulk = (d.len(), paint) }
                }
                assert!(contrast(disc, &bulk.1) >= 3.0, "{theme}: logo {} on disc {disc}: {:.2}:1", bulk.1, contrast(disc, &bulk.1));
            }
            assert_eq!(badges, 2, "{theme}: {xml}");
        }
    }

    /// A component diagram with a client, a service and a queue, a plain call and an
    /// async event.
    const KEYED: &str = "nodes: [{id: web, title: Web, type: client}, {id: api, title: orders-api, type: service}, {id: q, title: events, type: queue, display: tile}]\n\
                         edges: [{from: web, to: api}, {from: api, to: q, edge_style: async}]\n";

    #[test]
    fn plain_arrows_are_named_in_the_legend_after_the_categories() {
        let xml = render(&DiagramPayload::from_yaml(KEYED).unwrap(), "light");
        let at = |s: &str| xml.find(&format!(">{s}</text>")).unwrap_or_else(|| panic!("no legend entry `{s}`: {xml}"));
        assert!(at("Messaging") < at("Call / request") && at("Call / request") < at("Async / event"), "categories, then the plain arrow, then the styles");
        // A flowchart's arrows mean "then", not a call: no entry there.
        let flow = render(&DiagramPayload::from_yaml(&format!("diagram_type: flowchart\n{KEYED}")).unwrap(), "light");
        assert!(!flow.contains("Call / request"), "{flow}");
    }

    #[test]
    fn a_line_drawn_its_own_way_is_in_the_legend_after_the_styles() {
        // A dotted arrow gets "Dotted line" after the styles; arrows whose own fields
        // repeat the async style's line or the plain line add nothing.
        let yaml = KEYED.replace(
            "edge_style: async}]",
            "edge_style: async}, {from: q, to: web, line_style: dotted}, {from: web, to: q, edge_style: async, line_style: dashed}, {from: q, to: api, line_style: solid}]",
        );
        let xml = render(&DiagramPayload::from_yaml(&yaml).unwrap(), "light");
        let legend = &xml[xml.find(">Legend</text>").expect("a legend")..];
        let entries: Vec<&str> = legend.split("</text>").filter_map(|c| c.rsplit('>').next()).filter(|t| !t.is_empty()).collect();
        assert_eq!(entries, ["Legend", "Frontend", "Backend", "Messaging", "Call / request", "Async / event", "Dotted line"], "{xml}");
    }

    /// The legend's entries after its heading, in order.
    fn legend_entries(xml: &str) -> Vec<&str> {
        let legend = &xml[xml.find(">Legend</text>").expect("a legend")..];
        legend.split("</text>").filter_map(|c| c.rsplit('>').next()).filter(|t| !t.is_empty()).skip(1).collect()
    }

    #[test]
    fn a_legends_marks_start_on_its_left_line_and_stand_one_gap_from_their_words() {
        // Tiles, outlined boxes, a decision's diamond, solid and dashed lines, one of them
        // ("4 4") with a gap at its sample's end; on one row and on several.
        let arch = KEYED.replace("{from: web, to: api}", "{from: web, to: api}, {from: q, to: api, edge_style: data}, {from: api, to: web, edge_style: return}");
        let boxes = format!("diagram_type: flowchart\n{}", arch.replace("display: tile}", "display: tile}, {id: d, title: Paid?, type: decision}"));
        let mut kinds = HashSet::new();
        for (theme, yaml) in ["light", "mono-light", "classic"].into_iter().flat_map(|t| [(t, &arch), (t, &boxes)]) {
            let xml = render(&DiagramPayload::from_yaml(yaml).unwrap(), theme);
            let mut tokens = DesignTokens::default();
            let look = Theme::builtin(theme).unwrap();
            look.apply_to_tokens(&mut tokens);
            let num = |a: &HashMap<String, String>, k: &str| a.get(k).map_or(0.0, |v| v.parse::<f64>().unwrap());
            let texts = xml.matches("<text").count() - xml[xml.find(">Legend</text>").expect("a legend")..].matches("<text").count();
            let els = elements(&xml);
            let head = els.iter().enumerate().filter(|(_, (n, _))| n == "text").nth(texts - 1).expect("the heading").0;
            let left = num(&els[head].1, "x");
            // The first shape before a word is its mark: a tile, not the glyph drawn on it.
            let mut mark: Option<Option<(f64, f64)>> = None;
            let (mut word_end, mut row) = (left, 0.0);
            let mut words = legend_entries(&xml).into_iter();
            for (name, a) in &els[head + 1..] {
                let ink = match name.as_str() {
                    // A bare glyph's ink is its own drawing: `mark_ink` knows it.
                    "use" => None,
                    "rect" => Some((num(a, "x") - num(a, "stroke-width") / 2.0, num(a, "x") + num(a, "width") + num(a, "stroke-width") / 2.0)),
                    "line" if words.len() > 0 => Some((num(a, "x1"), num(a, "x2") - if a.get("stroke-dasharray").is_some_and(|d| d == "4 4") { 2.0 } else { 0.0 })),
                    "polygon" => {
                        let xs: Vec<f64> = a["points"].split(' ').map(|p| p.split_once(',').unwrap().0.parse().unwrap()).collect();
                        Some((xs[3] - 0.94, xs[1] + 0.94))
                    }
                    "text" => {
                        let word = words.next().expect("an entry");
                        let new_row = (num(a, "y") - row).abs() > 1.0;
                        if let Some((x0, x1)) = mark.take().flatten() {
                            let from = if new_row { left } else { word_end + tokens.px(2.5) };
                            assert!((x0 - from).abs() < 0.2, "{theme}: `{word}`'s mark starts at {x0}, not {from}");
                            assert!((num(a, "x") - x1 - 8.0).abs() < 0.2, "{theme}: `{word}` is {} from its mark", num(a, "x") - x1);
                        }
                        row = num(a, "y");
                        word_end = num(a, "x") + tokens.text_width(word, look.font.edge_label_size, false);
                        continue;
                    }
                    _ => continue,
                };
                if mark.is_none() {
                    kinds.insert(name.clone());
                    mark = Some(ink);
                }
            }
            assert_eq!(words.len(), 0, "{theme}: every entry seen");
        }
        assert_eq!(kinds.len(), 4, "boxes, lines, a diamond and a glyph: {kinds:?}");
    }

    #[test]
    fn a_flow_arrow_is_in_the_key_of_every_diagram_type() {
        // A flowchart has no "Call / request" entry, so a `flow` arrow is keyed by its
        // name, first among the arrows; in an architecture diagram it is the plain arrow.
        let yaml = KEYED.replace("{from: web, to: api}", "{from: web, to: api, edge_style: flow}");
        let flow = render(&DiagramPayload::from_yaml(&format!("diagram_type: flowchart\n{yaml}")).unwrap(), "light");
        assert_eq!(legend_entries(&flow), ["Frontend", "Backend", "Messaging", "Flow", "Async / event"], "{flow}");
        let arch = render(&DiagramPayload::from_yaml(&yaml).unwrap(), "light");
        assert_eq!(legend_entries(&arch), ["Frontend", "Backend", "Messaging", "Call / request", "Async / event"], "{arch}");
    }

    #[test]
    fn stream_and_data_draw_apart_and_are_both_keyed() {
        let yaml = KEYED.replace("{from: web, to: api}", "{from: web, to: api, edge_style: data}").replace("edge_style: async", "edge_style: stream");
        for theme in ["light", "mono-light"] {
            let xml = render(&DiagramPayload::from_yaml(&yaml).unwrap(), theme);
            // The two arrows, their paths stripped, draw different lines.
            let strokes: Vec<&str> = xml.split("<path d=\"").skip(1).filter_map(|c| c.split_once("/>").map(|(p, _)| p)).filter(|p| p.contains("marker-end")).map(|p| p.split_once('"').map_or(p, |(_, rest)| rest)).collect();
            assert_eq!(strokes.len(), 2, "{theme}: {strokes:?}");
            assert_ne!(strokes[0], strokes[1], "{theme}: data and stream draw alike");
            assert_eq!(legend_entries(&xml), ["Frontend", "Backend", "Messaging", "Data read/write", "Stream"], "{theme}: {xml}");
        }
    }

    #[test]
    fn black_and_white_legend_swatches_tell_categories_apart() {
        // Every swatch in the legend, its place stripped, before the text it keys.
        let swatches = |xml: &str| -> Vec<String> {
            let legend = &xml[xml.find(">Legend</text>").expect("a legend")..];
            legend
                .split("</text>")
                .skip(1)
                .filter_map(|chunk| chunk.find("<text").map(|i| &chunk[..i]))
                .filter(|sw| !sw.trim_start().starts_with("<line"))
                .map(|sw| sw.split(' ').filter(|t| !t.starts_with("x=") && !t.starts_with("y=")).collect::<Vec<_>>().join(" "))
                .collect()
        };
        for theme in ["mono-light", "mono-dark", "light"] {
            let sw = swatches(&render(&DiagramPayload::from_yaml(KEYED).unwrap(), theme));
            assert_eq!(sw.len(), 3, "{theme}: {sw:?}");
            for (i, a) in sw.iter().enumerate() {
                assert!(sw[..i].iter().all(|b| a != b), "{theme}: two swatches alike: {a}");
            }
        }
        // Colour themes keep their plain colour swatches.
        assert!(!swatches(&render(&DiagramPayload::from_yaml(KEYED).unwrap(), "light")).iter().any(|s| s.contains("<use")));
    }

    #[test]
    fn one_ink_flowchart_legend_shows_what_each_category_draws() {
        let yaml = "diagram_type: flowchart\nnodes: [{id: k, title: Run KYC, type: service}, {id: d, title: Identity verified?, type: decision}, {id: e, title: Done, type: end}]\n\
                    edges: [{from: k, to: d}, {from: d, to: e, edge_style: error}]\n";
        for theme in ["mono-light", "mono-dark"] {
            let xml = render(&DiagramPayload::from_yaml(yaml).unwrap(), theme);
            let legend = &xml[xml.find(">Legend</text>").expect("a legend")..];
            let backend = &legend[..legend.find(">Backend<").expect("a Backend entry")];
            let other = &legend[backend.len()..legend.find(">Other<").expect("an Other entry")];
            // Backend draws its `<>` glyph, Other its decisions' diamond: no two plain boxes.
            assert!(backend.contains("<use") && !backend.contains("<rect"), "{theme}: {backend}");
            assert!(other.contains("<polygon") && !other.contains("<use") && !other.contains("<rect"), "{theme}: {other}");
        }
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
        assert!(xml.contains("marker-er-mand-one"));
        assert!(xml.contains("marker-er-many"));
        assert!(xml.contains("[PK]") || xml.contains("id"));
    }

    /// Each draw.io ER end draws its own marks, max mark at the entity (the right edge),
    /// min mark further out (docs section 100).
    #[test]
    fn test_er_markers_draw_min_and_max() {
        // (marker, family, bars, rings, crow's feet)
        let cases = [
            ("ERmandOne", "er-mand-one", 2, 0, 0),
            ("ERone", "er-one", 1, 0, 0),
            ("ERzeroToOne", "er-zero-one", 1, 1, 0),
            ("ERmany", "er-many", 0, 0, 1),
            ("ERoneToMany", "er-one-many", 1, 0, 1),
            ("ERzeroToMany", "er-zero-many", 0, 1, 1),
        ];
        for (kind, family, bars, rings, crows) in cases {
            let mut markers = Markers::default();
            let id = markers.id(kind, "#000", false, 0.0).unwrap();
            assert!(id.starts_with(&format!("marker-{family}-")), "{kind}: {id}");
            let mut buf = Vec::new();
            markers.write_defs(&mut Writer::new(Cursor::new(&mut buf)), 7.0).unwrap();
            let defs = String::from_utf8(buf).unwrap();
            assert_eq!(defs.matches(" V").count(), bars, "{kind}: {defs}");
            assert_eq!(defs.matches("<circle").count(), rings, "{kind}: {defs}");
            assert_eq!(defs.matches(" L").count(), 3 * crows, "{kind}: {defs}");
            // The max mark (drawn first: a bar, or the crow's root) is nearer the entity
            // than the min mark (a ring, or the second path).
            let xs = |p: &str| -> Vec<f64> {
                defs.match_indices(p).map(|(i, _)| defs[i + p.len()..].split(['"', ' ']).next().unwrap().parse().unwrap()).collect()
            };
            let (paths, rings) = (xs("<path d=\"M"), xs("cx=\""));
            if let Some(&min_x) = rings.first().or(paths.get(1)) {
                assert!(min_x < paths[0], "{kind}: min mark at {min_x}, max at {}: {defs}", paths[0]);
            }
        }
    }

    /// The line of an arrow with a hollow head ends at the head's back, on a whole dash, and
    /// the head's tip stays on the box (docs section 425).
    #[test]
    fn no_line_runs_inside_a_hollow_head() {
        // (style, the end with the hollow head, the head's length, the first dash)
        let cases = [
            ("inheritance", "marker-end", 7.0, None),
            ("realization", "marker-end", 7.0, Some(6.0)),
            ("error", "marker-end", 7.0, Some(6.0)),
            ("aggregation", "marker-start", 14.0, None),
            ("zero_to_many", "marker-end", 18.55, None),
            ("one_to_zero_or_one", "marker-end", 12.95, None),
        ];
        let flow = "direction: TB\nnodes: [{id: a, label: A}, {id: b, label: B}]\nedges: [{from: a, to: b, edge_style: STYLE}]\n";
        let messages = "diagram_type: sequence\nnodes: [{id: a, label: A}, {id: b, label: B}]\nedges: [{from: a, to: b, edge_style: STYLE}]\n";
        for (yaml, (style, end, back, dash)) in [flow, messages].into_iter().flat_map(|y| cases.map(|c| (y, c))) {
            // A message has no head at its start.
            if yaml == messages && end == "marker-start" {
                continue;
            }
            let ends = |style: &str| {
                let els = elements(&render(&DiagramPayload::from_yaml(&yaml.replace("STYLE", style)).unwrap(), "light"));
                let line = els.iter().find(|(n, a)| n == "path" && a.contains_key(end)).unwrap_or_else(|| panic!("{style}: no head")).1.clone();
                let id = line[end].trim_start_matches("url(#").trim_end_matches(')').to_string();
                let marker = els.iter().find(|(n, a)| n == "marker" && a["id"] == id).unwrap().1.clone();
                let n: Vec<f64> = line["d"].split(' ').filter_map(|v| v.parse().ok()).collect();
                (line, marker["markerWidth"].parse::<f64>().unwrap() - 2.0 - marker["refX"].parse::<f64>().unwrap(), n)
            };
            let (line, under, n) = ends(style);
            assert!((under - back).abs() < 0.01, "{style}: the head stands on {under} px of line, not {back}");
            // A plain arrow between the same boxes runs from outline to outline.
            let (_, none, whole) = ends("bidirectional");
            assert_eq!(none, 0.0);
            let len = (n[n.len() - 1] - n[if yaml == messages { 0 } else { 1 }]).abs();
            let full = (whole[whole.len() - 1] - whole[if yaml == messages { 0 } else { 1 }]).abs();
            assert!((full - len - back).abs() < 0.11, "{style}: a line of {len} and a head of {back} do not make {full}");
            if let Some(first) = dash {
                let marks: Vec<f64> = line["stroke-dasharray"].split(' ').map(|v| v.parse().unwrap()).collect();
                assert!((marks[0] / first - 1.0).abs() < 0.2, "{marks:?}");
                let over = (len - marks[0]).rem_euclid(marks[0] + marks[1]);
                assert!(over.min(marks[0] + marks[1] - over) < 0.3, "{style}: the dash at the head's back is cut: {over} of {marks:?}");
            }
        }
    }

    /// The pointer meets paths only, so the stretch under a hollow head keeps an unseen one.
    #[test]
    fn interactive_a_hollow_head_can_be_pointed_at() {
        let yaml = "interactive: {highlight: true}\nnodes: [{id: a, label: A}, {id: b, label: B}]\nedges: [{from: a, to: b, edge_style: STYLE}]\n";
        let unseen = |style: &str| {
            let paths = arrow_paths(&render(&DiagramPayload::from_yaml(&yaml.replace("STYLE", style)).unwrap(), "light"));
            paths.into_iter().filter(|(_, a)| a["fill"] == "transparent").map(|(_, a)| path::path_length(&a["d"])).collect::<Vec<_>>()
        };
        assert_eq!(unseen("inheritance"), [7.0]);
        assert_eq!(unseen("aggregation"), [14.0]);
        assert!(unseen("sync").is_empty());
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
            // The arrows' animations (docs section 500) are named by the root id instead.
            let named = selector.starts_with(&format!(".{id}-")) || ["from", "to"].contains(&selector);
            assert!(selector.starts_with(&format!("#{id}")) || named, "{selector}");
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
        // With highlight the script switches the march (docs section 500), of the lit arrows
        // only, and the style's own stands down; without the script a faded arrow's march is paused.
        let still = render(&DiagramPayload::from_yaml(&format!("interactive: {{highlight: true}}\n{yaml}")).unwrap(), "light");
        assert!(!both.contains("function streaks("), "no control, no streaks: {both}");
        for part in ["function move(", &format!(".rdg-still .rdg-flow:not(.{id}-m){{animation:none}}"), ".rdg-edge:not(:hover,:focus) .rdg-flow{animation-play-state:paused}"] {
            assert_eq!([&both, &alone, &still].map(|svg| svg.matches(part).count()), [1, 0, 0], "{part}: {both}");
        }
        let d_of = |svg: &str| {
            let mut v: Vec<String> = elements(svg).into_iter().filter(|(_, a)| a.get("class").is_some_and(|c| c == "rdg-flow")).map(|(_, a)| a["d"].clone()).collect();
            v.sort();
            v
        };
        assert_eq!(d_of(&alone), d_of(&both));
        // Flow off: no stroke marches by itself (the keyframes are the step control's).
        let off = render(&DiagramPayload::from_yaml(&format!("interactive: true\n{yaml}")).unwrap(), "light");
        assert!(!off.contains("class=\"rdg-flow") && !off.contains("--p:") && !off.contains(&format!("#{id} .rdg-flow{{")), "{off}");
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
        // The arrows start still, and marching where the file has flow; the script switches them.
        let flow = render(&DiagramPayload::from_yaml(&format!("interactive: {{steps: true, flow: true}}\n{STEPS_YAML}")).unwrap(), "light");
        assert!(alone.contains("mode=0&&") && !alone.contains("%flow%") && flow.contains("mode=1&&") && flow.contains("{animation:none}"), "{flow}");
        assert_eq!((alone.matches("function move(").count(), flow.matches("function move(").count()), (1, 1), "one switch");
        // The streaks are the script's own strokes: the file has none, and no arrow is redrawn.
        assert!(alone.contains("function streaks(") && !alone.contains("u.p.setAttribute('d'") && elements(&alone).iter().all(|(_, a)| a.get("class").is_none_or(|c| c != "rdg-streak")), "{alone}");
        // The control's switch: highlight looks for items only while it is on.
        assert!(alone.contains("setAttribute('role','switch')") && defs.contains("closest('.rdg:not(.rdg-off) :is("), "{defs}");
    }

    #[test]
    fn interactive_arrows_move_by_css_animations_that_reach_raised_copies() {
        for fx in ["{steps: true}", "{highlight: true, flow: true}", "{highlight: true, steps: true, flow: true}"] {
            let svg = render(&DiagramPayload::from_yaml(&format!("interactive: {fx}\n{STEPS_YAML}")).unwrap(), "light");
            let id = elements(&svg)[0].1["id"].clone();
            assert!(!svg.contains("requestAnimationFrame"), "{fx}: nothing is written per frame");
            // Each rule that starts an animation in a copy stands alone, named by the root id:
            // a copy matches no rule that names an ancestor.
            let css = &svg[svg.find("<style>").unwrap() + "<style>".len()..svg.find("</style>").unwrap()];
            let steps = fx.contains("steps");
            for (class, keys, on) in [("m", "flow", true), ("s>path", "run", steps)] {
                let started = css.split('}').any(|r| r.starts_with(&format!(".{id}-{class}{{")) && r.contains(&format!("animation:{id}-{keys} ")));
                assert_eq!((started, css.matches(&format!("@keyframes {id}-{keys}{{")).count()), (on, usize::from(on)), "{fx} {class}: {css}");
            }
            // An original hidden under its raised copy stands still.
            let paused = |sel: &str| css.split('}').any(|r| r.contains(&format!("#{id} .rdg-up{sel}")) && r.ends_with("{animation-play-state:paused"));
            assert_eq!((paused(&format!(".{id}-m")), paused(&format!("+.{id}-s>path"))), (true, steps), "{fx}: {css}");
        }
    }

    // A browser's cost per frame grows with a streak's layers (docs section 505).
    #[test]
    fn interactive_a_streak_is_three_layers_that_stack_to_a_strong_head() {
        let svg = render(&DiagramPayload::from_yaml(&format!("interactive: {{steps: true}}\n{STEPS_YAML}")).unwrap(), "light");
        let (before, _) = svg.split_once("]].forEach(l=>").expect("the table of layers in `chain`");
        let table = &before[before.rfind("[[").unwrap() + 2..];
        let strengths: Vec<f64> = table.split("],[").map(|l| l.split_once(',').unwrap().1.parse().unwrap()).collect();
        assert_eq!(strengths.len(), 3, "{table}");
        let head = 1.0 - strengths.iter().map(|a| 1.0 - a).product::<f64>();
        assert!(head >= 0.9, "{table}: {head}");
    }

    // Only the arrows' layer is kept apart, and only while arrows move: keeping more shifts how
    // lines and edges are drawn (docs section 502).
    #[test]
    fn interactive_only_the_arrows_layer_is_kept_apart_while_arrows_move() {
        let (march, lit, flow) = ("{highlight: true, flow: true}", "{highlight: true}", "{flow: true}");
        for (fx, yaml, moves) in [("{steps: true}", STEPS_YAML, 1), (march, STEPS_YAML, 1), (march, SEQUENCE_YAML, 1), (lit, STEPS_YAML, 0), (flow, STEPS_YAML, 0)] {
            let svg = render(&DiagramPayload::from_yaml(&format!("interactive: {fx}\n{yaml}")).unwrap(), "light");
            let rule = format!("}}#{}.rdg-move>.rdg-edges{{will-change:opacity}}", elements(&svg)[0].1.get("id").map_or("", String::as_str));
            let parts = [rule.as_str(), "will-change", "R.classList.toggle('rdg-move',m!='off')"].map(|p| svg.matches(p).count());
            assert_eq!(parts, [moves; 3], "{fx}");
            assert!(moves == 0 || svg.matches("<g class=\"rdg-edges\"").count() == 1, "{fx}");
        }
    }

    // Both scripts that move arrows watch for the drawing leaving the view; no other file does.
    #[test]
    fn interactive_arrows_stand_still_out_of_view() {
        for (fx, watches) in [("{steps: true}", true), ("{highlight: true, flow: true}", true), ("{highlight: true}", false), ("{flow: true}", false)] {
            let svg = render(&DiagramPayload::from_yaml(&format!("interactive: {fx}\n{STEPS_YAML}")).unwrap(), "light");
            let parts = ["if(window.IntersectionObserver)new IntersectionObserver(l=>{seen=l.pop().isIntersecting;move(want)}).observe(R)", "function move(m){want=m;if(!seen)m='off';"];
            assert_eq!(parts.map(|p| svg.matches(p).count()), [usize::from(watches); 2], "{fx}");
        }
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
        assert!(defs.contains(".rdg-up *{fill-opacity:0;stroke-opacity:0}") && defs.contains(".rdg-up use{opacity:0}") && defs.contains("rdg-ctl") && defs.contains("rdg-js"), "{defs}");
        // A numbered diagram steps by its own numbers.
        let numbered = render(&DiagramPayload::from_yaml(&format!("interactive: {{steps: true}}\nnumbered: true\n{SEQUENCE_YAML}")).unwrap(), "light");
        let steps: Vec<String> = with_class(&elements(&numbered), "rdg-edge").iter().map(|e| e["data-step"].clone()).collect();
        assert_eq!(steps, ["1", "2", "3", "4", "5"]);
        assert!(numbered.contains("data-steps=\"1 2 3 4 5\"") && !numbered.contains("<title>") && !numbered.contains("rdg-js"), "{numbered}");
    }

    #[test]
    fn no_lifeline_is_drawn_over_a_dividers_label() {
        // Three participants: the middle one's lifeline runs through the divider's middle.
        let yaml = "participants: [{id: a, label: A}, {id: b, label: B}, {id: c, label: C}]\n\
            sequence:\n\
            - {from: a, to: b, label: ask}\n\
            - divider: later on\n\
            - {from: b, to: c, label: tell}\n";
        for interactive in ["", "interactive: true\n"] {
            let svg = render(&DiagramPayload::from_yaml(&format!("{interactive}{yaml}")).unwrap(), "light");
            let els = elements(&svg);
            let num = |a: &HashMap<String, String>, k: &str| a.get(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(f64::NAN);
            let words = svg.find(">later on<").unwrap();
            let text = svg[..words].matches("<text").count();
            let label = els.iter().enumerate().filter(|(_, (n, _))| n == "text").nth(text - 1).unwrap().0;
            let (pill, rect) = els[..label].iter().enumerate().rfind(|(_, (n, _))| n == "rect").map(|(i, (_, a))| (i, a)).unwrap();
            let (x, w) = (num(rect, "x"), num(rect, "width"));
            let lifelines: Vec<(usize, f64)> = els.iter().enumerate().filter(|(_, (n, a))| n == "line" && a.get("x1") == a.get("x2")).map(|(i, (_, a))| (i, num(a, "x1"))).collect();
            assert!(lifelines.iter().any(|&(_, lx)| x < lx && lx < x + w), "a lifeline crosses the label: {lifelines:?}, {x} + {w}");
            assert!(lifelines.iter().all(|&(i, _)| i < pill), "the pill ({pill}) follows every lifeline: {lifelines:?}");
        }
    }

    #[test]
    fn interactive_a_raised_copy_never_takes_the_pointer() {
        // `<use>` copies inherit `pointer-events: none` from their layer; a hit path that
        // set its own would take the pointer from the original and flicker.
        let svg = render(&DiagramPayload::from_yaml(&format!("interactive: true\n{STEPS_YAML}")).unwrap(), "light");
        assert!(svg.contains("rdg-hit"), "{svg}");
        assert_eq!(svg.matches("pointer-events").count(), 3, "the two raise layers and the focus ring's only");
        assert_eq!(svg.matches("'pointer-events':'none'").count(), 3, "{svg}");
    }

    #[test]
    fn interactive_a_lit_nodes_groups_keep_their_strength() {
        // A group dims alone, unless it is marked with what is lit; no rule dims them all.
        let nested = INTERACTIVE_YAML.replace("groups: [{id: core, label: Core, nodes: [orders, users, billing]}]", "groups: [{id: core, label: Core, nodes: [orders, users]}, {id: pay, label: Pay, parent: core, nodes: [billing]}]");
        let people = "participants: [{id: a, label: A}, {id: b, label: B}, {id: c, label: C}]\ngroups: [{id: core, label: Core, nodes: [b, c]}]\nsequence:\n- {from: a, to: b, label: ask}\n- {from: b, to: c, label: tell}\n";
        for (yaml, want) in [
            (format!("interactive: true\n{nested}"), vec![("core", 3), ("pay", 1)]),
            (format!("interactive: {{steps: true}}\n{nested}"), vec![("core", 3), ("pay", 1)]),
            (format!("interactive: true\n{people}"), vec![("core", 2)]),
        ] {
            let svg = render(&DiagramPayload::from_yaml(&yaml).unwrap(), "light");
            let els = elements(&svg);
            let root = els[0].1["id"].clone();
            assert!(!svg.contains(".rdg-groups{opacity") && !svg.contains(".rdg-groups:"), "{svg}");
            assert!(svg.contains(".rdg-group:not(.rdg-on){opacity:.5}") || svg.contains(".rdg-group:not(.rdg-now){opacity:.5}"), "{svg}");
            assert!(svg.contains("A('.rdg-groups [data-nodes]')"), "{svg}");
            // Each group names every node in it, nested ones too, by the ids the nodes have.
            let named: Vec<(&str, usize)> = els.iter().filter_map(|(_, a)| Some((a.get("data-group")?.as_str(), a.get("data-nodes")?.split(' ').count()))).collect();
            assert_eq!(named, want, "{yaml}");
            for key in els.iter().filter_map(|(_, a)| a.get("data-nodes")).flat_map(|n| n.split(' ')) {
                assert!(with_class(&els, "rdg-node").iter().any(|n| n.get("id").is_some_and(|i| *i == format!("{root}-{key}"))), "{key} in {yaml}");
            }
        }
    }

    #[test]
    fn interactive_only_a_keyboards_focus_is_ringed_and_in_the_nodes_shape() {
        for name in ["light", "dark", "mono-light", "mono-dark", "classic"] {
            let theme = Theme::builtin(name).unwrap();
            let svg = render(&DiagramPayload::from_yaml(&format!("interactive: true\n{INTERACTIVE_YAML}")).unwrap(), name);
            let root = elements(&svg)[0].1["id"].clone();
            // The ring is a copy of the node's shape in the text colour, not the browser's rectangle.
            assert!(svg.contains(&format!("#{root} .rdg-ring>*{{fill:none;stroke:{};", theme.text.primary)), "{name}: {svg}");
            assert!(svg.contains(&format!("#{root}.rdg-js .rdg-node:focus-visible{{outline:none}}")) && svg.contains("class:'rdg-ring'"), "{name}: {svg}");
            assert!(contrast(&theme.text.primary, &theme.canvas.background) >= 3.0, "{name}");
            // Esc after a click makes the browser call the focus a keyboard's; the root's mark says it is not.
            assert!(svg.contains(&format!("#{root}.rdg.rdg-ptr :focus,")) && svg.contains("if(v.key!='Escape')R.classList.toggle('rdg-ptr'"), "{name}: {svg}");
        }
    }

    #[test]
    fn interactive_scripts_key_nodes_without_inherited_names() {
        // A node id may be `constructor` or `toString`, which a plain `{}` already has.
        let svg = render(&DiagramPayload::from_yaml(&format!("interactive: true\n{STEPS_YAML}")).unwrap(), "light");
        assert_eq!(svg.matches("N=Object.create(null)").count(), 2, "highlight and steps");
        assert!(!svg.contains("N={}"), "{svg}");
    }

    /// The px a path of the step control spans across: `M` and the relative `h`, `v`, `l`, `a`, `z`.
    fn icon_span(d: &str, stroke: f64) -> (f64, f64) {
        let (mut x, mut span) = (0.0, (f64::INFINITY, f64::NEG_INFINITY));
        for part in d.split_inclusive(|c: char| c.is_ascii_alphabetic()).collect::<Vec<_>>().windows(2) {
            let nums: Vec<f64> = part[1].trim_end_matches(|c: char| c.is_ascii_alphabetic()).replace('-', " -").split_whitespace().map(|v| v.parse().unwrap()).collect();
            match part[0].chars().last().unwrap() {
                'M' => x = nums[0],
                'h' => x += nums[0],
                'l' => {
                    for step in nums.chunks(2) {
                        span = (span.0.min(x), span.1.max(x));
                        x += step[0];
                    }
                }
                // The power icon's arc: most of a circle of radius `nums[0]`, level ends.
                'a' => {
                    let mid = x + nums[5] / 2.0;
                    span = (span.0.min(mid - nums[0]), span.1.max(mid + nums[0]));
                }
                _ => {}
            }
            span = (span.0.min(x), span.1.max(x));
        }
        ((span.0 - stroke / 2.0) * 0.7, (span.1 + stroke / 2.0) * 0.7)
    }

    #[test]
    fn interactive_the_step_controls_icons_stand_evenly_apart() {
        let svg = render(&DiagramPayload::from_yaml(&format!("interactive: {{steps: true}}\n{STEPS_YAML}")).unwrap(), "light");
        let between = |a: &str, b: &str| -> &str { svg.split_once(a).unwrap_or_else(|| panic!("no {a}")).1.split_once(b).unwrap().0 };
        let n = |a: &str, b: &str| -> f64 { between(a, b).parse().unwrap() };
        let count = 20.0;
        let w = n("w+=", ";ba.") + count;
        let words = n("tx.setAttribute('x',", "+w/2)");
        // Each button: its x, and the icons it is ever drawn as.
        let head = format!("{}z", between("[an]+'", "'"));
        let buttons = [
            (n("bp=btn(", ","), vec![format!("{}z", between("'Previous step','", "z'"))], 0.0),
            (n("bq=btn(", ","), vec![format!("{}z", between("PLAY='", "z'")), format!("{}z", between("PAUSE='", "z'"))], 0.0),
            (n("bn=btn(", ","), vec![format!("{}z", between("'Next step','", "z')"))], 0.0),
            (w - n("ba.setAttribute('transform','translate('+(w-", ")"), ["off:'", "dashes:'", "streaks:'"].map(|k| format!("{}{head}", between(k, "'"))).to_vec(), 2.0),
            (w - n("bs.setAttribute('transform','translate('+(w-", ")"), vec![format!("{}z", between("'Interactivity','", "'"))], 2.0),
        ];
        let mut ink: Vec<(f64, f64)> = buttons
            .iter()
            .map(|(x, icons, stroke)| {
                let spans: Vec<_> = icons.iter().map(|d| icon_span(d, *stroke)).collect();
                assert!(spans.iter().all(|s| (s.0 - spans[0].0).abs() < 0.01 && (s.1 - spans[0].1).abs() < 0.01), "an icon changes in place: {spans:?}");
                (x + spans[0].0, x + spans[0].1)
            })
            .collect();
        ink.insert(3, (words, words + count));
        let gaps: Vec<f64> = ink.windows(2).map(|p| p[1].0 - p[0].1).collect();
        assert!(gaps.iter().all(|g| (g - gaps[0]).abs() < 0.05), "gaps {gaps:?}");
        assert!((ink[0].0 - (w - ink[5].1)).abs() < 0.05, "left {}, right {}", ink[0].0, w - ink[5].1);
        // The press areas are as wide as ever and do not meet.
        assert!(svg.contains("mk(b,'rect',{width:17,height:18,rx:8})"));
        assert!(buttons.windows(2).all(|p| p[1].0 - p[0].0 >= 17.0 - 1e-9), "{buttons:?}");
    }

    #[test]
    fn interactive_the_step_control_keeps_the_drawings_margin() {
        // A sequence's header starts 12 px down; a graph's drawing keeps the canvas margin.
        let first = |yaml: &str| {
            let svg = render(&DiagramPayload::from_yaml(&format!("interactive: {{steps: true}}\n{yaml}")).unwrap(), "light");
            assert!(!svg.contains("%margin%"));
            let at = svg.split_once("at=fit(1,").unwrap().1;
            at[..at.find(')').unwrap()].to_string()
        };
        assert_eq!(first(SEQUENCE_YAML), "0,0,24,12");
        assert_eq!(first(STEPS_YAML), "0,0,24,28");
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
