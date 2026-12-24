//! Radar (spider) charts: one spoke per axis from a shared centre, the first at 12
//! o'clock and the rest clockwise, and each series a closed polygon through its values.
//!
//! The centre is zero on every spoke, so a value is a distance from it on one shared,
//! nice'd scale (or a spoke's own `max`). The grid is concentric polygons at the scale's
//! ticks, labelled once, between the first two spokes where no value lies. A series is
//! an outline in its colour over a light translucent fill, with a dot at each value;
//! spoke names sit outside the rim, anchored away from it by their angle.

use std::f64::consts::TAU;

use rdg_layout::wrap_label;
use rdg_schema::chart::{ChartPayload, ColorScale, Labels, NumberFormat, Stack};

use crate::Issue;
use crate::chrome::{Ctx, Header, LegendEntry, assemble};
use crate::format::Format;
use crate::labels::spread;
use crate::scale::{nice, tick_step, ticks};
use crate::scene::{Anchor, Baseline, Card, Circle, Item, Line, Path, Role, Scene, Seg, Shape, Stroke, with_alpha};

/// Every problem with a radar payload; `max_series` is the theme's series limit (the
/// scatter's: the palette slots that stay apart pairwise).
pub(crate) fn issues(p: &ChartPayload, max_series: usize) -> Vec<Issue> {
    let mut out = crate::not_for(
        "radar",
        &[
            ("data", p.data.is_some()),
            ("slices", !p.slices.is_empty()),
            ("center", p.center.is_some()),
            ("center_label", p.center_label.is_some()),
            ("other", p.other.is_some()),
            ("stack", p.stack != Stack::None),
            ("orientation", p.orientation.is_some()),
            ("sort", p.sort.is_some()),
            ("labels", p.labels != Labels::Auto),
            ("root", p.root.is_some()),
            ("layout", p.layout.is_some()),
            ("today", p.today.is_some()),
            ("weekends", p.weekends),
            ("sections", !p.sections.is_empty()),
            ("tasks", !p.tasks.is_empty()),
            ("events", !p.events.is_empty()),
            ("links", !p.links.is_empty()),
            ("nodes", !p.nodes.is_empty()),
            ("align", p.align.is_some()),
            ("link_color", p.link_color.is_some()),
            ("units", p.units.is_some()),
            ("rows", !p.rows.is_empty()),
            ("columns", !p.columns.is_empty()),
            ("values", !p.values.is_empty()),
            ("scale", p.scale != ColorScale::default()),
            ("midpoint", p.midpoint.is_some()),
            ("legend_title", p.legend_title.is_some()),
            ("items", !p.items.is_empty()),
            ("depth", p.depth.is_some()),
            ("people", !p.people.is_empty()),
            ("branch_colors", p.branch_colors),
        ],
    );
    let refuse = |path: &str, message: &str, hint: &str| Issue { error: true, path: path.into(), message: message.into(), hint: Some(hint.into()) };
    if !p.categories.is_empty() {
        out.push(refuse("categories", "a radar names its spokes in `axes`, not `categories`", "rename `categories:` to `axes:`"));
    }
    for (name, given) in [("x", p.x.is_some()), ("y", p.y.is_some())] {
        if given {
            out.push(refuse(name, &format!("a radar has no `{name}` axis"), "`max:` sets the value at the rim, `format:` how values are written"));
        }
    }
    if p.min.is_some() {
        out.push(refuse("min", "a radar's centre is always 0", "a polygon's area only means something from zero; draw lines or bars to show a range"));
    }

    let n = p.axes.len();
    if n < 3 {
        out.push(refuse("axes", &format!("a radar needs at least 3 axes (got {n})"), "with one or two measures, draw a bar chart: `diagram_type: bar`, the measures as `categories`"));
    } else if n > 8 {
        out.push(Issue {
            error: false,
            path: "axes".into(),
            message: format!("{n} axes crowd a radar; 8 or fewer read well"),
            hint: Some("split the axes over two charts, or draw grouped bars".into()),
        });
    }
    for (i, a) in p.axes.iter().enumerate() {
        if a.name.trim().is_empty() {
            out.push(Issue::error(&format!("axes[{i}]"), "a spoke needs a name"));
        }
        if let Some(m) = a.max.filter(|m| !(m.is_finite() && *m > 0.0)) {
            out.push(Issue::error(&format!("axes[{i}].max"), &format!("a spoke runs from 0 at the centre to `max` at the rim, so `max` is above 0 (got {m})")));
        }
    }
    if let Some(m) = p.max.filter(|m| !(m.is_finite() && *m > 0.0)) {
        out.push(Issue::error("max", &format!("the scale runs from 0 at the centre to `max` at the rim, so `max` is above 0 (got {m})")));
    }

    if p.series.is_empty() {
        out.push(Issue::error("series", "a radar chart needs `series`, each with one value per axis"));
    } else if p.series.len() > max_series {
        out.push(Issue {
            error: true,
            path: "series".into(),
            message: format!("{} series, but a radar keeps at most {max_series} apart (overlaid polygons stop reading past that)", p.series.len()),
            hint: Some("draw one radar per group (small multiples), or compare the groups in grouped bars".into()),
        });
    }
    for (i, s) in p.series.iter().enumerate() {
        let at = format!("series[{i}]");
        if !s.points.is_empty() {
            out.push(Issue::error(&format!("{at}.points"), "radar series take `values`, one per axis in the order of `axes`"));
        }
        if s.name.is_empty() && p.series.len() > 1 {
            out.push(Issue::warning(&format!("{at}.name"), "a series without a name has an empty legend entry"));
        }
        if s.values.len() != n && n > 0 {
            out.push(Issue::error(&format!("{at}.values"), &format!("{} value(s) for {n} axes: a radar needs one per axis, in the order of `axes`", s.values.len())));
        }
        for (j, &v) in s.values.iter().enumerate() {
            let path = format!("{at}.values[{j}]");
            let own = p.axes.get(j).and_then(|a| a.max);
            if v.is_nan() {
                out.push(Issue::error(&path, "a radar needs a value on every axis (`null` would leave a hole in the polygon)"));
            } else if !v.is_finite() {
                out.push(Issue::error(&path, &format!("`{v}` is not a finite number")));
            } else if v < 0.0 {
                out.push(Issue {
                    error: true,
                    path,
                    message: format!("{v} is below 0: a radar's centre is 0, and its area misleads with negatives"),
                    hint: Some("draw a bar chart, whose bars grow down from zero".into()),
                });
            } else if let Some((m, from)) = own.map(|m| (m, format!("axes[{j}].max"))).or_else(|| p.max.map(|m| (m, "max".to_string()))).filter(|(m, _)| v > *m) {
                out.push(Issue::error(&path, &format!("{v} is past the rim: `{from}` is {m}")));
            }
        }
    }
    out
}

