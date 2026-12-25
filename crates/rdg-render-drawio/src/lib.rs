//! draw.io (`mxfile`) XML rendering backend.
//!
//! ## draw.io (`mxfile`) format rules enforced here
//!
//! * Always **uncompressed** — `<mxfile><diagram><mxGraphModel><root>`.
//! * `<root>` always begins with the two mandatory stub cells:
//!   `<mxCell id="0" />` and `<mxCell id="1" parent="0" />`.
//! * Node cells carry `vertex="1"`, edge cells carry `edge="1"` (mutually exclusive).
//! * Coordinates from the layout engine are injected into `<mxGeometry … as="geometry" />`.
//! * Semantic node types are mapped to pre-coded draw.io `style=` strings.

mod chart;
mod html;
mod sequence;
mod style;

pub use chart::render_chart_drawio;
pub use style::{edge_style, group_style, marker_style, node_style};

use anyhow::Result;
use quick_xml::{
    Writer,
    events::{BytesDecl, BytesEnd, BytesStart, Event},
};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use petgraph::stable_graph::EdgeIndex;
use rdg_render_core::annotate::End;
use rdg_render_core::trunk;

use rdg_graph::CompiledGraph;
use rdg_layout::{DesignTokens, LayoutResult};
use rdg_render_core::routing::{EdgeRoutingPlan, Side};
use rdg_render_core::look::{edge_label_color, edge_look, group_look, node_look};
use rdg_render_core::theme::Theme;

use html::{format_html_label_with_details, format_html_table_or_class};
use sequence::render_sequence_drawio;

