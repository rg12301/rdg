//! draw.io for a chart [`Scene`]: every primitive an editable, ungrouped cell with a
//! stable id (`chart-<n>`). Rects, circles and text are vertices; lines and polylines
//! are free edges with no arrows; filled paths are `shape=stencil(...)` vertices; pie
//! and donut slices are draw.io's own `mxgraph.basic.pie` and `partConcEllipse` shapes,
//! whose angles are turns clockwise from 12 o'clock like the scene's. A card
//! (a box with its text) is one vertex, and a link is a curved edge attached to the
//! cells it joins, so it follows them when they are dragged. A frame (a kanban column, a
//! card with its tags) is a container cell, a swimlane when it has a header band, and
//! its members are its children, so they move with it.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::io::Cursor;

use anyhow::Result;
use base64::Engine as _;
use quick_xml::Writer;
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, Event};

use rdg_chart::scene::{Anchor, Arrow, Card, Glyph, Hatch, HatchKind, Hatched, Path, Role, Scene, Seg, Shape, Stroke, num, split_alpha};

type W<'a> = Writer<Cursor<&'a mut Vec<u8>>>;

/// The `.drawio` document of `scene`.
///
/// # Errors
///
/// XML serialisation failing (practically infallible).
pub fn render_chart_drawio(scene: &Scene) -> Result<String> {
    let mut buf = Vec::with_capacity(16384);
    let mut w = Writer::new_with_indent(Cursor::new(&mut buf), b' ', 2);
    w.write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))?;
    start(&mut w, "mxfile", &[("host", "aigraph-compiler"), ("version", "1.0")])?;
    start(&mut w, "diagram", &[("id", "diagram-1"), ("name", "Page-1")])?;
    start(
        &mut w,
        "mxGraphModel",
        &[
            ("dx", "1422"),
            ("dy", "762"),
            ("grid", "1"),
            ("gridSize", "10"),
            ("guides", "1"),
            ("tooltips", "1"),
            ("connect", "1"),
            ("arrows", "1"),
            ("fold", "1"),
            ("page", "0"),
            ("pageScale", "1"),
            ("background", &scene.background),
            ("math", "1"),
            ("shadow", "0"),
        ],
    )?;
    start(&mut w, "root", &[])?;
    empty(&mut w, "mxCell", &[("id", "0")])?;
    empty(&mut w, "mxCell", &[("id", "1"), ("parent", "0")])?;
    // A locked, invisible frame keeps the margins when the drawing is exported.
    let frame = "rounded=0;fillColor=none;strokeColor=none;locked=1;movable=0;resizable=0;rotatable=0;deletable=0;editable=0;connectable=0;selectable=0;";
    vertex_in(&mut w, "chart-0", "1", "", None, frame, (0.0, 0.0, scene.width, scene.height))?;
    let font = &scene.font_family;
    // A frame's members are its children, placed from its top-left corner.
    let mut parents: Vec<Option<usize>> = vec![None; scene.items.len()];
    for (n, item) in scene.items.iter().enumerate() {
        if let Shape::Frame(f) = &item.shape {
            for &m in &f.members {
                anyhow::ensure!(m > n && m < scene.items.len(), "a frame's members come after it");
                parents[m] = Some(n);
            }
        }
    }
    for (n, item) in scene.items.iter().enumerate() {
        let id = format!("chart-{}", n + 1);
        let tip = item.name.as_deref().filter(|_| scene.tooltips && item.role == Role::Mark);
        let (parent, shape) = match parents[n] {
            None => ("1".to_string(), Cow::Borrowed(&item.shape)),
            Some(p) => {
                anyhow::ensure!(matches!(item.shape, Shape::Rect(_) | Shape::Text(_) | Shape::Card(_) | Shape::Frame(_)), "a frame holds only rects, texts, cards and frames");
                let (x0, y0, _, _) = scene.items[p].shape.bounds();
                let mut shape = item.shape.clone();
                shape.translate(-x0, -y0);
                (format!("chart-{}", p + 1), Cow::Owned(shape))
            }
        };
        match &*shape {
            Shape::Rect(r) => {
                let radius = r.corners.max();
                let rounding = if radius > 0.0 { format!("rounded=1;absoluteArcSize=1;arcSize={};", num(2.0 * radius)) } else { "rounded=0;".into() };
                let style = format!("{rounding}{}strokeColor=none;html=1;", fill_style(&r.fill));
                vertex_in(&mut w, &id, &parent, "", tip, &style, (r.x, r.y, r.w, r.h))?;
                // A hatch is a second cell over the first, so either stays editable.
                if let Some(h) = &r.hatch {
                    let style = format!("{rounding}{}strokeColor=none;html=1;", hatch_style(h));
                    vertex_in(&mut w, &format!("{id}-hatch"), &parent, "", None, &style, (r.x, r.y, r.w, r.h))?;
                }
            }
            Shape::Wedge(wg) => {
                let shape = match (wg.is_full(), wg.inner > 0.0) {
                    (true, false) => "ellipse;".to_string(),
                    (true, true) => format!("shape=mxgraph.basic.donut;dx={};", num(wg.r - wg.inner)),
                    (false, false) => format!("shape=mxgraph.basic.pie;startAngle={};endAngle={};", turn(wg.start), turn(wg.end)),
                    (false, true) => format!("shape=mxgraph.basic.partConcEllipse;startAngle={};endAngle={};arcWidth={};", turn(wg.start), turn(wg.end), turn((wg.r - wg.inner) / wg.r)),
                };
                let bounds = (wg.cx - wg.r, wg.cy - wg.r, 2.0 * wg.r, 2.0 * wg.r);
                let stroke = stroke_style(wg.stroke.as_ref());
                vertex_in(&mut w, &id, &parent, "", tip, &format!("{shape}html=1;fillColor={};{stroke}", wg.fill), bounds)?;
                // The same slice again, the separator over its hatch as in the SVG.
                if let Some(h) = &wg.hatch {
                    vertex_in(&mut w, &format!("{id}-hatch"), &parent, "", None, &format!("{shape}html=1;{}{stroke}", hatch_style(h)), bounds)?;
                }
            }
            Shape::Circle(c) => {
                let style = format!("ellipse;html=1;{}{}", fill_style(c.fill.as_deref().unwrap_or("none")), stroke_style(c.stroke.as_ref()));
                vertex_in(&mut w, &id, &parent, "", tip, &style, (c.cx - c.r, c.cy - c.r, 2.0 * c.r, 2.0 * c.r))?;
            }
            Shape::Text(t) => {
                let align = match t.anchor {
                    Anchor::Start => "left",
                    Anchor::Middle => "center",
                    Anchor::End => "right",
                };
                let mut style = format!(
                    "text;html=0;strokeColor=none;fillColor=none;align={align};verticalAlign=middle;spacing=0;whiteSpace=nowrap;fontFamily={font};fontSize={};fontColor={};fontStyle={};",
                    num(t.size),
                    t.color,
                    u8::from(t.bold)
                );
                if t.rotate != 0.0 {
                    let _ = write!(style, "rotation={};", num(t.rotate));
                }
                vertex_in(&mut w, &id, &parent, &t.text, tip, &style, (t.left(), t.top(), t.width, t.height))?;
            }
            Shape::Line(l) => line(&mut w, &id, &stroke_style(Some(&l.stroke)), &[(l.x1, l.y1), (l.x2, l.y2)], None)?,
            // Square corners: a rounded edge would shave the peaks of a data line.
            Shape::Polyline(p) => line(&mut w, &id, &format!("{}rounded=0;", stroke_style(Some(&p.stroke))), &p.points, None)?,
            Shape::Card(c) => vertex_in(&mut w, &id, &parent, &card_value(c), tip, &card_style(c, font), (c.x, c.y, c.w, c.h))?,
            Shape::Frame(f) => {
                let c = &f.card;
                // A swimlane draws its text in the header band, a plain container in its box.
                let kind = if f.header > 0.0 { format!("swimlane;startSize={};swimlaneLine=0;swimlaneFillColor={};", num(f.header), c.fill.as_deref().unwrap_or("none")) } else { String::new() };
                let style = format!("{kind}container=1;collapsible=0;{}", card_style(c, font));
                vertex_in(&mut w, &id, &parent, &card_value(c), tip, &style, (c.x, c.y, c.w, c.h))?;
            }
            Shape::Gradient(g) => {
                // draw.io's gradients have two colours: one cell per pair of stops, each a px
                // under the next, so the canvas never shows at a join.
                let last = g.stops.len().saturating_sub(2);
                for (k, pair) in g.stops.windows(2).enumerate() {
                    let [(a, from), (b, to)] = pair else { continue };
                    let (xa, xb) = ((g.x + a * g.w).round(), (g.x + b * g.w).round());
                    if xb <= xa {
                        continue;
                    }
                    let style = format!("rounded=0;fillColor={from};gradientColor={to};gradientDirection=east;strokeColor=none;html=1;");
                    let id = if k == 0 { id.clone() } else { format!("{id}-{}", k + 1) };
                    vertex_in(&mut w, &id, &parent, "", tip, &style, (xa, g.y, xb - xa + if k < last { 1.0 } else { 0.0 }, g.h))?;
                }
            }
            Shape::Link(l) => {
                let (Some(&first), Some(&last)) = (l.points.first(), l.points.last()) else { continue };
                let mut style = format!("curved=1;{}", stroke_style(Some(&l.stroke)));
                for (end, item, (px, py)) in [("exit", l.from, first), ("entry", l.to, last)] {
                    let (x0, y0, x1, y1) = scene.items[item].shape.bounds();
                    let frac = |p: f64, a: f64, b: f64| if b > a { ((p - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 };
                    let (fx, fy) = (frac(px, x0, x1), frac(py, y0, y1));
                    let (dx, dy) = (px - (x0 + fx * (x1 - x0)), py - (y0 + fy * (y1 - y0)));
                    let _ = write!(style, "{end}X={};{end}Y={};{end}Dx={};{end}Dy={};{end}Perimeter=0;", num(fx), num(fy), num(dx), num(dy));
                }
                let ends = (format!("chart-{}", l.from + 1), format!("chart-{}", l.to + 1));
                line(&mut w, &id, &style, &l.points, Some((&ends.0, &ends.1)))?;
            }
            // An outlined box (a heatmap's no-data cell) stays a plain rectangle.
            Shape::Path(p) if p.fill.is_none() && is_box(&p.segs) => {
                let Some((x0, y0, x1, y1)) = p.bounds() else { continue };
                vertex_in(&mut w, &id, &parent, "", tip, &format!("rounded=0;fillColor=none;html=1;{}", stroke_style(p.stroke.as_ref())), (x0, y0, x1 - x0, y1 - y0))?;
            }
            Shape::Path(p) | Shape::Hatched(Hatched { path: p, .. }) => {
                let Some((x0, y0, x1, y1)) = p.bounds() else { continue };
                let (pw, ph) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
                let (fill, opacity) = split_alpha(p.fill.as_deref().unwrap_or("none"));
                let opacity = opacity.map(|o| format!("fillOpacity={};", num((o * 100.0).round()))).unwrap_or_default();
                let stroke = stroke_style(p.stroke.as_ref());
                let style = format!("shape=stencil({});html=1;fillColor={fill};{opacity}{stroke}", compress(&stencil(p, x0, y0, pw, ph)));
                vertex_in(&mut w, &id, &parent, "", tip, &style, (x0, y0, pw, ph))?;
                // A hatched band's hatch: the same path filled with the pattern, its outline over it.
                if let Shape::Hatched(Hatched { hatch: h, .. }) = &*shape {
                    let pattern = Path { fill: Some(h.color.clone()), ..p.clone() };
                    let style = format!("shape=stencil({});html=1;{}{stroke}", compress(&stencil(&pattern, x0, y0, pw, ph)), hatch_style(h));
                    vertex_in(&mut w, &format!("{id}-hatch"), &parent, "", None, &style, (x0, y0, pw, ph))?;
                }
            }
            Shape::Diamond(d) => {
                let style = format!("rhombus;html=1;fillColor={};{}", d.fill, stroke_style(d.stroke.as_ref()));
                vertex_in(&mut w, &id, &parent, "", tip, &style, (d.cx - d.w / 2.0, d.cy - d.h / 2.0, d.w, d.h))?;
            }
            Shape::Marker(m) => {
                let shape = match m.glyph {
                    Glyph::Square => "rounded=0;",
                    Glyph::Triangle => "triangle;direction=north;",
                    Glyph::Diamond => "rhombus;",
                };
                let style = format!("{shape}html=1;{}{}", fill_style(&m.fill), stroke_style(m.stroke.as_ref()));
                vertex_in(&mut w, &id, &parent, "", tip, &style, (m.x, m.y, m.w, m.h))?;
            }
            Shape::Arrow(a) => arrow(&mut w, scene, &id, a)?,
        }
    }
    for name in ["root", "mxGraphModel", "diagram", "mxfile"] {
        w.write_event(Event::End(BytesEnd::new(name)))?;
    }
    Ok(String::from_utf8(buf)?)
}

/// True for an axis-aligned rectangle drawn corner to corner and closed.
fn is_box(segs: &[Seg]) -> bool {
    let [Seg::Move(ax, ay), Seg::Line(bx, by), Seg::Line(cx, cy), Seg::Line(dx, dy), Seg::Close] = *segs else { return false };
    (ay == by && bx == cx && cy == dy && dx == ax) || (ax == bx && by == cy && cx == dx && dy == ay)
}

fn start(w: &mut W, name: &str, attrs: &[(&str, &str)]) -> Result<()> {
    let mut e = BytesStart::new(name);
    e.extend_attributes(attrs.iter().copied());
    w.write_event(Event::Start(e))?;
    Ok(())
}

fn empty(w: &mut W, name: &str, attrs: &[(&str, &str)]) -> Result<()> {
    let mut e = BytesStart::new(name);
    e.extend_attributes(attrs.iter().copied());
    w.write_event(Event::Empty(e))?;
    Ok(())
}

/// A fraction of a turn with four decimals (0.01° at the rim of a 300 px pie), trimmed.
fn turn(v: f64) -> String {
    let s = format!("{:.4}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `fillColor` (and `fillOpacity` for a `#rrggbbaa` colour).
fn fill_style(fill: &str) -> String {
    match split_alpha(fill) {
        (color, Some(alpha)) => format!("fillColor={color};fillOpacity={};", num(alpha * 100.0)),
        (color, None) => format!("fillColor={color};"),
    }
}

/// A hatch as draw.io's own pattern fill, whatever the shape it fills: its lines in
/// `fillColor` on a clear ground, turned from upright as the SVG's.
fn hatch_style(h: &Hatch) -> String {
    let (pattern, angle) = match h.kind {
        HatchKind::Forward => ("hatch", -45),
        HatchKind::Back => ("hatch", 45),
        HatchKind::Cross => ("cross-hatch", -45),
    };
    format!("fillColor={};fillStyle={pattern};hachureGap={};fillWeight={};hachureAngle={angle};", h.color, num(h.spacing), num(h.width))
}

fn stroke_style(s: Option<&Stroke>) -> String {
    match s {
        None => "strokeColor=none;".into(),
        Some(s) => {
            let mut style = format!("strokeColor={};strokeWidth={};", s.color, num(s.width));
            if let Some(d) = &s.dash {
                let _ = write!(style, "dashed=1;dashPattern={};", d.replace(',', " "));
            }
            style
        }
    }
}

/// A vertex inside the cell `parent`, its geometry from that cell's top-left; with a
/// `tooltip`, its value is a `UserObject` holding the id, the label and the tooltip, as
/// draw.io writes a cell whose data was edited (the inner `mxCell` carries the parent).
fn vertex_in(w: &mut W, id: &str, parent: &str, value: &str, tooltip: Option<&str>, style: &str, (x, y, width, height): (f64, f64, f64, f64)) -> Result<()> {
    let cell = [("style", style), ("vertex", "1"), ("parent", parent)];
    match tooltip {
        Some(tip) => {
            start(w, "UserObject", &[("id", id), ("label", value), ("tooltip", tip)])?;
            start(w, "mxCell", &cell)?;
        }
        None => start(w, "mxCell", &[[("id", id), ("value", value)].as_slice(), &cell].concat())?,
    }
    empty(w, "mxGeometry", &[("x", &num(x)), ("y", &num(y)), ("width", &num(width)), ("height", &num(height)), ("as", "geometry")])?;
    w.write_event(Event::End(BytesEnd::new("mxCell")))?;
    if tooltip.is_some() {
        w.write_event(Event::End(BytesEnd::new("UserObject")))?;
    }
    Ok(())
}

/// An edge through `pts` with no arrows, the inner points as waypoints: free, or attached
/// to the cells `ends` names (source, target).
fn line(w: &mut W, id: &str, stroke: &str, pts: &[(f64, f64)], ends: Option<(&str, &str)>) -> Result<()> {
    let style = format!("endArrow=none;startArrow=none;html=1;edgeStyle=none;{stroke}");
    let mut attrs = vec![("id", id), ("value", ""), ("style", &style), ("edge", "1"), ("parent", "1")];
    if let Some((source, target)) = ends {
        attrs.extend([("source", source), ("target", target)]);
    }
    start(w, "mxCell", &attrs)?;
    start(w, "mxGeometry", &[("relative", "1"), ("as", "geometry")])?;
    let (Some(&first), Some(&last)) = (pts.first(), pts.last()) else {
        anyhow::bail!("a line needs two points");
    };
    empty(w, "mxPoint", &[("x", &num(first.0)), ("y", &num(first.1)), ("as", "sourcePoint")])?;
    empty(w, "mxPoint", &[("x", &num(last.0)), ("y", &num(last.1)), ("as", "targetPoint")])?;
    if pts.len() > 2 {
        start(w, "Array", &[("as", "points")])?;
        for &(x, y) in &pts[1..pts.len() - 1] {
            empty(w, "mxPoint", &[("x", &num(x)), ("y", &num(y))])?;
        }
        w.write_event(Event::End(BytesEnd::new("Array")))?;
    }
    w.write_event(Event::End(BytesEnd::new("mxGeometry")))?;
    w.write_event(Event::End(BytesEnd::new("mxCell")))?;
    Ok(())
}

/// A card's text as draw.io HTML: its lines, escaped, one `<br>` apart. The cell's
/// style is the first line's; a line in another size, colour or weight (a muted detail)
/// carries its own in a span.
fn card_value(c: &Card) -> String {
    let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let Some(first) = c.lines.first() else { return String::new() };
    c.lines
        .iter()
        .map(|t| {
            if (t.size, &t.color, t.bold) == (first.size, &first.color, first.bold) {
                return escape(&t.text);
            }
            let weight = if t.bold { "bold" } else { "normal" };
            format!(r#"<span style="font-size: {}px; color: {}; font-weight: {weight};">{}</span>"#, num(t.size), t.color, escape(&t.text))
        })
        .collect::<Vec<_>>()
        .join("<br>")
}

/// A card's box (filled and rounded, or a rule along its bottom edge) and its text,
/// inset from the box as the scene places it. Text turned -90° (a treemap tile's, read
/// bottom to top) is `horizontal=0`: draw.io lays the label out in the box with its
/// sides swapped and turns it -90° about the box's centre (`mxCellRenderer.getLabelBounds`,
/// `mxText.verticalTextRotation`), so the label's left is the box's bottom, its top the
/// box's left, and the insets are measured from those edges.
fn card_style(c: &Card, font: &str) -> String {
    let mut style = match (&c.fill, &c.underline) {
        (Some(fill), _) if c.radius > 0.0 => format!("rounded=1;absoluteArcSize=1;arcSize={};fillColor={fill};strokeColor=none;", num(2.0 * c.radius)),
        (Some(fill), _) => format!("rounded=0;fillColor={fill};strokeColor=none;"),
        (None, Some(s)) => format!("shape=partialRectangle;top=0;left=0;right=0;bottom=1;fillColor=none;{}", stroke_style(Some(s))),
        (None, None) => "text;fillColor=none;strokeColor=none;".into(),
    };
    style.push_str("html=1;whiteSpace=nowrap;verticalAlign=top;spacing=0;");
    if let Some(t) = c.lines.first() {
        let align = match t.anchor {
            Anchor::Start => "left",
            Anchor::Middle => "center",
            Anchor::End => "right",
        };
        // The text's start, end and top, each as its distance in from the box's edge.
        let (start, end, top) = if t.rotate == -90.0 {
            style.push_str("horizontal=0;");
            let start = t.y - (t.left() - t.x);
            (c.y + c.h - start, start - t.width - c.y, t.x + t.top() - t.y - c.x)
        } else {
            (t.left() - c.x, c.x + c.w - t.left() - t.width, t.top() - c.y)
        };
        let _ = write!(
            style,
            "align={align};spacingLeft={};spacingRight={};spacingTop={};fontFamily={font};fontSize={};fontColor={};fontStyle={};lineHeight={};",
            num(start.max(0.0)),
            num(end.max(0.0)),
            num(top),
            num(t.size),
            t.color,
            u8::from(t.bold),
            num(t.height / t.size)
        );
    }
    style
}

/// A connector edge: attached to the cells of the marks it joins (at the exact points
/// the scene's route leaves and enters them), the route's bends as waypoints.
fn arrow(w: &mut W, scene: &Scene, id: &str, a: &Arrow) -> Result<()> {
    let (Some(&first), Some(&last)) = (a.points.first(), a.points.last()) else {
        anyhow::bail!("an arrow needs two points");
    };
    let head = if a.head > 0.0 { format!("endArrow=block;endFill=1;endSize={};", num(a.head)) } else { "endArrow=none;".into() };
    let mut style = format!("edgeStyle=orthogonalEdgeStyle;rounded=0;html=1;startArrow=none;{head}{}", stroke_style(Some(&a.stroke)));
    // Where `p` lies on the cell of item `i`, as draw.io's constraint fractions.
    let constraint = |i: Option<usize>, p: (f64, f64)| {
        let (x0, y0, x1, y1) = scene.items.get(i?)?.shape.bounds();
        let frac = |v: f64, lo: f64, hi: f64| if hi > lo { (v - lo) / (hi - lo) } else { 0.5 };
        Some((format!("chart-{}", i? + 1), frac(p.0, x0, x1), frac(p.1, y0, y1)))
    };
    let mut attrs = vec![("id".to_string(), id.to_string()), ("value".into(), String::new())];
    if let Some((cell, fx, fy)) = constraint(a.from, first) {
        let _ = write!(style, "exitX={};exitY={};exitDx=0;exitDy=0;exitPerimeter=0;", turn(fx), turn(fy));
        attrs.push(("source".into(), cell));
    }
    if let Some((cell, fx, fy)) = constraint(a.to, last) {
        let _ = write!(style, "entryX={};entryY={};entryDx=0;entryDy=0;entryPerimeter=0;", turn(fx), turn(fy));
        attrs.push(("target".into(), cell));
    }
    attrs.splice(2..2, [("style".to_string(), style), ("edge".into(), "1".into()), ("parent".into(), "1".into())]);
    let mut e = BytesStart::new("mxCell");
    e.extend_attributes(attrs.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    w.write_event(Event::Start(e))?;
    start(w, "mxGeometry", &[("relative", "1"), ("as", "geometry")])?;
    empty(w, "mxPoint", &[("x", &num(first.0)), ("y", &num(first.1)), ("as", "sourcePoint")])?;
    empty(w, "mxPoint", &[("x", &num(last.0)), ("y", &num(last.1)), ("as", "targetPoint")])?;
    if a.points.len() > 2 {
        start(w, "Array", &[("as", "points")])?;
        for &(x, y) in &a.points[1..a.points.len() - 1] {
            empty(w, "mxPoint", &[("x", &num(x)), ("y", &num(y))])?;
        }
        w.write_event(Event::End(BytesEnd::new("Array")))?;
    }
    w.write_event(Event::End(BytesEnd::new("mxGeometry")))?;
    w.write_event(Event::End(BytesEnd::new("mxCell")))?;
    Ok(())
}

/// The stencil XML of `p`, in coordinates relative to its box at `(x0, y0)`.
fn stencil(p: &Path, x0: f64, y0: f64, w: f64, h: f64) -> String {
    let (x, y) = (|v: f64| num(v - x0), |v: f64| num(v - y0));
    let mut s = format!(r#"<shape w="{}" h="{}" aspect="variable" strokewidth="inherit"><foreground><path>"#, num(w), num(h));
    for seg in &p.segs {
        let _ = match *seg {
            Seg::Move(a, b) => write!(s, r#"<move x="{}" y="{}"/>"#, x(a), y(b)),
            Seg::Line(a, b) => write!(s, r#"<line x="{}" y="{}"/>"#, x(a), y(b)),
            Seg::Cubic(a, b, c, d, e, f) => write!(s, r#"<curve x1="{}" y1="{}" x2="{}" y2="{}" x3="{}" y3="{}"/>"#, x(a), y(b), x(c), y(d), x(e), y(f)),
            Seg::Arc { rx, ry, rotation, large, sweep, x: ex, y: ey } => write!(
                s,
                r#"<arc rx="{}" ry="{}" x-axis-rotation="{}" large-arc-flag="{}" sweep-flag="{}" x="{}" y="{}"/>"#,
                num(rx),
                num(ry),
                num(rotation),
                u8::from(large),
                u8::from(sweep),
                x(ex),
                y(ey)
            ),
            Seg::Close => write!(s, "<close/>"),
        };
    }
    s.push_str("</path>");
    s.push_str(match (p.fill.is_some(), p.stroke.is_some()) {
        (true, true) => "<fillstroke/>",
        (true, false) => "<fill/>",
        _ => "<stroke/>",
    });
    s.push_str("</foreground></shape>");
    s
}

/// draw.io's `Graph.compress`: base64 of raw deflate of `encodeURIComponent(xml)`.
fn compress(xml: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(stored_deflate(uri_encode(xml).as_bytes()))
}

/// JavaScript's `encodeURIComponent`.
fn uri_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Raw deflate (RFC 1951) of `data` as stored blocks: no compression, no crate.
fn stored_deflate(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 5 * (data.len() / 65535 + 1));
    let mut chunks = data.chunks(65535).peekable();
    if chunks.peek().is_none() {
        out.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
    }
    while let Some(chunk) = chunks.next() {
        out.push(u8::from(chunks.peek().is_none()));
        let len = u16::try_from(chunk.len()).expect("chunks are at most 65535 bytes");
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdg_chart::scene::{Baseline, Corners, Diamond, Frame, Gradient, Hatch, Item, Lights, Line, Rect, Role, Text, Wedge};

    /// Inflates stored blocks (the only kind [`stored_deflate`] writes), checking NLEN.
    fn inflate_stored(mut d: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let (head, rest) = d.split_at(5);
            assert_eq!(head[0] & 0b110, 0, "a stored block");
            let len = u16::from_le_bytes([head[1], head[2]]);
            assert_eq!(!len, u16::from_le_bytes([head[3], head[4]]));
            let (block, rest) = rest.split_at(usize::from(len));
            out.extend_from_slice(block);
            d = rest;
            if head[0] & 1 == 1 {
                assert!(d.is_empty());
                return out;
            }
        }
    }

    #[test]
    fn stored_deflate_round_trips_across_blocks() {
        for n in [0usize, 1, 65535, 65536, 200_000] {
            let data: Vec<u8> = (0..n).map(|i| (i * 7 % 251) as u8).collect();
            let packed = stored_deflate(&data);
            assert_eq!(packed.len(), n + 5 * n.div_ceil(65535).max(1));
            assert_eq!(inflate_stored(&packed), data, "{n} bytes");
        }
        assert_eq!(uri_encode("<a b=\"1\"/>é"), "%3Ca%20b%3D%221%22%2F%3E%C3%A9");
        let xml = "<shape/>";
        let raw = base64::engine::general_purpose::STANDARD.decode(compress(xml)).unwrap();
        assert_eq!(String::from_utf8(inflate_stored(&raw)).unwrap(), uri_encode(xml));
    }

    #[test]
    fn primitives_become_plain_cells() {
        let scene = Scene {
            width: 100.0,
            height: 80.0,
            background: "#fff".into(),
            font_family: "Inter".into(),
            items: vec![
                Item { role: Role::Mark, series: Some(0), name: None, datum: None, shape: Shape::Rect(Rect { x: 1.0, y: 2.0, w: 24.0, h: 30.0, fill: "#257de0".into(), corners: Corners::uniform(4.0), hatch: None }) },
                Item { role: Role::Grid, series: None, name: None, datum: None, shape: Shape::Line(Line { x1: 0.0, y1: 5.0, x2: 90.0, y2: 5.0, stroke: Stroke { color: "#eee".into(), width: 1.0, dash: None } }) },
                Item {
                    role: Role::Mark,
                    series: None,
                    name: None,
                    datum: None,
                    shape: Shape::Path(Path { segs: vec![Seg::Move(10.0, 10.0), Seg::Line(20.0, 10.0), Seg::Line(15.0, 20.0), Seg::Close], fill: Some("#000".into()), stroke: None }),
                },
            ],
            notes: Vec::new(),
            tooltips: false,
            lights: Lights::Datum, guide: None,
        };
        let x = render_chart_drawio(&scene).unwrap();
        assert!(x.contains(r#"<mxCell id="1" parent="0"/>"#));
        assert!(x.contains(r##"id="chart-1" value="" style="rounded=1;absoluteArcSize=1;arcSize=8;fillColor=#257de0;"##));
        assert!(x.contains(r#"style="endArrow=none;startArrow=none;"#) && x.contains(r#"as="targetPoint""#));
        let enc = x.split("shape=stencil(").nth(1).unwrap().split(')').next().unwrap();
        let raw = base64::engine::general_purpose::STANDARD.decode(enc).unwrap();
        let xml = String::from_utf8(inflate_stored(&raw)).unwrap();
        assert!(xml.starts_with("%3Cshape%20w%3D%2210%22%20h%3D%2210%22"), "{xml}");
    }

    #[test]
    fn a_hatched_rect_is_its_fill_then_a_pattern_cell_over_it() {
        let hatch = |kind| Some(Hatch { kind, color: "#555555".into(), spacing: 6.0, width: 1.25 });
        let rect = |x: f64, hatch| Item { role: Role::Mark, series: Some(1), name: None, datum: None, shape: Shape::Rect(Rect { x, y: 0.0, w: 20.0, h: 20.0, fill: "#cccccc".into(), corners: Corners::default(), hatch }) };
        let items = vec![rect(0.0, hatch(HatchKind::Forward)), rect(30.0, hatch(HatchKind::Back)), rect(60.0, hatch(HatchKind::Cross)), rect(90.0, None)];
        let x = render_chart_drawio(&Scene { width: 120.0, height: 20.0, background: "#fff".into(), font_family: "Inter".into(), items, notes: Vec::new(), tooltips: false, lights: Lights::Datum, guide: None }).unwrap();
        assert!(x.contains(r##"id="chart-1" value="" style="rounded=0;fillColor=#cccccc;"##), "{x}");
        assert!(x.contains(r##"id="chart-1-hatch" value="" style="rounded=0;fillColor=#555555;fillStyle=hatch;hachureGap=6;fillWeight=1.25;hachureAngle=-45;"##), "{x}");
        assert!(x.contains(r#"id="chart-2-hatch""#) && x.contains("fillStyle=hatch;hachureGap=6;fillWeight=1.25;hachureAngle=45;"), "135° turns the other way");
        assert!(x.contains(r#"id="chart-3-hatch""#) && x.contains("fillStyle=cross-hatch;"));
        assert!(!x.contains(r#"id="chart-4-hatch""#), "a plain rect is one cell");
    }

    #[test]
    fn a_colour_scale_is_a_cell_per_pair_of_stops_each_reaching_under_the_next() {
        let stops = vec![(0.0, "#111111".to_string()), (0.25, "#555555".to_string()), (1.0, "#999999".to_string())];
        let items = vec![Item { role: Role::Legend, series: None, name: None, datum: None, shape: Shape::Gradient(Gradient { x: 10.0, y: 0.0, w: 100.0, h: 10.0, stops }) }];
        let x = render_chart_drawio(&Scene { width: 120.0, height: 20.0, background: "#fff".into(), font_family: "Inter".into(), items, notes: Vec::new(), tooltips: false, lights: Lights::Datum, guide: None }).unwrap();
        let (a, b) = (cell(&x, "chart-1").unwrap(), cell(&x, "chart-1-2").unwrap());
        assert!(a.0.contains("fillColor=#111111;gradientColor=#555555;") && a.1.contains(r#"x="10""#) && a.1.contains(r#"width="26""#), "{a:?}");
        assert!(b.0.contains("fillColor=#555555;gradientColor=#999999;") && b.1.contains(r#"x="35""#) && b.1.contains(r#"width="75""#), "{b:?}");
    }

    /// The style and the geometry of the cell `id` (inside its `UserObject`, if any).
    fn cell<'a>(x: &'a str, id: &str) -> Option<(&'a str, &'a str)> {
        let rest = x.split_once(&format!(r#"id="{id}""#))?.1;
        let body = rest.split("</mxCell>").next()?;
        let style = body.split_once(r#"style=""#)?.1.split('"').next()?;
        let geometry = body.split_once("<mxGeometry ")?.1.split("/>").next()?;
        Some((style, geometry))
    }

    #[test]
    fn a_hatched_band_or_slice_gets_a_pattern_cell_of_its_own_shape() {
        let cloud = include_str!("../../../examples/sankey_cloud_cost_allocation/sankey_cloud_cost_allocation.yaml");
        let pie = "diagram_type: pie\ndata: {Support: 6, Compute: 48, Licences: 4, Storage: 21, Network: 12}\n";
        let donut = "diagram_type: donut\ndata: {Support: 6, Compute: 48, Licences: 4, Storage: 21, Network: 12}\n";
        for theme in ["mono-light", "mono-dark"] {
            for yaml in [cloud, pie, donut] {
                let payload = rdg_schema::chart::ChartPayload::from_yaml(yaml).unwrap();
                let scene = rdg_chart::layout(&payload, &rdg_render_core::theme::Theme::builtin(theme).unwrap()).unwrap();
                let x = render_chart_drawio(&scene).unwrap();
                let mut hatched = 0;
                for (n, item) in scene.items.iter().enumerate() {
                    let hatch = match &item.shape {
                        Shape::Hatched(h) => Some(&h.hatch),
                        Shape::Wedge(w) => w.hatch.as_ref(),
                        _ => continue,
                    };
                    let id = format!("chart-{}", n + 1);
                    let pattern = cell(&x, &format!("{id}-hatch"));
                    let Some(h) = hatch else {
                        assert!(pattern.is_none(), "{theme}: {id} is plain, one cell");
                        continue;
                    };
                    hatched += 1;
                    let ((style, geometry), (fill_style, fill_geometry)) = (pattern.unwrap_or_else(|| panic!("{theme}: {id} has no pattern cell")), cell(&x, &id).unwrap());
                    assert_eq!(geometry, fill_geometry, "{theme}: {id}'s pattern lies on it");
                    // The same outline (the stencil, or the slice's shape and angles), filled with the pattern.
                    assert_eq!(style.split("html=1;").next(), fill_style.split("html=1;").next(), "{theme}: {id}");
                    assert!(style.contains(&hatch_style(h)), "{theme}: {id}: {style}");
                    assert!(x.find(&format!(r#"id="{id}-hatch""#)) > x.find(&format!(r#"id="{id}""#)), "{theme}: the pattern goes over its mark");
                }
                assert!(hatched > 0, "{theme}: some mark is hatched");
                assert_eq!(x.matches("fillStyle=").count(), scene.items.iter().map(|i| match &i.shape {
                    Shape::Rect(r) => usize::from(r.hatch.is_some()),
                    Shape::Wedge(w) => usize::from(w.hatch.is_some()),
                    Shape::Hatched(_) => 1,
                    _ => 0,
                }).sum::<usize>(), "{theme}: one pattern cell per hatched mark");
            }
        }
    }

    #[test]
    fn a_turned_treemap_label_is_a_vertical_label_from_the_tiles_bottom_left() {
        let yaml = "diagram_type: treemap\nitems:\n  - {label: Big, value: 230}\n  - {label: Thin, children: [{label: sugiyama, value: 9}, {label: sequence, value: 8}]}\n";
        for theme in ["light", "mono-light"] {
            let payload = rdg_schema::chart::ChartPayload::from_yaml(yaml).unwrap();
            let scene = rdg_chart::layout(&payload, &rdg_render_core::theme::Theme::builtin(theme).unwrap()).unwrap();
            let x = render_chart_drawio(&scene).unwrap();
            let mut turned = 0;
            for (n, item) in scene.items.iter().enumerate() {
                let Shape::Card(c) = &item.shape else { continue };
                let (style, _) = cell(&x, &format!("chart-{}", n + 1)).unwrap();
                if c.lines.first().is_none_or(|t| t.rotate == 0.0) {
                    assert!(!style.contains("horizontal=0;"), "{theme}: level text stays level: {style}");
                    continue;
                }
                turned += 1;
                // Read bottom to top, 5 px in from the tile's bottom (the label's left); its line box
                // starts 1.12 px from the left edge (its top), which puts the capitals 5 px in too.
                assert!(style.contains("horizontal=0;align=left;spacingLeft=5;") && style.contains("verticalAlign=top;") && style.contains("spacingTop=1.12;"), "{theme}: {style}");
            }
            assert_eq!(turned, 2, "{theme}: both thin tiles turn their labels (a mono chip carries them)");
        }
    }

    #[test]
    fn a_named_mark_carries_its_name_as_a_tooltip_when_the_scene_asks() {
        let cell = Item { role: Role::Mark, series: Some(0), name: Some("Network › NAT gateway: 6".into()), datum: None, shape: Shape::Rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0, fill: "#257de0".into(), corners: Corners::default(), hatch: None }) };
        let scene = |tooltips| Scene { width: 10.0, height: 10.0, background: "#fff".into(), font_family: "Inter".into(), items: vec![cell.clone()], notes: Vec::new(), tooltips, lights: Lights::Datum, guide: None };
        let x = render_chart_drawio(&scene(true)).unwrap();
        assert!(x.contains(r#"<UserObject id="chart-1" label="" tooltip="Network › NAT gateway: 6">"#), "{x}");
        assert!(x.contains(r#"<mxCell style="rounded=0;"#) && x.rsplit("</mxCell>").next().is_some_and(|t| t.trim_start().starts_with("</UserObject>")), "{x}");
        assert!(!render_chart_drawio(&scene(false)).unwrap().contains("UserObject"));
    }

    #[test]
    fn a_dependency_arrow_is_an_edge_attached_to_its_bars() {
        let bar = |x: f64, y: f64| Item { role: Role::Mark, series: Some(0), name: None, datum: None, shape: Shape::Rect(Rect { x, y, w: 40.0, h: 10.0, fill: "#257de0".into(), corners: Corners::uniform(3.0), hatch: None }) };
        let stroke = Stroke { color: "#8792a2".into(), width: 1.0, dash: None };
        let arrow = Arrow { points: vec![(40.0, 5.0), (68.0, 5.0), (68.0, 30.0)], stroke, head: 5.0, from: Some(0), to: Some(1) };
        let diamond = Diamond { cx: 120.0, cy: 55.0, w: 10.0, h: 10.0, fill: "#111".into(), stroke: None };
        let items = vec![bar(0.0, 0.0), bar(60.0, 30.0), Item { role: Role::Mark, series: None, name: None, datum: None, shape: Shape::Arrow(arrow) }, Item { role: Role::Mark, series: None, name: None, datum: None, shape: Shape::Diamond(diamond) }];
        let x = render_chart_drawio(&Scene { width: 200.0, height: 100.0, background: "#fff".into(), font_family: "Inter".into(), items, notes: Vec::new(), tooltips: false, lights: Lights::Datum, guide: None }).unwrap();
        assert!(x.contains(r#"id="chart-3" value="" style="edgeStyle=orthogonalEdgeStyle;"#), "{x}");
        assert!(x.contains("endArrow=block;endFill=1;endSize=5;"));
        assert!(x.contains("exitX=1;exitY=0.5;") && x.contains("entryX=0.2;entryY=0;"), "{x}");
        assert!(x.contains(r#"edge="1" parent="1" source="chart-1" target="chart-2""#), "{x}");
        assert!(x.contains(r#"<mxPoint x="68" y="5"/>"#));
        assert!(x.contains(r#"style="rhombus;html=1;fillColor=#111;strokeColor=none;""#));
    }

    #[test]
    fn a_tree_card_keeps_its_muted_detail_and_its_elbow_has_no_head() {
        let text = |y: f64, s: &str, size: f64, bold: bool, color: &str| Text { x: 50.0, y, text: s.into(), anchor: Anchor::Middle, baseline: Baseline::Hanging, size, bold, color: color.into(), rotate: 0.0, width: 40.0, height: size * 1.2 };
        let card = |y: f64| Card { x: 20.0, y, w: 60.0, h: 40.0, fill: Some("#e8ecf1".into()), radius: 6.0, underline: None, lines: vec![text(y + 8.0, "CTO", 12.0, true, "#111827"), text(y + 22.4, "Ada & co", 11.0, false, "#5b6474")] };
        let stroke = Stroke { color: "#9aa3b2".into(), width: 1.25, dash: None };
        let elbow = Arrow { points: vec![(50.0, 40.0), (50.0, 80.0)], stroke, head: 0.0, from: Some(1), to: Some(2) };
        let items = vec![Item { role: Role::Mark, series: None, name: None, datum: None, shape: Shape::Arrow(elbow) }, Item { role: Role::Mark, series: None, name: None, datum: None, shape: Shape::Card(card(0.0)) }, Item { role: Role::Mark, series: None, name: None, datum: None, shape: Shape::Card(card(80.0)) }];
        let x = render_chart_drawio(&Scene { width: 100.0, height: 120.0, background: "#fff".into(), font_family: "Inter".into(), items, notes: Vec::new(), tooltips: false, lights: Lights::Datum, guide: None }).unwrap();
        assert!(x.contains("startArrow=none;endArrow=none;strokeColor=#9aa3b2;"), "{x}");
        assert!(x.contains(r#"source="chart-2" target="chart-3""#), "{x}");
        // The cell takes the label's style; the detail line its own size, colour and weight.
        assert!(x.contains(r#"value="CTO&lt;br&gt;&lt;span style=&quot;font-size: 11px; color: #5b6474; font-weight: normal;&quot;&gt;Ada &amp;amp; co&lt;/span&gt;""#), "{x}");
        assert!(x.contains("fontSize=12;fontColor=#111827;fontStyle=1;"), "{x}");
    }

    #[test]
    fn slices_are_native_pie_and_ring_shapes() {
        let stroke = Stroke { color: "#ffffff".into(), width: 2.0, dash: None };
        let wedge = Wedge { cx: 100.0, cy: 100.0, r: 50.0, inner: 0.0, start: 0.0, end: 0.52747, fill: "#257de0".into(), stroke: Some(stroke), hatch: None };
        let ring = Wedge { inner: 30.0, start: 0.52747, end: 1.0, ..wedge.clone() };
        let full = Wedge { start: 0.0, end: 1.0, ..ring.clone() };
        let items = [wedge, ring, full].map(|w| Item { role: Role::Mark, series: Some(0), name: None, datum: None, shape: Shape::Wedge(w) }).to_vec();
        let x = render_chart_drawio(&Scene { width: 200.0, height: 200.0, background: "#fff".into(), font_family: "Inter".into(), items, notes: Vec::new(), tooltips: false, lights: Lights::Datum, guide: None }).unwrap();
        assert!(x.contains(r##"style="shape=mxgraph.basic.pie;startAngle=0;endAngle=0.5275;html=1;fillColor=#257de0;strokeColor=#ffffff;strokeWidth=2;""##), "{x}");
        assert!(x.contains("shape=mxgraph.basic.partConcEllipse;startAngle=0.5275;endAngle=1;arcWidth=0.4;"));
        assert!(x.contains("shape=mxgraph.basic.donut;dx=20;"));
        assert!(x.contains(r#"<mxGeometry x="50" y="50" width="100" height="100" as="geometry"/>"#));
    }

    #[test]
    fn a_frame_is_a_container_whose_members_are_its_children() {
        let text = |x: f64, y: f64, s: &str| Text { x, y, text: s.into(), anchor: Anchor::Start, baseline: Baseline::Hanging, size: 12.0, bold: true, color: "#111827".into(), rotate: 0.0, width: 30.0, height: 14.4 };
        let card = |x: f64, y: f64, w: f64, h: f64, label: &str| Card { x, y, w, h, fill: Some("#eceff3".into()), radius: 6.0, underline: None, lines: vec![text(x + 10.0, y + 8.0, label)] };
        let item = |shape| Item { role: Role::Mark, series: None, name: None, datum: None, shape };
        let bar = Rect { x: 35.0, y: 75.0, w: 3.0, h: 30.0, fill: "#dc3c3d".into(), corners: Corners::uniform(1.5), hatch: None };
        let items = vec![
            item(Shape::Frame(Frame { card: card(20.0, 30.0, 200.0, 300.0, "To do"), header: 40.0, members: vec![1] })),
            item(Shape::Frame(Frame { card: card(30.0, 70.0, 180.0, 40.0, "Fix login"), header: 0.0, members: vec![2] })),
            item(Shape::Rect(bar)),
        ];
        let x = render_chart_drawio(&Scene { width: 240.0, height: 340.0, background: "#fff".into(), font_family: "Inter".into(), items, notes: Vec::new(), tooltips: false, lights: Lights::Datum, guide: None }).unwrap();
        assert!(x.contains(r##"id="chart-1" value="To do" style="swimlane;startSize=40;swimlaneLine=0;swimlaneFillColor=#eceff3;container=1;collapsible=0;"##), "{x}");
        assert!(x.contains(r##"id="chart-2" value="Fix login" style="container=1;collapsible=0;rounded=1;"##), "{x}");
        // Each child sits in its parent's frame, at its offset from the parent's corner.
        let flat: String = x.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(flat.contains(r#"vertex="1" parent="chart-1"> <mxGeometry x="10" y="40" width="180" height="40""#), "{x}");
        assert!(flat.contains(r#"vertex="1" parent="chart-2"> <mxGeometry x="5" y="5" width="3" height="30""#), "{x}");
    }

    #[test]
    fn a_tooltipped_member_of_a_frame_keeps_its_parent_inside_the_user_object() {
        let label = Text { x: 30.0, y: 38.0, text: "To do".into(), anchor: Anchor::Start, baseline: Baseline::Hanging, size: 12.0, bold: true, color: "#111827".into(), rotate: 0.0, width: 30.0, height: 14.4 };
        let lane = Card { x: 20.0, y: 30.0, w: 200.0, h: 300.0, fill: Some("#eceff3".into()), radius: 6.0, underline: None, lines: vec![label] };
        let bar = Rect { x: 35.0, y: 75.0, w: 150.0, h: 30.0, fill: "#257de0".into(), corners: Corners::default(), hatch: None };
        let items = vec![
            Item { role: Role::Mark, series: None, name: None, datum: None, shape: Shape::Frame(Frame { card: lane, header: 40.0, members: vec![1] }) },
            Item { role: Role::Mark, series: Some(0), name: Some("Fix login".into()), datum: None, shape: Shape::Rect(bar) },
        ];
        let x = render_chart_drawio(&Scene { width: 240.0, height: 340.0, background: "#fff".into(), font_family: "Inter".into(), items, notes: Vec::new(), tooltips: true, lights: Lights::Datum, guide: None }).unwrap();
        let flat: String = x.split_whitespace().collect::<Vec<_>>().join(" ");
        // The tooltip goes on the UserObject; the parent and the frame-relative geometry on its mxCell.
        assert!(flat.contains(r#"<UserObject id="chart-2" label="" tooltip="Fix login"> <mxCell style="rounded=0;"#), "{x}");
        assert!(flat.contains(r#"vertex="1" parent="chart-1"> <mxGeometry x="15" y="45" width="150" height="30" as="geometry"/> </mxCell> </UserObject>"#), "{x}");
    }
}