/// The point at `r` from the centre, `turn` clockwise from 12 o'clock.
fn polar(r: f64, turn: f64) -> (f64, f64) {
    let a = turn * TAU;
    (r * a.sin(), -r * a.cos())
}

/// A closed polygon through `pts`.
fn polygon(pts: &[(f64, f64)]) -> Vec<Seg> {
    let mut segs: Vec<Seg> = pts.iter().enumerate().map(|(i, &(x, y))| if i == 0 { Seg::Move(x, y) } else { Seg::Line(x, y) }).collect();
    segs.push(Seg::Close);
    segs
}

/// Twice the area a polygon encloses (shoelace).
fn area(pts: &[(f64, f64)]) -> f64 {
    pts.iter().zip(pts.iter().cycle().skip(1)).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f64>().abs()
}

/// How far `chip` keeps from the line through the centre along unit `u`: 0 when it
/// straddles the line, else its nearest corner's distance.
fn clearance(chip: &Card, u: (f64, f64)) -> f64 {
    let side = |x: f64, y: f64| x * u.1 - y * u.0;
    let d = [(chip.x, chip.y), (chip.x + chip.w, chip.y), (chip.x, chip.y + chip.h), (chip.x + chip.w, chip.y + chip.h)].map(|(x, y)| side(x, y));
    if d.iter().all(|&v| v > 0.0) || d.iter().all(|&v| v < 0.0) { d.iter().fold(f64::INFINITY, |m, v| m.min(v.abs())) } else { 0.0 }
}

/// The scale every spoke without its own `max` shares: its rim value, its ring values
/// (the rim last) and how the rings' labels are written.
struct Scale {
    max: f64,
    rings: Vec<f64>,
    format: Format,
}