/// Render the compiled, laid-out graph to an uncompressed draw.io XML string.
///
/// `edge_plans` is expected to be the output of
/// [`rdg_render_core::routing::plan_all_edge_routes`] (or, more commonly,
/// [`rdg_render_core::review::compute_reviewed_layout`]) for this exact `layout` — the
/// caller computes and reviews it once, then feeds the same result to whichever backend(s)
/// it renders, rather than each backend silently recomputing (and potentially disagreeing
/// on) routing. Ignored for sequence diagrams, which never route edges.
///
/// The output can be saved with a `.drawio` extension and opened directly in
/// the draw.io desktop app or <https://app.diagrams.net>.
///
/// # Errors
///
/// Returns an error if XML serialization fails (practically infallible for
/// well-formed inputs).
pub fn render_drawio(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    edge_plans: &HashMap<EdgeIndex, EdgeRoutingPlan>,
    theme: &Theme,
    background: Option<&str>,
    tokens: &DesignTokens,
) -> Result<String> {
    if let Some(seq) = &layout.sequence_info {
        return render_sequence_drawio(compiled, layout, seq, theme, background, tokens);
    }

    let mut buf = Vec::with_capacity(4096);
    let mut w = Writer::new_with_indent(Cursor::new(&mut buf), b' ', 2);

    // <?xml version="1.0" encoding="UTF-8"?>
    w.write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))?;

    // <mxfile host="aigraph-compiler" version="1.0">
    let mut mxfile = BytesStart::new("mxfile");
    mxfile.push_attribute(("host", "aigraph-compiler"));
    mxfile.push_attribute(("version", "1.0"));
    w.write_event(Event::Start(mxfile))?;

    // <diagram id="diagram-1" name="Page-1">
    let mut diagram = BytesStart::new("diagram");
    diagram.push_attribute(("id", "diagram-1"));
    diagram.push_attribute(("name", "Page-1"));
    w.write_event(Event::Start(diagram))?;

    // <mxGraphModel …>
    let mut model = BytesStart::new("mxGraphModel");
    model.push_attribute(("dx", "1422"));
    model.push_attribute(("dy", "762"));
    model.push_attribute(("grid", "1"));
    model.push_attribute(("gridSize", "10"));
    model.push_attribute(("guides", "1"));
    model.push_attribute(("tooltips", "1"));
    model.push_attribute(("connect", "1"));
    model.push_attribute(("arrows", "1"));
    model.push_attribute(("fold", "1"));
    model.push_attribute(("page", "0"));
    model.push_attribute(("pageScale", "1"));
    let bg_color = background.unwrap_or(&theme.canvas.background);
    model.push_attribute(("background", bg_color));
    model.push_attribute(("math", "1"));
    model.push_attribute(("shadow", "0"));
    w.write_event(Event::Start(model))?;

    // <root>
    w.write_event(Event::Start(BytesStart::new("root")))?;

    // Mandatory stub cells — MUST always be present.
    // <mxCell id="0" />
    let mut cell0 = BytesStart::new("mxCell");
    cell0.push_attribute(("id", "0"));
    w.write_event(Event::Empty(cell0))?;

    // <mxCell id="1" parent="0" />
    let mut cell1 = BytesStart::new("mxCell");
    cell1.push_attribute(("id", "1"));
    cell1.push_attribute(("parent", "0"));
    w.write_event(Event::Empty(cell1))?;

    // --- Optional Diagram Title Header --------------------------------------
    // Title, description and legend sit in the diagram's largest white patches (see
    // `rdg_render_core::frame`).
    let frame = rdg_render_core::frame::compute_frame(compiled, layout, edge_plans, theme, tokens);
    // The canvas itself, as an invisible cell behind everything: draw.io crops exports to
    // the drawn cells, so without it the margin would be lost on every side.
    if let Some(f) = &frame {
        let (cw, ch) = f.canvas_size();
        write_canvas_cell(&mut w, cw, ch)?;
    }
    if let Some(t) = frame.as_ref().and_then(|f| f.title.as_ref()) {
        let f = &theme.font;
        let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let line = |text: &str, size: f64, color: &str, lh: f64, bold: bool| {
            let body = format!("<font style=\"font-size:{size}px;color:{color};line-height:{lh:.0}px;\">{}</font>", esc(text));
            if bold { format!("<b>{body}</b>") } else { body }
        };
        let mut parts: Vec<String> = t.title_lines.iter().map(|l| line(l, f.title_size, &theme.title.color, t.title_lh, true)).collect();
        parts.extend(t.description_lines.iter().map(|l| line(l, f.description_size, &theme.title.description_color, t.description_lh, false)));
        // Lines aligned to the canvas edge the block sits nearest (see `frame::align_to_canvas`).
        let (align, x) = match t.align {
            rdg_render_core::frame::Align::Left => ("left", t.x),
            rdg_render_core::frame::Align::Center => ("center", t.x - 2.0),
            rdg_render_core::frame::Align::Right => ("right", t.x - 4.0),
        };
        let title_style = format!(
            "text;html=1;strokeColor=none;fillColor=none;align={align};verticalAlign=top;rounded=0;whiteSpace=nowrap;spacing=0;fontFamily={};",
            f.family
        );
        write_vertex(&mut w, "diagram_title_header", &parts.join("<br/>"), &title_style, (x, t.y, t.w + 4.0, t.h))?;
    }

    // --- Group / Swimlane container cells -----------------------------------
    // Outer groups first; each cell sits in its enclosing group's cell (draw.io
    // coordinates are relative to the parent), so moving a group moves what's inside.
    let rects = rdg_layout::groups::group_rects(compiled, layout, tokens);
    // A group's cell id and absolute top-left, for the cells placed inside it.
    let cell_of = |g: usize| rects[g].map(|(x, y, _, _)| (compiled.groups[g].id.as_str(), (x.round(), y.round())));
    let parent_of = |g: Option<usize>| g.and_then(cell_of).unwrap_or(("1", (0.0, 0.0)));
    let backdrops = rdg_render_core::look::fill_backdrops(theme, compiled);
    let fills = rdg_render_core::surface::Fills::new(theme, compiled, &rects);
    let mut looks = fills.edge_looks(theme, compiled, layout, edge_plans, tokens);
    for gi in compiled.group_tree.outer_first() {
        let (group, Some((gx, gy, gw, gh))) = (&compiled.groups[gi], rects[gi]) else { continue };
        let (parent_id, (px, py)) = parent_of(compiled.group_tree.parent[gi]);
        let look = group_look(theme, group).on_fill(theme, group, backdrops[gi].as_deref());
        let style_owned = group_style(theme, &look);
        // The title as the layout measured it: split onto two lines when long.
        let title = rdg_layout::groups::group_title_lines(group, tokens, layout.group_title_wrapped.contains(&gi))
            .into_iter()
            .map(|l| if theme.group.title_uppercase { l.to_uppercase() } else { l })
            .collect::<Vec<_>>()
            .join("<br>");
        let group_value = match group.resolved_icon().and_then(|k| rdg_icons::icon_as_data_uri(&k, theme.icon_style()).map(|uri| (k, uri))) {
            Some((key, uri)) => format!(
                "<img src=\"{uri}\" width=\"{s}\" height=\"{s}\" style=\"vertical-align:middle;margin-right:{gap}px;{plate}\"/>{title}",
                s = rdg_layout::groups::group_icon_size(tokens).0,
                gap = rdg_layout::groups::group_icon_size(tokens).1,
                // On a dark canvas the logo sits on the theme's light plate, as in a card.
                plate = theme.icon.backdrop.as_deref().filter(|_| !rdg_icons::is_glyph(&key)).map_or(String::new(), |c| format!("background-color:{c};border-radius:3px;padding:1px;")),
            ),
            None => title,
        };

        let mut g_cell = BytesStart::new("mxCell");
        g_cell.push_attribute(("id", group.id.as_str()));
        g_cell.push_attribute(("value", group_value.as_str()));
        g_cell.push_attribute(("style", style_owned.as_str()));
        g_cell.push_attribute(("vertex", "1"));
        g_cell.push_attribute(("parent", parent_id));
        w.write_event(Event::Start(g_cell))?;

        let mut g_geo = BytesStart::new("mxGeometry");
        g_geo.push_attribute(("x", (gx.round() - px).to_string().as_str()));
        g_geo.push_attribute(("y", (gy.round() - py).to_string().as_str()));
        g_geo.push_attribute(("width", gw.round().to_string().as_str()));
        g_geo.push_attribute(("height", gh.round().to_string().as_str()));
        g_geo.push_attribute(("as", "geometry"));
        w.write_event(Event::Empty(g_geo))?;

        w.write_event(Event::End(BytesEnd::new("mxCell")))?;
    }

    // --- Node cells ---------------------------------------------------------
    for node_idx in compiled.graph.node_indices() {
        let node_data = &compiled.graph[node_idx];
        let nl = match layout.positions.get(&node_idx) {
            Some(p) => p,
            None => continue,
        };
        let look = node_look(theme, node_data).on_fill(theme, node_data, tokens, compiled.group_of(node_idx).and_then(|g| backdrops[g].as_deref()));
        let tooltip = node_data.metadata.as_deref().unwrap_or("");
        let is_icon_node = look.shape == "icon";
        let is_tile = look.shape == "tile";
        // A box's icon goes inline before its title, the two centred together (tables
        // and class cards draw their own header, icon nodes put the logo on top,
        // markers have no icon).
        let boxed = matches!(look.shape.as_str(), "card" | "cylinder" | "ellipse" | "diamond");
        let inline_icon = node_data.icon.as_deref().filter(|_| node_data.fields.is_empty() && boxed);
        let halo = tokens.icon_halo_size();
        // Logo nodes and markers: the mark on top, the caption from under it.
        let mark = rdg_layout::caption_mark(node_data, tokens);
        let mut style = node_style(theme, &look, rdg_layout::caption_top(node_data, tokens).unwrap_or(0.0));

        // Build HTML label: title line + detail lines, typography, code spans.
        let html_value = if look.shape == "bar" {
            String::new()
        } else if rdg_layout::is_field_card(node_data, tokens) {
            style.push_str("spacingTop=0;spacingBottom=0;spacingLeft=0;spacingRight=0;overflow=hidden;verticalAlign=top;");
            format_html_table_or_class(node_data.heading(), &node_data.fields, theme, &look, tokens, &node_data.node_type)
        } else {
            format_html_label_with_details(node_data, theme, &look, tokens, inline_icon)
        };

        // `style_extra` is a raw draw.io style fragment appended verbatim, for whatever
        // this schema doesn't expose a typed field for.
        if let Some(extra) = &node_data.style_extra {
            style.push_str(extra);
        }

        let (parent_id, (px, py)) = parent_of(compiled.group_of(node_idx));
        // A fork or join's cell is its bar; its label is a text cell beside it (docs section 116).
        let (nl, bar_label) = &cell_rect(node_data, nl, tokens);
        let (rel_x, rel_y) = (nl.x - px, nl.y - py);

        // A `link` makes the shape clickable in draw.io, represented by wrapping the
        // (now id/value-less) mxCell in a <UserObject id=".." label=".." link="..">, exactly
        // how draw.io itself represents a clickable shape — there's no `link=` style token.
        let wrapped_in_user_object = node_data.link.is_some();
        if let Some(link) = &node_data.link {
            let mut user_object = BytesStart::new("UserObject");
            user_object.push_attribute(("id", node_data.id.as_str()));
            user_object.push_attribute(("label", html_value.as_str()));
            user_object.push_attribute(("link", link.as_str()));
            if !tooltip.is_empty() {
                user_object.push_attribute(("tooltip", tooltip));
            }
            w.write_event(Event::Start(user_object))?;
        }

        let mut cell = BytesStart::new("mxCell");
        if !wrapped_in_user_object {
            cell.push_attribute(("id", node_data.id.as_str()));
            cell.push_attribute(("value", html_value.as_str()));
            if !tooltip.is_empty() {
                cell.push_attribute(("tooltip", tooltip));
            }
        }
        cell.push_attribute(("style", style.as_str()));
        cell.push_attribute(("vertex", "1"));
        cell.push_attribute(("parent", parent_id));
        w.write_event(Event::Start(cell))?;

        // <mxGeometry x="…" y="…" width="…" height="…" as="geometry" />
        let mut geo = BytesStart::new("mxGeometry");
        geo.push_attribute(("x", rel_x.round().to_string().as_str()));
        geo.push_attribute(("y", rel_y.round().to_string().as_str()));
        geo.push_attribute(("width", nl.width.round().to_string().as_str()));
        geo.push_attribute(("height", nl.height.round().to_string().as_str()));
        geo.push_attribute(("as", "geometry"));
        w.write_event(Event::Empty(geo))?;

        w.write_event(Event::End(BytesEnd::new("mxCell")))?;
        if wrapped_in_user_object {
            w.write_event(Event::End(BytesEnd::new("UserObject")))?;
        }
        if let Some(l) = bar_label {
            let value = format_html_label_with_details(node_data, theme, &look, tokens, None);
            write_child(&mut w, &format!("{}_label", node_data.id), &value, &style::bar_label_style(theme, &look), parent_id, (l.x - px, l.y - py, l.width, l.height))?;
        }

        // A marker's shape, centred at the top of its box above the caption.
        if let (Some(m), false) = (mark, is_icon_node || is_tile) {
            let letter = match look.shape.as_str() {
                "history" => "H",
                "deep_history" => "H*",
                _ => "",
            };
            write_child(&mut w, &format!("{}_mark", node_data.id), letter, &marker_style(&look), &node_data.id, ((nl.width - m) / 2.0, 0.0, m, m))?;
        }
        // A tile: the category-coloured square with its glyph, and the brand badge on
        // its corner, as child cells at the top of the (invisible) box.
        if is_tile {
            let size = tokens.tile_size;
            let x0 = (nl.width - size) / 2.0;
            let tile_style = format!(
                "rounded=1;absoluteArcSize=1;arcSize={};fillColor={};strokeColor=none;connectable=0;editable=0;",
                2.0 * theme.icon.tile.radius,
                look.stroke
            );
            write_child(&mut w, &format!("{}_tile", node_data.id), "", &tile_style, &node_data.id, (x0, 0.0, size, size))?;
            let g = size * theme.icon.tile.glyph_scale;
            if let Some(uri) = rdg_icons::icon_as_data_uri(&look.glyph, rdg_icons::IconStyle::Mono(&theme.canvas.background)) {
                let glyph_style = format!(
                    "shape=image;image={};imageAspect=1;aspect=fixed;fillColor=none;strokeColor=none;connectable=0;editable=0;",
                    uri.replacen(";base64,", ",", 1)
                );
                write_child(&mut w, &format!("{}_glyph", node_data.id), "", &glyph_style, &node_data.id, (x0 + (size - g) / 2.0, (size - g) / 2.0, g, g))?;
            }
            let b = tokens.tile_badge_size;
            if let Some(uri) = node_data.icon.as_deref().filter(|_| b > 0.0).and_then(|k| rdg_icons::icon_as_data_uri(k, theme.icon_style())) {
                let (bx, by) = (x0 + size - b * 0.35, size - b * 0.35);
                let r = b / 2.0 + 1.5;
                let disc = theme.icon.backdrop.as_ref().unwrap_or(&theme.canvas.background);
                let ring = format!("ellipse;fillColor={disc};strokeColor={};strokeWidth=1;connectable=0;editable=0;", look.stroke);
                write_child(&mut w, &format!("{}_badge_ring", node_data.id), "", &ring, &node_data.id, (bx - r, by - r, 2.0 * r, 2.0 * r))?;
                let badge_style = format!(
                    "shape=image;image={};imageAspect=1;aspect=fixed;fillColor=none;strokeColor=none;connectable=0;editable=0;",
                    uri.replacen(";base64,", ",", 1)
                );
                write_child(&mut w, &format!("{}_badge", node_data.id), "", &badge_style, &node_data.id, (bx - b * 0.36, by - b * 0.36, b * 0.72, b * 0.72))?;
            }
        }
        // An icon node's logo, centred in its halo at the top of the box (a card's icon
        // is inline in its label, above).
        if is_icon_node {
            if let Some(plate) = theme.icon.backdrop.as_deref() {
                // The halo filled with a light plate, so dark marks stay visible on dark
                // canvases.
                let shape = if tokens.icon_halo_circle { "ellipse;".to_string() } else { format!("rounded=1;absoluteArcSize=1;arcSize={};", 2.0 * (look.corner_radius + 2.0)) };
                let plate_style = format!("{shape}fillColor={plate};strokeColor=none;connectable=0;editable=0;");
                let x = (nl.width - halo) / 2.0;
                write_child(&mut w, &format!("{}_plate", node_data.id), "", &plate_style, &node_data.id, (x, 0.0, halo, halo))?;
            }
            let size = tokens.icon_node_size;
            // Round corners are cut in the image itself: draw.io has no style that clips one.
            let corner = rdg_render_core::style::logo_corner(theme, tokens) / size;
            if let Some(uri) = node_data.icon.as_deref().and_then(|k| rdg_icons::logo_document(k, theme.icon_style(), corner)).map(|d| rdg_icons::data_uri(&d)) {
                // draw.io styles are `;`-separated, so its image URIs drop the `;base64`.
                let logo_style = format!(
                    "shape=image;image={};imageAspect=1;aspect=fixed;fillColor=none;strokeColor=none;connectable=0;editable=0;",
                    uri.replacen(";base64,", ",", 1)
                );
                let (bx, by) = rdg_render_core::style::logo_offset(nl.width, size, halo);
                write_child(&mut w, &format!("{}_badge", node_data.id), "", &logo_style, &node_data.id, (bx, by, size, size))?;
            }
        }
    }

    // --- Edge cells ---------------------------------------------------------

    // Label and flow-badge spots come from the shared scorer so draw.io and SVG agree
    // (see `rdg_render_core::annotate`).
    let annotations = rdg_render_core::annotate::place_edge_annotations(compiled, layout, edge_plans, tokens, rdg_render_core::annotate::Seat::OnLine);
    // Line jumps when the diagram has crossings to spare, the same rule the SVG uses.
    let drawn: Vec<(EdgeIndex, Vec<(f64, f64)>)> = compiled
        .graph
        .edge_indices()
        .filter_map(|e| rdg_render_core::annotate::edge_polyline(compiled, layout, e, edge_plans.get(&e), tokens).map(|p| (e, p)))
        .collect();
    let listed: Vec<(EdgeIndex, &[(f64, f64)])> = drawn.iter().map(|(e, p)| (*e, p.as_slice())).collect();
    let crossing_count = trunk::crossings_once(&listed, &trunk::bus_points(compiled, layout, edge_plans)).len();
    let jumps_on = theme.edge.line_jumps || crossing_count >= rdg_render_core::routing::JUMPS_FROM_CROSSINGS;

    // A bundle's members meet at one dot on the trunk (docs section 64); an edge that
    // turns on the dot is drawn with square corners, since a rounded corner there
    // curves the line away from the dot (section 56).
    let tees: Vec<(f64, f64)> = edge_plans.values().flat_map(|p| [p.start, p.junction]).flatten().collect();
    // mxGraph draws an arrowhead over its own line's end, so a heavy stroke may carry
    // it: no stroke stops short of a head here.
    let paths: Vec<(EdgeIndex, &[(f64, f64)])> = drawn.iter().map(|(e, p)| (*e, p.as_slice())).collect();
    let strokes = trunk::strokes(&paths, edge_plans, |_| (0.0, 0.0));
    // Every cell id is unique (docs section 101): an edge is named as the author wrote
    // it, and a second arrow between the same pair takes `_2`, `_3`, ... in edge order.
    let mut taken: HashSet<String> = HashSet::new();
    for edge_idx in compiled.graph.edge_indices() {
        let (src, dst) = compiled.graph.edge_endpoints(edge_idx).unwrap();
        let edge_data = &compiled.graph[edge_idx];
        let src_id = &compiled.graph[src].id;
        let dst_id = &compiled.graph[dst].id;
        let label = edge_data.label.as_deref().unwrap_or("");

        // If the edge was reversed for cycle breaking, flip source/target back.
        let (render_src, render_dst) = if edge_data.reversed {
            (dst_id.as_str(), src_id.as_str())
        } else {
            (src_id.as_str(), dst_id.as_str())
        };
        let base = format!("e_{render_src}_{render_dst}");
        let mut edge_id = base.clone();
        for n in 2.. {
            if !taken.contains(&edge_id) {
                break;
            }
            edge_id = format!("{base}_{n}");
        }
        taken.insert(edge_id.clone());

        let plan = edge_plans.get(&edge_idx);
        let port_frac = plan.map_or(0.5, |p| p.exit_port);
        let entry_port_frac = plan.map_or(0.5, |p| p.entry_port);
        let src_side = plan.map_or(Side::Bottom, |p| p.src_side);
        let dst_side = plan.map_or(Side::Top, |p| p.dst_side);
        let waypoints = plan.map_or(&[][..], |p| p.waypoints.as_slice());

        // Exact attachment on the drawn outline (ellipse, cylinder cap, diamond, a
        // captioned node's mark), as relative coordinates with perimeter projection off —
        // draw.io would otherwise project a bounding-box point toward the centre, landing
        // it off the face normal.
        let rel = |n: petgraph::stable_graph::NodeIndex, nl: &rdg_layout::NodeLayout, (px, py): (f64, f64)| {
            let cell = cell_rect(&compiled.graph[n], nl, tokens).0;
            ((px - cell.x) / cell.width, (py - cell.y) / cell.height)
        };
        let exit_s_idx = if edge_data.reversed { dst } else { src };
        let entry_s_idx = if edge_data.reversed { src } else { dst };
        let exit_nl = layout.positions.get(&exit_s_idx);
        let entry_nl = layout.positions.get(&entry_s_idx);
        let exit_pt = exit_nl.map(|nl| rdg_render_core::routing::node_attach_point(compiled, exit_s_idx, nl, src_side, port_frac, tokens));
        let entry_pt = entry_nl.map(|nl| rdg_render_core::routing::node_attach_point(compiled, entry_s_idx, nl, dst_side, entry_port_frac, tokens));
        // Line, arrowheads and label type from the theme's look for this edge style,
        // with the edge's own overrides; `style_extra` is appended verbatim.
        let look = looks.remove(&edge_idx).unwrap_or_else(|| edge_look(theme, edge_data));
        let marked = |kind: &str| !kind.is_empty() && !kind.eq_ignore_ascii_case("none");
        let exit_attr = match (exit_nl, exit_pt) {
            (Some(nl), Some(p)) => {
                // An end on a logo with no plate, a tile or a marker runs on to the drawing
                // itself, as in the SVG (docs sections 133, 414, 418 and 419).
                let next = waypoints.first().copied().or(entry_pt).unwrap_or(p);
                let (ex, ey) = rel(exit_s_idx, nl, rdg_render_core::routing::run_on_to_logo(&compiled.graph[exit_s_idx], nl, src_side, (next, p, look.tail.as_deref().is_some_and(marked)), false, theme, tokens));
                format!("exitX={ex:.5};exitY={ey:.5};exitDx=0;exitDy=0;exitPerimeter=0;")
            }
            _ => format!("exitX={port_frac:.5};exitY=1.0;exitDx=0;exitDy=0;"),
        };
        let entry_attr = match (entry_nl, entry_pt) {
            (Some(nl), Some(p)) => {
                let prev = waypoints.last().copied().or(exit_pt).unwrap_or(p);
                let (ex, ey) = rel(entry_s_idx, nl, rdg_render_core::routing::run_on_to_logo(&compiled.graph[entry_s_idx], nl, dst_side, (prev, p, marked(&look.head)), false, theme, tokens));
                format!("entryX={ex:.5};entryY={ey:.5};entryDx=0;entryDy=0;entryPerimeter=0;")
            }
            _ => format!("entryX={entry_port_frac:.5};entryY=0.0;entryDx=0;entryDy=0;"),
        };

        // Flow-numbering badge: a small floating circle beside the line near its source,
        // when this edge has a resolved `step` (i.e. the diagram opted into `numbered: true`).
        if let (Some(step), Some(&(bx, by))) = (edge_data.step.as_deref(), annotations.badges.get(&edge_idx)) {
            write_step_badge(&mut w, &edge_id, step, bx, by, 1.0, theme, tokens)?;
        }
        // On a long arrow, a smaller one before the arrowhead.
        if let (Some(step), Some(&(bx, by))) = (edge_data.step.as_deref(), annotations.end_badges.get(&edge_idx)) {
            write_step_badge(&mut w, &format!("{edge_id}_end"), step, bx, by, rdg_render_core::annotate::END_BADGE_SCALE, theme, tokens)?;
        }

        let flow = compiled.interactive.flow && look.dash.is_some();
        let spot = if label.is_empty() { None } else { annotations.labels.get(&edge_idx) };
        let plate = spot.map_or(theme.edge_label.background.as_str(), |s| fills.plate(theme, (s.cx, s.cy)));
        // The placer may have wrapped the label onto two lines to fit a gap (html=1 label);
        // a folded label (one of a fan saying the same thing) is not drawn at all.
        let label_value = if annotations.folded.contains(&edge_idx) { String::new() } else { spot.map_or_else(|| label.to_string(), |s| s.text.replace('\n', "<br>")) };
        // An arrow joining a bundle's trunk ends at a free point with a dot for a head;
        // one branching off a trunk starts at a free point with a dot for a tail.
        let junction = plan.and_then(|p| p.junction);
        let start = plan.and_then(|p| p.start);
        // The line is one cell per stroke (docs section 62): heavier where its bundle
        // shares it, so no stretch is drawn twice. The cell holding the label keeps the
        // edge's id; the others are `<id>_trunk<n>`.
        let path = drawn.iter().find(|(e, _)| *e == edge_idx).map_or(&[][..], |(_, p)| p.as_slice());
        let total: f64 = path.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
        let whole = [trunk::Stroke { from: 0.0, to: total, heavy: false, dash_from: false, dash_to: false }];
        let own = strokes.get(&edge_idx).map_or(&whole[..], Vec::as_slice);
        let main = spot.and_then(|sp| own.iter().position(|s| sp.along <= s.to + 0.5)).unwrap_or(own.len() - 1);
        // One corner radius for the whole arrow, as in the SVG (docs section 430). draw.io
        // measures a leg between two corners from the end of the first curve, so both take
        // the same radius only up to a third of it.
        let hop = tokens.px(trunk::JUMP_RADIUS);
        let hops = listed.iter().position(|(e, _)| jumps_on && *e == edge_idx).map_or(Vec::new(), |k| trunk::hop_points(k, &listed, hop));
        let between = path.get(1..path.len().max(2) - 1).unwrap_or_default().windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1) / 3.0);
        let corner = between.fold(trunk::corner_radii(path, &tees, &hops, hop).into_iter().fold(0.0, f64::max), f64::min);
        for (i, s) in own.iter().enumerate() {
            let (at_start, at_end) = (s.from <= 0.0, s.to >= total);
            let cut = if own.len() == 1 { Vec::new() } else { trunk::sub_path(path, s.from, s.to) };
            if own.len() > 1 && cut.len() < 2 {
                continue;
            }
            let mut edge_style = String::new();
            if at_start {
                edge_style.push_str(&exit_attr);
            }
            if at_end {
                edge_style.push_str(&entry_attr);
            }
            edge_style.push_str(&style::edge_style(theme, &look, jumps_on, plate));
            if path.len() > 2 {
                edge_style.push_str(&format!("arcSize={:.1};", 2.0 * corner));
            }
            edge_style.push_str(edge_data.style_extra.as_deref().unwrap_or(""));
            // Flow (docs section 302): draw.io's viewer and its SVG export march the
            // dashes of a dashed edge from the cell's source to its target.
            if flow {
                edge_style.push_str("flowAnimation=1;");
            }
            // Heavier where shared; mxGraph scales the dash pattern with the width itself.
            if s.heavy {
                edge_style.push_str(&format!("strokeWidth={};", look.width * theme.edge.trunk_width));
            }
            // The stroke's own corners: the route's waypoints, or the cut's.
            let inner: Vec<(f64, f64)> = if own.len() == 1 { waypoints.to_vec() } else { cut[1..cut.len() - 1].to_vec() };
            if inner.iter().any(|w| tees.iter().any(|t| (t.0 - w.0).abs() < 1.0 && (t.1 - w.1).abs() < 1.0)) {
                edge_style.push_str("rounded=0;");
            }
            // A member ends (or starts) at a loose point on the trunk, with a dot.
            if !at_end {
                edge_style.push_str("endArrow=none;");
            } else if junction.is_some() {
                edge_style.push_str("endArrow=oval;endFill=1;endSize=4;");
            }
            if !at_start {
                edge_style.push_str("startArrow=none;");
            } else if start.is_some() {
                edge_style.push_str("startArrow=oval;startFill=1;startSize=4;");
            }
            let source_pt = if at_start { start } else { cut.first().copied() };
            let target_pt = if at_end { junction } else { cut.last().copied() };
            let mut points = inner;
            let (mut source_pt, mut target_pt) = (source_pt, target_pt);
            // draw.io starts a dash pattern at the cell's source and cannot offset it: a
            // free stroke that should end on a dash, and need not start on one, is
            // written from its far end, unless its dashes march, which they do from the
            // cell's source: then it keeps the arrow's direction.
            if s.dash_to && !s.dash_from && i != main && !at_start && !at_end && !flow {
                std::mem::swap(&mut source_pt, &mut target_pt);
                points.reverse();
            }
            let id = if i == main { edge_id.clone() } else { format!("{edge_id}_trunk{i}") };
            let mut cell = BytesStart::new("mxCell");
            cell.push_attribute(("id", id.as_str()));
            cell.push_attribute(("value", if i == main { label_value.as_str() } else { "" }));
            cell.push_attribute(("style", edge_style.as_str()));
            cell.push_attribute(("edge", "1"));
            if at_start && start.is_none() {
                cell.push_attribute(("source", render_src));
            }
            if at_end && junction.is_none() {
                cell.push_attribute(("target", render_dst));
            }
            cell.push_attribute(("parent", "1"));
            w.write_event(Event::Start(cell))?;

            // <mxGeometry x="…" y="…" relative="1" as="geometry">   (label: x along path, y beside it)
            //   <Array as="points"> <mxPoint x="..." y="..." /> … </Array>
            // </mxGeometry>
            let mut geo = BytesStart::new("mxGeometry");
            if let Some(spot) = spot.filter(|_| i == main) {
                let (mut gx, gy) = spot.drawio_geometry();
                if own.len() > 1 {
                    gx = 2.0 * (spot.along - s.from) / (s.to - s.from) - 1.0;
                }
                geo.push_attribute(("x", format!("{gx:.4}").as_str()));
                geo.push_attribute(("y", format!("{gy:.1}").as_str()));
            }
            geo.push_attribute(("relative", "1"));
            geo.push_attribute(("as", "geometry"));
            if points.is_empty() && source_pt.is_none() && target_pt.is_none() {
                w.write_event(Event::Empty(geo))?;
            } else {
                w.write_event(Event::Start(geo))?;
                for (p, which) in [(source_pt, "sourcePoint"), (target_pt, "targetPoint")] {
                    if let Some((jx, jy)) = p {
                        let mut pt = BytesStart::new("mxPoint");
                        pt.push_attribute(("x", format!("{jx:.1}").as_str()));
                        pt.push_attribute(("y", format!("{jy:.1}").as_str()));
                        pt.push_attribute(("as", which));
                        w.write_event(Event::Empty(pt))?;
                    }
                }
                let mut arr = BytesStart::new("Array");
                arr.push_attribute(("as", "points"));
                w.write_event(Event::Start(arr))?;
                for &(wx, wy) in &points {
                    let mut pt = BytesStart::new("mxPoint");
                    pt.push_attribute(("x", format!("{wx:.1}").as_str()));
                    pt.push_attribute(("y", format!("{wy:.1}").as_str()));
                    w.write_event(Event::Empty(pt))?;
                }
                w.write_event(Event::End(BytesEnd::new("Array")))?;
                w.write_event(Event::End(BytesEnd::new("mxGeometry")))?;
            }

            w.write_event(Event::End(BytesEnd::new("mxCell")))?;
        }

        // End labels (a multiplicity, a role): label cells of the stroke that carries the
        // end, at its source (x = -1) or target (x = 1), offset from there to the spot.
        for (end, gx, name) in [(End::Tail, "-1", "from"), (End::Head, "1", "to")] {
            let Some(spot) = annotations.end_labels.get(&(edge_idx, end)) else { continue };
            let stroke = if end == End::Tail { own.iter().position(|s| s.from <= 0.0) } else { own.iter().rposition(|s| s.to >= total) };
            let (Some(k), Some(&at)) = (stroke, if end == End::Tail { path.first() } else { path.last() }) else { continue };
            let parent = if k == main { edge_id.clone() } else { format!("{edge_id}_trunk{k}") };
            let label_color = look.label_color.as_deref().unwrap_or(if theme.edge_label.use_edge_color { look.color.as_str() } else { theme.edge_label.color.as_str() });
            let plate = fills.plate(theme, (spot.cx, spot.cy));
            let on_fill = edge_label_color(theme, &look, plate);
            let label_color = if plate == theme.edge_label.background { label_color } else { &on_fill };
            let style = format!(
                "edgeLabel;html=1;resizable=0;points=[];align=center;verticalAlign=middle;labelBackgroundColor={plate};fontFamily={};fontSize={};fontColor={label_color};",
                look.font.as_deref().unwrap_or(&theme.font.family),
                look.label_size,
            );
            let mut cell = BytesStart::new("mxCell");
            let id = format!("{edge_id}_{name}");
            cell.push_attribute(("id", id.as_str()));
            cell.push_attribute(("value", spot.text.replace('\n', "<br>").as_str()));
            cell.push_attribute(("style", style.as_str()));
            cell.push_attribute(("vertex", "1"));
            cell.push_attribute(("connectable", "0"));
            cell.push_attribute(("parent", parent.as_str()));
            w.write_event(Event::Start(cell))?;
            let mut geo = BytesStart::new("mxGeometry");
            geo.push_attribute(("x", gx));
            geo.push_attribute(("relative", "1"));
            geo.push_attribute(("as", "geometry"));
            w.write_event(Event::Start(geo))?;
            let mut pt = BytesStart::new("mxPoint");
            pt.push_attribute(("x", format!("{:.1}", spot.cx - at.0).as_str()));
            pt.push_attribute(("y", format!("{:.1}", spot.cy - at.1).as_str()));
            pt.push_attribute(("as", "offset"));
            w.write_event(Event::Empty(pt))?;
            w.write_event(Event::End(BytesEnd::new("mxGeometry")))?;
            w.write_event(Event::End(BytesEnd::new("mxCell")))?;
        }

        // A label standing off its line gets a thin leader from the line to its box.
        if let Some(spot) = spot.filter(|s| s.leader && !annotations.folded.contains(&edge_idx)) {
            let (x, y, pw, ph) = spot.rect();
            let (ax, ay) = spot.anchor;
            let (bx, by) = (ax.clamp(x, x + pw), ay.clamp(y, y + ph));
            let label_color = look.label_color.as_deref().unwrap_or(if theme.edge_label.use_edge_color { look.color.as_str() } else { theme.edge_label.color.as_str() });
            let mut cell = BytesStart::new("mxCell");
            let leader_id = format!("{edge_id}_leader");
            cell.push_attribute(("id", leader_id.as_str()));
            cell.push_attribute(("value", ""));
            let style = format!("edgeStyle=none;html=1;endArrow=none;startArrow=none;strokeColor={label_color};strokeWidth=0.6;opacity=80;");
            cell.push_attribute(("style", style.as_str()));
            cell.push_attribute(("edge", "1"));
            cell.push_attribute(("parent", "1"));
            w.write_event(Event::Start(cell))?;
            let mut geo = BytesStart::new("mxGeometry");
            geo.push_attribute(("relative", "1"));
            geo.push_attribute(("as", "geometry"));
            w.write_event(Event::Start(geo))?;
            for (px, py, which) in [(ax, ay, "sourcePoint"), (bx, by, "targetPoint")] {
                let mut pt = BytesStart::new("mxPoint");
                pt.push_attribute(("x", format!("{px:.1}").as_str()));
                pt.push_attribute(("y", format!("{py:.1}").as_str()));
                pt.push_attribute(("as", which));
                w.write_event(Event::Empty(pt))?;
            }
            w.write_event(Event::End(BytesEnd::new("mxGeometry")))?;
            w.write_event(Event::End(BytesEnd::new("mxCell")))?;
        }
    }

    // --- Legend: categories and edge styles used, in a white patch ---------------
    if let Some(l) = frame.as_ref().and_then(|f| f.legend.as_ref()) {
        write_legend(&mut w, theme, tokens, &l.items, l.x, l.y, l.max_w, l.w, l.align)?;
    }
    if let Some((x0, x1, y)) = frame.as_ref().and_then(|f| f.rule) {
        let style = format!("line;strokeWidth=1;strokeColor={};html=1;connectable=0;", theme.title.rule_color);
        write_vertex(&mut w, "diagram_header_rule", "", &style, (x0, y - 1.0, x1 - x0, 2.0))?;
    }

    w.write_event(Event::End(BytesEnd::new("root")))?;
    w.write_event(Event::End(BytesEnd::new("mxGraphModel")))?;
    w.write_event(Event::End(BytesEnd::new("diagram")))?;
    w.write_event(Event::End(BytesEnd::new("mxfile")))?;

    Ok(String::from_utf8(buf)?)
}

