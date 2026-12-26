//! SVG for a chart [`Scene`]: one plain element per primitive, numbers with at most two
//! decimals, so the output is deterministic.

use std::collections::HashMap;
use std::io::Cursor;

use anyhow::Result;
use quick_xml::Writer;
use quick_xml::events::{BytesDecl, BytesText, Event};

use rdg_chart::scene::{Anchor, Arrow, Corners, Frame, Gradient, Hatch, HatchKind, Hatched, Item, Join, Lights, Role, Scene, Seg, Shape, Stroke, Text, num, split_alpha};

use rdg_render_core::theme::Theme;
use rdg_schema::Interactive;

use crate::{W, close, el, interactive, open, readout, text_el};

/// With more marks than this, tabbing visits the legend rows and one mark per series.
const TAB_STOPS: usize = 60;

/// The SVG document of `scene`, drawn in `theme`; with `fx.highlight` or
/// `fx.tooltips`, the interactive one (docs sections 305 and 308). The other effects write
/// nothing here, and every named mark has its `<title>` either way.
///
/// # Errors
///
/// XML serialisation failing (practically infallible).
pub fn render_chart_svg(scene: &Scene, theme: &Theme, fx: Interactive) -> Result<String> {
    // A tree's or mind map's cards have no name but their own text: no readout.
    let fx = Interactive { tooltips: fx.tooltips && scene.items.iter().any(|it| it.role == Role::Mark && it.name.is_some()), ..fx };
    // The plain document names the interactive one, so two charts on a page never share an id.
    let root = if fx.highlight || fx.tooltips { Some(interactive::hashed_id(&render_chart_svg(scene, theme, Interactive::default())?)) } else { None };
    let mut buf = Vec::with_capacity(16384);
    let mut w = Writer::new_with_indent(Cursor::new(&mut buf), b' ', 2);
    w.write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))?;
    let guide = scene.guide.as_ref().filter(|_| fx.tooltips);
    let mut attrs = vec![
        ("xmlns", "http://www.w3.org/2000/svg".into()),
        ("version", "1.1".into()),
        ("width", num(scene.width)),
        ("height", num(scene.height)),
        ("viewBox", format!("0 0 {} {}", num(scene.width), num(scene.height))),
        ("font-family", scene.font_family.clone()),
    ];
    if let Some(id) = &root {
        let lights = match &scene.lights {
            Lights::Series | Lights::Sets(_) => "series",
            Lights::Datum => "datum",
            Lights::Flow(_) => "flow",
            Lights::Cross { .. } => "cross",
        };
        attrs.extend([("id", id.clone()), ("class", "rdg".into()), ("role", "graphics-document".into()), ("aria-roledescription", "chart".into()), ("data-lights", lights.into())]);
        attrs.extend(guide.map(|g| ("data-guide", readout::guide_attr(g))));
    }
    open(&mut w, "svg", &attrs)?;
    // Each distinct hatch becomes one pattern, numbered in order of first use.
    let mut hatches: Vec<&Hatch> = Vec::new();
    for item in &scene.items {
        let hatch = match &item.shape {
            Shape::Rect(r) => r.hatch.as_ref(),
            Shape::Wedge(w) => w.hatch.as_ref(),
            Shape::Hatched(h) => Some(&h.hatch),
            _ => None,
        };
        if let Some(h) = hatch.filter(|h| !hatches.contains(h)) {
            hatches.push(h);
        }
    }
    // Each distinct run of colour stops becomes one linear gradient.
    let mut ramps: Vec<&[(f64, String)]> = Vec::new();
    for item in &scene.items {
        if let Shape::Gradient(g) = &item.shape {
            if !ramps.contains(&g.stops.as_slice()) {
                ramps.push(&g.stops);
            }
        }
    }
    // An SVG inlined in a page shares the page's ids, so an interactive one prefixes its own.
    let defs = Defs { prefix: root.as_ref().map(|id| format!("{id}-")).unwrap_or_default(), hatches, ramps };
    let Defs { prefix, hatches, ramps } = &defs;
    if !hatches.is_empty() || !ramps.is_empty() || root.is_some() {
        open(&mut w, "defs", &[])?;
        if let Some(id) = &root {
            interactive::write_chart_effects(&mut w, id, theme, &scene.lights, fx, guide.is_some())?;
        }
        for (i, stops) in ramps.iter().enumerate() {
            open(&mut w, "linearGradient", &[("id", format!("{prefix}ramp-{i}")), ("x1", "0".into()), ("y1", "0".into()), ("x2", "1".into()), ("y2", "0".into())])?;
            for (at, color) in *stops {
                // Two decimals of a percent: two of the plain offset would be a px off on the bar.
                el(&mut w, "stop", &[("offset", format!("{}%", num(at * 100.0))), ("stop-color", color.clone())])?;
            }
            close(&mut w, "linearGradient")?;
        }
        for (i, h) in hatches.iter().enumerate() {
            let s = num(h.spacing);
            let angle = if h.kind == HatchKind::Back { "135" } else { "45" };
            open(&mut w, "pattern", &[("id", format!("{prefix}hatch-{i}")), ("patternUnits", "userSpaceOnUse".into()), ("width", s.clone()), ("height", s.clone()), ("patternTransform", format!("rotate({angle})"))])?;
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
    // Plain connectors (no head, no title) leaving one mark in one stroke, such as a
    // tree parent's elbows, are one path where the first of them stands, so the
    // stretches they share are inked once: each member with its item.
    let mut families: Vec<Vec<(usize, &Arrow)>> = Vec::new();
    let mut later = vec![false; scene.items.len()];
    for (i, item) in scene.items.iter().enumerate() {
        let Shape::Arrow(a) = &item.shape else { continue };
        if a.head > 0.0 || a.from.is_none() || item.name.is_some() {
            continue;
        }
        match families.iter_mut().find(|f| f[0].1.from == a.from && f[0].1.stroke == a.stroke) {
            Some(f) => {
                f.push((i, a));
                later[i] = true;
            }
            None => families.push(vec![(i, a)]),
        }
    }
    let mut stops = if root.is_some() { stops(scene, guide.is_none()) } else { HashMap::new() };
    let mut parts = if root.is_some() { parts(scene, &stops) } else { vec![None; scene.items.len()] };
    if !fx.highlight {
        // Only the data have a readout.
        parts.iter_mut().for_each(|p| *p = p.filter(|p| matches!(p, Part::Datum(..))));
    }
    let mut within: Option<Part> = None;
    for (i, item) in scene.items.iter().enumerate() {
        if later[i] {
            continue;
        }
        let family = families.iter().find(|f| f[0].0 == i && f.len() > 1);
        if parts[i] != within {
            if within.is_some() {
                close(&mut w, "g")?;
            }
            within = parts[i];
            if let Some(part) = within {
                let data = family.map_or_else(|| item.datum.into_iter().collect(), |f| f.iter().filter_map(|m| scene.items[m.0].datum).collect());
                let named = if fx.tooltips { readout::mark_attrs(scene, i) } else { Vec::new() };
                open_part(&mut w, scene, i, part, data, family.map(|f| ways(f)), named, &mut stops)?;
            }
        }
        if let Some(f) = family {
            let arrows: Vec<&Arrow> = f.iter().map(|m| m.1).collect();
            let mut attrs = vec![("d", connector_path(&arrows)), ("fill", "none".into())];
            attrs.extend(stroke_attrs(&arrows[0].stroke));
            el(&mut w, "path", &attrs)?;
            continue;
        }
        let titled = item.role == Role::Mark && item.name.is_some();
        if titled {
            open(&mut w, "g", &[])?;
            open(&mut w, "title", &[])?;
            w.write_event(Event::Text(BytesText::new(item.name.as_deref().unwrap_or_default())))?;
            close(&mut w, "title")?;
        }
        shape(&mut w, item, &defs)?;
        if titled {
            close(&mut w, "g")?;
        }
    }
    if within.is_some() {
        close(&mut w, "g")?;
    }
    close(&mut w, "svg")?;
    Ok(String::from_utf8(buf)?)
}

/// The document's hatch patterns and gradients, numbered by place, their ids behind `prefix`.
struct Defs<'a> {
    prefix: String,
    hatches: Vec<&'a Hatch>,
    ramps: Vec<&'a [(f64, String)]>,
}