impl Scale {
    /// `values` nice'd up from 0 to about `count` rings, `max` winning.
    fn new(values: &[f64], max: Option<f64>, count: f64, mode: NumberFormat) -> Scale {
        let top = max.unwrap_or_else(|| {
            let hi = values.iter().copied().fold(0.0, f64::max);
            if hi > 0.0 { nice((0.0, hi), count).1 } else { 1.0 }
        });
        let mut rings: Vec<f64> = ticks(0.0, top, count).into_iter().filter(|&t| t > 0.0 && t < top * (1.0 - 1e-9)).collect();
        rings.push(top);
        let step = tick_step(0.0, top, count).abs();
        Scale { max: top, rings, format: Format::for_ticks(step, top, mode, false) }
    }
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    // `crate::layout` refused any payload with errors.
    let c = &ctx.theme.chart;
    let (ax, rd, ln) = (&c.axis, &c.radar, &c.line);
    let n = p.axes.len();
    let k = p.series.len();
    let r = rd.radius;
    let count = (r / rd.ring_spacing).max(2.0);
    let surface = p.canvas.as_ref().and_then(|c| c.background.clone()).unwrap_or_else(|| ctx.theme.canvas.background.clone());
    let mode = p.format.unwrap_or(NumberFormat::Auto);
    let turn = |j: usize| j as f64 / n as f64;

    // --- Scales ---------------------------------------------------------------------------
    // Spokes without their own `max` share one scale; with any spoke on its own, the
    // rings mark shares of each rim and every spoke names its rim value instead.
    let own_scales = p.axes.iter().any(|a| a.max.is_some());
    let shared_values: Vec<f64> = p.series.iter().flat_map(|s| s.values.iter().enumerate().filter(|(j, _)| p.axes[*j].max.is_none()).map(|(_, &v)| v)).collect();
    let shared = Scale::new(&shared_values, p.max, count, mode);
    let rims: Vec<f64> = p.axes.iter().map(|a| a.max.unwrap_or(shared.max)).collect();
    let rings: Vec<f64> = if own_scales { Scale::new(&[1.0], Some(1.0), count, mode).rings } else { shared.rings.iter().map(|t| t / shared.max).collect() };
    let fills: Vec<String> = p.series.iter().enumerate().map(|(i, s)| s.color.as_deref().filter(|_| ctx.theme.custom_colors).map_or_else(|| c.palette[i].clone(), str::to_string)).collect();

    let mut items: Vec<Item> = Vec::new();
    let item = |role, series, name: Option<String>, shape| Item { role, series, name, shape };

    // --- Grid: rings, then spokes -----------------------------------------------------------
    let grid = Stroke { color: c.grid.color.clone(), width: c.grid.width, dash: None };
    for &f in &rings {
        let pts: Vec<(f64, f64)> = (0..n).map(|j| polar(f * r, turn(j))).collect();
        items.push(item(Role::Grid, None, None, Shape::Path(Path { segs: polygon(&pts), fill: None, stroke: Some(grid.clone()) })));
    }
    for j in 0..n {
        let (x2, y2) = polar(r, turn(j));
        items.push(item(Role::Grid, None, None, Shape::Line(Line { x1: 0.0, y1: 0.0, x2, y2, stroke: grid.clone() })));
    }

    // --- Spoke names, outside the rim -----------------------------------------------------------
    // Anchored away from the rim by the angle: names right of the centre start at their
    // point, left of it end there, at 12 and 6 o'clock they are centred; vertically the
    // box slides from hanging under (6 o'clock) to standing on (12 o'clock) its point.
    let lh = ctx.line_height(rd.label_size);
    let small_lh = ctx.line_height(ax.label_size);
    let chars = ((rd.wrap_width / ctx.tokens.char_width(rd.label_size)) as usize).max(8);
    struct Name {
        lines: Vec<String>,
        rim: Option<String>,
        anchor: Anchor,
        x: f64,
        /// Centre of the box, then its height.
        mid: f64,
        h: f64,
    }
    let mut names: Vec<Name> = p
        .axes
        .iter()
        .enumerate()
        .map(|(j, a)| {
            let lines = if ctx.text_width(&a.name, rd.label_size) > rd.wrap_width { wrap_label(&a.name, chars) } else { vec![a.name.clone()] };
            let rim = own_scales.then(|| format!("max {}", Format::for_ticks(1.0, rims[j], mode, false).for_values(&[rims[j]]).format(rims[j])));
            let h = lines.len() as f64 * lh + if rim.is_some() { small_lh } else { 0.0 };
            let a = turn(j) * TAU;
            let (x, y) = polar(r + rd.label_gap, turn(j));
            let anchor = if a.sin().abs() < 1e-6 {
                Anchor::Middle
            } else if a.sin() > 0.0 {
                Anchor::Start
            } else {
                Anchor::End
            };
            Name { lines, rim, anchor, x, mid: y - a.cos() * h / 2.0, h }
        })
        .collect();
    // Names on one side keep their order and never overlap (spread over the box middles,
    // a gap of the tallest box), however many spokes crowd that side.
    for side in [Anchor::Start, Anchor::End] {
        let mut on: Vec<usize> = (0..n).filter(|&j| names[j].anchor == side).collect();
        on.sort_by(|&a, &b| names[a].mid.total_cmp(&names[b].mid));
        let gap = on.iter().map(|&j| names[j].h).fold(0.0, f64::max) + ctx.tokens.px(0.25);
        let wanted: Vec<f64> = on.iter().map(|&j| names[j].mid).collect();
        for (&j, at) in on.iter().zip(spread(&wanted, gap, f64::NEG_INFINITY, f64::INFINITY)) {
            names[j].mid = at;
        }
    }
    for (j, nm) in names.iter().enumerate() {
        let who = Some(p.axes[j].name.clone());
        let mut y = nm.mid - nm.h / 2.0;
        for line in &nm.lines {
            items.push(item(Role::Axis, None, who.clone(), ctx.text(nm.x, y, line, nm.anchor, Baseline::Hanging, rd.label_size, false, &c.value_label.color)));
            y += lh;
        }
        if let Some(rim) = &nm.rim {
            items.push(item(Role::Axis, None, who.clone(), ctx.text(nm.x, y, rim, nm.anchor, Baseline::Hanging, ax.label_size, false, &ax.label_color)));
        }
    }

