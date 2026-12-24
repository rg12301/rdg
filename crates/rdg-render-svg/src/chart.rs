//! SVG for a chart [`Scene`]: one plain element per primitive, numbers with at most two
//! decimals, so the output is deterministic.

use std::io::Cursor;

use anyhow::Result;
use quick_xml::Writer;
use quick_xml::events::{BytesDecl, BytesText, Event};

use rdg_chart::scene::{Anchor, Corners, Frame, Gradient, Hatch, HatchKind, Item, Role, Scene, Seg, Shape, Stroke, Text, num, split_alpha};

use crate::{W, close, el, open, text_el};

/// The SVG document of `scene`.
///
/// # Errors
///
/// XML serialisation failing (practically infallible).
pub fn render_chart_svg(scene: &Scene) -> Result<String> {
    let mut buf = Vec::with_capacity(16384);
    let mut w = Writer::new_with_indent(Cursor::new(&mut buf), b' ', 2);
    w.write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))?;
    open(
        &mut w,
        "svg",
        &[
            ("xmlns", "http://www.w3.org/2000/svg".into()),
            ("version", "1.1".into()),
            ("width", num(scene.width)),
            ("height", num(scene.height)),
            ("viewBox", format!("0 0 {} {}", num(scene.width), num(scene.height))),
            ("font-family", scene.font_family.clone()),
        ],
    )?;
    // Each distinct hatch becomes one pattern, numbered in order of first use.
    let mut hatches: Vec<&Hatch> = Vec::new();
    for item in &scene.items {
        let hatch = match &item.shape {
            Shape::Rect(r) => r.hatch.as_ref(),
            Shape::Wedge(w) => w.hatch.as_ref(),
            _ => None,
        };
        if let Some(h) = hatch.filter(|h| !hatches.contains(h)) {
            hatches.push(h);
        }
    }
    // Each distinct pair of gradient ends becomes one linear gradient.
    let mut ramps: Vec<(&str, &str)> = Vec::new();
    for item in &scene.items {
        if let Shape::Gradient(g) = &item.shape {
            let ends = (g.from.as_str(), g.to.as_str());
            if !ramps.contains(&ends) {
                ramps.push(ends);
            }
        }
    }
    if !hatches.is_empty() || !ramps.is_empty() {
        open(&mut w, "defs", &[])?;
        for (i, (from, to)) in ramps.iter().enumerate() {
            open(&mut w, "linearGradient", &[("id", format!("ramp-{i}")), ("x1", "0".into()), ("y1", "0".into()), ("x2", "1".into()), ("y2", "0".into())])?;
            el(&mut w, "stop", &[("offset", "0".into()), ("stop-color", (*from).to_string())])?;
            el(&mut w, "stop", &[("offset", "1".into()), ("stop-color", (*to).to_string())])?;
            close(&mut w, "linearGradient")?;
        }
        for (i, h) in hatches.iter().enumerate() {
            let s = num(h.spacing);
            let angle = if h.kind == HatchKind::Back { "135" } else { "45" };
            open(&mut w, "pattern", &[("id", format!("hatch-{i}")), ("patternUnits", "userSpaceOnUse".into()), ("width", s.clone()), ("height", s.clone()), ("patternTransform", format!("rotate({angle})"))])?;
            let line = |w: &mut W, x2: &str, y2: &str| el(w, "line", &[("x1", "0".into()), ("y1", "0".into()), ("x2", x2.into()), ("y2", y2.into()), ("stroke", h.color.clone()), ("stroke-width", num(h.width))]);
            line(&mut w, "0", &s)?;
            if h.kind == HatchKind::Cross {
                line(&mut w, &s, "0")?;
            }
            close(&mut w, "pattern")?;
        }
        close(&mut w, "defs")?;
    }
    el(&mut w, "rect", &[("width", "100%".into()), ("height", "100%".into()), ("fill", scene.background.clone())])?;
    for item in &scene.items {
        let titled = item.role == Role::Mark && item.name.is_some();
        if titled {
            open(&mut w, "g", &[])?;
            open(&mut w, "title", &[])?;
            w.write_event(Event::Text(BytesText::new(item.name.as_deref().unwrap_or_default())))?;
            close(&mut w, "title")?;
        }
        shape(&mut w, item, &hatches, &ramps)?;
        if titled {
            close(&mut w, "g")?;
        }
    }
    close(&mut w, "svg")?;
    Ok(String::from_utf8(buf)?)
}