/// A plain vertex cell at absolute `(x, y, w, h)`.
/// An invisible, locked cell the size of the canvas, so exports keep the margin.
pub(crate) fn write_canvas_cell<W: std::io::Write>(w: &mut Writer<W>, width: f64, height: f64) -> Result<()> {
    write_vertex(
        w,
        "canvas_frame",
        "",
        "rounded=0;fillColor=none;strokeColor=none;locked=1;movable=0;resizable=0;rotatable=0;deletable=0;editable=0;connectable=0;selectable=0;",
        (0.0, 0.0, width.round(), height.round()),
    )
}

/// A decorative child cell of `parent` at `rect` (relative to it).
/// The rect of a node's cell: its box, or for a fork or join the bar in it, with the box
/// of the label beside the bar (docs section 116).
fn cell_rect(nd: &rdg_graph::NodeData, nl: &rdg_layout::NodeLayout, tokens: &DesignTokens) -> (rdg_layout::NodeLayout, Option<rdg_layout::NodeLayout>) {
    if rdg_layout::marker_shape(&nd.node_type) == Some("bar") {
        rdg_layout::bar_parts(nl, tokens.bar_thickness(), rdg_layout::bar_label_size(nd, tokens))
    } else {
        (nl.clone(), None)
    }
}

fn write_child<W: std::io::Write>(w: &mut Writer<W>, id: &str, value: &str, style: &str, parent: &str, rect: (f64, f64, f64, f64)) -> Result<()> {
    let mut c = BytesStart::new("mxCell");
    c.push_attribute(("id", id));
    c.push_attribute(("value", value));
    c.push_attribute(("style", style));
    c.push_attribute(("vertex", "1"));
    c.push_attribute(("parent", parent));
    w.write_event(Event::Start(c))?;
    let mut g = BytesStart::new("mxGeometry");
    g.push_attribute(("x", format!("{:.0}", rect.0).as_str()));
    g.push_attribute(("y", format!("{:.0}", rect.1).as_str()));
    g.push_attribute(("width", format!("{:.0}", rect.2).as_str()));
    g.push_attribute(("height", format!("{:.0}", rect.3).as_str()));
    g.push_attribute(("as", "geometry"));
    w.write_event(Event::Empty(g))?;
    w.write_event(Event::End(BytesEnd::new("mxCell")))?;
    Ok(())
}