    // --- Series: polygons (largest first, so smaller ones lie on top), then dots ------------
    let shapes: Vec<Vec<(f64, f64)>> = p.series.iter().map(|s| s.values.iter().enumerate().map(|(j, &v)| polar(r * v / rims[j], turn(j))).collect()).collect();
    let mut order: Vec<usize> = (0..k).collect();
    order.sort_by(|&a, &b| area(&shapes[b]).total_cmp(&area(&shapes[a])));
    for &s in &order {
        let outline = Stroke { color: fills[s].clone(), width: ln.width, dash: None };
        let shape = Shape::Path(Path { segs: polygon(&shapes[s]), fill: Some(with_alpha(&fills[s], rd.fill_opacity)), stroke: Some(outline) });
        items.push(item(Role::Mark, Some(s), Some(p.series[s].name.clone()), shape));
    }
    if p.markers != Labels::Off {
        let ring = Stroke { color: surface.clone(), width: ln.marker_ring, dash: None };
        for (s, sd) in p.series.iter().enumerate() {
            for (j, (&v, &(cx, cy))) in sd.values.iter().zip(&shapes[s]).enumerate() {
                let fmt = if own_scales { Format::for_ticks(1.0, rims[j], mode, false) } else { shared.format };
                let value = fmt.for_values(&[v]).format(v);
                let name = [sd.name.as_str(), &format!("{}: {value}", p.axes[j].name)].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                items.push(item(Role::Mark, Some(s), Some(name), Shape::Circle(Circle { cx, cy, r: ln.marker_radius, fill: Some(fills[s].clone()), stroke: Some(ring.clone()) })));
            }
        }
    }

    // --- Ring values, between the first two spokes ----------------------------------------------
    // Between spokes 0 and 1, where no value ever lies: each centred on its ring's edge
    // there, at the point of that edge with equal room from both spokes (the bisector,
    // give or take the chip's shape), on a chip of the surface colour drawn over the
    // series so a crossing outline never hides the number. A chip must keep a dot's reach
    // plus `tick_gap` from both spokes; near the centre the wedge is too narrow for some,
    // and those are left out (the evenly spaced rings still read without them).
    if !own_scales {
        let pad = ctx.tokens.px(0.25);
        let half = 0.5 / n as f64 * TAU;
        let reach = ln.marker_radius + ln.marker_ring / 2.0 + rd.tick_gap;
        let spokes = [polar(1.0, 0.0), polar(1.0, turn(1))];
        // Along a ring's edge, from spoke 1 towards spoke 0.
        let along = (spokes[0].0 - spokes[1].0, spokes[0].1 - spokes[1].1);
        let along = (along.0 / along.0.hypot(along.1), along.1 / along.0.hypot(along.1));
        for &t in &shared.rings {
            let rt = r * t / shared.max;
            let (mx, my) = polar(rt * half.cos(), half / TAU);
            let chip_at = |d: f64| match ctx.text(mx + d * along.0, my + d * along.1, &shared.format.format(t), Anchor::Middle, Baseline::Middle, ax.label_size, false, &ax.label_color) {
                Shape::Text(text) => Some(Card { x: text.left() - pad, y: text.top(), w: text.width + 2.0 * pad, h: text.height, fill: Some(surface.clone()), radius: pad, underline: None, lines: vec![text] }),
                _ => None,
            };
            // Room from spoke 0 shrinks as the chip slides towards it and room from spoke 1
            // grows: halve the edge until they meet.
            let (mut lo, mut hi) = (-rt * half.sin(), rt * half.sin());
            for _ in 0..48 {
                let d = (lo + hi) / 2.0;
                let Some(chip) = chip_at(d) else { break };
                if clearance(&chip, spokes[0]) > clearance(&chip, spokes[1]) { lo = d } else { hi = d }
            }
            if let Some(chip) = chip_at((lo + hi) / 2.0).filter(|c| spokes.iter().all(|&u| clearance(c, u) >= reach)) {
                items.push(item(Role::Axis, None, None, Shape::Card(chip)));
            }
        }
    }