/// `fill` (and `fill-opacity` for a `#rrggbbaa` colour).
fn fill_attrs(fill: &str) -> Vec<(&'static str, String)> {
    let (color, alpha) = split_alpha(fill);
    let mut a = vec![("fill", color.to_string())];
    if let Some(alpha) = alpha {
        a.push(("fill-opacity", num(alpha)));
    }
    a
}

fn stroke_attrs(s: &Stroke) -> Vec<(&'static str, String)> {
    let mut a = vec![("stroke", s.color.clone()), ("stroke-width", num(s.width))];
    if let Some(d) = &s.dash {
        a.push(("stroke-dasharray", d.clone()));
    }
    a
}

/// A rectangle with per-corner radii as a path.
fn rounded_rect(x: f64, y: f64, w: f64, h: f64, c: Corners) -> String {
    let arc = |d: &mut String, r: f64, ex: f64, ey: f64| {
        if r > 0.0 {
            d.push_str(&format!("A{} {} 0 0 1 {} {}", num(r), num(r), num(ex), num(ey)));
        }
    };
    let mut d = format!("M{} {}H{}", num(x + c.tl), num(y), num(x + w - c.tr));
    arc(&mut d, c.tr, x + w, y + c.tr);
    d.push_str(&format!("V{}", num(y + h - c.br)));
    arc(&mut d, c.br, x + w - c.br, y + h);
    d.push_str(&format!("H{}", num(x + c.bl)));
    arc(&mut d, c.bl, x, y + h - c.bl);
    d.push_str(&format!("V{}", num(y + c.tl)));
    arc(&mut d, c.tl, x + c.tl, y);
    d.push('Z');
    d
}

fn path_data(segs: &[Seg]) -> String {
    let mut d = String::new();
    for s in segs {
        match *s {
            Seg::Move(x, y) => d.push_str(&format!("M{} {}", num(x), num(y))),
            Seg::Line(x, y) => d.push_str(&format!("L{} {}", num(x), num(y))),
            Seg::Cubic(a, b, c, e, x, y) => d.push_str(&format!("C{} {} {} {} {} {}", num(a), num(b), num(c), num(e), num(x), num(y))),
            Seg::Arc { rx, ry, rotation, large, sweep, x, y } => {
                d.push_str(&format!("A{} {} {} {} {} {} {}", num(rx), num(ry), num(rotation), u8::from(large), u8::from(sweep), num(x), num(y)));
            }
            Seg::Close => d.push('Z'),
        }
    }
    d
}

