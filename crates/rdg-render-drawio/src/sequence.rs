//! draw.io sequence diagram rendering: participant groups, fragments (`umlFrame`),
//! dividers, lifelines, activation bars, messages, notes and participant boxes (or
//! `umlActor` figures), from the geometry `rdg_layout`'s sequence layout computed.

use anyhow::Result;
use quick_xml::{
    Writer,
    events::{BytesDecl, BytesEnd, BytesStart, Event},
};
use std::io::Cursor;

use rdg_graph::CompiledGraph;
use rdg_layout::{DesignTokens, LayoutResult, SequenceLayoutInfo};

use crate::html::format_html_label_with_details;
use crate::style::{dash_style, edge_style, node_style};
use crate::{write_legend, write_vertex};
use rdg_layout::{actor_figure_h, message_label_lines};
use rdg_render_core::look::{group_look, node_look};
use rdg_render_core::theme::{Theme, tint_over};

pub fn render_sequence_drawio(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    seq: &SequenceLayoutInfo,
    theme: &Theme,
    background: Option<&str>,
    tokens: &DesignTokens,
) -> Result<String> {
    let theme = &theme.for_sequence();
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

    // Mandatory stub cells
    let mut cell0 = BytesStart::new("mxCell");
    cell0.push_attribute(("id", "0"));
    w.write_event(Event::Empty(cell0))?;

    let mut cell1 = BytesStart::new("mxCell");
    cell1.push_attribute(("id", "1"));
    cell1.push_attribute(("parent", "0"));
    w.write_event(Event::Empty(cell1))?;

    // Title / Description
    if let Some(title) = &compiled.title {
        let f = &theme.font;
        let title_html = format!(
            "<b><font style=\"font-size:{}px;color:{};\">{title}</font></b>{}",
            f.title_size,
            theme.title.color,
            compiled.description.as_deref().map_or(String::new(), |desc| format!(
                "<br/><font style=\"font-size:{}px;color:{};\">{desc}</font>",
                f.description_size, theme.title.description_color
            ))
        );
        let title_style_owned = format!(
            "text;html=1;strokeColor=none;fillColor=none;align=left;verticalAlign=top;rounded=0;whiteSpace=nowrap;fontFamily={};",
            f.family
        );
        let title_style = title_style_owned.as_str();
        let mut t_cell = BytesStart::new("mxCell");
        t_cell.push_attribute(("id", "diagram_title_header"));
        t_cell.push_attribute(("value", title_html.as_str()));
        t_cell.push_attribute(("style", title_style));
        t_cell.push_attribute(("vertex", "1"));
        t_cell.push_attribute(("parent", "1"));
        w.write_event(Event::Start(t_cell))?;

        let mut t_geo = BytesStart::new("mxGeometry");
        t_geo.push_attribute(("x", "24"));
        t_geo.push_attribute(("y", "12"));
        t_geo.push_attribute(("width", format!("{:.0}", tokens.text_width(title, f.title_size, true)).as_str()));
        t_geo.push_attribute(("height", format!("{:.0}", tokens.title_band_for(compiled.description.is_some())).as_str()));
        t_geo.push_attribute(("as", "geometry"));
        w.write_event(Event::Empty(t_geo))?;
        w.write_event(Event::End(BytesEnd::new("mxCell")))?;
    }

    let st = &theme.sequence;
    let f = &theme.font;
    // The canvas, the legend's place and the header rule: shared with the SVG renderer.
    let frame = rdg_render_core::frame::sequence_frame(compiled, layout, seq, theme, tokens);
    crate::write_canvas_cell(&mut w, frame.canvas_w, frame.canvas_h)?;
    if let Some((x0, x1, y)) = frame.rule {
        let style = format!("line;strokeWidth=1;strokeColor={};html=1;connectable=0;", theme.title.rule_color);
        write_vertex(&mut w, "diagram_header_rule", "", &style, (x0, y - 1.0, x1 - x0, 2.0))?;
    }
    let lbl = f.edge_label_size;
    let lh = tokens.line_height(lbl);
    let bg = bg_color.to_string();
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let text_style = |color: &str, size: f64, bold: bool, align: &str| {
        format!(
            "text;html=1;strokeColor=none;fillColor=none;align={align};verticalAlign=middle;whiteSpace=nowrap;fontFamily={};fontSize={size};fontColor={color};fontStyle={};",
            f.family,
            u8::from(bold)
        )
    };

    // Participant groups.
    let backdrops = rdg_render_core::look::fill_backdrops(theme, compiled);
    let fills = rdg_render_core::surface::Fills::for_sequence(theme, compiled, seq);
    for g in &seq.groups {
        let gl = group_look(theme, &compiled.groups[g.group]).on_fill(theme, &compiled.groups[g.group], backdrops[g.group].as_deref());
        let style = format!(
            "rounded=1;absoluteArcSize=1;arcSize={};html=1;whiteSpace=wrap;fillColor={};fillOpacity={};strokeColor={};strokeWidth={};{}verticalAlign=top;align=left;spacingLeft={};spacingTop={};fontFamily={};fontSize={};fontColor={};fontStyle={};connectable=0;",
            2.0 * gl.corner_radius,
            gl.fill,
            (gl.fill_opacity * 100.0).round(),
            gl.stroke,
            gl.stroke_width,
            dash_style(gl.dash.as_deref()),
            tokens.px(1.0),
            tokens.px(0.5),
            f.family,
            f.group_title_size,
            gl.title_color,
            u8::from(gl.title_bold)
        );
        write_vertex(&mut w, &format!("seq_group_{}", g.group), &esc(&gl.title), &style, (g.x, g.y, g.w, g.h))?;
    }

    // Fragments: a frame with the keyword in its tab, the guard beside it.
    let fs = &st.fragment;
    for (i, fr) in seq.fragments.iter().enumerate() {
        let tab_w = tokens.text_width(&fr.kind, lbl, true) + tokens.px(2.0);
        let style = format!(
            "shape=umlFrame;whiteSpace=wrap;html=1;pointerEvents=0;width={tab_w:.0};height={:.0};fillColor={};strokeColor={};strokeWidth={};fontFamily={};fontSize={lbl};fontColor={};fontStyle=1;align=left;verticalAlign=top;spacingLeft={};spacingTop=-1;connectable=0;",
            fr.tab_h, fs.tab_fill, fs.stroke, fs.width, f.family, fs.tab_text, tokens.px(0.5)
        );
        write_vertex(&mut w, &format!("seq_frag_{i}"), &esc(&fr.kind), &style, (fr.x, fr.y, fr.w, fr.h))?;
        for (j, (sy, _, _)) in fr.separators.iter().enumerate() {
            let style = format!("endArrow=none;html=1;strokeColor={};strokeWidth={};{}", fs.stroke, fs.width, dash_style(Some(&fs.separator_dash)));
            write_line(&mut w, &format!("seq_frag_{i}_sep_{j}"), "", &style, &[(fr.x, *sy), (fr.x + fr.w, *sy)], None)?;
        }
    }

    // Divider rules.
    for (i, d) in seq.dividers.iter().enumerate() {
        let ds = &st.divider;
        let cy = d.y + lh / 2.0;
        let style = format!("endArrow=none;html=1;strokeColor={};strokeWidth={};{}", ds.color, ds.width, dash_style(ds.dash.as_deref()));
        write_line(&mut w, &format!("seq_divider_{i}"), "", &style, &[(seq.min_x, cy), (seq.max_x, cy)], None)?;
    }

    // Lifelines (a destroyed one ends in an ✕); a participant's later stretches, after a
    // branch that destroyed it, take ids `_2`, `_3`, ….
    let ls = &st.lifeline;
    for (i, l) in seq.lifelines.iter().enumerate() {
        let id = &compiled.graph[l.node].id;
        let before = seq.lifelines[..i].iter().filter(|p| p.node == l.node).count();
        let suffix = if before == 0 { String::new() } else { format!("_{}", before + 1) };
        let style = format!("endArrow=none;html=1;strokeColor={};strokeWidth={};{}", ls.color, ls.width, dash_style(ls.dash.as_deref()));
        write_line(&mut w, &format!("{id}_lifeline{suffix}"), "", &style, &[(l.x, l.y0), (l.x, l.y1)], None)?;
        if l.destroyed {
            let s = tokens.px(2.0);
            let style = format!("shape=umlDestroy;html=1;strokeWidth=2;strokeColor={};", theme.text.primary);
            write_vertex(&mut w, &format!("{id}_destroy{suffix}"), "", &style, (l.x - s / 2.0, l.y1 - s / 2.0, s, s))?;
        }
    }

    // Activation bars.
    for (i, a) in seq.activations.iter().enumerate() {
        let cat = node_look(theme, &compiled.graph[a.node]).stroke;
        let stroke = if st.activation.category_stroke { cat.clone() } else { st.activation.stroke.clone() };
        // A solid tint over the canvas, so the bar hides the lifeline under it.
        let fill = if st.activation.fill == "@category" { tint_over(&cat, 0.28, &bg) } else { st.activation.fill.clone() };
        let style = format!("rounded=0;html=1;fillColor={fill};strokeColor={stroke};strokeWidth=1.25;connectable=0;");
        write_vertex(&mut w, &format!("seq_activation_{i}"), "", &style, (a.x, a.y0, a.width, a.y1 - a.y0))?;
    }

    // Divider labels, after the lifelines and bars: a lifeline through the middle would
    // strike through the words.
    for (i, d) in seq.dividers.iter().enumerate().filter(|(_, d)| !d.label.is_empty()) {
        let ds = &st.divider;
        let tw = tokens.text_width(&d.label, lbl, false) + tokens.px(2.0);
        let style = format!(
            "rounded=1;arcSize=50;html=1;whiteSpace=nowrap;fillColor={bg};strokeColor={};strokeWidth={};fontFamily={};fontSize={lbl};fontColor={};align=center;verticalAlign=middle;",
            ds.color, ds.width, f.family, theme.text.muted
        );
        write_vertex(&mut w, &format!("seq_divider_{i}_label"), &esc(&d.label), &style, ((seq.min_x + seq.max_x - tw) / 2.0, d.y, tw, lh))?;
    }

    // Fragment guards, after the lifelines and bars so they draw over them, on the label
    // background as message labels are (the layout set them clear of the bars). The cells
    // keep their old offsets from the text x: the tab guard's a quarter unit left of it.
    for (i, fr) in seq.fragments.iter().enumerate() {
        let tab = fr.label.as_ref().map(|g| (format!("seq_frag_{i}_guard"), g, (fr.label_x - tokens.px(0.25), fr.y, fr.tab_h)));
        let seps = fr.separators.iter().enumerate().filter_map(|(j, (sy, g, x))| g.as_ref().map(|g| (format!("seq_frag_{i}_sep_{j}_guard"), g, (*x, *sy + 1.0, lh))));
        for (id, g, (x, y, h)) in tab.into_iter().chain(seps) {
            let text = format!("[{g}]");
            let tw = tokens.text_width(&text, lbl, false) + 4.0;
            let (plate, ink) = fills.guard(theme, (x + tw / 2.0, y + h / 2.0));
            let guard_style = format!("{}labelBackgroundColor={plate};", text_style(&ink, lbl, false, "left"));
            write_vertex(&mut w, &id, &esc(&text), &guard_style, (x, y, tw, h))?;
        }
    }

    // Messages, their labels above the arrow (right of a self-call's loop).
    for msg in &seq.messages {
        let ed = &compiled.graph[msg.edge_idx];
        let (mut look, plate, ink) = fills.message(theme, ed, msg, tokens);
        look.label_color = Some(ink);
        let lines = message_label_lines(compiled, msg.edge_idx);
        let value = lines.iter().map(|l| esc(l)).collect::<Vec<_>>().join("<br/>");
        let label_w = tokens.widest(&lines, lbl, false);
        let label_h = lines.len() as f64 * lh;
        let mut style = format!("{}rounded=0;edgeStyle=none;jumpStyle=none;", edge_style(theme, &look, theme.edge.line_jumps, &plate));
        // Flow (docs sections 302 and 304): a dashed message marches from sender to receiver.
        if compiled.interactive.flow && look.dash.is_some() {
            style.push_str("flowAnimation=1;");
        }
        let id = format!("msg_{}", msg.edge_idx.index());
        if msg.is_self_call {
            let right = msg.from_x.max(msg.to_x) + msg.loop_w;
            let pts = [(msg.from_x, msg.y), (right, msg.y), (right, msg.y + msg.loop_h), (msg.to_x, msg.y + msg.loop_h)];
            // draw.io anchors an edge label at the path's middle (here, on the loop's
            // right side), so shift it right by half its width.
            let (l1, l2, l3) = (right - msg.from_x, msg.loop_h, right - msg.to_x);
            let half = (l1 + l2 + l3) / 2.0;
            let mid_y = if half <= l1 { msg.y } else if half <= l1 + l2 { msg.y + (half - l1) } else { msg.y + msg.loop_h };
            let mid_x = if half <= l1 { msg.from_x + half } else if half <= l1 + l2 { right } else { right - (half - l1 - l2) };
            let want = (right + tokens.px(0.75) + label_w / 2.0, msg.y + msg.loop_h / 2.0);
            write_line(&mut w, &id, &value, &format!("{style}align=center;"), &pts, Some((want.0 - mid_x, want.1 - mid_y)))?;
        } else {
            // draw.io anchors the label at the arrow's middle; the layout may have moved it.
            let offset = (!lines.is_empty()).then_some((msg.label_x - (msg.from_x + msg.to_x) / 2.0, -(label_h / 2.0 + tokens.px(0.5))));
            write_line(&mut w, &id, &value, &style, &[(msg.from_x, msg.y), (msg.to_x, msg.y)], offset)?;
        }
    }

    // Notes.
    for (i, n) in seq.notes.iter().enumerate() {
        let (fill, stroke, text) = st.note.colours(&n.kind);
        let style = format!(
            "shape=note;size={};html=1;whiteSpace=wrap;fillColor={};strokeColor={};strokeWidth=1;fontFamily={};fontSize={};fontColor={};align=left;verticalAlign=middle;spacingLeft={};spacingRight={};",
            n.fold(),
            fill,
            stroke,
            f.family,
            f.node_detail_size,
            text,
            tokens.px(1.0) - 2.0,
            // Two pixels under the padding, so a font a hair wider does not wrap again.
            tokens.px(1.0) - 4.0 + n.fold()
        );
        let value = n.lines.iter().map(|l| esc(l)).collect::<Vec<_>>().join("<br/>");
        write_vertex(&mut w, &format!("seq_note_{i}"), &value, &style, (n.x, n.y, n.w, n.h))?;
    }

    // Participants, on top: the heads, then the ones repeated at the lifelines' feet.
    let heads = compiled.graph.node_indices().filter_map(|idx| layout.positions.get(&idx).map(|nl| (idx, nl, compiled.graph[idx].id.clone())));
    let feet = seq.foot.iter().map(|(idx, nl)| (*idx, nl, format!("{}_foot", compiled.graph[*idx].id)));
    for (node_idx, nl, id) in heads.chain(feet) {
        let nd = &compiled.graph[node_idx];
        let look = node_look(theme, nd).on_fill(theme, nd, tokens, fills.at((nl.x + nl.width / 2.0, nl.y + nl.height / 2.0)));
        if look.shape == "actor" {
            let fig = actor_figure_h(tokens) - tokens.px(0.5);
            let fw = fig * 0.62;
            let style = format!(
                "shape=umlActor;verticalLabelPosition=bottom;verticalAlign=top;html=1;outlineConnect=0;fillColor=none;strokeColor={};strokeWidth=1.75;fontFamily={};fontSize={};fontColor={};fontStyle=1;spacingTop={};",
                look.stroke, f.family, f.node_title_size, look.title_color, tokens.px(0.5) - 2.0
            );
            let caption: Vec<String> = rdg_layout::node_lines(nd, tokens.wrap_chars_normal).iter().map(|l| esc(&l.text)).collect();
            write_vertex(&mut w, &id, &caption.join("<br/>"), &style, (nl.x + (nl.width - fw) / 2.0, nl.y, fw, fig))?;
            continue;
        }
        let style = node_style(theme, &look, 0.0);
        let value = format_html_label_with_details(nd, theme, &look, tokens, nd.icon.as_deref());
        write_vertex(&mut w, &id, &value, &style, (nl.x, nl.y, nl.width, nl.height))?;
    }

    if let Some(l) = &frame.legend {
        write_legend(&mut w, theme, tokens, &l.items, l.x, l.y, l.max_w, l.w, l.align)?;
    }

    // </root></mxGraphModel></diagram></mxfile>
    w.write_event(Event::End(BytesEnd::new("root")))?;
    w.write_event(Event::End(BytesEnd::new("mxGraphModel")))?;
    w.write_event(Event::End(BytesEnd::new("diagram")))?;
    w.write_event(Event::End(BytesEnd::new("mxfile")))?;

    String::from_utf8(buf).map_err(|e| anyhow::anyhow!("invalid UTF-8 in drawio output: {e}"))
}