    let mut notes = Vec::new();
    if own_scales {
        notes.push("spokes have their own scales, so the rings mark shares of each rim and each spoke names its rim value".to_string());
    }
    let legend = if p.legend.unwrap_or(k >= 2) {
        (0..k).map(|s| LegendEntry { series: s, name: p.series[s].name.clone(), fill: fills[s].clone(), hatch: None }).collect()
    } else {
        Vec::new()
    };
    let header = Header { title: p.title.as_deref(), description: p.description.as_deref(), legend };
    let canvas = p.canvas.as_ref();
    assemble(ctx, items, &header, canvas.and_then(|c| c.margin), canvas.and_then(|c| c.background.as_deref()), notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Text;
    use rdg_render_core::theme::Theme;

    const TWO: &str = "diagram_type: radar\nmax: 5\naxes: [Read, Write, Scale, Ops, Ecosystem, Cost]\nseries:\n  - {name: Postgres, values: [4.5, 3.5, 2, 4.5, 5, 4]}\n  - {name: Cockroach, values: [3, 3.5, 5, 3, 2.5, 2.5]}\n";

    fn scene(yaml: &str) -> Scene {
        let theme = Theme::builtin("light").unwrap();
        crate::layout(&ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap()
    }

    fn issues(yaml: &str) -> Vec<Issue> {
        crate::validate(&ChartPayload::from_yaml(yaml).unwrap(), &Theme::builtin("light").unwrap())
    }

    fn error_at<'a>(all: &'a [Issue], path: &str) -> &'a Issue {
        all.iter().find(|i| i.error && i.path == path).unwrap_or_else(|| panic!("no error at {path}: {all:?}"))
    }

    fn shapes(s: &Scene, role: Role) -> Vec<&Shape> {
        s.items.iter().filter(|i| i.role == role).map(|i| &i.shape).collect()
    }

    /// The centre: where every spoke starts.
    fn centre(s: &Scene) -> (f64, f64) {
        let Some(Shape::Line(l)) = shapes(s, Role::Grid).into_iter().find(|s| matches!(s, Shape::Line(_))) else { panic!("spokes") };
        (l.x1, l.y1)
    }

