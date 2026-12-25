//! SVG sequence diagram rendering: participant groups, fragments, dividers, lifelines,
//! activation bars, messages, notes and participant boxes (or actor figures), all
//! drawn from the theme and the geometry `rdg_layout`'s sequence layout computed.

use anyhow::Result;
use quick_xml::{
    Writer,
    events::{BytesDecl, BytesText, Event},
};
use std::io::Cursor;

use rdg_graph::CompiledGraph;
use rdg_layout::{DesignTokens, LayoutResult, MESSAGE_LABEL_PAD, SequenceLayoutInfo, actor_figure_h, message_label_lines};
use rdg_render_core::look::{LegendItem, group_look, legend_category, legend_style, node_look};
use rdg_render_core::theme::{Theme, tint_over};

use crate::{Markers, W, close, dash_attr, draw_legend, draw_node, edge_attrs, edge_words, el, f1, fit_dash, hollow_len, interactive, node_tip, open, path, text_el, tooltip};

pub fn render_sequence_svg(
    compiled: &CompiledGraph,
    layout: &LayoutResult,
    seq: &SequenceLayoutInfo,
    theme: &Theme,
    background: Option<&str>,
    tokens: &DesignTokens,
) -> Result<String> {
    let theme = &theme.for_sequence();
    let f = &theme.font;
    let st = &theme.sequence;
    let bg = background.unwrap_or(&theme.canvas.background).to_string();
    let frame = rdg_render_core::frame::sequence_frame(compiled, layout, seq, theme, tokens);
    let (canvas_w, canvas_h) = (frame.canvas_w, frame.canvas_h);

    let fills = rdg_render_core::surface::Fills::for_sequence(theme, compiled, seq);
    // Message looks (a reply keeps its own style; the theme dashes it), with each label's
    // plate and ink.
    let mut markers = Markers::default();
    let looks: Vec<_> = seq
        .messages
        .iter()
        .map(|msg| {
            let (look, plate, ink) = fills.message(theme, &compiled.graph[msg.edge_idx], msg, tokens);
            // A hollow head's line ends at the head's back (docs section 425).
            let before = if msg.is_self_call { msg.from_x.max(msg.to_x) + msg.loop_w } else { msg.from_x };
            let mut end = [(before, msg.y), (msg.to_x, msg.y)];
            let cut = path::cut_end(&mut end, 1, 0, hollow_len(&look.head, look.head_fill, theme.edge.head_size));
            let head = markers.id(&look.head, &look.color, look.head_fill, cut);
            (look, head, plate, ink, end[1].0)
        })
        .collect();

    // The interactive structure (docs section 304): the layers and item groups of section
    // 300 when highlight, tooltips or steps is on; flow alone needs only the root id and
    // its style. Every message is a step, in script order: its own number when the
    // diagram is numbered, else its place. Off, nothing below writes a byte of it.
    let fx = compiled.interactive;
    let msg_steps: Vec<String> = seq.messages.iter().enumerate().map(|(i, m)| compiled.graph[m.edge_idx].step.clone().unwrap_or_else(|| (i + 1).to_string())).collect();
    let mut step_order: Vec<&str> = Vec::new();
    for s in msg_steps.iter().filter(|_| fx.steps) {
        if !step_order.contains(&s.as_str()) {
            step_order.push(s);
        }
    }
    let steps = !step_order.is_empty();
    let on = fx.highlight || fx.tooltips || steps;
    let root = (on || fx.flow).then(|| interactive::root_id(compiled));
    let legend_keys = (fx.highlight || steps) && frame.legend.is_some();
    let legend: &[LegendItem] = frame.legend.as_ref().filter(|_| legend_keys).map_or(&[], |l| &l.items);
    let layer = |w: &mut W, class: &str| if on { open(w, "g", &[("class", class.into())]) } else { Ok(()) };
    let end_layer = |w: &mut W| if on { close(w, "g") } else { Ok(()) };
    // A participant is drawn in parts (lifeline, bars, box), each its own group with the
    // participant's `data-id`; only the box takes focus.
    let part = |w: &mut W, node: petgraph::stable_graph::NodeIndex| if on { open(w, "g", &[("class", "rdg-node".into()), ("data-id", compiled.graph[node].id.clone())]) } else { Ok(()) };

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
    open(&mut w, "defs", &[])?;
    if theme.node.shadow {
        w.write_event(Event::Text(BytesText::from_escaped(
            r##"<filter id="card-shadow" x="-10%" y="-10%" width="120%" height="140%"><feDropShadow dx="0" dy="2" stdDeviation="2.5" flood-color="#000000" flood-opacity="0.1"/></filter>"##,
        )))?;
    }
    markers.write_defs(&mut w, theme.edge.head_size)?;
    if let Some(id) = &root {
        interactive::write_effects(&mut w, id, theme, &bg, fx.highlight, fx.flow, steps.then_some((24.0, 12.0)))?;
    }
    close(&mut w, "defs")?;
    el(&mut w, "rect", &[("width", "100%".into()), ("height", "100%".into()), ("fill", bg.clone())])?;

    if let Some(title) = &compiled.title {
        let lh = tokens.line_height(f.title_size);
        text_el(&mut w, &[("x", "24".into()), ("y", f1(12.0 + lh * 0.8)), ("font-size", format!("{}", f.title_size)), ("font-weight", "bold".into()), ("fill", theme.title.color.clone())], title)?;
        if let Some(desc) = &compiled.description {
            text_el(
                &mut w,
                &[("x", "24".into()), ("y", f1(12.0 + lh + tokens.line_height(f.description_size) * 0.85)), ("font-size", format!("{}", f.description_size)), ("fill", theme.title.description_color.clone())],
                desc,
            )?;
        }
    }

    // Participant groups, behind everything.
    let backdrops = rdg_render_core::look::fill_backdrops(theme, compiled);
    layer(&mut w, "rdg-groups")?;
    for g in &seq.groups {
        if on {
            let mut attrs = vec![("class", "rdg-group".into()), ("data-group", compiled.groups[g.group].id.clone())];
            if fx.highlight || steps {
                attrs.push(("data-nodes", interactive::keys('n', compiled.nodes_within(g.group).iter().map(|n| n.index()))));
            }
            open(&mut w, "g", &attrs)?;
        }
        let gl = group_look(theme, &compiled.groups[g.group]).on_fill(theme, &compiled.groups[g.group], backdrops[g.group].as_deref());
        let mut a = vec![
            ("x", f1(g.x)),
            ("y", f1(g.y)),
            ("width", f1(g.w)),
            ("height", f1(g.h)),
            ("rx", f1(gl.corner_radius)),
            ("fill", gl.fill.clone()),
            ("fill-opacity", format!("{:.3}", gl.fill_opacity)),
            ("stroke", gl.stroke.clone()),
            ("stroke-width", f1(gl.stroke_width)),
        ];
        a.extend(dash_attr(gl.dash.as_deref()));
        el(&mut w, "rect", &a)?;
        text_el(
            &mut w,
            &[
                ("x", f1(g.x + tokens.px(1.0))),
                ("y", f1(g.y + tokens.px(1.0) + f.group_title_size * 0.8)),
                ("font-size", format!("{}", f.group_title_size)),
                ("font-weight", if gl.title_bold { "bold" } else { "normal" }.into()),
                ("fill", gl.title_color.clone()),
            ],
            &gl.title,
        )?;
        if on {
            close(&mut w, "g")?;
        }
    }
    end_layer(&mut w)?;

    // Fragments (outer first) and dividers: the frame of the script, one layer.
    layer(&mut w, "rdg-frames")?;
    let lbl = f.edge_label_size;
    for fr in &seq.fragments {
        if on {
            open(&mut w, "g", &[("class", "rdg-fragment".into())])?;
        }
        let fs = &st.fragment;
        el(&mut w, "rect", &[("x", f1(fr.x)), ("y", f1(fr.y)), ("width", f1(fr.w)), ("height", f1(fr.h)), ("fill", "none".into()), ("stroke", fs.stroke.clone()), ("stroke-width", f1(fs.width))])?;
        let tab_w = tokens.text_width(&fr.kind, lbl, true) + tokens.px(2.0);
        let notch = (fr.tab_h * 0.35).min(6.0);
        el(
            &mut w,
            "path",
            &[
                ("d", format!("M {x:.1} {y:.1} H {r:.1} V {b1:.1} L {r2:.1} {b:.1} H {x:.1} Z", x = fr.x, y = fr.y, r = fr.x + tab_w, b1 = fr.y + fr.tab_h - notch, r2 = fr.x + tab_w - notch, b = fr.y + fr.tab_h)),
                ("fill", fs.tab_fill.clone()),
                ("stroke", fs.stroke.clone()),
                ("stroke-width", f1(fs.width)),
            ],
        )?;
        let baseline = fr.y + fr.tab_h / 2.0 + lbl * 0.35;
        text_el(&mut w, &[("x", f1(fr.x + tokens.px(0.75))), ("y", f1(baseline)), ("font-size", format!("{lbl}")), ("font-weight", "bold".into()), ("fill", fs.tab_text.clone())], &fr.kind)?;
        for (sy, _, _) in &fr.separators {
            let mut a = vec![("x1", f1(fr.x)), ("y1", f1(*sy)), ("x2", f1(fr.x + fr.w)), ("y2", f1(*sy)), ("stroke", fs.stroke.clone()), ("stroke-width", f1(fs.width))];
            a.extend(dash_attr(Some(&fs.separator_dash)));
            el(&mut w, "line", &a)?;
        }
        if on {
            close(&mut w, "g")?;
        }
    }

    // Divider rules; their labels follow the lifelines.
    for d in &seq.dividers {
        let ds = &st.divider;
        let lh = tokens.line_height(lbl);
        let cy = d.y + lh / 2.0;
        let mut a = vec![("x1", f1(seq.min_x)), ("y1", f1(cy)), ("x2", f1(seq.max_x)), ("y2", f1(cy)), ("stroke", ds.color.clone()), ("stroke-width", f1(ds.width))];
        a.extend(dash_attr(ds.dash.as_deref()));
        el(&mut w, "line", &a)?;
    }
    end_layer(&mut w)?;

    // Lifelines, then activation bars: parts of their participants.
    layer(&mut w, "rdg-lifelines")?;
    for l in &seq.lifelines {
        part(&mut w, l.node)?;
        let ls = &st.lifeline;
        let mut a = vec![("x1", f1(l.x)), ("y1", f1(l.y0)), ("x2", f1(l.x)), ("y2", f1(l.y1)), ("stroke", ls.color.clone()), ("stroke-width", f1(ls.width))];
        a.extend(dash_attr(ls.dash.as_deref()));
        // The highlight gives a lifeline a wide hit line (no bytes in the file).
        if fx.highlight {
            a.push(("class", "rdg-lifeline".into()));
        }
        el(&mut w, "line", &a)?;
        if l.destroyed {
            let s = tokens.px(1.0);
            let ink = theme.text.primary.clone();
            el(&mut w, "path", &[("d", format!("M {:.1} {:.1} L {:.1} {:.1} M {:.1} {:.1} L {:.1} {:.1}", l.x - s, l.y1 - s, l.x + s, l.y1 + s, l.x + s, l.y1 - s, l.x - s, l.y1 + s)), ("stroke", ink), ("stroke-width", "2".into())])?;
        }
        if on {
            close(&mut w, "g")?;
        }
    }
    for a in &seq.activations {
        part(&mut w, a.node)?;
        let cat = node_look(theme, &compiled.graph[a.node]).stroke;
        let stroke = if st.activation.category_stroke { cat.clone() } else { st.activation.stroke.clone() };
        // `@category`: a tint of the participant's colour, mixed over the canvas so the bar
        // is opaque and hides the lifeline under it (UML draws the bar over the lifeline).
        let fill = if st.activation.fill == "@category" { tint_over(&cat, 0.28, &bg) } else { st.activation.fill.clone() };
        el(&mut w, "rect", &[("x", f1(a.x)), ("y", f1(a.y0)), ("width", f1(a.width)), ("height", f1(a.y1 - a.y0)), ("fill", fill), ("stroke", stroke), ("stroke-width", "1.25".into())])?;
        if on {
            close(&mut w, "g")?;
        }
    }
    end_layer(&mut w)?;

    // Fragment guards, each on a plate like a message label's, over the lifelines, bars and
    // group borders (the layout set them clear of the bars, inside their frame). Interactive,
    // they are a second layer of the frame, and fade with it. Divider labels join them: a
    // lifeline through the middle would strike through the words.
    let lh = tokens.line_height(lbl);
    let guards: Vec<(&String, f64, f64)> = seq
        .fragments
        .iter()
        .flat_map(|fr| {
            let tab = fr.label.as_ref().map(|g| (g, fr.label_x, fr.y + fr.tab_h / 2.0 + lbl * 0.35));
            let seps = fr.separators.iter().filter_map(|(sy, g, x)| g.as_ref().map(|g| (g, *x, sy + lh * 0.85)));
            tab.into_iter().chain(seps)
        })
        .collect();
    let pills: Vec<_> = seq.dividers.iter().filter(|d| !d.label.is_empty()).collect();
    if !guards.is_empty() || !pills.is_empty() {
        layer(&mut w, "rdg-frames rdg-guards")?;
        for d in pills {
            let ds = &st.divider;
            let tw = tokens.text_width(&d.label, lbl, false) + tokens.px(2.0);
            let cx = (seq.min_x + seq.max_x) / 2.0;
            el(&mut w, "rect", &[("x", f1(cx - tw / 2.0)), ("y", f1(d.y)), ("width", f1(tw)), ("height", f1(lh)), ("rx", f1(lh / 2.0)), ("fill", bg.clone()), ("stroke", ds.color.clone()), ("stroke-width", f1(ds.width))])?;
            text_el(&mut w, &[("x", f1(cx)), ("y", f1(d.y + lh / 2.0 + lbl * 0.35)), ("text-anchor", "middle".into()), ("font-size", format!("{lbl}")), ("fill", theme.text.muted.clone())], &d.label)?;
        }
        for (g, x, baseline) in guards {
            let text = format!("[{g}]");
            let tw = tokens.text_width(&text, lbl, false);
            let top = baseline - lbl * 0.35 - lh / 2.0;
            let (plate, ink) = fills.guard(theme, (x + tw / 2.0, top + lh / 2.0));
            el(&mut w, "rect", &[("x", f1(x - MESSAGE_LABEL_PAD / 2.0)), ("y", f1(top)), ("width", f1(tw + MESSAGE_LABEL_PAD)), ("height", f1(lh)), ("fill", plate)])?;
            text_el(&mut w, &[("x", f1(x)), ("y", f1(baseline)), ("font-size", format!("{lbl}")), ("fill", ink)], &text)?;
        }
        end_layer(&mut w)?;
    }

    // Messages, each followed by its label (in its own group, pointing at it).
    layer(&mut w, "rdg-edges")?;
    for ((msg, (look, head, plate, color, end_x)), step) in seq.messages.iter().zip(&looks).zip(msg_steps) {
        let lines = message_label_lines(compiled, msg.edge_idx);
        let edge = format!("e{}", msg.edge_idx.index());
        if let Some(id) = root.as_deref().filter(|_| on) {
            let mut attrs = edge_attrs(compiled, msg.edge_idx, id, Some(step));
            attrs.extend(legend_style(theme, &compiled.graph[msg.edge_idx], legend).map(|k| ("data-style", k)));
            open(&mut w, "g", &attrs)?;
            if fx.tooltips {
                tooltip(&mut w, &edge_words(compiled, msg.edge_idx, " → "))?;
            }
        }
        let mut attrs = vec![("fill", "none".to_string()), ("stroke", look.color.clone()), ("stroke-width", f1(look.width))];
        let cut = *end_x != msg.to_x;
        let dash = look.dash.as_deref().map(|d| {
            let turn = if msg.is_self_call { 2.0 * (msg.from_x.max(msg.to_x) + msg.loop_w) - msg.from_x - end_x + msg.loop_h } else { (end_x - msg.from_x).abs() };
            fit_dash(d, turn, cut, cut, None).0
        });
        attrs.extend(dash_attr(dash.as_deref()));
        // Marching dashes towards the head, which a message draws at its end (docs section 302).
        if let Some(style) = dash.as_deref().filter(|_| fx.flow).and_then(|d| interactive::flow_style(d, None, true)) {
            attrs.extend([("class", "rdg-flow".into()), ("style", style)]);
        }
        if let Some(m) = head {
            attrs.push(("marker-end", format!("url(#{m})")));
        }
        // The pointer meets a path, never its marker: this one stands in for the line under
        // a hollow head.
        let unseen = |w: &mut W, y: f64| if on && cut { el(w, "path", &[("d", format!("M {end_x:.1} {y:.1} H {:.1}", msg.to_x)), ("fill", "transparent".into())]) } else { Ok(()) };
        // The path closes the arrow's group; the label follows in its own.
        let label_open = |w: &mut W| -> Result<()> {
            if on {
                close(w, "g")?;
                if !lines.is_empty() {
                    open(w, "g", &[("class", "rdg-label".into()), ("data-edge", edge.clone())])?;
                }
            }
            Ok(())
        };
        if msg.is_self_call {
            let right = msg.from_x.max(msg.to_x) + msg.loop_w;
            attrs.push(("d", format!("M {:.1} {:.1} H {right:.1} V {:.1} H {:.1}", msg.from_x, msg.y, msg.y + msg.loop_h, end_x)));
            el(&mut w, "path", &attrs)?;
            unseen(&mut w, msg.y + msg.loop_h)?;
            label_open(&mut w)?;
            let top = msg.y + (msg.loop_h - lines.len() as f64 * lh) / 2.0;
            for (i, line) in lines.iter().enumerate() {
                text_el(&mut w, &[("x", f1(right + tokens.px(0.75))), ("y", f1(top + lh * (i as f64 + 0.75))), ("font-size", format!("{lbl}")), ("fill", color.clone())], line)?;
            }
        } else {
            attrs.push(("d", format!("M {:.1} {:.1} H {:.1}", msg.from_x, msg.y, end_x)));
            el(&mut w, "path", &attrs)?;
            unseen(&mut w, msg.y)?;
            label_open(&mut w)?;
            let cx = msg.label_x;
            let n = lines.len() as f64;
            // A backdrop so lifelines the label crosses don't strike through it.
            let tw = tokens.widest(&lines, lbl, false) + MESSAGE_LABEL_PAD;
            if tw > MESSAGE_LABEL_PAD {
                el(&mut w, "rect", &[("x", f1(cx - tw / 2.0)), ("y", f1(msg.y - tokens.px(0.5) - n * lh)), ("width", f1(tw)), ("height", f1(n * lh)), ("fill", plate.clone())])?;
            }
            for (i, line) in lines.iter().enumerate() {
                let baseline = msg.y - tokens.px(0.5) - (n - 1.0 - i as f64) * lh - lh * 0.2;
                text_el(&mut w, &[("x", f1(cx)), ("y", f1(baseline)), ("text-anchor", "middle".into()), ("font-size", format!("{lbl}")), ("fill", color.clone())], line)?;
            }
        }
        if on && !lines.is_empty() {
            close(&mut w, "g")?;
        }
    }
    end_layer(&mut w)?;

    // Notes, each lit with the message it follows or a participant it is over.
    let nfs = f.node_detail_size;
    let nlh = tokens.line_height(nfs);
    layer(&mut w, "rdg-notes")?;
    for n in &seq.notes {
        if on {
            let over: Vec<&str> = n.over.iter().map(|&p| compiled.graph[p].id.as_str()).collect();
            let mut attrs = vec![("class", "rdg-note".into()), ("data-over", over.join(" "))];
            attrs.extend(n.after.map(|e| ("data-after", format!("e{}", e.index()))));
            open(&mut w, "g", &attrs)?;
        }
        let (fill, stroke, text) = st.note.colours(&n.kind);
        let fold = n.fold();
        el(
            &mut w,
            "path",
            &[
                ("d", format!("M {x:.1} {y:.1} H {r1:.1} L {r:.1} {y1:.1} V {b:.1} H {x:.1} Z", x = n.x, y = n.y, r1 = n.x + n.w - fold, r = n.x + n.w, y1 = n.y + fold, b = n.y + n.h)),
                ("fill", fill),
                ("stroke", stroke.clone()),
                ("stroke-width", "1".into()),
            ],
        )?;
        el(&mut w, "path", &[("d", format!("M {:.1} {:.1} V {:.1} H {:.1}", n.x + n.w - fold, n.y, n.y + fold, n.x + n.w)), ("fill", "none".into()), ("stroke", stroke), ("stroke-width", "1".into())])?;
        let top = n.y + (n.h - n.lines.len() as f64 * nlh) / 2.0;
        for (i, line) in n.lines.iter().enumerate() {
            text_el(&mut w, &[("x", f1(n.x + tokens.px(1.0))), ("y", f1(top + nlh * (i as f64 + 0.75))), ("font-size", format!("{nfs}")), ("fill", text.clone())], line)?;
        }
        if on {
            close(&mut w, "g")?;
        }
    }
    end_layer(&mut w)?;

    // Participants, on top: the box (or figure) is the part that takes focus.
    let shadow_attr = || theme.node.shadow.then(|| ("filter", "url(#card-shadow)".to_string()));
    // The heads at the top, then the ones repeated at the lifelines' feet (their icon ids
    // numbered past the top row's, so no id is used twice). A foot head is a part of its
    // participant like its lifeline: the same `data-id`, lit with the top head, but only
    // the top head takes focus and carries the participant's element id.
    layer(&mut w, "rdg-nodes")?;
    let heads = compiled.graph.node_indices().filter_map(|idx| layout.positions.get(&idx).map(|nl| (idx, nl, idx.index(), true)));
    let feet = seq.foot.iter().map(|(idx, nl)| (*idx, nl, compiled.graph.node_count() + idx.index(), false));
    for (idx, nl, n, top) in heads.chain(feet) {
        let nd = &compiled.graph[idx];
        let look = node_look(theme, nd).on_fill(theme, nd, tokens, fills.at((nl.x + nl.width / 2.0, nl.y + nl.height / 2.0)));
        if let Some(id) = root.as_deref().filter(|_| on) {
            let mut attrs = vec![("class", "rdg-node".into())];
            attrs.extend(top.then(|| ("id", format!("{id}-n{}", idx.index()))));
            attrs.push(("data-id", nd.id.clone()));
            attrs.extend(legend_category(theme, nd, legend).map(|c| ("data-category", c)));
            if top {
                attrs.extend([("tabindex", "0".into()), ("aria-label", interactive::plain(nd.heading()))]);
            }
            open(&mut w, "g", &attrs)?;
            if fx.tooltips {
                tooltip(&mut w, &node_tip(nd))?;
            }
        }
        if look.shape == "actor" {
            draw_actor(&mut w, theme, tokens, nd, nl.x + nl.width / 2.0, nl.y, &look.stroke, &look.title_color)?;
        } else {
            draw_node(&mut w, theme, tokens, nd, nl, &look, n, &shadow_attr)?;
        }
        if on {
            close(&mut w, "g")?;
        }
    }
    end_layer(&mut w)?;

    if let Some(l) = &frame.legend {
        layer(&mut w, "rdg-legend")?;
        draw_legend(&mut w, theme, tokens, &l.items, l.x, l.y, l.max_w, l.w, l.align, legend_keys)?;
        end_layer(&mut w)?;
    }
    if let Some((x0, x1, y)) = frame.rule {
        el(&mut w, "line", &[("x1", x0.to_string()), ("y1", f1(y)), ("x2", f1(x1)), ("y2", f1(y)), ("stroke", theme.title.rule_color.clone()), ("stroke-width", "1".into())])?;
    }

    close(&mut w, "svg")?;
    String::from_utf8(buf).map_err(|e| anyhow::anyhow!("invalid UTF-8 in svg output: {e}"))
}