fn shape(w: &mut W, item: &Item, hatches: &[&Hatch], ramps: &[(&str, &str)]) -> Result<()> {
    match &item.shape {
        Shape::Gradient(Gradient { x, y, w: gw, h, from, to }) => {
            let i = ramps.iter().position(|r| *r == (from.as_str(), to.as_str())).expect("every gradient's ends are in the defs");
            el(w, "rect", &[("x", num(*x)), ("y", num(*y)), ("width", num(*gw)), ("height", num(*h)), ("fill", format!("url(#ramp-{i})"))])?;
        }
        Shape::Rect(r) => {
            let geometry = |fill: String| -> Vec<(&'static str, String)> {
                if r.corners.is_uniform() {
                    let mut a = vec![("x", num(r.x)), ("y", num(r.y)), ("width", num(r.w)), ("height", num(r.h))];
                    if r.corners.tl > 0.0 {
                        a.push(("rx", num(r.corners.tl)));
                    }
                    a.extend(fill_attrs(&fill));
                    a
                } else {
                    let mut a = vec![("d", rounded_rect(r.x, r.y, r.w, r.h, r.corners))];
                    a.extend(fill_attrs(&fill));
                    a
                }
            };
            let name = if r.corners.is_uniform() { "rect" } else { "path" };
            el(w, name, &geometry(r.fill.clone()))?;
            if let Some(i) = r.hatch.as_ref().and_then(|h| hatches.iter().position(|x| *x == h)) {
                el(w, name, &geometry(format!("url(#hatch-{i})")))?;
            }
        }
        Shape::Line(l) => {
            let mut a = vec![("x1", num(l.x1)), ("y1", num(l.y1)), ("x2", num(l.x2)), ("y2", num(l.y2))];
            a.extend(stroke_attrs(&l.stroke));
            if l.x1 == l.x2 || l.y1 == l.y2 {
                a.push(("shape-rendering", "crispEdges".into()));
            }
            el(w, "line", &a)?;
        }
        Shape::Polyline(p) => {
            let pts: Vec<String> = p.points.iter().map(|&(x, y)| format!("{},{}", num(x), num(y))).collect();
            let mut a = vec![("points", pts.join(" ")), ("fill", "none".into())];
            a.extend(stroke_attrs(&p.stroke));
            a.push(("stroke-linejoin", "round".into()));
            a.push(("stroke-linecap", "round".into()));
            el(w, "polyline", &a)?;
        }
        Shape::Path(p) => {
            let (fill, opacity) = split_alpha(p.fill.as_deref().unwrap_or("none"));
            let mut a = vec![("d", path_data(&p.segs)), ("fill", fill.to_string())];
            if let Some(o) = opacity {
                a.push(("fill-opacity", num(o)));
            }
            if let Some(s) = &p.stroke {
                a.extend(stroke_attrs(s));
            }
            el(w, "path", &a)?;
        }
        Shape::Wedge(wg) => {
            // The separator is the stroke, drawn again over a hatch so it stays on top.
            let attrs = |fill: String| {
                let mut a = vec![("d", path_data(&wg.segs())), ("fill", fill)];
                if let Some(s) = &wg.stroke {
                    a.extend(stroke_attrs(s));
                    a.push(("stroke-linejoin", "round".into()));
                }
                a
            };
            el(w, "path", &attrs(wg.fill.clone()))?;
            if let Some(i) = wg.hatch.as_ref().and_then(|h| hatches.iter().position(|x| *x == h)) {
                el(w, "path", &attrs(format!("url(#hatch-{i})")))?;
            }
        }
        Shape::Circle(c) => {
            let mut a = vec![("cx", num(c.cx)), ("cy", num(c.cy)), ("r", num(c.r))];
            a.extend(fill_attrs(c.fill.as_deref().unwrap_or("none")));
            if let Some(s) = &c.stroke {
                a.extend(stroke_attrs(s));
            }
            el(w, "circle", &a)?;
        }
        Shape::Text(t) => text(w, t)?,
        // A frame's members are items of their own, drawn after it.
        Shape::Card(c) | Shape::Frame(Frame { card: c, .. }) => {
            if let Some(fill) = &c.fill {
                let mut a = vec![("x", num(c.x)), ("y", num(c.y)), ("width", num(c.w)), ("height", num(c.h))];
                if c.radius > 0.0 {
                    a.push(("rx", num(c.radius)));
                }
                a.push(("fill", fill.clone()));
                el(w, "rect", &a)?;
            }
            if let Some(s) = &c.underline {
                let y = num(c.y + c.h);
                let mut a = vec![("x1", num(c.x)), ("y1", y.clone()), ("x2", num(c.x + c.w)), ("y2", y)];
                a.extend(stroke_attrs(s));
                el(w, "line", &a)?;
            }
            for t in &c.lines {
                text(w, t)?;
            }
        }
        Shape::Link(l) => {
            let mut a = vec![("d", path_data(&l.segs())), ("fill", "none".into())];
            a.extend(stroke_attrs(&l.stroke));
            el(w, "path", &a)?;
        }
        Shape::Diamond(d) => {
            let pts: Vec<String> = d.corners().iter().map(|&(x, y)| format!("{},{}", num(x), num(y))).collect();
            let mut a = vec![("points", pts.join(" ")), ("fill", d.fill.clone())];
            if let Some(s) = &d.stroke {
                a.extend(stroke_attrs(s));
            }
            el(w, "polygon", &a)?;
        }
        Shape::Arrow(ar) if ar.head <= 0.0 => {
            let pts: Vec<String> = ar.points.iter().map(|&(x, y)| format!("{},{}", num(x), num(y))).collect();
            let mut a = vec![("points", pts.join(" ")), ("fill", "none".into())];
            a.extend(stroke_attrs(&ar.stroke));
            el(w, "polyline", &a)?;
        }
        Shape::Arrow(ar) => {
            // The line stops at the head's base; the head is a filled triangle to the tip.
            let n = ar.points.len();
            let (Some(&tip), Some(&prev)) = (ar.points.last(), n.checked_sub(2).and_then(|i| ar.points.get(i))) else { return Ok(()) };
            let len = (tip.0 - prev.0).hypot(tip.1 - prev.1).max(1e-9);
            let (ux, uy) = ((tip.0 - prev.0) / len, (tip.1 - prev.1) / len);
            let base = (tip.0 - ux * ar.head, tip.1 - uy * ar.head);
            let mut pts: Vec<String> = ar.points[..n - 1].iter().map(|&(x, y)| format!("{},{}", num(x), num(y))).collect();
            pts.push(format!("{},{}", num(base.0), num(base.1)));
            let mut a = vec![("points", pts.join(" ")), ("fill", "none".into())];
            a.extend(stroke_attrs(&ar.stroke));
            el(w, "polyline", &a)?;
            let half = ar.head * 0.6;
            let (l, r) = ((base.0 - uy * half, base.1 + ux * half), (base.0 + uy * half, base.1 - ux * half));
            let d = format!("M{} {}L{} {}L{} {}Z", num(tip.0), num(tip.1), num(l.0), num(l.1), num(r.0), num(r.1));
            el(w, "path", &[("d", d), ("fill", ar.stroke.color.clone())])?;
        }
    }
    Ok(())
}