impl Defs<'_> {
    fn hatch(&self, i: usize) -> String {
        format!("url(#{}hatch-{i})", self.prefix)
    }

    fn ramp(&self, i: usize) -> String {
        format!("url(#{}ramp-{i})", self.prefix)
    }
}

/// The group an item is written in in an interactive chart; consecutive items of one part
/// share it.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// Marks and labels of a datum, in a series.
    Datum(usize, Option<usize>),
    /// A line between marks that is no datum of the reader's (a waterfall's connector, a
    /// journey's track): it fades with the rest and never answers the pointer.
    Tie,
    /// The legend row of a series.
    Row(usize),
    /// The name of a series among the marks (a git graph's branch).
    Name(usize),
    /// A frame item (a baseline, a today line) drawn over the marks.
    Over,
}

/// The part of each item; `None` for one that neither lights nor covers a mark.
fn parts(scene: &Scene, named: &HashMap<usize, (String, bool)>) -> Vec<Option<Part>> {
    let mut marks: Vec<(f64, f64, f64, f64)> = Vec::new();
    let part = |item: &Item| match (item.role, item.datum, item.series) {
        (Role::Legend, ..) => item.series.map(Part::Row),
        (Role::Mark, Some(d), None) if !named.contains_key(&d) && !matches!(scene.lights, Lights::Flow(_)) => Some(Part::Tie),
        (role, Some(d), series) => {
            marks.extend((role == Role::Mark).then(|| item.shape.bounds()));
            Some(Part::Datum(d, series))
        }
        (Role::Label, None, Some(s)) => Some(Part::Name(s)),
        _ => {
            // A baseline ends where its bars do, so one pixel apart still counts.
            let (x0, y0, x1, y1) = item.shape.bounds();
            marks.iter().any(|m| x0 < m.2 + 1.0 && m.0 < x1 + 1.0 && y0 < m.3 + 1.0 && m.1 < y1 + 1.0).then_some(Part::Over)
        }
    };
    scene.items.iter().map(part).collect()
}

/// The named data: each datum's name (its first named mark's, or that card's text) and
/// whether tabbing stops at it: at each where there are few, else (and where a guide reads
/// every point, `each` false) at one per series.
fn stops(scene: &Scene, each: bool) -> HashMap<usize, (String, bool)> {
    let mut stops: Vec<(usize, Option<usize>, String)> = Vec::new();
    for item in scene.items.iter().filter(|it| it.role == Role::Mark) {
        let text = || match &item.shape {
            Shape::Card(c) | Shape::Frame(Frame { card: c, .. }) => c.lines.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" "),
            _ => String::new(),
        };
        let (Some(d), name) = (item.datum, item.name.as_ref().map_or_else(text, |n| n.to_string())) else { continue };
        if !name.is_empty() && stops.iter().all(|s| s.0 != d) {
            stops.push((d, item.series, name));
        }
    }
    let every = each && stops.len() <= TAB_STOPS;
    let first = |i: usize| stops[..i].iter().all(|s| s.1 != stops[i].1);
    stops.iter().enumerate().map(|(i, (d, _, name))| (*d, (interactive::plain(name), every || first(i)))).collect()
}

/// The numbers as an attribute's list.
fn numbers(list: &[usize]) -> String {
    list.iter().map(usize::to_string).collect::<Vec<_>>().join(" ")
}