/// A stick figure in `ink`, its caption (title bold, details muted) underneath.
#[allow(clippy::too_many_arguments)]
fn draw_actor(w: &mut W, theme: &Theme, tokens: &DesignTokens, nd: &rdg_graph::NodeData, cx: f64, top: f64, ink: &str, text: &str) -> Result<()> {
    let h = actor_figure_h(tokens) - tokens.px(0.5);
    let (r, neck, hip) = (h * 0.16, top + h * 0.32, top + h * 0.68);
    let d = format!(
        "M {cx:.1} {neck:.1} V {hip:.1} M {l:.1} {arm:.1} H {rr:.1} M {cx:.1} {hip:.1} L {l2:.1} {b:.1} M {cx:.1} {hip:.1} L {r2:.1} {b:.1}",
        l = cx - h * 0.3,
        rr = cx + h * 0.3,
        arm = top + h * 0.45,
        l2 = cx - h * 0.26,
        r2 = cx + h * 0.26,
        b = top + h
    );
    el(w, "circle", &[("cx", f1(cx)), ("cy", f1(top + r)), ("r", f1(r)), ("fill", "none".into()), ("stroke", ink.to_string()), ("stroke-width", "1.75".into())])?;
    el(w, "path", &[("d", d), ("fill", "none".into()), ("stroke", ink.to_string()), ("stroke-width", "1.75".into()), ("stroke-linecap", "round".into())])?;
    let fs = theme.font.node_title_size;
    let lh = tokens.line_height(fs);
    // The same lines the layout sized the caption for.
    for (i, line) in rdg_layout::node_lines(nd, tokens.wrap_chars_normal).iter().enumerate() {
        text_el(
            w,
            &[
                ("x", f1(cx)),
                ("y", f1(top + actor_figure_h(tokens) + lh * (i as f64 + 0.75))),
                ("text-anchor", "middle".into()),
                ("font-size", format!("{fs}")),
                ("font-weight", if line.is_subtitle { "normal" } else { "bold" }.into()),
                ("fill", text.to_string()),
            ],
            &line.text,
        )?;
    }
    Ok(())
}