pub(crate) fn write_vertex<W: std::io::Write>(w: &mut Writer<W>, id: &str, value: &str, style: &str, rect: (f64, f64, f64, f64)) -> Result<()> {
    let mut c = BytesStart::new("mxCell");
    c.push_attribute(("id", id));
    c.push_attribute(("value", value));
    c.push_attribute(("style", style));
    c.push_attribute(("vertex", "1"));
    c.push_attribute(("parent", "1"));
    w.write_event(Event::Start(c))?;
    let mut g = BytesStart::new("mxGeometry");
    for (k, v) in [("x", rect.0), ("y", rect.1), ("width", rect.2), ("height", rect.3)] {
        g.push_attribute((k, format!("{v:.1}").as_str()));
    }
    g.push_attribute(("as", "geometry"));
    w.write_event(Event::Empty(g))?;
    w.write_event(Event::End(BytesEnd::new("mxCell")))?;
    Ok(())
}

/// The legend block: a heading, then rows of category swatches and edge-style samples.
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_legend<W: std::io::Write>(
    w: &mut Writer<W>,
    theme: &Theme,
    tokens: &DesignTokens,
    items: &[rdg_render_core::look::LegendItem],
    x0: f64,
    y0: f64,
    max_w: f64,
    block_w: f64,
    align: rdg_render_core::frame::Align,
) -> Result<()> {
    use rdg_render_core::look::{LEGEND_WORD_GAP, LegendItem};
    let f = &theme.font;
    let text_style = |size: f64, color: &str, bold: bool| {
        format!(
            "text;html=1;strokeColor=none;fillColor=none;align=left;verticalAlign=middle;whiteSpace=nowrap;spacing=0;fontFamily={};fontSize={size};fontColor={color};fontStyle={};",
            f.family,
            u8::from(bold)
        )
    };
    let head_h = tokens.line_height(f.group_title_size);
    let head_w = rdg_render_core::look::legend_heading_width(theme, tokens);
    write_vertex(w, "legend_title", "Legend", &text_style(f.group_title_size, &theme.text.primary, true), (align.line_x(x0, block_w, head_w), y0, head_w, head_h))?;
    let row_h = f.edge_label_size * 1.35 + 10.0;
    let mut y = y0 + f.group_title_size * 1.35 + 6.0;
    for (r, row) in rdg_render_core::look::legend_rows(items, theme, tokens, max_w).iter().enumerate() {
        let mut x = align.line_x(x0, block_w, rdg_render_core::look::legend_row_width(row, tokens));
        for (k, (it, width)) in row.iter().enumerate() {
            let id = format!("legend_{r}_{k}");
            let mid = y + row_h / 2.0;
            let (ink_x, ink_w) = it.mark_ink();
            // Where the mark's shape goes for its ink to start at `x`.
            let mx = x - ink_x;
            let label = match it {
                LegendItem::Category { label, fill, fill_opacity, stroke, solid, glyph, diamond, .. } => {
                    if let Some(key) = glyph {
                        // Colours alone would not tell the swatches apart: a small tile
                        // with its glyph, or the glyph in the category's ink.
                        let (ink, gx, gs) = if *solid {
                            let style = format!("rounded=1;absoluteArcSize=1;arcSize=8;fillColor={stroke};strokeColor=none;connectable=0;");
                            write_vertex(w, &format!("{id}_swatch"), "", &style, (mx, mid - 9.0, 18.0, 18.0))?;
                            (theme.canvas.background.as_str(), mx + 3.0, 12.0)
                        } else {
                            (stroke.as_str(), mx, 16.0)
                        };
                        if let Some(uri) = rdg_icons::icon_as_data_uri(key, rdg_icons::IconStyle::Mono(ink)) {
                            let style = format!("shape=image;image={};imageAspect=1;aspect=fixed;fillColor=none;strokeColor=none;connectable=0;", uri.replacen(";base64,", ",", 1));
                            write_vertex(w, &format!("{id}_glyph"), "", &style, (gx, mid - gs / 2.0, gs, gs))?;
                        }
                    } else if *solid {
                        let style = format!("rounded=1;absoluteArcSize=1;arcSize=8;fillColor={stroke};strokeColor=none;connectable=0;");
                        write_vertex(w, &format!("{id}_swatch"), "", &style, (mx, mid - 7.0, 14.0, 14.0))?;
                    } else if *diamond {
                        // The category's nodes are decisions that show no glyph: their shape.
                        let style = format!("rhombus;fillColor={fill};fillOpacity={};strokeColor={stroke};strokeWidth=1.25;connectable=0;", (fill_opacity * 100.0).round());
                        write_vertex(w, &format!("{id}_swatch"), "", &style, (mx, mid - 8.0, 18.0, 16.0))?;
                    } else {
                        let style = format!(
                            "rounded=1;absoluteArcSize=1;arcSize=6;fillColor={fill};fillOpacity={};strokeColor={stroke};strokeWidth=1.25;connectable=0;",
                            (fill_opacity * 100.0).round()
                        );
                        write_vertex(w, &format!("{id}_swatch"), "", &style, (mx, mid - 6.375, 12.75, 12.75))?;
                    }
                    label
                }
                LegendItem::Edge { label, look } => {
                    let dash = style::dash_style(look.dash.as_deref());
                    let style = format!("endArrow=none;html=1;strokeColor={};strokeWidth={};{dash}", look.color, look.width);
                    let mut c = BytesStart::new("mxCell");
                    let sid = format!("{id}_line");
                    c.push_attribute(("id", sid.as_str()));
                    c.push_attribute(("value", ""));
                    c.push_attribute(("style", style.as_str()));
                    c.push_attribute(("edge", "1"));
                    c.push_attribute(("parent", "1"));
                    w.write_event(Event::Start(c))?;
                    let mut g = BytesStart::new("mxGeometry");
                    g.push_attribute(("relative", "1"));
                    g.push_attribute(("as", "geometry"));
                    w.write_event(Event::Start(g))?;
                    for (k2, px) in [("sourcePoint", mx), ("targetPoint", mx + 22.0)] {
                        let mut p = BytesStart::new("mxPoint");
                        p.push_attribute(("x", format!("{px:.1}").as_str()));
                        p.push_attribute(("y", format!("{mid:.1}").as_str()));
                        p.push_attribute(("as", k2));
                        w.write_event(Event::Empty(p))?;
                    }
                    w.write_event(Event::End(BytesEnd::new("mxGeometry")))?;
                    w.write_event(Event::End(BytesEnd::new("mxCell")))?;
                    label
                }
            };
            let word = ink_w + LEGEND_WORD_GAP;
            write_vertex(w, &format!("{id}_label"), label, &text_style(f.edge_label_size, &theme.text.muted, false), (x + word, mid - row_h / 2.0, width - word, row_h))?;
            x += width;
        }
        y += row_h;
    }
    Ok(())
}