/// The points of each connector of a family, connector by connector (docs section 306). One
/// that runs straight down gets a point at the bus its siblings leave it on, so its last
/// stretch is its own.
fn ways(family: &[(usize, &Arrow)]) -> String {
    let bus = family.iter().find(|m| m.1.points.len() > 2).map(|m| m.1.points[1]);
    let way = |m: &(usize, &Arrow)| {
        let mut points = m.1.points.clone();
        if let Some(bus) = bus.filter(|_| points.len() == 2) {
            points.insert(1, bus);
        }
        points.iter().map(|&(x, y)| format!("{},{}", num(x), num(y))).collect::<Vec<_>>().join(" ")
    };
    family.iter().map(way).collect::<Vec<_>>().join("|")
}

/// Opens the group of `part`, whose first item is `i` and whose items draw `data` (a
/// family of connectors with its `ways`). A datum's name goes to its first group of marks,
/// and out of `stops`; `named` is what the readout says of a group of marks.
#[allow(clippy::too_many_arguments)]
fn open_part(w: &mut W, scene: &Scene, i: usize, part: Part, data: Vec<usize>, ways: Option<String>, named: Vec<(&'static str, String)>, stops: &mut HashMap<usize, (String, bool)>) -> Result<()> {
    let mut attrs = Vec::new();
    match part {
        Part::Over => attrs.push(("class", "rdg-over".to_string())),
        Part::Tie => attrs.push(("class", "rdg-tie".to_string())),
        Part::Row(series) => {
            let name = scene.items[i..].iter().take_while(|it| it.role == Role::Legend && it.series == Some(series)).find_map(|it| if let Shape::Text(t) = &it.shape { Some(t.text.as_str()) } else { None });
            attrs.extend([("class", "rdg-legend-item".into()), ("data-series", series.to_string()), ("tabindex", "0".into()), ("role", "button".into()), ("aria-label", format!("Legend: {}", interactive::plain(name.unwrap_or_default())))]);
        }
        Part::Name(series) => attrs.extend([("class", "rdg-label".into()), ("data-series", series.to_string())]),
        Part::Datum(datum, series) => {
            let mark = scene.items[i].role == Role::Mark;
            attrs.push(("class", if mark { "rdg-mark" } else { "rdg-label" }.into()));
            attrs.push(("data-datum", numbers(&data)));
            let sets = match &scene.lights {
                Lights::Sets(shared) => shared.iter().find(|r| r.0 == datum).map(|r| r.1.as_slice()),
                _ => None,
            };
            let series = sets.map_or_else(|| series.map(|s| s.to_string()), |sets| Some(numbers(sets)));
            attrs.extend(series.map(|s| ("data-series", s)));
            if let Lights::Cross { rows, columns } = scene.lights {
                // A row label's datum has a row only, a column label's a column only.
                let label = datum.checked_sub(rows * columns);
                let row = label.map_or(Some(datum / columns), |l| (l < rows).then_some(l));
                let column = label.map_or(Some(datum % columns), |l| l.checked_sub(rows));
                attrs.extend(row.map(|r| ("data-row", r.to_string())));
                attrs.extend(column.map(|c| ("data-col", c.to_string())));
            }
            if let Lights::Flow(joins) = &scene.lights {
                let ends: Vec<&Join> = data.iter().filter_map(|d| joins.iter().find(|j| j.link == *d)).collect();
                if let Some(first) = ends.first() {
                    attrs.extend([("data-from", first.from.to_string()), ("data-to", numbers(&ends.iter().map(|j| j.to).collect::<Vec<_>>()))]);
                    attrs.extend(first.aside.then(|| ("data-aside", "1".into())));
                    attrs.extend(ways.map(|w| ("data-ways", w)));
                }
            }
            attrs.extend(named.into_iter().filter(|_| mark));
            if let Some((name, tab)) = mark.then(|| stops.remove(&datum)).flatten() {
                attrs.extend(tab.then(|| ("tabindex", "0".into())));
                attrs.extend([("role", "graphics-symbol".into()), ("aria-label", name)]);
            }
        }
    }
    open(w, "g", &attrs)
}

/// The path data of connectors that share stretches: every axis-aligned piece merged
/// with the collinear pieces it overlaps or touches, so each stretch is drawn once, then
/// pieces chained where exactly two end at one point, so an elbow keeps its square
/// corner. A piece ending inside another (a drop from a bus) ends on its centre line,
/// inside the other's stroke, and one path's stroke is one shape, so no junction is
/// inked twice. Other pieces are kept as they are.
fn connector_path(arrows: &[&Arrow]) -> String {
    const EPS: f64 = 1e-6;
    // (vertical, the fixed coordinate, from, to) with from < to; then the slanted pieces.
    let mut straight: Vec<(bool, f64, f64, f64)> = Vec::new();
    let mut slanted: Vec<((f64, f64), (f64, f64))> = Vec::new();
    for pair in arrows.iter().flat_map(|a| a.points.windows(2)) {
        let &[(x1, y1), (x2, y2)] = pair else { continue };
        if (y1 - y2).abs() < EPS && (x1 - x2).abs() >= EPS {
            straight.push((false, y1, x1.min(x2), x1.max(x2)));
        } else if (x1 - x2).abs() < EPS && (y1 - y2).abs() >= EPS {
            straight.push((true, x1, y1.min(y2), y1.max(y2)));
        } else if (x1 - x2).abs() >= EPS || (y1 - y2).abs() >= EPS {
            slanted.push(((x1, y1), (x2, y2)));
        }
    }
    straight.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2)));
    let mut pieces: Vec<((f64, f64), (f64, f64))> = Vec::new();
    let mut run: Option<(bool, f64, f64, f64)> = None;
    let end = |(v, c, lo, hi): (bool, f64, f64, f64)| if v { ((c, lo), (c, hi)) } else { ((lo, c), (hi, c)) };
    for s in straight {
        match &mut run {
            Some(r) if r.0 == s.0 && (r.1 - s.1).abs() < EPS && s.2 <= r.3 + EPS => r.3 = r.3.max(s.3),
            _ => pieces.extend(run.replace(s).map(end)),
        }
    }
    pieces.extend(run.map(end));
    pieces.extend(slanted);
    let same = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < EPS && (a.1 - b.1).abs() < EPS;
    let ends_at = |p: (f64, f64)| pieces.iter().filter(|&&(a, b)| same(a, p) || same(b, p)).count();
    let step = |d: &mut String, from: (f64, f64), to: (f64, f64)| {
        if (from.1 - to.1).abs() < EPS {
            d.push_str(&format!("H{}", num(to.0)));
        } else if (from.0 - to.0).abs() < EPS {
            d.push_str(&format!("V{}", num(to.1)));
        } else {
            d.push_str(&format!("L{} {}", num(to.0), num(to.1)));
        }
    };
    let mut used = vec![false; pieces.len()];
    let mut d = String::new();
    // Chains start at a free end (a card, a bus's T); a closed loop, if any, anywhere.
    for closed in [false, true] {
        for i in 0..pieces.len() {
            let (a, b) = pieces[i];
            let start = if ends_at(a) != 2 {
                a
            } else if ends_at(b) != 2 || closed {
                b
            } else {
                continue;
            };
            if used[i] {
                continue;
            }
            used[i] = true;
            let mut at = if same(start, a) { b } else { a };
            d.push_str(&format!("M{} {}", num(start.0), num(start.1)));
            step(&mut d, start, at);
            while ends_at(at) == 2 {
                let Some(j) = (0..pieces.len()).find(|&j| !used[j] && (same(pieces[j].0, at) || same(pieces[j].1, at))) else { break };
                used[j] = true;
                let next = if same(pieces[j].0, at) { pieces[j].1 } else { pieces[j].0 };
                step(&mut d, at, next);
                at = next;
            }
        }
    }
    d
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