    fn texts(s: &Scene, role: Role) -> Vec<Text> {
        s.items
            .iter()
            .filter(|i| i.role == role)
            .filter_map(|i| match &i.shape {
                Shape::Text(t) => Some(t.clone()),
                Shape::Card(c) => c.lines.first().cloned(),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn spokes_start_at_twelve_and_run_clockwise() {
        let s = scene(TWO);
        let (cx, cy) = centre(&s);
        let r = Theme::builtin("light").unwrap().chart.radar.radius;
        let ends: Vec<(f64, f64)> = shapes(&s, Role::Grid)
            .into_iter()
            .filter_map(|sh| match sh {
                Shape::Line(l) => Some((l.x2 - cx, l.y2 - cy)),
                _ => None,
            })
            .collect();
        assert_eq!(ends.len(), 6);
        for (j, &(x, y)) in ends.iter().enumerate() {
            let a = j as f64 / 6.0 * TAU;
            assert!((x - r * a.sin()).abs() < 1e-9 && (y + r * a.cos()).abs() < 1e-9, "spoke {j} ends at ({x}, {y})");
        }
        assert!(ends[0].0.abs() < 1e-9 && ends[0].1 < 0.0, "the first spoke points up");
        assert!(ends[1].0 > 0.0, "the second is to its right: clockwise");
    }

    #[test]
    fn the_grid_is_polygons_at_nice_ticks_labelled_between_the_first_two_spokes() {
        let s = scene(TWO);
        let (cx, cy) = centre(&s);
        let r = Theme::builtin("light").unwrap().chart.radar.radius;
        let rings: Vec<&Path> = shapes(&s, Role::Grid)
            .into_iter()
            .filter_map(|sh| match sh {
                Shape::Path(p) => Some(p),
                _ => None,
            })
            .collect();
        // max: 5 and about four rings to a 160 px radius: 1, 2, 3, 4, 5.
        assert_eq!(rings.len(), 5);
        for (k, ring) in rings.iter().enumerate() {
            assert_eq!(ring.segs.len(), 7, "a hexagon, closed, not a circle");
            let Seg::Move(x, y) = ring.segs[0] else { panic!() };
            assert!((x - cx).abs() < 1e-9 && (cy - y - r * (k + 1) as f64 / 5.0).abs() < 1e-9);
            assert!(ring.fill.is_none());
        }
        let labels = texts(&s, Role::Axis).into_iter().filter(|t| t.text.parse::<f64>().is_ok()).collect::<Vec<_>>();
        assert_eq!(labels.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["1", "2", "3", "4", "5"]);
        // Each centred on its ring's edge between spokes 0 and 1, within a few px of their
        // bisector (30 degrees round).
        let b = ((TAU / 12.0).sin(), -(TAU / 12.0).cos());
        for (k, t) in labels.iter().enumerate() {
            let (x, y) = (t.x - cx, t.y - cy);
            let on = r * (k + 1) as f64 / 5.0 * (TAU / 12.0).cos();
            assert!((x * b.0 + y * b.1 - on).abs() < 1e-6 && t.anchor == Anchor::Middle, "{} off its ring at ({x}, {y})", t.text);
            assert!((x * b.1 - y * b.0).abs() < 4.0, "{} strays from the bisector: ({x}, {y})", t.text);
        }
    }

    /// The ring-value chips of a scene.
    fn chips(s: &Scene) -> Vec<Card> {
        s.items
            .iter()
            .filter_map(|i| match &i.shape {
                Shape::Card(c) if i.role == Role::Axis => Some(c.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn ring_values_stand_between_two_spokes_clear_of_every_spoke_and_dot() {
        let line = Theme::builtin("light").unwrap().chart.line;
        for (n, vs) in (3..=12).flat_map(|n| [(n, [1, 2, 3]), (n, [3, 4, 5])]) {
            // A dot on every ring value of the first two spokes: where the values used to sit.
            let axes = (0..n).map(|j| format!("A{j}")).collect::<Vec<_>>().join(", ");
            let series: String = vs.iter().map(|v| format!("  - {{name: S{v}, values: [{v}, {v}{}]}}\n", ", 1".repeat(n - 2))).collect();
            let s = scene(&format!("diagram_type: radar\nmax: 5\naxes: [{axes}]\nseries:\n{series}"));
            let (cx, cy) = centre(&s);
            let cards = chips(&s);
            assert!(cards.len() >= 3, "{n} spokes keep most ring values: {}", cards.len());
            let (mid, ring) = (0.5 / n as f64 * TAU, 160.0 / 5.0);
            let b = (mid.sin(), -mid.cos());
            for c in &cards {
                let (x, y) = (c.x + c.w / 2.0 - cx, c.y + c.h / 2.0 - cy);
                let a = x.atan2(-y);
                assert!(a > 0.0 && a < 2.0 * mid, "{n} spokes: chip {} not between the first two spokes", c.lines[0].text);
                let on = c.lines[0].text.parse::<f64>().unwrap() * ring * mid.cos();
                assert!((x * b.0 + y * b.1 - on).abs() < 1e-6, "{n} spokes: chip {} off its ring", c.lines[0].text);
                for sh in shapes(&s, Role::Grid) {
                    if let Shape::Line(l) = sh {
                        // The spoke as points every half pixel: none inside the chip.
                        for k in 0..=400 {
                            let f = f64::from(k) / 400.0;
                            let (px, py) = (l.x1 + f * (l.x2 - l.x1), l.y1 + f * (l.y2 - l.y1));
                            assert!(!(px > c.x && px < c.x + c.w && py > c.y && py < c.y + c.h), "{n} spokes: chip {} on a spoke", c.lines[0].text);
                        }
                    }
                }
                for sh in shapes(&s, Role::Mark) {
                    if let Shape::Circle(d) = sh {
                        let (nx, ny) = (d.cx.clamp(c.x, c.x + c.w), d.cy.clamp(c.y, c.y + c.h));
                        let reach = d.r + line.marker_ring / 2.0;
                        assert!((nx - d.cx).hypot(ny - d.cy) > reach, "{n} spokes: chip {} on a dot at ({}, {})", c.lines[0].text, d.cx, d.cy);
                    }
                }
            }
        }
    }

    #[test]
    fn a_series_is_a_closed_translucent_polygon_with_a_dot_per_value() {
        let theme = Theme::builtin("light").unwrap();
        let s = scene(TWO);
        let (cx, cy) = centre(&s);
        let polys: Vec<(usize, &Path)> = s
            .items
            .iter()
            .filter(|i| i.role == Role::Mark)
            .filter_map(|i| match &i.shape {
                Shape::Path(p) => Some((i.series.unwrap(), p)),
                _ => None,
            })
            .collect();
        assert_eq!(polys.len(), 2);
        for &(si, p) in &polys {
            assert_eq!(p.segs.last(), Some(&Seg::Close));
            let (color, alpha) = crate::scene::split_alpha(p.fill.as_deref().unwrap());
            assert_eq!(color, theme.chart.palette[si]);
            assert!(alpha.is_some_and(|a| a > 0.0 && a <= 0.2), "a light fill: {alpha:?}");
            let stroke = p.stroke.as_ref().unwrap();
            assert_eq!((stroke.color.as_str(), stroke.width), (theme.chart.palette[si].as_str(), 2.0));
        }
        // Postgres's first value, 4.5 of 5, straight up from the centre.
        let Seg::Move(x, y) = polys.iter().find(|p| p.0 == 0).unwrap().1.segs[0] else { panic!() };
        assert!((x - cx).abs() < 1e-9 && (cy - y - 0.9 * theme.chart.radar.radius).abs() < 1e-9);
        // The larger polygon is drawn first, so the smaller lies on top.
        assert_eq!(polys[0].0, 0);
        let dots = s.items.iter().filter(|i| i.role == Role::Mark && matches!(i.shape, Shape::Circle(_))).count();
        assert_eq!(dots, 12);
        assert!(s.items.iter().any(|i| i.name.as_deref() == Some("Cockroach · Scale: 5")));
        assert_eq!(s.items.iter().filter(|i| i.role == Role::Legend).count(), 4, "two series: a legend");
        let one = scene("diagram_type: radar\naxes: [a, b, c]\nseries: [{name: x, values: [1, 2, 3]}]\nmarkers: false\n");
        assert!(one.items.iter().all(|i| i.role != Role::Legend), "one series: none");
        assert!(one.items.iter().all(|i| !matches!(i.shape, Shape::Circle(_))), "markers: false");
    }

    #[test]
    fn spoke_names_sit_outside_the_rim_anchored_by_their_angle() {
        let theme = Theme::builtin("light").unwrap();
        let r = theme.chart.radar.radius;
        for yaml in [TWO, "diagram_type: radar\naxes: [Mean time to recovery after a regional failover, b, c, d, e, f, g, Deployment frequency per week]\nseries: [{values: [1, 2, 3, 4, 5, 6, 7, 8]}]\n"] {
            let s = scene(yaml);
            let (cx, cy) = centre(&s);
            let names: Vec<(String, Text)> = s.items.iter().filter(|i| i.role == Role::Axis && i.name.is_some()).filter_map(|i| if let Shape::Text(t) = &i.shape { Some((i.name.clone().unwrap(), t.clone())) } else { None }).collect();
            let axes = ChartPayload::from_yaml(yaml).unwrap().axes;
            for (j, a) in axes.iter().enumerate() {
                let turn = j as f64 / axes.len() as f64 * TAU;
                let want = if turn.sin().abs() < 1e-6 {
                    Anchor::Middle
                } else if turn.sin() > 0.0 {
                    Anchor::Start
                } else {
                    Anchor::End
                };
                let lines: Vec<&Text> = names.iter().filter(|(n, _)| *n == a.name).map(|(_, t)| t).collect();
                assert!(!lines.is_empty() && lines.iter().all(|t| t.anchor == want), "{}: {want:?}", a.name);
                for t in lines {
                    // The box's nearest point to the centre is outside the rim.
                    let nx = (cx).clamp(t.left(), t.left() + t.width);
                    let ny = (cy).clamp(t.top(), t.top() + t.height);
                    assert!((nx - cx).hypot(ny - cy) > r, "{} reaches into the plot", t.text);
                }
            }
            // No two names overlap.
            let boxes: Vec<(f64, f64, f64, f64)> = names.iter().map(|(_, t)| (t.left(), t.top(), t.left() + t.width, t.top() + t.height)).collect();
            for (i, a) in boxes.iter().enumerate() {
                for b in &boxes[i + 1..] {
                    assert!(a.2 <= b.0 || b.2 <= a.0 || a.3 <= b.1 + 1e-9 || b.3 <= a.1 + 1e-9, "{a:?} overlaps {b:?}");
                }
            }
        }
    }

    #[test]
    fn spokes_with_their_own_max_name_it_and_rings_carry_no_values() {
        let s = scene("diagram_type: radar\naxes: [{name: Sales, max: 6500}, {name: IT, max: 30000}, Support]\nmax: 40000\nseries: [{name: Budget, values: [4200, 20000, 35000]}]\n");
        let axis = texts(&s, Role::Axis);
        assert!(axis.iter().all(|t| t.text.parse::<f64>().is_err()), "no ring values: {axis:?}");
        let rims: Vec<&str> = axis.iter().filter(|t| t.text.starts_with("max ")).map(|t| t.text.as_str()).collect();
        assert_eq!(rims, ["max 6,500", "max 30K", "max 40K"]);
        assert!(s.notes.iter().any(|n| n.contains("own scales")));
        // 4200 of 6500, straight up.
        let (cx, cy) = centre(&s);
        let Some(Shape::Path(p)) = s.items.iter().find(|i| i.role == Role::Mark).map(|i| &i.shape) else { panic!() };
        let Seg::Move(x, y) = p.segs[0] else { panic!() };
        let r = Theme::builtin("light").unwrap().chart.radar.radius;
        assert!((x - cx).abs() < 1e-9 && (cy - y - r * 4200.0 / 6500.0).abs() < 1e-9);
    }

    #[test]
    fn a_radar_refuses_what_its_shape_would_misstate() {
        let few = issues("diagram_type: radar\naxes: [a, b]\nseries: [{values: [1, 2]}]\n");
        assert!(error_at(&few, "axes").hint.as_deref().is_some_and(|h| h.contains("diagram_type: bar")), "{few:?}");
        let neg = issues("diagram_type: radar\naxes: [a, b, c]\nseries: [{values: [1, -2, 3]}]\n");
        assert!(error_at(&neg, "series[0].values[1]").message.contains("below 0"));
        let short = issues("diagram_type: radar\naxes: [a, b, c]\nseries: [{values: [1, 2]}]\n");
        assert!(error_at(&short, "series[0].values").message.contains("2 value(s) for 3 axes"));
        let gap = issues("diagram_type: radar\naxes: [a, b, c]\nseries: [{values: [1, null, 2]}]\n");
        error_at(&gap, "series[0].values[1]");
        let past = issues("diagram_type: radar\nmax: 5\naxes: [a, {name: b, max: 2}, c]\nseries: [{values: [6, 3, 1]}]\n");
        assert!(error_at(&past, "series[0].values[0]").message.contains("`max` is 5"));
        assert!(error_at(&past, "series[0].values[1]").message.contains("`axes[1].max` is 2"));
        let four = issues("diagram_type: radar\naxes: [a, b, c]\nseries: [{name: p, values: [1, 1, 1]}, {name: q, values: [1, 1, 1]}, {name: r, values: [1, 1, 1]}, {name: s, values: [1, 1, 1]}]\n");
        error_at(&four, "series");
        let many = issues("diagram_type: radar\naxes: [a, b, c, d, e, f, g, h, i]\nseries: [{values: [1, 1, 1, 1, 1, 1, 1, 1, 1]}]\n");
        assert!(many.iter().any(|i| !i.error && i.path == "axes"), "past 8 axes warns: {many:?}");
        assert!(many.iter().all(|i| !i.error));
        let wrong = issues("diagram_type: radar\ncategories: [a, b, c]\nmin: 1\nseries: [{values: [1, 1, 1]}]\n");
        assert!(error_at(&wrong, "categories").hint.as_deref().is_some_and(|h| h.contains("axes")));
        error_at(&wrong, "min");
        let bar = issues("diagram_type: bar\naxes: [a, b, c]\ndata: {a: 1}\n");
        error_at(&bar, "axes");
    }
}