/// Writes a small floating filled-circle vertex carrying a flow-sequence number, centered
/// at `(x, y)`. Independent of any edge cell — draw.io has no "detached badge on this edge"
/// primitive, so this is just its own tiny vertex placed where the badge belongs.
#[expect(clippy::too_many_arguments, reason = "a drawing call with its geometry, scale and styles spelled out")]
fn write_step_badge<W: std::io::Write>(
    w: &mut Writer<W>,
    edge_id: &str,
    step: &str,
    x: f64,
    y: f64,
    scale: f64,
    theme: &Theme,
    tokens: &DesignTokens,
) -> Result<()> {
    // A circle, or a pill for a longer step (`16a`); `scale` < 1 for the far-end badge,
    // which is hollow: an echo of the one at the source, not a second step.
    let hollow = scale < 1.0;
    let (bw, bh) = if hollow { rdg_render_core::annotate::end_badge_size(step, tokens) } else { rdg_render_core::annotate::badge_size(step, tokens) };
    let b = &theme.badge;
    let (fill, stroke, text) = if hollow { (theme.canvas.background.as_str(), b.fill.as_str(), b.fill.as_str()) } else { (b.fill.as_str(), "none", b.text.as_str()) };
    let style = format!(
        "rounded=1;arcSize=50;whiteSpace=wrap;html=1;fillColor={fill};strokeColor={stroke};strokeWidth=1.5;fontColor={text};fontSize={};fontStyle=1;fontFamily={};spacing=0;",
        theme.font.badge_size * scale, theme.font.family
    );

    let mut cell = BytesStart::new("mxCell");
    let id = format!("step_{edge_id}");
    cell.push_attribute(("id", id.as_str()));
    cell.push_attribute(("value", step));
    cell.push_attribute(("style", style.as_str()));
    cell.push_attribute(("vertex", "1"));
    cell.push_attribute(("parent", "1"));
    w.write_event(Event::Start(cell))?;

    let mut geo = BytesStart::new("mxGeometry");
    geo.push_attribute(("x", (x - bw / 2.0).round().to_string().as_str()));
    geo.push_attribute(("y", (y - bh / 2.0).round().to_string().as_str()));
    geo.push_attribute(("width", bw.to_string().as_str()));
    geo.push_attribute(("height", bh.to_string().as_str()));
    geo.push_attribute(("as", "geometry"));
    w.write_event(Event::Empty(geo))?;

    w.write_event(Event::End(BytesEnd::new("mxCell")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_and_a_line_on_an_authors_fill_take_their_colours_for_it() {
        // Docs section 417: as in the SVG, the label's plate is the fill and the async
        // line's orange (2.02:1 on it in `dark`) is darkened until it reads 3:1.
        let yaml = "nodes: [{id: a, label: A, type: service}, {id: b, label: B, type: service}]\nedges: [{from: a, to: b, label: emits, edge_style: async}]\n\
                    groups: [{id: g, label: G, nodes: [a, b], fill: '#eef2ff'}]\n";
        let theme = Theme::builtin("dark").unwrap();
        let mut tokens = DesignTokens::default();
        theme.apply_to_tokens(&mut tokens);
        let mut compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        rdg_render_core::look::prepare_graph(&theme, &mut compiled);
        let layout = compute_layout(&compiled, &LayoutConfig { tokens, ..LayoutConfig::default() }).unwrap();
        let plans = rdg_render_core::routing::plan_all_edge_routes(&compiled, &layout, rdg_render_core::routing::RoutingAlgorithm::CornerHeuristic, &tokens, 0.0);
        let xml = render_drawio(&compiled, &layout, &plans, &theme, None, &tokens).unwrap();
        let cell = xml.lines().find(|l| l.contains("id=\"e_a_b\"")).expect("the arrow's cell");
        assert!(cell.contains("labelBackgroundColor=#eef2ff;"), "{cell}");
        assert!(cell.contains("strokeColor=") && !cell.contains(&format!("strokeColor={};", theme.edge_look(Some("async")).color)), "{cell}");
    }

    /// Docs section 434: the key's name, the rules and the outline are the SVG's colours.
    #[test]
    fn a_tables_key_and_rules_have_the_colours_of_the_svg() {
        let mut payload = one_node_payload();
        payload.nodes[0].node_type = "table".into();
        payload.nodes[0].fields = vec!["isbn: TEXT [PK]".into()];
        let theme = rdg_render_core::theme::Theme::builtin("classic").unwrap();
        let mut compiled = build_graph(&payload).unwrap();
        rdg_render_core::look::prepare_graph(&theme, &mut compiled);
        let nd = compiled.graph.node_weights().next().unwrap();
        let look = node_look(&theme, nd).on_fill(&theme, nd, &DesignTokens::default(), None);
        let xml = render(&payload, "classic");
        for part in [format!("font-weight:bold;color:{};", look.key_color()), format!("border-bottom:1px solid {};", look.field_rule_color()), format!("strokeColor={};", look.stroke)] {
            assert!(xml.contains(&part), "no `{part}`");
        }
    }

    #[test]
    fn a_label_in_nested_groups_has_the_colour_behind_it_as_its_background() {
        // Docs section 423: as in the SVG, two of `dark`'s 7 % tints over its canvas.
        let yaml = "nodes: [{id: a, label: A, type: service}, {id: b, label: B, type: service}]\nedges: [{from: a, to: b, label: emits, from_label: one}]\n\
                    groups: [{id: out, label: Out, nodes: [in]}, {id: in, label: In, nodes: [a, b]}]\n";
        let theme = Theme::builtin("dark").unwrap();
        let mut tokens = DesignTokens::default();
        theme.apply_to_tokens(&mut tokens);
        let mut compiled = build_graph(&DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        rdg_render_core::look::prepare_graph(&theme, &mut compiled);
        let layout = compute_layout(&compiled, &LayoutConfig { tokens, ..LayoutConfig::default() }).unwrap();
        let plans = rdg_render_core::routing::plan_all_edge_routes(&compiled, &layout, rdg_render_core::routing::RoutingAlgorithm::CornerHeuristic, &tokens, 0.0);
        let xml = render_drawio(&compiled, &layout, &plans, &theme, None, &tokens).unwrap();
        let tint = rdg_render_core::look::group_look(&theme, &compiled.groups[0]);
        let ch = |hex: &str| [1, 3, 5].map(|i| f64::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap()));
        let over = |b: [f64; 3]| std::array::from_fn(|i| b[i] + (ch(&tint.fill)[i] - b[i]) * tint.fill_opacity);
        let [r, g, b] = over(over(ch(&theme.canvas.background))).map(|v: f64| v.round() as u8);
        for id in ["e_a_b", "e_a_b_from"] {
            let cell = xml.lines().find(|l| l.contains(&format!("id=\"{id}\""))).unwrap_or_else(|| panic!("{id}: {xml}"));
            assert!(cell.contains(&format!("labelBackgroundColor=#{r:02x}{g:02x}{b:02x};")), "{cell}");
        }
    }

    use rdg_graph::build_graph;
    use rdg_layout::{LayoutConfig, compute_layout};
    use rdg_schema::{DiagramPayload, EdgeDef, GroupDef, NodeDef};

    fn one_node_payload() -> DiagramPayload {
        DiagramPayload {
            nodes: vec![NodeDef {
                id: "n1".to_owned(),
                label: "Node 1".to_owned(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn two_node_payload() -> DiagramPayload {
        DiagramPayload {
            nodes: vec![
                NodeDef {
                    id: "n1".to_owned(),
                    label: "Source".to_owned(),
                    node_type: "database".to_owned(),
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
        render_drawio(&compiled, &layout, &edge_plans, &theme, None, &tokens).unwrap()
    }

    #[test]
    fn code_in_a_label_keeps_its_own_spacing() {
        // Docs section 132: each HTML label line reads as its source without the backticks.
        let mut p = two_node_payload();
        p.nodes[0].label = "Schema Parser\n(`serde_yaml`)\n(`petgraph` + FAS)".into();
        p.nodes[1].label = "a `b` c".into();
        let xml = render(&p, "light");
        let lines: Vec<String> = xml
            .split(" value=\"")
            .skip(1)
            .flat_map(|c| {
                let html = c.split('"').next().unwrap_or("").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&");
                html.split("<br/>")
                    .map(|line| {
                        let chars: String = line.split('<').map(|s| s.split_once('>').map_or(s, |(_, t)| t)).collect();
                        chars.split_whitespace().collect::<Vec<_>>().join(" ")
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        for want in ["(serde_yaml)", "a b c", "(petgraph + FAS)"] {
            assert!(lines.iter().any(|l| l == want), "`{want}` is printed as written: {lines:?}");
        }
    }

    #[test]
    fn test_drawio_has_mandatory_root_cells() {
        let xml = render(&one_node_payload(), "standard");
        assert!(xml.contains("<mxCell id=\"0\""));
        assert!(xml.contains("<mxCell id=\"1\" parent=\"0\""));
    }

    #[test]
    fn test_drawio_node_has_vertex_attribute() {
        let xml = render(&one_node_payload(), "standard");
        assert!(xml.contains("vertex=\"1\""));
    }

    #[test]
    fn test_drawio_edge_has_edge_attribute() {
        let xml = render(&two_node_payload(), "standard");
        assert!(xml.contains("edge=\"1\""));
    }

    #[test]
    fn test_drawio_no_vertex_on_edges() {
        let xml = render(&two_node_payload(), "standard");
        // Every "edge=\"1\"" cell must not also declare vertex="1" on the same mxCell.
        for cell in xml.split("<mxCell").skip(1) {
            let header_end = cell.find('>').unwrap_or(cell.len());
            let header = &cell[..header_end];
            if header.contains("edge=\"1\"") {
                assert!(!header.contains("vertex=\"1\""));
            }
        }
    }

    #[test]
    fn test_drawio_dark_mode_canvas_and_edges() {
        let xml = render(&two_node_payload(), "dark");
        let dark = rdg_render_core::theme::Theme::builtin("dark").unwrap();
        assert!(xml.contains(&format!("background=\"{}\"", dark.canvas.background)));
    }

    #[test]
    fn test_drawio_renders_groups_and_semantic_edge_styles() {
        let payload = DiagramPayload {
            groups: vec![GroupDef {
                id: "g1".to_owned(),
                label: "Cluster".to_owned(),
                color: Some("#0284c7".to_owned()),
                nodes: vec!["n1".to_owned(), "n2".to_owned()],
                ..Default::default()
            }],
            nodes: vec![
                NodeDef {
                    id: "n1".to_owned(),
                    label: "A".to_owned(),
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
                edge_style: Some("async".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let xml = render(&payload, "standard");
        assert!(xml.contains("container=1"));
        let light = rdg_render_core::theme::Theme::builtin("light").unwrap();
        let dash = light.edge_look(Some("async")).dash.unwrap();
        assert!(xml.contains(&format!("dashPattern={dash}")));
        // The group keeps its explicit colour.
        assert!(xml.contains("strokeColor=#0284c7"));
    }

    #[test]
    fn test_every_dash_is_in_px_at_any_stroke_width() {
        let node = |id: &str| NodeDef { id: id.to_owned(), label: id.to_owned(), ..Default::default() };
        let edge = |from: &str, to: &str| EdgeDef { from: from.into(), to: to.into(), edge_style: Some("async".to_owned()), ..Default::default() };
        let flow = DiagramPayload {
            groups: vec![GroupDef { id: "g".to_owned(), label: "G".to_owned(), nodes: vec!["a".to_owned(), "b".to_owned()], ..Default::default() }],
            nodes: vec![node("a"), node("b"), node("c")],
            edges: vec![edge("a", "c"), edge("b", "c")],
            ..Default::default()
        };
        let sequence = DiagramPayload { diagram_type: "sequence".to_owned(), nodes: vec![node("a"), node("b")], edges: vec![edge("a", "b")], ..Default::default() };
        for xml in [render(&flow, "standard"), render(&sequence, "standard")] {
            let dashed: Vec<&str> = xml.split("style=\"").skip(1).filter_map(|s| s.split('"').next()).filter(|s| s.contains("dashed=1")).collect();
            assert!(!dashed.is_empty());
            // mxGraph multiplies `dashPattern` by the stroke width unless `fixDash` is set; the SVG does not.
            for style in dashed {
                assert!(style.contains("fixDash=1"), "{style}");
            }
        }
    }

    #[test]
    fn no_lifeline_is_drawn_over_a_dividers_label() {
        let yaml = "participants: [{id: a, label: A}, {id: b, label: B}, {id: c, label: C}]\n\
            sequence:\n\
            - {from: a, to: b, label: ask}\n\
            - divider: later on\n\
            - {from: b, to: c, label: tell}\n";
        let xml = render(&DiagramPayload::from_yaml(yaml).unwrap(), "light");
        let at = |id: &str| xml.find(&format!("id=\"{id}\"")).unwrap_or_else(|| panic!("no cell {id}"));
        let label = at("seq_divider_0_label");
        for id in ["seq_divider_0", "a_lifeline", "b_lifeline", "c_lifeline"] {
            assert!(at(id) < label, "{id} is under the label");
        }
    }

    #[test]
    fn flow_marks_exactly_the_dashed_edges_and_nothing_else_changes() {
        // No legend: its sample lines are not arrows and stay still.
        let yaml = "legend: false\ngroups: [{id: core, label: Core, nodes: [a, b]}]\n\
            nodes: [{id: a, label: A}, {id: b, label: B}, {id: c, label: C}, {id: d, label: D}]\n\
            edges:\n\
            - {from: [a, b], to: c, label: emit, edge_style: async}\n\
            - {from: c, to: d, label: read}\n\
            - {from: d, to: a, edge_style: error}\n";
        let with = |interactive: &str| render(&DiagramPayload::from_yaml(&format!("{interactive}{yaml}")).unwrap(), "light");
        let plain = with("");
        // Highlight and tooltips do not reach the .drawio.
        assert_eq!(with("interactive: true\n"), plain);
        assert!(!plain.contains("flowAnimation"));
        let flow = with("interactive: {flow: true}\n");
        let edges: Vec<&str> = flow.split("<mxCell ").filter(|c| c.contains("edge=\"1\"")).filter_map(|c| c.split("style=\"").nth(1)?.split('"').next()).collect();
        let dashed = edges.iter().filter(|s| s.contains("dashed=1")).count();
        assert!(dashed >= 3, "{edges:?}");
        for s in &edges {
            assert_eq!(s.contains("dashed=1"), s.contains("flowAnimation=1;"), "{s}");
        }
    }

    #[test]
    fn a_notes_text_box_stops_before_its_fold() {
        let yaml = "participants: [{id: a, label: A}, {id: b, label: B}]\n\
            sequence: [{from: a, to: b, label: ask}, {note: deduplicated for 5 min, over: b}]\n";
        let out = render(&DiagramPayload::from_yaml(yaml).unwrap(), "light");
        let style = out.split("shape=note;").nth(1).and_then(|s| s.split('"').next()).expect("a note");
        let num = |key: &str| style.split(';').find_map(|kv| kv.strip_prefix(key)).unwrap_or_else(|| panic!("no {key} in {style}")).parse::<f64>().unwrap();
        assert!(num("spacingRight=") >= num("size=") + 4.0, "{style}");
    }

    #[test]
    fn flow_marks_exactly_the_dashed_messages_of_a_sequence_diagram() {
        // An async message is solid in a sequence diagram (docs section 87), so a dashed
        // `auth` message stands beside it: two of the four messages are dashed.
        let yaml = "participants: [{id: a, label: A}, {id: b, label: B}]\n\
            sequence:\n\
            - {from: a, to: b, label: ask}\n\
            - {from: b, to: a, label: answer, style: reply}\n\
            - {from: a, to: b, label: ping, style: async}\n\
            - {from: a, to: b, label: token, style: auth}\n";
        let with = |interactive: &str| render(&DiagramPayload::from_yaml(&format!("{interactive}{yaml}")).unwrap(), "light");
        let plain = with("");
        assert_eq!(with("interactive: true\n"), plain);
        let flow = with("interactive: {flow: true}\n");
        let cells: Vec<&str> = flow.split("<mxCell ").filter(|c| c.contains("edge=\"1\"")).collect();
        let style = |c: &str| c.split("style=\"").nth(1).and_then(|s| s.split('"').next()).unwrap_or("").to_string();
        let messages: Vec<String> = cells.iter().filter(|c| c.contains("id=\"msg_")).map(|c| style(c)).collect();
        assert_eq!(messages.len(), 4);
        assert_eq!(messages.iter().filter(|s| s.contains("flowAnimation=1;")).count(), 2, "{messages:?}");
        for s in &messages {
            assert_eq!(s.contains("dashed=1"), s.contains("flowAnimation=1;"), "{s}");
        }
        // Nothing but the messages marches (lifelines are dashed too).
        assert_eq!(flow.matches("flowAnimation").count(), 2);
        assert_eq!(flow.replace("flowAnimation=1;", ""), plain);
    }

    #[test]
    fn test_composition_edge_is_theme_aware() {
        let payload = DiagramPayload {
            nodes: vec![
                NodeDef {
                    id: "n1".to_owned(),
                    label: "A".to_owned(),
                    node_type: "class".to_owned(),
                    ..Default::default()
                },
                NodeDef {
                    id: "n2".to_owned(),
                    label: "B".to_owned(),
                    node_type: "class".to_owned(),
                    ..Default::default()
                },
            ],
            edges: vec![EdgeDef {
                from: "n1".to_owned().into(),
                to: "n2".to_owned().into(),
                edge_style: Some("composition".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let light = render(&payload, "standard");
        let dark = render(&payload, "dark");
        assert!(light.contains("startArrow=diamond;startFill=1"));
        let (lt, dt) = (
            rdg_render_core::theme::Theme::builtin("light").unwrap(),
            rdg_render_core::theme::Theme::builtin("dark").unwrap(),
        );
        assert!(light.contains(&format!("strokeColor={}", lt.edge.color)));
        assert!(dark.contains(&format!("strokeColor={}", dt.edge.color)));
        assert_ne!(lt.edge.color, dt.edge.color);
    }

    // -----------------------------------------------------------------------
    // Phase G: edge cases + Phase F feature coverage
    // -----------------------------------------------------------------------

    #[test]
    fn test_unicode_edge_and_node_labels_produce_valid_escaped_xml() {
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
        // quick-xml must have escaped the raw "<script>" and "&" rather than passing them
        // through unescaped (which would produce invalid/unsafe XML).
        assert!(!xml.contains("<script>"));
        assert!(xml.contains("支付服务"));
        assert!(xml.contains("é") && xml.contains("ü"));
    }

    #[test]
    fn test_style_extra_appears_verbatim_in_node_and_edge_style() {
        let payload = DiagramPayload {
            nodes: vec![
                NodeDef {
                    id: "n1".to_owned(),
                    label: "A".to_owned(),
                    style_extra: Some("opacity=42;".to_owned()),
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
                style_extra: Some("curved=1;".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let xml = render(&payload, "standard");
        assert!(xml.contains("opacity=42;"));
        assert!(xml.contains("curved=1;"));
    }

    #[test]
    fn a_one_colour_icon_in_a_dark_card_has_no_plate_and_a_dark_logo_a_disc() {
        // Docs section 420, as in the SVG.
        let payload = DiagramPayload::from_yaml("diagram_type: flowchart\nnodes: [{id: a, title: Ann, type: user}, {id: k, title: events, type: service, icon: kafka}, {id: t, title: web, type: service, icon: typescript}]\n").unwrap();
        let xml = render(&payload, "dark");
        assert_eq!(xml.matches("background-color:#e2e8f0;border-radius:12px;padding:4px;").count(), 1, "{xml}");
        assert_eq!(xml.matches("background-color:").count(), 1, "one plate, under kafka's near-black mark: {xml}");
        let person = rdg_icons::icon_as_data_uri("user", rdg_icons::IconStyle::Mono("#f8fafc")).unwrap();
        assert!(xml.contains(&person), "the person in the title's ink: {xml}");
    }

    #[test]
    fn a_rows_tile_and_logo_cells_start_their_titles_on_one_line() {
        // Docs section 438: the cell's top plus its label's inset, for a tile and a logo.
        let payload = DiagramPayload::from_yaml("groups: [{id: g, label: G, nodes: [files, orders]}]\nnodes: [{id: files, type: storage}, {id: orders, type: database, db_type: elasticsearch}]\n").unwrap();
        let xml = render(&payload, "light");
        assert!(xml.contains("id=\"files_tile\"") && !xml.contains("id=\"orders_tile\""), "a tile and a bare logo: {xml}");
        let [files, orders] = ["files", "orders"].map(|id| {
            let cell = xml.split_once(&format!("<mxCell id=\"{id}\"")).unwrap().1;
            let num = |from: &str, end: char| cell.split_once(from).unwrap().1.split_once(end).unwrap().0.parse::<f64>().unwrap();
            num("spacingTop=", ';') + num(" y=\"", '"')
        });
        assert_eq!(files, orders, "{xml}");
    }

    #[test]
    fn test_architecture_components_are_tile_cells() {
        let payload = DiagramPayload::from_yaml("nodes: [{id: api, title: orders-api, type: service, language: go}]\n").unwrap();
        let xml = render(&payload, "standard");
        assert!(xml.contains("id=\"api_tile\"") && xml.contains("id=\"api_glyph\"") && xml.contains("id=\"api_badge\""), "{xml}");
        assert!(xml.contains("fillColor=#059669;strokeColor=none"), "the tile is the category colour");
        // On the dark canvas the badge disc is the theme's light plate, not the canvas.
        let dark = render(&payload, "dark");
        assert!(dark.contains("ellipse;fillColor=#e2e8f0;"), "{dark}");
    }

    #[test]
    fn a_fork_is_a_filled_bar_cell_and_a_history_a_ring_with_its_letter() {
        let payload = DiagramPayload::from_yaml(
            "diagram_type: state\nnodes: [{id: f, label: Split, type: fork}, {id: a, type: state}, {id: b, type: state}, {id: h, type: history}, {id: d, type: deep_history}]\n\
             edges: [{from: f, to: a}, {from: f, to: b}, {from: a, to: h}, {from: b, to: d}]\n",
        )
        .unwrap();
        let xml = render(&payload, "standard");
        // Every cell parses; collect (value, style) by id.
        let mut cells = std::collections::HashMap::new();
        let mut reader = quick_xml::Reader::from_str(&xml);
        loop {
            match reader.read_event().expect("well-formed draw.io XML") {
                Event::Eof => break,
                Event::Start(e) | Event::Empty(e) if e.name().as_ref() == b"mxCell" => {
                    let attr = |k: &[u8]| e.try_get_attribute(k).unwrap().map(|a| a.unescape_value().unwrap().into_owned());
                    if let Some(id) = attr(b"id") {
                        cells.insert(id, (attr(b"value").unwrap_or_default(), attr(b"style").unwrap_or_default()));
                    }
                }
                _ => {}
            }
        }
        let (value, style) = &cells["f"];
        assert!(value.is_empty(), "the bar cell has no value: {value}");
        assert!(style.starts_with("rounded=1;arcSize=50;fillColor=") && style.contains("strokeColor=none"), "{style}");
        // Its label is a text cell beside it (docs section 116).
        let (value, style) = cells.get("f_label").unwrap_or_else(|| panic!("the fork's label has a cell: {xml}"));
        assert!(value.contains("Split") && style.starts_with("text;"), "{value} {style}");
        assert_eq!(cells["h_mark"].0, "H");
        assert_eq!(cells["d_mark"].0, "H*");
        assert!(cells["h_mark"].1.starts_with("ellipse;") && cells["h_mark"].1.contains("fillColor=none"), "{}", cells["h_mark"].1);
    }

    #[test]
    fn a_decision_in_an_architecture_diagram_stays_a_diamond_and_its_terminals_markers() {
        let payload = DiagramPayload::from_yaml(
            "nodes: [{id: s, type: start}, {id: q, type: queue}, {id: db, type: database}, {id: api, type: service}, {id: fn, type: function}, \
             {id: st, type: storage}, {id: web, type: client}, {id: w, type: service}, {id: gate, label: Approved?, type: decision}, {id: e, type: end}]\n\
             edges: [{from: s, to: web}, {from: web, to: api}, {from: api, to: gate}, {from: gate, to: w}, {from: w, to: e}]\n",
        )
        .unwrap();
        assert_eq!(payload.resolved_diagram_type(), "architecture");
        let xml = render(&payload, "light");
        let style = |id: &str| {
            let cell = xml.split(&format!("<mxCell id=\"{id}\"")).nth(1).unwrap_or_else(|| panic!("no cell {id}: {xml}"));
            cell.split("style=\"").nth(1).and_then(|s| s.split('"').next()).unwrap_or_default().to_string()
        };
        assert!(style("gate").starts_with("rhombus;"), "{}", style("gate"));
        assert!(style("s_mark").starts_with("ellipse;") && style("e_mark").starts_with("shape=endState;"), "{xml}");
        assert!(xml.contains("<mxCell id=\"api_tile\""), "the components are tiles: {xml}");
    }

    #[test]
    fn an_arrow_leaves_an_unnamed_marker_from_its_cells_edge() {
        // Docs section 418: the bottom of an unnamed start dot or choice (their cells are as
        // high as the marks) is where its arrow starts; a named choice's starts under the name.
        let yaml = "diagram_type: state\nnodes: [{id: s, type: start}, {id: c, type: choice}, {id: b, label: Paid, type: state}, {id: n, label: Named, type: choice}, {id: d, label: Done, type: state}]\n\
                    edges: [{from: s, to: c}, {from: c, to: b}, {from: n, to: d}]\n";
        let xml = render(&DiagramPayload::from_yaml(yaml).unwrap(), "light");
        let exit = |id: &str| -> f64 {
            let cell = xml.split(&format!("<mxCell id=\"{id}\"")).nth(1).unwrap_or_else(|| panic!("no cell {id}: {xml}"));
            cell.split("exitY=").nth(1).and_then(|s| s.split(';').next()).unwrap().parse().unwrap()
        };
        assert_eq!((exit("e_s_c"), exit("e_c_b")), (1.0, 1.0));
        assert!(exit("e_n_d") > 1.0, "{xml}");
    }

    #[test]
    fn an_arrow_ends_on_a_logos_ink_and_not_on_its_square() {
        // Docs section 419: the logo is a disc of radius 12 in the middle of its 48 px square,
        // which starts 8 px down the cell. An arrow from above ends 20 px down, on the disc.
        rdg_icons::register_icon("disc", r#"<svg viewBox="0 0 48 48"><circle cx="24" cy="24" r="12"/></svg>"#).unwrap();
        let yaml = "nodes: [{id: a, label: a, type: service}, {id: b, label: b, type: database, icon: disc, display: icon}]\nedges: [{from: a, to: b}]\n";
        let xml = render(&DiagramPayload::from_yaml(yaml).unwrap(), "light");
        let number = |cell: &str, key: &str| -> f64 {
            let after = xml.split(&format!("<mxCell id=\"{cell}\"")).nth(1).and_then(|s| s.split(key).nth(1)).unwrap_or_else(|| panic!("no {key} in {cell}: {xml}"));
            after.split([';', '"']).next().unwrap().parse().unwrap()
        };
        let down = number("e_a_b", "entryY=") * number("b", " height=\"");
        assert!((down - 20.0).abs() < 0.1 && number("e_a_b", "entryX=") == 0.5, "the arrow ends {down:.1} px down the cell\n{xml}");
    }

    #[test]
    fn a_logo_on_a_solid_square_is_an_image_with_a_tiles_corners() {
        // Docs section 435: the corners are cut in the image. Redis has a shape of its own.
        let yaml = "nodes: [{id: d, label: d, type: database, icon: dynamodb, display: icon}, {id: r, label: r, type: database, icon: redis, display: icon}]\n";
        let xml = render(&DiagramPayload::from_yaml(yaml).unwrap(), "light");
        let image = |doc: Option<String>| rdg_icons::data_uri(&doc.unwrap()).replacen(";base64,", ",", 1);
        let color = rdg_icons::IconStyle::Color;
        assert!(xml.contains(&image(rdg_icons::logo_document("dynamodb", color, 10.0 / 44.0))), "{xml}");
        assert!(!xml.contains(&image(rdg_icons::icon_document("dynamodb", color))), "{xml}");
        assert!(xml.contains(&image(rdg_icons::icon_document("redis", color))), "{xml}");
    }

    #[test]
    fn test_class_preset_resolution_reflected_in_rendered_style() {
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
        assert!(xml.contains("strokeColor=#ef4444"));
    }

    #[test]
    fn test_link_wraps_node_in_user_object() {
        let payload = DiagramPayload {
            nodes: vec![NodeDef {
                id: "n1".to_owned(),
                label: "A".to_owned(),
                link: Some("https://example.com".to_owned()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let xml = render(&payload, "standard");
        assert!(xml.contains("<UserObject"));
        assert!(xml.contains("link=\"https://example.com\""));
        // The id/value move up to UserObject — the inner mxCell must not duplicate them.
        assert!(!xml.contains("<mxCell id=\"n1\""));
    }

    #[test]
    fn test_numbered_edges_render_step_badges() {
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
        assert!(xml.contains("value=\"1\""));
        assert!(xml.contains("id=\"step_"));
    }

    #[test]
    fn a_long_numbered_arrow_has_a_hollow_badge_before_its_head() {
        let yaml = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/ci_pipeline_retries/ci_pipeline_retries.yaml")).unwrap();
        let xml = render(&DiagramPayload::from_yaml(&yaml).unwrap(), "standard");
        // The source badge has no stroke; the far-end one is a ring of the badge colour.
        assert!(xml.contains("strokeColor=none;strokeWidth=1.5"));
        let end = xml.split("id=\"step_").filter(|c| c.contains("_end\"")).count();
        assert!(end >= 2, "{end} end badges");
        assert!(xml.split("id=\"step_").filter(|c| c.contains("_end\"")).all(|c| !c.contains("strokeColor=none")));
    }

    #[test]
    fn one_ink_flowchart_legend_draws_other_as_its_decisions_diamond() {
        let yaml = "diagram_type: flowchart\nnodes: [{id: k, title: Run KYC, type: service}, {id: d, title: Identity verified?, type: decision}]\nedges: [{from: k, to: d}, {from: d, to: k, edge_style: error}]\n";
        let xml = render(&DiagramPayload::from_yaml(yaml).unwrap(), "mono-light");
        assert!(xml.contains("id=\"legend_0_0_glyph\""), "Backend's swatch is its glyph: {xml}");
        assert!(xml.contains("style=\"rhombus;fillColor=#ffffff"), "Other's swatch is a diamond: {xml}");
    }

    #[test]
    fn a_legends_heading_marks_and_words_stand_on_the_same_lines_as_in_the_svg() {
        let yaml = "nodes: [{id: web, title: Web, type: client}, {id: q, title: events, type: queue, display: tile}]\nedges: [{from: web, to: q, edge_style: async}]\n";
        for theme in ["light", "classic"] {
            let xml = render(&DiagramPayload::from_yaml(yaml).unwrap(), theme);
            let cell = |id: &str| &xml[xml.find(&format!("id=\"{id}\"")).unwrap_or_else(|| panic!("{theme}: no {id}: {xml}"))..];
            let num = |id: &str, k: &str| -> f64 { cell(id).split_once(&format!(" {k}=\"")).unwrap().1.split('"').next().unwrap().parse().unwrap() };
            let left = num("legend_title", "x");
            let stroke = if theme == "classic" { 0.625 } else { 0.0 };
            assert!((num("legend_0_0_swatch", "x") - stroke - left).abs() < 0.1, "{theme}: the first mark under the heading");
            let end = num("legend_0_0_swatch", "x") + num("legend_0_0_swatch", "width") + stroke;
            assert!((num("legend_0_0_label", "x") - end - 8.0).abs() < 0.2, "{theme}: a swatch's word");
            assert!((num("legend_0_2_label", "x") - num("legend_0_2_line", "x") - 30.0).abs() < 0.2, "{theme}: a line's word");
            // draw.io sets text 2 px inside its cell unless told not to.
            for id in ["legend_title", "legend_0_0_label"] {
                assert!(cell(id).split("</mxCell>").next().unwrap().contains("spacing=0;"), "{theme}: {id}");
            }
        }
    }

    #[test]
    fn plain_arrows_are_named_in_the_legend_after_the_categories() {
        let payload = DiagramPayload::from_yaml(
            "nodes: [{id: web, title: Web, type: client}, {id: api, title: orders-api, type: service}, {id: q, title: events, type: queue, display: tile}]\n\
             edges: [{from: web, to: api}, {from: api, to: q, edge_style: async}]\n",
        )
        .unwrap();
        let xml = render(&payload, "light");
        let at = |s: &str| xml.find(&format!("value=\"{s}\"")).unwrap_or_else(|| panic!("no legend entry `{s}`: {xml}"));
        assert!(at("Messaging") < at("Call / request") && at("Call / request") < at("Async / event"), "categories, then the plain arrow, then the styles");
    }

    #[test]
    fn an_arrows_corners_have_the_radius_of_the_svg() {
        // Docs section 430: an L between two nodes far apart takes the full 14 px, which
        // draw.io's `arcSize` states as a diameter; its own default is 20.
        let payload = DiagramPayload::from_yaml("direction: LR\nnodes: [{id: a, title: A}, {id: b, title: B}, {id: c, title: C}, {id: d, title: D}]\nedges: [{from: a, to: b}, {from: a, to: c}, {from: a, to: d}]\n").unwrap();
        let xml = render(&payload, "light");
        assert!(xml.contains("arcSize=28.0;"), "{xml}");
    }

    #[test]
    fn a_line_drawn_its_own_way_is_in_the_legend_after_the_styles() {
        let payload = DiagramPayload::from_yaml(
            "nodes: [{id: web, title: Web, type: client}, {id: api, title: orders-api, type: service}, {id: q, title: events, type: queue, display: tile}]\n\
             edges: [{from: web, to: api}, {from: api, to: q, edge_style: async}, {from: q, to: web, line_style: dotted}, {from: web, to: q, edge_style: async, line_style: dashed}, {from: q, to: api, line_style: solid}]\n",
        )
        .unwrap();
        let xml = render(&payload, "light");
        let at = |s: &str| xml.find(&format!("value=\"{s}\"")).unwrap_or_else(|| panic!("no legend entry `{s}`: {xml}"));
        assert!(at("Async / event") < at("Dotted line"), "the dotted line after the styles");
        // Its sample, the line cell just before it, is dotted; the arrows repeating a
        // style's or the plain line add nothing.
        let sample = &xml[xml[..at("Dotted line")].rfind("_line\"").expect("a sample line")..at("Dotted line")];
        assert!(sample.contains("dashPattern=2 3"), "{sample}");
        assert_eq!(xml.matches("value=\"Dotted line\"").count(), 1);
        assert!(!xml.contains("value=\"Dashed line\""), "{xml}");
    }

    #[test]
    fn test_unnumbered_diagram_has_no_step_badges() {
        let xml = render(&two_node_payload(), "standard");
        assert!(!xml.contains("id=\"step_"));
    }
}