fn text(w: &mut W, t: &Text) -> Result<()> {
    let anchor = match t.anchor {
        Anchor::Start => "start",
        Anchor::Middle => "middle",
        Anchor::End => "end",
    };
    let y = t.baseline_y();
    let mut a = vec![("x", num(t.x)), ("y", num(y)), ("text-anchor", anchor.into()), ("font-size", num(t.size))];
    if t.bold {
        a.push(("font-weight", "bold".into()));
    }
    a.push(("fill", t.color.clone()));
    if t.rotate != 0.0 {
        a.push(("transform", format!("rotate({} {} {})", num(t.rotate), num(t.x), num(t.y))));
    }
    text_el(w, &a, &t.text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdg_chart::scene::{Arrow, Baseline, Diamond, Rect, Side, Text, Wedge};

    fn item(shape: Shape) -> Item {
        Item { role: Role::Mark, series: Some(0), name: Some("a · Q1: 3".into()), shape }
    }

    #[test]
    fn a_scene_becomes_plain_svg_with_trimmed_numbers() {
        let hatch = Hatch { kind: HatchKind::Cross, color: "#fff".into(), spacing: 6.0, width: 1.25 };
        let scene = Scene {
            width: 200.0,
            height: 100.0,
            background: "#ffffff".into(),
            font_family: "Inter".into(),
            items: vec![
                item(Shape::Rect(Rect { x: 10.0, y: 20.125, w: 24.0, h: 50.0, fill: "#257de0".into(), corners: Corners::data_end(4.0, Side::Top), hatch: Some(hatch) })),
                item(Shape::Text(Text { x: 5.0, y: 5.0, text: "<Q1>".into(), anchor: Anchor::End, baseline: Baseline::Hanging, size: 11.0, bold: false, color: "#111".into(), rotate: 0.0, width: 20.0, height: 10.0 })),
            ],
            notes: Vec::new(),
            tooltips: false,
        };
        let svg = render_chart_svg(&scene).unwrap();
        assert!(svg.contains(r##"d="M14 20.13H30A4 4 0 0 1 34 24.13V70.13H10V24.13A4 4 0 0 1 14 20.13Z" fill="#257de0""##), "{svg}");
        assert!(svg.contains(r#"fill="url(#hatch-0)""#) && svg.contains("<pattern id=\"hatch-0\""));
        assert!(svg.contains("<title>a · Q1: 3</title>"));
        assert!(svg.contains(r#"y="12.8" text-anchor="end""#) && svg.contains("&lt;Q1&gt;"));
    }

    #[test]
    fn a_diamond_is_a_polygon_and_an_arrow_ends_in_a_head() {
        let stroke = Stroke { color: "#8792a2".into(), width: 1.0, dash: None };
        let diamond = Diamond { cx: 50.0, cy: 20.0, w: 10.0, h: 10.0, fill: "#111827".into(), stroke: None };
        let arrow = Arrow { points: vec![(0.0, 10.0), (20.0, 10.0), (20.0, 40.0)], stroke, head: 5.0, from: None, to: None };
        let scene = Scene { width: 100.0, height: 50.0, background: "#ffffff".into(), font_family: "Inter".into(), items: vec![item(Shape::Diamond(diamond)), item(Shape::Arrow(arrow))], notes: Vec::new(), tooltips: false };
        let svg = render_chart_svg(&scene).unwrap();
        assert!(svg.contains(r##"<polygon points="50,15 55,20 50,25 45,20" fill="#111827"/>"##), "{svg}");
        assert!(svg.contains(r#"<polyline points="0,10 20,10 20,35" fill="none""#), "{svg}");
        assert!(svg.contains(r##"<path d="M20 40L17 35L23 35Z" fill="#8792a2"/>"##), "{svg}");
        // A connector with no head (a tree's elbow) runs to its last point, with no triangle.
        let stroke = Stroke { color: "#9aa3b2".into(), width: 1.25, dash: None };
        let elbow = Arrow { points: vec![(10.0, 0.0), (10.0, 9.0), (30.0, 9.0), (30.0, 18.0)], stroke, head: 0.0, from: None, to: None };
        let scene = Scene { width: 40.0, height: 20.0, background: "#ffffff".into(), font_family: "Inter".into(), items: vec![item(Shape::Arrow(elbow))], notes: Vec::new(), tooltips: false };
        let svg = render_chart_svg(&scene).unwrap();
        assert!(svg.contains(r##"<polyline points="10,0 10,9 30,9 30,18" fill="none" stroke="#9aa3b2" stroke-width="1.25"/>"##), "{svg}");
        assert!(!svg.contains("<path"), "{svg}");
    }

    #[test]
    fn a_wedge_is_an_exact_arc_path_with_its_separator() {
        let stroke = Stroke { color: "#ffffff".into(), width: 2.0, dash: None };
        let wedge = Wedge { cx: 100.0, cy: 100.0, r: 50.0, inner: 30.0, start: 0.0, end: 0.25, fill: "#257de0".into(), stroke: Some(stroke), hatch: None };
        let scene = Scene { width: 200.0, height: 200.0, background: "#ffffff".into(), font_family: "Inter".into(), items: vec![item(Shape::Wedge(wedge))], notes: Vec::new(), tooltips: false };
        let svg = render_chart_svg(&scene).unwrap();
        assert!(svg.contains(r##"d="M100 70L100 50A50 50 0 0 1 150 100L130 100A30 30 0 0 0 100 70Z" fill="#257de0" stroke="#ffffff" stroke-width="2""##), "{svg}");
    }
}