fn shape(w: &mut W, item: &Item, defs: &Defs) -> Result<()> {
    let Defs { hatches, ramps, .. } = defs;
    match &item.shape {
        Shape::Gradient(Gradient { x, y, w: gw, h, stops }) => {
            let i = ramps.iter().position(|r| r == stops).expect("every gradient's stops are in the defs");
            el(w, "rect", &[("x", num(*x)), ("y", num(*y)), ("width", num(*gw)), ("height", num(*h)), ("fill", defs.ramp(i))])?;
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
                el(w, name, &geometry(defs.hatch(i)))?;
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
        // The fill, then the hatch, then the stroke over both.
        Shape::Hatched(Hatched { path: p, hatch }) => {
            let d = path_data(&p.segs);
            let (fill, opacity) = split_alpha(p.fill.as_deref().unwrap_or("none"));
            let mut a = vec![("d", d.clone()), ("fill", fill.to_string())];
            if let Some(o) = opacity {
                a.push(("fill-opacity", num(o)));
            }
            el(w, "path", &a)?;
            let i = hatches.iter().position(|x| *x == hatch).expect("every hatch is in the defs");
            let mut a = vec![("d", d), ("fill", defs.hatch(i))];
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
                el(w, "path", &attrs(defs.hatch(i)))?;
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
        Shape::Marker(m) => {
            let pts: Vec<String> = m.corners().iter().map(|&(x, y)| format!("{},{}", num(x), num(y))).collect();
            let mut a = vec![("points", pts.join(" "))];
            a.extend(fill_attrs(&m.fill));
            if let Some(s) = &m.stroke {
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
    use crate::tests::{elements, with_class};
    use rdg_chart::scene::{Arrow, Baseline, Diamond, Rect, Side, Text, Wedge};

    fn item(shape: Shape) -> Item {
        Item { role: Role::Mark, series: Some(0), name: Some("a · Q1: 3".into()), datum: Some(0), shape }
    }

    /// The document with every effect off, in the light theme.
    fn plain_svg(scene: &Scene) -> Result<String> {
        render_chart_svg(scene, &Theme::builtin("light").unwrap(), Interactive::default())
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
            lights: Lights::Datum,
            guide: None,
        };
        let svg = plain_svg(&scene).unwrap();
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
        let scene = Scene { width: 100.0, height: 50.0, background: "#ffffff".into(), font_family: "Inter".into(), items: vec![item(Shape::Diamond(diamond)), item(Shape::Arrow(arrow))], notes: Vec::new(), tooltips: false, lights: Lights::Datum, guide: None };
        let svg = plain_svg(&scene).unwrap();
        assert!(svg.contains(r##"<polygon points="50,15 55,20 50,25 45,20" fill="#111827"/>"##), "{svg}");
        assert!(svg.contains(r#"<polyline points="0,10 20,10 20,35" fill="none""#), "{svg}");
        assert!(svg.contains(r##"<path d="M20 40L17 35L23 35Z" fill="#8792a2"/>"##), "{svg}");
        // A connector with no head (a tree's elbow) runs to its last point, with no triangle.
        let stroke = Stroke { color: "#9aa3b2".into(), width: 1.25, dash: None };
        let elbow = Arrow { points: vec![(10.0, 0.0), (10.0, 9.0), (30.0, 9.0), (30.0, 18.0)], stroke, head: 0.0, from: None, to: None };
        let scene = Scene { width: 40.0, height: 20.0, background: "#ffffff".into(), font_family: "Inter".into(), items: vec![item(Shape::Arrow(elbow))], notes: Vec::new(), tooltips: false, lights: Lights::Datum, guide: None };
        let svg = plain_svg(&scene).unwrap();
        assert!(svg.contains(r##"<polyline points="10,0 10,9 30,9 30,18" fill="none" stroke="#9aa3b2" stroke-width="1.25"/>"##), "{svg}");
        assert!(!svg.contains("<path"), "{svg}");
    }

    /// Every straight piece the connector elements (stroked in `color`) of `svg` draw.
    fn drawn_pieces(svg: &str, color: &str) -> Vec<((f64, f64), (f64, f64))> {
        let attr = |line: &str, name: &str| line.split(&format!(" {name}=\"")).nth(1).and_then(|r| r.split('"').next()).map(str::to_string);
        let mut pieces = Vec::new();
        for line in svg.lines().filter(|l| l.contains(&format!(r#"fill="none" stroke="{color}""#))) {
            // Each point in order, and whether the pen moves there without drawing.
            let mut path: Vec<((f64, f64), bool)> = Vec::new();
            if let Some(points) = attr(line, "points") {
                for (i, p) in points.split(' ').enumerate() {
                    let (x, y) = p.split_once(',').unwrap();
                    path.push(((x.parse().unwrap(), y.parse().unwrap()), i == 0));
                }
            } else if let Some(d) = attr(line, "d") {
                let spaced: String = d.chars().flat_map(|c| if c.is_ascii_alphabetic() { vec![' ', c, ' '] } else { vec![c] }).collect();
                let mut words = spaced.split_whitespace();
                while let Some(cmd) = words.next() {
                    let mut n = || words.next().unwrap().parse::<f64>().unwrap();
                    let (x, y) = path.last().map_or((0.0, 0.0), |p| p.0);
                    let to = match cmd {
                        "M" | "L" => ((n(), n()), cmd == "M"),
                        "H" => ((n(), y), false),
                        "V" => ((x, n()), false),
                        other => panic!("a connector draws only straight pieces, not `{other}`"),
                    };
                    path.push(to);
                }
            }
            pieces.extend(path.windows(2).filter(|w| !w[1].1).map(|w| (w[0].0, w[1].0)));
        }
        pieces
    }

    #[test]
    fn a_tree_draws_each_connector_stretch_once_and_leaves_none_out() {
        let theme = rdg_render_core::theme::Theme::builtin("light").unwrap();
        let color = theme.chart.tree.line_color.clone();
        let examples = [include_str!("../../../examples/tree_rdg_source/tree_rdg_source.yaml"), include_str!("../../../examples/tree_engineering_org/tree_engineering_org.yaml")];
        for yaml in examples {
            let scene = rdg_chart::layout(&rdg_schema::chart::ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap();
            let drawn = drawn_pieces(&plain_svg(&scene).unwrap(), &color);
            // (vertical, the fixed coordinate, from, to), straight pieces only.
            let span = |((x1, y1), (x2, y2)): ((f64, f64), (f64, f64))| if x1 == x2 { (true, x1, y1.min(y2), y1.max(y2)) } else { (false, y1, x1.min(x2), x1.max(x2)) };
            for (i, &a) in drawn.iter().enumerate() {
                for &b in &drawn[i + 1..] {
                    let (a, b) = (span(a), span(b));
                    let shared = a.3.min(b.3) - a.2.max(b.2);
                    assert!(!(a.0 == b.0 && a.1 == b.1 && shared > 0.0), "two connector pieces share {shared} px: {a:?} and {b:?}");
                }
            }
            // Nothing a scene connector runs along is left undrawn.
            for item in &scene.items {
                let Shape::Arrow(arrow) = &item.shape else { continue };
                for pair in arrow.points.windows(2) {
                    let s = span((pair[0], pair[1]));
                    let covered = drawn.iter().map(|&d| span(d)).any(|d| d.0 == s.0 && (d.1 - s.1).abs() < 0.01 && d.2 <= s.2 + 0.01 && s.3 <= d.3 + 0.01);
                    assert!(covered, "the connector piece {s:?} is not drawn");
                }
            }
        }
    }

    #[test]
    fn a_wedge_is_an_exact_arc_path_with_its_separator() {
        let stroke = Stroke { color: "#ffffff".into(), width: 2.0, dash: None };
        let wedge = Wedge { cx: 100.0, cy: 100.0, r: 50.0, inner: 30.0, start: 0.0, end: 0.25, fill: "#257de0".into(), stroke: Some(stroke), hatch: None };
        let scene = Scene { width: 200.0, height: 200.0, background: "#ffffff".into(), font_family: "Inter".into(), items: vec![item(Shape::Wedge(wedge))], notes: Vec::new(), tooltips: false, lights: Lights::Datum, guide: None };
        let svg = plain_svg(&scene).unwrap();
        assert!(svg.contains(r##"d="M100 70L100 50A50 50 0 0 1 150 100L130 100A30 30 0 0 0 100 70Z" fill="#257de0" stroke="#ffffff" stroke-width="2""##), "{svg}");
    }

    /// The chart of `yaml` with highlight on.
    fn interactive_svg(yaml: &str, theme: &str) -> String {
        svg_with(yaml, theme, Interactive { highlight: true, ..Interactive::default() })
    }

    /// The chart of `yaml` with tooltips on, alone.
    fn readout_svg(yaml: &str) -> String {
        svg_with(yaml, "light", Interactive { tooltips: true, ..Interactive::default() })
    }

    fn svg_with(yaml: &str, theme: &str, fx: Interactive) -> String {
        let theme = Theme::builtin(theme).unwrap();
        let scene = rdg_chart::layout(&rdg_schema::chart::ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap();
        render_chart_svg(&scene, &theme, fx).unwrap()
    }

    const BARS: &str = include_str!("../../../examples/interactive_bar_revenue/interactive_bar_revenue.yaml");

    #[test]
    fn a_chart_with_highlight_off_has_no_interactive_structure() {
        let theme = Theme::builtin("light").unwrap();
        let scene = rdg_chart::layout(&rdg_schema::chart::ChartPayload::from_yaml(BARS).unwrap(), &theme).unwrap();
        let off = plain_svg(&scene).unwrap();
        for sign in ["class=", "data-", "tabindex", "<style", "<script", "role=", " id="] {
            assert!(!off.contains(sign), "`{sign}` in {off}");
        }
        // The marks' titles are there anyway, and steps and flow have nothing to add.
        assert_eq!(render_chart_svg(&scene, &theme, Interactive { flow: true, steps: true, ..Interactive::default() }).unwrap(), off);
    }

    #[test]
    fn a_legend_row_its_marks_and_their_labels_share_a_series_key() {
        let svg = interactive_svg(BARS, "light");
        let els = elements(&svg);
        assert_eq!(els[0].1["data-lights"], "series");
        let rows = with_class(&els, "rdg-legend-item");
        let names: Vec<&str> = rows.iter().map(|r| r["aria-label"].as_str()).collect();
        assert_eq!(names, ["Legend: North America", "Legend: Europe", "Legend: Asia Pacific"]);
        for r in rows {
            assert_eq!((r["tabindex"].as_str(), r["role"].as_str()), ("0", "button"));
            let of = |class: &str| with_class(&els, class).into_iter().filter(|a| a["data-series"] == r["data-series"]).map(|a| a["data-datum"].clone()).collect::<Vec<_>>();
            assert_eq!(of("rdg-mark").len(), 4);
            assert_eq!(of("rdg-mark"), of("rdg-label"), "a bar and its value are one datum");
        }
        let mark = with_class(&els, "rdg-mark")[0];
        assert_eq!((mark["aria-label"].as_str(), mark["role"].as_str(), mark["tabindex"].as_str()), ("North America · Q1 2026: 4.2", "graphics-symbol", "0"));
        // The baseline is drawn over the bars, so it is raised with them.
        assert_eq!(with_class(&els, "rdg-over").len(), 1);
    }

    #[test]
    fn a_venn_count_names_every_set_its_region_lies_in() {
        let svg = interactive_svg("diagram_type: venn\nsets: [{label: A, size: 40}, {label: B, size: 50}]\noverlaps: [{sets: [A, B], size: 12}]\n", "light");
        let els = elements(&svg);
        assert_eq!(els[0].1["data-lights"], "series");
        let mut series: Vec<&str> = with_class(&els, "rdg-label").iter().map(|a| a["data-series"].as_str()).collect();
        series.sort_unstable();
        series.dedup();
        assert_eq!(series, ["0", "0 1", "1"]);
    }

    #[test]
    fn an_interactive_charts_own_ids_carry_its_root_id() {
        for yaml in [BARS, include_str!("../../../examples/heatmap_latency_change/heatmap_latency_change.yaml"), include_str!("../../../examples/sankey_signup_funnel/sankey_signup_funnel.yaml")] {
            let svg = interactive_svg(yaml, "mono-light");
            let els = elements(&svg);
            let root = &els[0].1["id"];
            let ids: Vec<&String> = els.iter().filter_map(|(_, a)| a.get("id")).collect();
            assert!(ids.len() > 1 && ids[1..].iter().all(|id| id.starts_with(&format!("{root}-"))), "{ids:?}");
            for part in svg.split("url(#").skip(1) {
                let id = part.split(')').next().unwrap();
                assert!(ids.iter().any(|i| *i == id), "`{id}` is not in {ids:?}");
            }
        }
        assert_ne!(elements(&interactive_svg(BARS, "light"))[0].1["id"], elements(&interactive_svg(&BARS.replace("6.3", "6.4"), "light"))[0].1["id"]);
    }

    #[test]
    fn past_sixty_marks_tabbing_visits_one_mark_per_series() {
        let chart = |n: usize| {
            let row = |v: usize| (0..n).map(|i| (i + v).to_string()).collect::<Vec<_>>().join(", ");
            interactive_svg(&format!("diagram_type: bar\ncategories: [{}]\nseries: [{{name: x, values: [{}]}}, {{name: constructor, values: [{}]}}]\n", row(0), row(1), row(2)), "light")
        };
        for (n, stops) in [(30, 60), (31, 2)] {
            let svg = chart(n);
            let els = elements(&svg);
            let marks = with_class(&els, "rdg-mark");
            assert_eq!(marks.iter().filter(|a| a.contains_key("tabindex")).count(), stops, "{n} categories");
            assert!(marks.iter().all(|a| a.contains_key("aria-label")), "every mark keeps its name");
            assert_eq!(with_class(&els, "rdg-legend-item").len(), 2);
        }
    }

    #[test]
    fn a_trees_merged_connectors_name_every_datum_they_draw() {
        let svg = interactive_svg(include_str!("../../../examples/tree_engineering_org/tree_engineering_org.yaml"), "light");
        let els = elements(&svg);
        assert_eq!(els[0].1["data-lights"], "flow");
        let mut data: Vec<&str> = with_class(&els, "rdg-mark").iter().flat_map(|a| a["data-datum"].split(' ')).collect();
        assert!(with_class(&els, "rdg-mark").iter().any(|a| a["data-datum"].contains(' ')), "a merged path");
        let n = data.len();
        data.sort_unstable();
        data.dedup();
        assert_eq!(data.len(), n, "each connector and card once");
    }

    #[test]
    fn a_line_between_marks_fades_but_does_not_answer_the_pointer() {
        for (yaml, ties) in [
            ("diagram_type: waterfall\nsteps: [{label: a, value: 5, total: true}, {label: b, value: 2}, {label: c, value: -1}]\n", 2),
            ("diagram_type: journey\nsections:\n  - {name: s, steps: [{label: a, score: 3}, {label: b, score: 4}]}\n", 1),
        ] {
            let els = elements(&interactive_svg(yaml, "light"));
            let found = with_class(&els, "rdg-tie");
            assert_eq!(found.len(), ties, "{yaml}");
            assert!(found.iter().all(|t| t.len() == 1), "a class and nothing to pick by: {found:?}");
            assert!(with_class(&els, "rdg-mark").iter().any(|m| m.contains_key("aria-label")));
        }
    }

    #[test]
    fn every_link_of_a_flow_chart_names_the_marks_it_joins() {
        for yaml in [
            include_str!("../../../examples/sankey_cloud_cost_allocation/sankey_cloud_cost_allocation.yaml"),
            include_str!("../../../examples/tree_rdg_source/tree_rdg_source.yaml"),
            include_str!("../../../examples/mindmap_launch_plan/mindmap_launch_plan.yaml"),
            include_str!("../../../examples/gitgraph_release_flow/gitgraph_release_flow.yaml"),
            include_str!("../../../examples/gantt_product_launch/gantt_product_launch.yaml"),
        ] {
            let svg = interactive_svg(yaml, "light");
            let els = elements(&svg);
            assert_eq!(els[0].1["data-lights"], "flow");
            assert!(svg.contains("walk="), "the walk is in the script");
            let marks = with_class(&els, "rdg-mark");
            let (links, nodes): (Vec<&HashMap<_, _>>, Vec<_>) = marks.iter().partition(|a| a.contains_key("data-to"));
            assert!(!links.is_empty());
            for link in links {
                let to: Vec<&str> = link["data-to"].split(' ').collect();
                assert_eq!(to.len(), link["data-datum"].split(' ').count(), "an end per link");
                for end in to.iter().chain([&link["data-from"].as_str()]) {
                    assert!(nodes.iter().any(|n| n["data-datum"] == *end), "no mark {end}");
                }
            }
        }
        assert!(!interactive_svg(BARS, "light").contains("walk="), "a chart without links has no walk");
    }

    #[test]
    fn the_ways_of_a_tree_parents_connectors_are_its_drawn_path() {
        let path = |points: &str| points.split(' ').map(|p| p.split_once(',').map(|(x, y)| (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap())).unwrap()).collect::<Vec<_>>();
        let on = |p: (f64, f64), (a, b): ((f64, f64), (f64, f64))| p.0 >= a.0.min(b.0) - 0.01 && p.0 <= a.0.max(b.0) + 0.01 && p.1 >= a.1.min(b.1) - 0.01 && p.1 <= a.1.max(b.1) + 0.01;
        // The middle child of three hangs straight below its parent.
        let three = "diagram_type: tree\nroot: {label: a, children: [b, c, d]}\n";
        for yaml in [three, include_str!("../../../examples/tree_rdg_source/tree_rdg_source.yaml"), include_str!("../../../examples/tree_engineering_org/tree_engineering_org.yaml")] {
            let svg = interactive_svg(yaml, "light");
            let els = elements(&svg);
            let families: Vec<_> = with_class(&els, "rdg-mark").into_iter().filter(|a| a.contains_key("data-ways")).collect();
            assert!(!families.is_empty());
            for f in families {
                let ways: Vec<Vec<(f64, f64)>> = f["data-ways"].split('|').map(path).collect();
                assert_eq!(ways.len(), f["data-datum"].split(' ').count(), "a way per connector");
                assert!(ways.iter().all(|w| w[0] == ways[0][0]), "all leave the parent at one point");
                // No other child's way runs over a way's last stretch: its middle is its own.
                for (i, w) in ways.iter().enumerate() {
                    let (a, b) = (w[w.len() - 2], w[w.len() - 1]);
                    let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                    for (j, other) in ways.iter().enumerate().filter(|(j, _)| *j != i) {
                        assert!(!other.windows(2).any(|s| on(mid, (s[0], s[1]))), "way {j} runs over the end of way {i}: {ways:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_heatmaps_cells_and_labels_name_their_row_and_column() {
        let svg = interactive_svg("diagram_type: heatmap\nrows: [x, y]\ncolumns: [a, b, c]\nvalues: [[1, 2, 3], [4, null, 6]]\n", "light");
        let els = elements(&svg);
        assert_eq!(els[0].1["data-lights"], "cross");
        let at = |class: &str| with_class(&els, class).iter().map(|a| (a.get("data-row").map_or("", |v| v), a.get("data-col").map_or("", |v| v))).collect::<Vec<_>>();
        assert_eq!(at("rdg-mark"), [("0", "0"), ("0", "1"), ("0", "2"), ("1", "0"), ("1", "1"), ("1", "2")]);
        assert_eq!(at("rdg-label"), [("", "0"), ("", "1"), ("", "2"), ("0", ""), ("1", "")]);
    }

    #[test]
    fn a_gantts_row_label_and_a_branchs_name_light_with_their_marks() {
        let svg = interactive_svg("diagram_type: gantt\ntasks: [{label: Spec, id: a, start: 2026-01-01, duration: 2d}, {label: Build, after: a, duration: 3d}]\n", "light");
        let label = svg.split("<g class=\"rdg-label\"").find(|g| g.contains(">Build</text>")).expect("the row label is a label");
        assert!(label.starts_with(" data-datum=\"1\""), "{label}");
        let svg = interactive_svg("diagram_type: gitgraph\ncommits: [{branch: main, message: m0}, {branch: fix, message: f1}]\n", "light");
        let name = svg.split("<g class=\"rdg-label\"").find(|g| g.contains(">fix</text>")).expect("the branch's name is a label");
        assert!(name.starts_with(" data-series=\"1\">") && !name.contains("f1"), "the branch's, not its first commit's: {name}");
    }

    #[test]
    fn no_copy_or_hit_shape_of_a_chart_sets_pointer_events() {
        // Only the layer of raised copies: a copy that took the pointer would flicker.
        assert_eq!(interactive_svg(BARS, "light").matches("pointer-events").count(), 1);
    }

    #[test]
    fn tooltips_alone_write_each_marks_name_and_value_and_no_highlight() {
        let svg = readout_svg(BARS);
        let els = elements(&svg);
        let marks = with_class(&els, "rdg-mark");
        assert_eq!(marks.len(), 12);
        assert_eq!((marks[0]["data-name"].as_str(), marks[0]["data-value"].as_str()), ("North America · Q1 2026", "4.2"));
        assert!(marks.iter().all(|m| m.contains_key("data-value") && m.contains_key("tabindex")));
        assert_eq!(with_class(&els, "rdg-label").len(), 12, "a value label finds its bar");
        // Without the script the browser's own tooltips stay.
        assert_eq!(svg.matches("<title>").count(), 12);
        for class in ["rdg-legend-item", "rdg-over"] {
            assert!(with_class(&els, class).is_empty(), "`{class}` is highlight's");
        }
        assert!(!interactive_svg(BARS, "light").contains("data-name"), "highlight alone reads no value");
        // Nothing to read, nothing written.
        let tree = "diagram_type: tree\npeople: [{label: a}, {label: b, parent: a}]\n";
        assert_eq!(readout_svg(tree), svg_with(tree, "light", Interactive::default()));
    }

    #[test]
    fn a_journey_steps_card_reads_the_score_of_its_dot() {
        let svg = readout_svg("diagram_type: journey\nsections:\n  - name: Try\n    steps:\n      - {label: Sign up, score: 2, actors: [Ana]}\n      - {label: constructor, score: 5}\n");
        let els = elements(&svg);
        let values: Vec<(&str, Option<&str>)> = with_class(&els, "rdg-mark").into_iter().filter_map(|m| Some((m.get("data-name")?.as_str(), m.get("data-value").map(String::as_str)))).collect();
        assert!(values.iter().filter(|v| v.0 == "Sign up").count() > 1, "a dot and a card: {values:?}");
        assert!(values.iter().all(|&(name, value)| value == match name { "Sign up" => Some("2"), "constructor" => Some("5"), _ => None }), "{values:?}");
    }

    const GAPS: &str = "diagram_type: line\nseries:\n  - {name: constructor, points: [[2026-01-01, 3], [2026-01-02, null], [2026-01-03, 4]]}\n  - {name: \"a|b 5% <i>\", points: [[2026-01-01, 1], [2026-01-02, 5]]}\n";

    #[test]
    fn a_line_chart_carries_its_values_by_x_for_the_guide() {
        let svg = readout_svg(GAPS);
        let els = elements(&svg);
        let fields: Vec<&str> = els[0].1["data-guide"].split('|').collect();
        assert_eq!(fields[0].split(' ').count(), 4, "{fields:?}");
        assert_eq!(fields[1].split(' ').count(), 3);
        assert_eq!(fields[2..5], ["Jan 1, 2026", "Jan 2, 2026", "Jan 3, 2026"]);
        assert_eq!((fields[5], fields[8]), ("constructor", "3 - 4"), "a gap has no value");
        assert_eq!(fields[7].split(' ').nth(1), Some("-"));
        assert_eq!((fields[9], fields[12]), ("a%7Cb 5%25 <i>", "1 5 -"));
        assert_eq!(fields.len(), 13, "a line chart has no totals");
        assert!(!svg.contains("5% <i>"), "a name is escaped wherever it is written");
        // The guide reads every point, so tabbing stops once per series, and no mark repeats it.
        let marks = with_class(&els, "rdg-mark");
        assert_eq!(marks.iter().filter(|m| m.contains_key("tabindex")).count(), 2);
        assert!(marks.iter().all(|m| !m.contains_key("data-name")));
        assert!(!interactive_svg(GAPS, "light").contains("data-guide"));
    }

    #[test]
    fn a_panel_stands_clear_of_what_its_mark_is_read_against() {
        let svg = readout_svg("diagram_type: heatmap\nrows: [x, y]\ncolumns: [a, b]\nvalues: [[1, 2], [3, null]]\n");
        // A cell with no data has its place in its row and column too.
        let cells = elements(&svg);
        assert_eq!(with_class(&cells, "rdg-mark").iter().filter(|m| m.contains_key("data-row") && m.contains_key("data-col")).count(), 4);
        for part in [
            // What a cell is read against: its row and its column.
            "d.row?e.row==d.row||e.col==d.col:",
            // A place must clear that as well as the mark; the corners are the places that
            // clear a row and a column at once.
            "s.c=x==m||x==e?1e7:",
            "r(x)?1e4:1",
            "go(R,u);go(L,u);go(R,v);go(L,v)",
            // By the cell, not by the pointer in it.
            "m.dataset.row?0:[p.x,p.y,p.x,p.y]",
        ] {
            assert_eq!(svg.matches(part).count(), 1, "`{part}` in {svg}");
        }
        // Every chart with panels places them so; a chart with a guide has none.
        assert!(readout_svg(BARS).contains("r=beside(m)") && !readout_svg(GAPS).contains("beside"));
    }

    #[test]
    fn a_panel_slides_along_its_mark_to_a_place_that_covers_nothing() {
        let svg = readout_svg(BARS);
        for part in [
            // Between the places above, beside and at the corners it tries those along each side.
            "if(x+k>L&&x+k<R){go(x+k,u);go(x+k,v)}if(y+k>u&&y+k<v){go(R,y+k);go(L,y+k)}",
            // With no clear place, the least share covered, near before far; past 36 px only a clear
            // one, or one that spares what the mark is read against.
            "n=D>36?o[2]>1e3?40:1e-9:.8*o[2],c;if(D<=(o[2]>1?60:36)&&(c=D*covers(X,Y,W,H,n/D))<n)o=[X,Y,c]",
            // The place round the mark is found once, and keyboard focus uses the same search.
            "home=home||round(f)",
            "mark(m,0,m)",
        ] {
            assert_eq!(svg.matches(part).count(), 1, "`{part}` in {svg}");
        }
    }

    #[test]
    fn a_panel_hides_no_other_mark_and_no_label_of_the_chart() {
        let svg = readout_svg(BARS);
        for part in [
            // Every text that is no mark's own: ticks, categories, titles, the legend.
            "X=A('text').filter(s=>!s.closest('.rdg-mark,.rdg-label'))",
            "X.forEach(s=>add(s))",
            // Every named mark and label, but not a label's leader line.
            "M.forEach(x=>{var e=x.dataset,k=x.matches('.rdg-mark');if(!k||e.name||e.value||e.row)",
            "if(k||s.localName!='line'&&s.getAttribute('fill')!='none')add(s,x)",
            // The mark's own label says what the panel says, so it is next to free.
            "x.dataset.datum==m.dataset.datum&&x.matches('.rdg-label')?.01:",
            // They are found once a chart, not once a mark.
            "if(!S||o!=z){clears();B=0}",
        ] {
            assert_eq!(svg.matches(part).count(), 1, "`{part}` in {svg}");
        }
    }

    #[test]
    fn the_readouts_layer_takes_no_pointer() {
        // The panel and the guide, and with highlight its layer of raised copies too.
        assert_eq!(readout_svg(GAPS).matches("pointer-events").count(), 1);
        assert_eq!(svg_with(GAPS, "light", Interactive { highlight: true, tooltips: true, ..Interactive::default() }).matches("pointer-events").count(), 2);
    }
}