/// A free-standing polyline edge through `pts` (no source/target cells), with an
/// optional absolute label offset from the path's midpoint.
fn write_line<W: std::io::Write>(w: &mut Writer<W>, id: &str, value: &str, style: &str, pts: &[(f64, f64)], offset: Option<(f64, f64)>) -> Result<()> {
    let mut cell = BytesStart::new("mxCell");
    cell.push_attribute(("id", id));
    cell.push_attribute(("value", value));
    cell.push_attribute(("style", style));
    cell.push_attribute(("edge", "1"));
    cell.push_attribute(("parent", "1"));
    w.write_event(Event::Start(cell))?;
    let mut geo = BytesStart::new("mxGeometry");
    geo.push_attribute(("relative", "1"));
    geo.push_attribute(("as", "geometry"));
    w.write_event(Event::Start(geo))?;
    let point = |w: &mut Writer<W>, (x, y): (f64, f64), role: Option<&str>| -> Result<()> {
        let mut p = BytesStart::new("mxPoint");
        p.push_attribute(("x", format!("{x:.1}").as_str()));
        p.push_attribute(("y", format!("{y:.1}").as_str()));
        if let Some(r) = role {
            p.push_attribute(("as", r));
        }
        w.write_event(Event::Empty(p))?;
        Ok(())
    };
    point(w, pts[0], Some("sourcePoint"))?;
    point(w, pts[pts.len() - 1], Some("targetPoint"))?;
    if pts.len() > 2 {
        let mut arr = BytesStart::new("Array");
        arr.push_attribute(("as", "points"));
        w.write_event(Event::Start(arr))?;
        for &p in &pts[1..pts.len() - 1] {
            point(w, p, None)?;
        }
        w.write_event(Event::End(BytesEnd::new("Array")))?;
    }
    if let Some(o) = offset {
        point(w, o, Some("offset"))?;
    }
    w.write_event(Event::End(BytesEnd::new("mxGeometry")))?;
    w.write_event(Event::End(BytesEnd::new("mxCell")))?;
    Ok(())
}
