//! Scatter and bubble charts: points on two numeric axes.
//!
//! Both axes are read, so both are nice'd (no forced zero) and both carry hairline
//! gridlines; `log: true` makes an axis logarithmic. A point is a dot of `point.radius`
//! in its series' colour, a little transparent so overlaps show, inside a ring in the
//! surface colour. When any point carries `size` the chart is a bubble chart: a bubble's
//! area is proportional to its size (radius ∝ √size over [0, max]), the largest drawn
//! first, with a size legend. Series differ by marker shape as well as by colour (a dot,
//! a square, a triangle, a diamond), except bubbles, which stay dots. Point labels sit
//! beside their point (right, left, above, below) wherever they cover no point and no
//! other label, and are left off otherwise.

use std::f64::consts::{FRAC_1_SQRT_2, PI, SQRT_2};

use rdg_schema::chart::{AxisDef, ChartPayload, Labels, NumberFormat, Orientation, PointDef, Sort, Stack};

use crate::Issue;
use crate::chrome::{Ctx, Header, LegendEntry, assemble};
use crate::format::{Format, exponent};
use crate::scale::{nice, tick_step, ticks};
use crate::scene::{Anchor, Baseline, Circle, Glyph, Item, Line, Marker, Name, Polyline, Role, Scene, Shape, Stroke, with_alpha};

/// A series as drawn: from `series`, or the top-level `points` as one unnamed series.
struct Series<'a> {
    name: &'a str,
    color: Option<&'a str>,
    points: &'a [PointDef],
    /// YAML path of the points (`series[1].points`).
    path: String,
}

fn series(p: &ChartPayload) -> Vec<Series<'_>> {
    match &p.points {
        Some(pts) if p.series.is_empty() => vec![Series { name: "", color: None, points: pts, path: "points".into() }],
        _ => p.series.iter().enumerate().map(|(i, s)| Series { name: &s.name, color: s.color.as_deref(), points: &s.points, path: format!("series[{i}].points") }).collect(),
    }
}

/// Every problem with a scatter payload; `max_series` is the theme's series limit.
pub(crate) fn issues(p: &ChartPayload, max_series: usize) -> Vec<Issue> {
    let mut out = crate::not_for(
        "scatter",
        &[
            ("categories", !p.categories.is_empty()),
            ("data", p.data.is_some()),
            ("stack", p.stack != Stack::None),
            ("orientation", p.orientation.is_some_and(|o| o != Orientation::Vertical)),
            ("sort", p.sort.is_some_and(|s| s != Sort::None)),
            ("split", p.split.is_some()),
            ("quadrants", p.quadrants.is_some()),
            ("ticks", p.ticks),
        ],
    );
    match (&p.points, p.series.is_empty()) {
        (Some(_), false) => out.push(Issue::error("points", "give either `points` (one series) or `series`, not both")),
        (None, true) => out.push(Issue::error("series", "a scatter chart needs `series` (each with `points`) or `points`")),
        _ => {}
    }
    if p.series.len() > max_series {
        out.push(Issue {
            error: true,
            path: "series".into(),
            message: format!("{} series, but a scatter keeps at most {max_series} apart by colour", p.series.len()),
            hint: Some("draw one chart per group (small multiples), or fold the smaller groups into one \"Other\" series".into()),
        });
    }
    for (i, s) in p.series.iter().enumerate() {
        if !s.values.is_empty() {
            out.push(Issue::error(&format!("series[{i}].values"), "scatter series take `points` ({x, y} or [x, y]), not `values`"));
        }
        if s.name.is_empty() && p.series.len() > 1 {
            out.push(Issue::warning(&format!("series[{i}].name"), "a series without a name has an empty legend entry"));
        }
    }
    let all = series(p);
    for s in all.iter().filter(|s| s.points.is_empty()) {
        out.push(Issue::error(&s.path, "no points"));
    }
    let (x, y) = (p.x.clone().unwrap_or_default(), p.y.clone().unwrap_or_default());
    for (name, def) in [("x", &x), ("y", &y)] {
        out.extend(crate::not_for("scatter", &[(&format!("{name}.low"), def.low.is_some()), (&format!("{name}.high"), def.high.is_some())]));
        if let (Some(min), Some(max)) = (def.min, def.max) {
            if min >= max {
                out.push(Issue::error(name, &format!("min ({min}) must be below max ({max})")));
            }
        }
        if def.log && def.min.is_some_and(|m| m <= 0.0) {
            out.push(Issue::error(&format!("{name}.min"), "a log axis holds only values above 0"));
        }
    }
    let sized = all.iter().flat_map(|s| s.points).filter(|q| q.size.is_some()).count();
    let total: usize = all.iter().map(|s| s.points.len()).sum();
    for s in &all {
        for (j, q) in s.points.iter().enumerate() {
            let at = |f: &str| format!("{}[{j}].{f}", s.path);
            let y_text = if q.y.is_nan() { "null".to_string() } else { q.y.to_string() };
            for (f, v, text, def) in [("x", q.x_number().unwrap_or(f64::NAN), q.x.as_str(), &x), ("y", q.y, y_text.as_str(), &y)] {
                if !v.is_finite() {
                    out.push(Issue::error(&at(f), &format!("`{text}` is not a finite number")));
                } else if def.log && v <= 0.0 {
                    out.push(Issue::error(&at(f), &format!("{v} cannot be drawn on a log axis (every value must be above 0)")));
                } else if def.min.is_some_and(|m| v < m) || def.max.is_some_and(|m| v > m) {
                    out.push(Issue::error(&at(f), &format!("{v} is outside `{f}.min` … `{f}.max`")));
                }
            }
            match q.size {
                Some(v) if !v.is_finite() || v < 0.0 => out.push(Issue::error(&at("size"), &format!("a bubble size is 0 or more (got {v})"))),
                None if sized > 0 => out.push(Issue::error(&at("size"), &format!("{sized} of {total} points have a `size`: a bubble chart needs one on every point"))),
                _ => {}
            }
        }
    }
    if let Some(def) = &p.size {
        out.extend(crate::not_for("scatter", &[("size.min", def.min.is_some()), ("size.log", def.log), ("size.low", def.low.is_some()), ("size.high", def.high.is_some())]));
        let largest = all.iter().flat_map(|s| s.points).filter_map(|q| q.size).fold(0.0, f64::max);
        match def.max {
            Some(m) if m <= 0.0 => out.push(Issue::error("size.max", "the size scale runs from 0 to `max`, so `max` is above 0")),
            Some(m) if m < largest => out.push(Issue::error("size.max", &format!("{m} is below the largest size ({largest})"))),
            _ => {}
        }
    }
    out
}

/// A point's x as a number: validation refused any point whose x is not one.
pub(crate) fn x_of(q: &PointDef) -> f64 {
    q.x_number().expect("validated: x is a number")
}

/// One numeric axis: its domain, its ticks with their labels, and the pixel range.
pub(crate) struct Axis {
    domain: (f64, f64),
    log: bool,
    range: (f64, f64),
    pub ticks: Vec<f64>,
    pub labels: Vec<String>,
}

impl Axis {
    /// The axis over `values`: nice'd with no forced zero (powers of ten for a log axis),
    /// `def.min` / `def.max` winning, about `count` ticks, mapped onto `range`. It ends
    /// on ticks, far enough out that each value's mark, reaching `reach[i]` px past it (0
    /// where `reach` runs out), stays inside `range`: the scale shrinks as the domain
    /// grows, so the ends are found again until they hold.
    pub fn new(values: &[f64], reach: &[f64], def: &AxisDef, count: f64, range: (f64, f64)) -> Axis {
        let mode = def.format.unwrap_or(NumberFormat::Auto);
        let (lo, hi) = values.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| (a.min(v), b.max(v)));
        let span = (range.1 - range.0).abs();
        let reaches = || values.iter().zip(reach.iter().copied().chain(std::iter::repeat(0.0)));
        // The extent the marks need in the axis' own units `t`, `per_px` units a pixel.
        let need = |t: &dyn Fn(f64) -> f64, per_px: f64| reaches().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (&v, r)| (a.min(t(v) - r * per_px), b.max(t(v) + r * per_px)));
        if def.log {
            let (lo, hi) = if lo.is_finite() { (lo, hi) } else { (1.0, 10.0) };
            let (mut want, mut domain) = ((lo.log10(), hi.log10()), (lo, hi));
            for _ in 0..8 {
                let d0 = def.min.unwrap_or_else(|| step_125(10f64.powf(want.0), false));
                let d1 = def.max.unwrap_or_else(|| step_125(10f64.powf(want.1), true)).max(d0 * 2.0);
                domain = log_ends(d0, d1, count, def);
                let got = need(&|v: f64| v.log10(), (domain.1 / domain.0).log10() / span);
                if got.0 >= domain.0.log10() - 1e-9 && got.1 <= domain.1.log10() + 1e-9 {
                    break;
                }
                want = (got.0.min(want.0), got.1.max(want.1));
            }
            let ticks = log_ticks(domain.0, domain.1, count);
            // Each tick in its own precision: one decade's step is the next one's tenth.
            let labels = ticks.iter().map(|&t| Format::for_ticks(t, t, mode, false).for_values(&[t]).format(t)).collect();
            return Axis { domain, log: true, range, ticks, labels };
        }
        let (lo, hi) = match (lo.is_finite(), lo == hi) {
            (false, _) => (0.0, 1.0),
            (true, true) => {
                let pad = if lo == 0.0 { 1.0 } else { lo.abs() / 10.0 };
                (lo - pad, hi + pad)
            }
            (true, false) => (lo, hi),
        };
        let (mut want, mut domain) = ((lo, hi), (lo, hi));
        for _ in 0..8 {
            let n = nice((def.min.unwrap_or(want.0), def.max.unwrap_or(want.1)), count);
            domain = (def.min.unwrap_or(n.0), def.max.unwrap_or(n.1));
            let got = need(&|v: f64| v, (domain.1 - domain.0) / span);
            let fits = |end: Option<f64>, ok: bool| end.is_some() || ok;
            if fits(def.min, got.0 >= domain.0 - 1e-9) && fits(def.max, got.1 <= domain.1 + 1e-9) {
                break;
            }
            want = (got.0.min(want.0), got.1.max(want.1));
        }
        let ticks = ticks(domain.0, domain.1, count);
        let step = tick_step(domain.0, domain.1, count).abs();
        let fmt = Format::for_ticks(step, domain.0.abs().max(domain.1.abs()), mode, false);
        let labels = ticks.iter().map(|&t| fmt.format(t)).collect();
        Axis { domain, log: false, range, ticks, labels }
    }

    /// `v` in the axis' own units: itself, or its log for a log axis.
    fn t(&self, v: f64) -> f64 {
        if self.log { v.log10() } else { v }
    }

    /// Pixel position of `t`, a value in the axis' own units ([`Axis::t`]).
    fn map_t(&self, t: f64) -> f64 {
        let (d0, d1) = (self.t(self.domain.0), self.t(self.domain.1));
        let (r0, r1) = self.range;
        if d1 == d0 { r0 } else { r0 + (t - d0) / (d1 - d0) * (r1 - r0) }
    }

    pub fn map(&self, v: f64) -> f64 {
        self.map_t(self.t(v))
    }
}

/// The 1-2-5 value (1, 2 or 5 × 10ⁿ) nearest `v` at or above it (`up`), or at or below
/// it: where a log axis ends, so it wastes at most a little of a decade on either side.
fn step_125(v: f64, up: bool) -> f64 {
    let e = exponent(v);
    let steps = (e - 1..=e + 1).flat_map(|e| [1u32, 2, 5].map(|m| format!("{m}e{e}").parse::<f64>().expect("a decimal literal")));
    let tol = v * 1e-9;
    if up { steps.filter(|&c| c >= v - tol).fold(f64::INFINITY, f64::min) } else { steps.filter(|&c| c <= v + tol).fold(0.0, f64::max) }
}

/// A log domain that ends on ticks: kept when its ticks run 1-2-5 (its ends are 1-2-5
/// values), else widened to the powers of ten its ticks fall on. `def.min` / `def.max`
/// stay as written.
fn log_ends(d0: f64, d1: f64, count: f64, def: &AxisDef) -> (f64, f64) {
    if (d1 / d0).log10() * 3.0 <= count {
        return (d0, d1);
    }
    // The top power moves up until it is a whole number of strides from the bottom one;
    // the stride grows with the span, so a few rounds settle it.
    let (e0, mut e1) = (d0.log10().floor(), d1.log10().ceil());
    for _ in 0..8 {
        let stride = ((e1 - e0) / count).ceil().max(1.0);
        let top = e0 + stride * ((e1 - e0) / stride).ceil();
        if top == e1 {
            break;
        }
        e1 = top;
    }
    (def.min.unwrap_or(10f64.powf(e0)), def.max.unwrap_or(10f64.powf(e1)))
}

/// Ticks of a log axis over `[d0, d1]`: powers of ten, with 2× and 5× between them when
/// the span is short enough for every one to fit `count`; every n-th power when even the
/// powers are too many.
pub(crate) fn log_ticks(d0: f64, d1: f64, count: f64) -> Vec<f64> {
    let (e0, e1) = (d0.log10().floor() as i32, d1.log10().ceil() as i32);
    let decades = (d1 / d0).log10();
    let (mults, stride): (&[u32], i32) = if decades * 3.0 <= count { (&[1, 2, 5], 1) } else { (&[1], ((decades / count).ceil() as i32).max(1)) };
    let inside = |v: f64| v >= d0 * (1.0 - 1e-9) && v <= d1 * (1.0 + 1e-9);
    (e0..=e1)
        .filter(|e| (e - e0) % stride == 0)
        .flat_map(|e| mults.iter().map(move |m| format!("{m}e{e}").parse::<f64>().expect("a decimal literal")))
        .filter(|&v| inside(v))
        .collect()
}

/// A point as drawn: a filled circle of radius `r` (the ring around it is extra).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Dot {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
}

/// The circle of a dot: `fill` inside `r`, then `ring` px of `surface` outside it.
pub(crate) fn dot_shape(d: Dot, fill: String, ring: f64, surface: &str) -> Shape {
    Shape::Circle(Circle { cx: d.cx, cy: d.cy, r: d.r + ring / 2.0, fill: Some(fill), stroke: Some(Stroke { color: surface.to_string(), width: ring, dash: None }) })
}

/// The marker of series slot `slot`: the dot (`None`), then a square, a triangle and a
/// diamond, repeating, so series differ by shape as well as by colour.
fn glyph(slot: usize) -> Option<Glyph> {
    [None, Some(Glyph::Square), Some(Glyph::Triangle), Some(Glyph::Diamond)][slot % 4]
}

/// The box of `glyph` standing for dot `d`, its outline pushed `out` px outward. A square
/// is as wide as the dot (at the dot's area it would be 7.1 px across, under the dot's
/// 8 px); a triangle, its centroid on the point, and a diamond have the dot's area.
fn glyph_box(glyph: Glyph, d: Dot, out: f64) -> Bounds {
    let around = |hw: f64, up: f64, down: f64| (d.cx - hw, d.cy - up, d.cx + hw, d.cy + down);
    match glyph {
        Glyph::Square => around(d.r + out, d.r + out, d.r + out),
        Glyph::Triangle => {
            // Area 3√3 ρ² for inradius ρ; moving each side out by `out` adds `out` to ρ.
            let rho = d.r * (PI / (3.0 * 3f64.sqrt())).sqrt() + out;
            around(rho * 3f64.sqrt(), 2.0 * rho, rho)
        }
        Glyph::Diamond => {
            // Area 2q² for half-diagonal q; a side `out` further out adds `out`·√2 to q.
            let q = d.r * (PI / 2.0).sqrt() + out * SQRT_2;
            around(q, q, q)
        }
    }
}

/// The marker of `glyph` for dot `d`, its outline pushed `out` px outward.
fn marker(glyph: Glyph, d: Dot, out: f64, fill: String, stroke: Option<Stroke>) -> Marker {
    let (x0, y0, x1, y1) = glyph_box(glyph, d, out);
    Marker { glyph, x: x0, y: y0, w: x1 - x0, h: y1 - y0, fill, stroke }
}

/// The mark of series slot `slot` at dot `d` ([`glyph`]): `fill` inside the dot's outline,
/// then `ring` px of `surface` outside it, as [`dot_shape`] draws a dot.
fn mark_shape(slot: usize, d: Dot, fill: String, ring: f64, surface: &str) -> Shape {
    match glyph(slot) {
        None => dot_shape(d, fill, ring, surface),
        Some(g) => Shape::Marker(marker(g, d, ring / 2.0, fill, Some(Stroke { color: surface.to_string(), width: ring, dash: None }))),
    }
}

/// How far the mark of series slot `slot` for a dot of radius `r` reaches from its point,
/// its outline pushed `out` px outward: to its farthest corner.
fn mark_reach(slot: usize, r: f64, out: f64) -> f64 {
    let Some(g) = glyph(slot) else { return r + out };
    marker(g, Dot { cx: 0.0, cy: 0.0, r }, out, String::new(), None).corners().iter().map(|&(x, y)| x.hypot(y)).fold(0.0, f64::max)
}

/// A box `(x0, y0, x1, y1)`.
pub(crate) type Bounds = (f64, f64, f64, f64);

/// Where a label went: its text box's top-left, and whether it stands off its point
/// (then a leader joins them).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Placement {
    pub x: f64,
    pub y: f64,
    pub leader: bool,
}

/// A label to place: the dot it names and its text box's size.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wanted {
    pub dot: usize,
    pub w: f64,
    pub h: f64,
}

fn boxes_meet(a: Bounds, b: Bounds, pad: f64) -> bool {
    a.0 < b.2 + pad && b.0 < a.2 + pad && a.1 < b.3 + pad && b.1 < a.3 + pad
}

fn box_meets_dot(b: Bounds, d: Dot) -> bool {
    let (nx, ny) = (d.cx.clamp(b.0, b.2), d.cy.clamp(b.1, b.3));
    (nx - d.cx).hypot(ny - d.cy) < d.r
}

/// Candidate text boxes for a `w`×`h` label beside dot `d` at distance `gap`: right,
/// left, above, below; with `far`, the four diagonals and then all eight again a line
/// height further out each step, five steps (those stand off and get a leader).
fn candidates(d: Dot, w: f64, h: f64, gap: f64, far: bool) -> Vec<(Bounds, bool)> {
    let mut out = Vec::new();
    for step in 0..if far { 6 } else { 1 } {
        let g = gap + f64::from(step) * h;
        let (r, e) = (d.r + g, (d.r + g) * FRAC_1_SQRT_2);
        let mut at = |x: f64, y: f64| out.push(((x, y, x + w, y + h), step > 0));
        at(d.cx + r, d.cy - h / 2.0);
        at(d.cx - r - w, d.cy - h / 2.0);
        at(d.cx - w / 2.0, d.cy - r - h);
        at(d.cx - w / 2.0, d.cy + r);
        if far {
            at(d.cx + e, d.cy - e - h);
            at(d.cx + e, d.cy + e);
            at(d.cx - e - w, d.cy - e - h);
            at(d.cx - e - w, d.cy + e);
        }
    }
    out
}

/// A spot for each label beside its dot that covers no dot, no other label (with `gap`
/// of air) and no `blocked` box, inside `bounds`. A spot that stands off has a leader,
/// which crosses no other dot, label or leader where such a spot is left; a point inside
/// a tight cluster has none, so its leader may cross dots, and failing that leaders.
/// `None` where every spot is taken. The most
/// hemmed-in labels choose first, so a free one does not take a crowded one's only spot;
/// ties keep the given order.
pub(crate) fn place_labels(dots: &[Dot], wanted: &[Wanted], bounds: Bounds, blocked: &[Bounds], gap: f64, far: bool) -> Vec<Option<Placement>> {
    let fixed_ok = |b: Bounds| b.0 >= bounds.0 && b.1 >= bounds.1 && b.2 <= bounds.2 && b.3 <= bounds.3 && !dots.iter().any(|&d| box_meets_dot(b, d)) && !blocked.iter().any(|&o| boxes_meet(b, o, 0.0));
    let leader_ok = |own: usize, seg: Segment| dots.iter().enumerate().all(|(j, d)| j == own || !segment_meets_dot(seg, *d));
    let loose: Vec<Vec<(Bounds, bool)>> = wanted.iter().map(|l| candidates(dots[l.dot], l.w, l.h, gap, far).into_iter().filter(|&(b, _)| fixed_ok(b)).collect()).collect();
    let strict: Vec<Vec<(Bounds, bool)>> = wanted.iter().zip(&loose).map(|(l, c)| c.iter().copied().filter(|&(b, lead)| !lead || leader_ok(l.dot, leader_segment(dots[l.dot], b))).collect()).collect();
    let mut order: Vec<usize> = (0..wanted.len()).collect();
    order.sort_by_key(|&i| strict[i].len());
    let mut placed: Vec<Bounds> = Vec::new();
    let mut leaders: Vec<Segment> = Vec::new();
    let mut out = vec![None; wanted.len()];
    let tiers = [(&strict, true), (&loose, true), (&loose, false)];
    for (i, (cands, tidy)) in tiers.iter().flat_map(|&t| order.iter().map(move |&i| (i, t))) {
        if out[i].is_some() {
            continue;
        }
        let d = dots[wanted[i].dot];
        let free = |&&(b, lead): &&(Bounds, bool)| {
            let seg = leader_segment(d, b);
            !placed.iter().any(|&o| boxes_meet(b, o, gap / 2.0))
                && (!tidy || !leaders.iter().any(|&l| (lead && segments_cross(l, seg)) || segment_meets_box(l, b)))
                && (!tidy || !lead || !placed.iter().any(|&o| segment_meets_box(seg, o)))
        };
        if let Some(&(b, lead)) = cands[i].iter().find(free) {
            placed.push(b);
            if lead {
                leaders.push(leader_segment(d, b));
            }
            out[i] = Some(Placement { x: b.0, y: b.1, leader: lead });
        }
    }
    out
}

/// A line segment `((x1, y1), (x2, y2))`.
type Segment = ((f64, f64), (f64, f64));

/// From dot `d`'s edge to the nearest point of box `b`.
fn leader_segment(d: Dot, b: Bounds) -> Segment {
    let (nx, ny) = (d.cx.clamp(b.0, b.2), d.cy.clamp(b.1, b.3));
    let len = (nx - d.cx).hypot(ny - d.cy).max(1e-9);
    ((d.cx + (nx - d.cx) / len * d.r, d.cy + (ny - d.cy) / len * d.r), (nx, ny))
}

fn segment_meets_dot((a, b): Segment, d: Dot) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = (dx * dx + dy * dy).max(1e-12);
    let t = (((d.cx - a.0) * dx + (d.cy - a.1) * dy) / len2).clamp(0.0, 1.0);
    (a.0 + t * dx - d.cx).hypot(a.1 + t * dy - d.cy) < d.r
}

/// True when the segment passes through the box's inside (touching its edge does not count).
fn segment_meets_box((a, b): Segment, o: Bounds) -> bool {
    let shift = |p: (f64, f64)| (p.0 - o.0, p.1 - o.1);
    clip(shift(a), shift(b), o.2 - o.0, o.3 - o.1).is_some_and(|(p, q)| (p.0 - q.0).hypot(p.1 - q.1) > 1e-6)
}

fn segments_cross((a, b): Segment, (c, d): Segment) -> bool {
    let side = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
    let (d1, d2, d3, d4) = (side(c, d, a), side(c, d, b), side(a, b, c), side(a, b, d));
    d1 * d2 < 0.0 && d3 * d4 < 0.0
}

/// The leader from dot `d` to the text box at `p` (`w`×`h`): from the dot's edge to the
/// box's nearest point.
pub(crate) fn leader(d: Dot, p: Placement, w: f64, h: f64, stroke: Stroke) -> Shape {
    let ((x1, y1), (x2, y2)) = leader_segment(d, (p.x, p.y, p.x + w, p.y + h));
    Shape::Line(Line { x1, y1, x2, y2, stroke })
}

/// Reference sizes for the bubble legend, largest first: the largest 1-2-5 value up to
/// `max`, then the 1-2-5 values at or under a quarter and a sixteenth of it.
fn size_legend_values(max: f64) -> Vec<f64> {
    let below = |v: f64| {
        let e = exponent(v);
        [5u32, 2, 1].iter().map(|m| format!("{m}e{e}").parse::<f64>().expect("a decimal literal")).find(|&c| c <= v * (1.0 + 1e-9)).unwrap_or(v)
    };
    let top = below(max);
    let mut out = vec![top];
    for v in [below(top / 4.0), below(top / 16.0)] {
        if out.last().is_some_and(|&l| v < l) {
            out.push(v);
        }
    }
    out
}

/// Clips the segment `a`–`b` to the box `(0, 0)`–`(w, h)` (Liang–Barsky).
fn clip(a: (f64, f64), b: (f64, f64), w: f64, h: f64) -> Option<((f64, f64), (f64, f64))> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [(-dx, a.0), (dx, w - a.0), (-dy, a.1), (dy, h - a.1)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else if p < 0.0 {
            t0 = t0.max(q / p);
        } else {
            t1 = t1.min(q / p);
        }
    }
    (t0 < t1).then_some(((a.0 + t0 * dx, a.1 + t0 * dy), (a.0 + t1 * dx, a.1 + t1 * dy)))
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    // `crate::layout` refused any payload with errors.
    let c = &ctx.theme.chart;
    let (ax, pt) = (&c.axis, &c.point);
    let all = series(p);
    let k = all.len();
    let (xdef, ydef) = (p.x.clone().unwrap_or_default(), p.y.clone().unwrap_or_default());
    let surface = p.canvas.as_ref().and_then(|c| c.background.clone()).unwrap_or_else(|| ctx.theme.canvas.background.clone());
    let mut notes = Vec::new();

    // --- Sizes and scales ---------------------------------------------------------------
    let bubbles = all.iter().flat_map(|s| s.points).any(|q| q.size.is_some());
    let size_max = p.size.as_ref().and_then(|s| s.max).unwrap_or_else(|| all.iter().flat_map(|s| s.points).filter_map(|q| q.size).fold(0.0, f64::max));
    let radius = |size: f64| if size_max > 0.0 { pt.bubble_max * (size / size_max).sqrt() } else { 0.0 };
    // A bubble's area is its size, which only a dot shows fairly: bubbles keep the dot.
    let slot = |s: usize| if bubbles { 0 } else { s };
    let (pw, ph) = (c.plot.width, c.plot.height);
    let xs: Vec<f64> = all.iter().flat_map(|s| s.points.iter().map(x_of)).collect();
    let ys: Vec<f64> = all.iter().flat_map(|s| s.points.iter().map(|q| q.y)).collect();
    // Each axis ends on a tick far enough out that every mark, ring and all, stays inside
    // the plot, so none crosses into the tick labels.
    let reach: Vec<f64> = all.iter().enumerate().flat_map(|(si, s)| s.points.iter().map(move |q| mark_reach(slot(si), if bubbles { radius(q.size.unwrap_or(0.0)) } else { pt.radius }, pt.ring))).collect();
    let xa = Axis::new(&xs, &reach, &xdef, (pw / ax.tick_spacing_x).max(2.0), (0.0, pw));
    let ya = Axis::new(&ys, &reach, &ydef, (ph / ax.tick_spacing_y).max(2.0), (ph, 0.0));
    let fills: Vec<String> = all.iter().enumerate().map(|(i, s)| s.color.filter(|_| ctx.theme.custom_colors).map_or_else(|| c.palette[i].clone(), str::to_string)).collect();

    let mut items: Vec<Item> = Vec::new();
    let item = |role, series, shape| Item { role, series, name: None, datum: None, shape };

    // --- Gridlines and tick labels --------------------------------------------------------
    let grid = Stroke { color: c.grid.color.clone(), width: c.grid.width, dash: None };
    for &t in &xa.ticks {
        let x = xa.map(t);
        items.push(item(Role::Grid, None, Shape::Line(Line { x1: x, y1: 0.0, x2: x, y2: ph + ax.tick_length, stroke: grid.clone() })));
    }
    for &t in &ya.ticks {
        let y = ya.map(t);
        items.push(item(Role::Grid, None, Shape::Line(Line { x1: -ax.tick_length, y1: y, x2: pw, y2: y, stroke: grid.clone() })));
    }
    let (gap, lh) = (ax.label_gap, ctx.line_height(ax.label_size));
    let label = |x, y, s: &str, anchor, baseline| item(Role::Axis, None, ctx.text(x, y, s, anchor, baseline, ax.label_size, false, &ax.label_color));
    for (&t, s) in xa.ticks.iter().zip(&xa.labels) {
        items.push(label(xa.map(t), ph + ax.tick_length + gap, s, Anchor::Middle, Baseline::Hanging));
    }
    for (&t, s) in ya.ticks.iter().zip(&ya.labels) {
        items.push(label(-ax.tick_length - gap, ya.map(t), s, Anchor::End, Baseline::Middle));
    }

    // --- Trend lines ----------------------------------------------------------------------
    if p.trend {
        let points: usize = all.iter().map(|s| s.points.len()).sum();
        for (si, s) in all.iter().enumerate() {
            let pts: Vec<(f64, f64)> = s.points.iter().map(|q| (xa.t(x_of(q)), ya.t(q.y))).collect();
            let n = pts.len() as f64;
            let (mx, my) = (pts.iter().map(|q| q.0).sum::<f64>() / n, pts.iter().map(|q| q.1).sum::<f64>() / n);
            let sxx: f64 = pts.iter().map(|q| (q.0 - mx).powi(2)).sum();
            if pts.len() < 2 || sxx == 0.0 {
                notes.push(format!("{}: a trend needs points at two or more x values, so none is drawn", if s.name.is_empty() { "the series" } else { s.name }));
                continue;
            }
            let b = pts.iter().map(|q| (q.0 - mx) * (q.1 - my)).sum::<f64>() / sxx;
            let (t0, t1) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, z), q| (a.min(q.0), z.max(q.0)));
            let end = |t: f64| (xa.map_t(t), ya.map_t(my + b * (t - mx)));
            if let Some((a, z)) = clip(end(t0), end(t1), pw, ph) {
                let stroke = Stroke { color: fills[si].clone(), width: pt.trend_width, dash: Some(pt.trend_dash.clone()) };
                let name = if s.name.is_empty() { "trend (least squares)".to_string() } else { format!("{} · trend (least squares)", s.name) };
                items.push(Item { role: Role::Mark, series: Some(si), name: Some(name.into()), datum: Some(points + si), shape: Shape::Line(Line { x1: a.0, y1: a.1, x2: z.0, y2: z.1, stroke }) });
            }
        }
    }

    // --- Points ---------------------------------------------------------------------------
    let fmt_x = Format::for_ticks(1.0, 1.0, xdef.format.unwrap_or(NumberFormat::Auto), false).for_values(&xs);
    let fmt_y = Format::for_ticks(1.0, 1.0, ydef.format.unwrap_or(NumberFormat::Auto), false).for_values(&ys);
    let size_fmt = Format::for_ticks(1.0, size_max, p.size.as_ref().and_then(|s| s.format).unwrap_or(NumberFormat::Auto), false);
    struct Mark<'a> {
        series: usize,
        dot: Dot,
        point: &'a PointDef,
    }
    let mut marks: Vec<Mark> = Vec::new();
    for (si, s) in all.iter().enumerate() {
        for q in s.points {
            let r = if bubbles { radius(q.size.unwrap_or(0.0)) } else { pt.radius };
            marks.push(Mark { series: si, dot: Dot { cx: xa.map(x_of(q)), cy: ya.map(q.y), r }, point: q });
        }
    }
    // Large bubbles first, so small ones sit on top (a stable sort keeps author order).
    if bubbles {
        marks.sort_by(|a, b| b.dot.r.total_cmp(&a.dot.r));
    }
    let opacity = if bubbles { pt.bubble_opacity } else { pt.opacity };
    for (i, m) in marks.iter().enumerate() {
        let fill = m.point.color.as_deref().filter(|_| ctx.theme.custom_colors).unwrap_or(&fills[m.series]);
        let mut value = format!("({}, {})", fmt_x.format(x_of(m.point)), fmt_y.format(m.point.y));
        if let Some(v) = m.point.size {
            value = format!("{value}, size {}", size_fmt.for_values(&[v]).format(v));
        }
        let who = [Some(all[m.series].name), m.point.label.as_deref()].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(": ");
        let name = Name::new(&who, if who.is_empty() { "" } else { ": " }, &value);
        items.push(Item { role: Role::Mark, series: Some(m.series), name: Some(name), datum: Some(i), shape: mark_shape(slot(m.series), m.dot, with_alpha(fill, opacity), pt.ring, &surface) });
    }

    // --- Point labels ---------------------------------------------------------------------
    if p.labels != Labels::Off {
        let vl = &c.value_label;
        // A label keeps off a dot and its ring, and off every corner of a glyph's fill, so
        // it stands as far beside a square or a diamond as beside a dot.
        let dots: Vec<Dot> = marks.iter().map(|m| Dot { r: mark_reach(slot(m.series), m.dot.r, 0.0).max(m.dot.r + pt.ring), ..m.dot }).collect();
        let texts: Vec<(usize, &str)> = marks.iter().enumerate().filter_map(|(i, m)| m.point.label.as_deref().map(|l| (i, l))).collect();
        let wanted: Vec<Wanted> = texts.iter().map(|&(i, l)| Wanted { dot: i, w: ctx.text_width(l, vl.size), h: ctx.line_height(vl.size) }).collect();
        let placed = place_labels(&dots, &wanted, (0.0, 0.0, pw, ph), &[], pt.label_gap, p.labels == Labels::On);
        let leader_stroke = Stroke { color: ax.color.clone(), width: ax.width, dash: None };
        let mut skipped = Vec::new();
        for ((&(i, l), w), spot) in texts.iter().zip(&wanted).zip(&placed) {
            let Some(at) = spot else {
                skipped.push(l);
                continue;
            };
            if at.leader {
                items.push(item(Role::Label, Some(marks[i].series), leader(dots[i], *at, w.w, w.h, leader_stroke.clone())).of(i));
            }
            items.push(item(Role::Label, Some(marks[i].series), ctx.text(at.x, at.y, l, Anchor::Start, Baseline::Hanging, vl.size, false, &vl.color)).of(i));
        }
        if !skipped.is_empty() {
            notes.push(format!("{} point label(s) left off for want of room beside the point: {}", skipped.len(), skipped.join(", ")));
        }
    }

    // --- Axis titles ----------------------------------------------------------------------
    let title_lh = ctx.line_height(ax.title_size);
    let title = |x, y, s: &str, anchor, baseline| item(Role::Axis, None, ctx.text(x, y, s, anchor, baseline, ax.title_size, false, &ax.title_color));
    if let Some(t) = xdef.title.as_deref() {
        items.push(title(pw / 2.0, ph + ax.tick_length + gap + lh + gap, t, Anchor::Middle, Baseline::Hanging));
    }
    if let Some(t) = ydef.title.as_deref() {
        // Over the tick labels, from the left edge of their column (as bar charts do).
        let top_label = ya.ticks.iter().map(|&t| ya.map(t) - lh / 2.0).fold(0.0, f64::min);
        let widest = ya.labels.iter().map(|s| ctx.text_width(s, ax.label_size)).fold(0.0, f64::max);
        let bottom = top_label - gap - (1.0 - crate::scene::BASELINE) * title_lh;
        items.push(title(-ax.tick_length - gap - widest, bottom, t, Anchor::Start, Baseline::Alphabetic));
    }

    // --- Size legend ----------------------------------------------------------------------
    if bubbles && size_max > 0.0 {
        let lg = &c.legend;
        let x0 = pw + lg.item_gap;
        let mut top = 0.0;
        if let Some(t) = p.size.as_ref().and_then(|s| s.title.as_deref()) {
            items.push(item(Role::Legend, None, ctx.text(x0, 0.0, t, Anchor::Start, Baseline::Hanging, ax.title_size, false, &ax.title_color)));
            top = title_lh + gap;
        }
        // The largest circle's label is centred on its top: room for its upper half.
        top += ctx.line_height(lg.size) / 2.0;
        let values = size_legend_values(size_max);
        let fmt = size_fmt.for_values(&values);
        let big = radius(values[0]);
        let base = top + 2.0 * big;
        let ring = Stroke { color: ax.color.clone(), width: ax.width, dash: None };
        // Nested circles on one base; each value's label level with its circle's top,
        // spread a line and the legend's gap apart where small circles' tops crowd.
        let tops: Vec<f64> = values.iter().map(|&v| base - 2.0 * radius(v)).collect();
        let at = crate::labels::spread(&tops, ctx.line_height(lg.size) + lg.gap, top, f64::INFINITY);
        let (cx, x1) = (x0 + big, x0 + 2.0 * big + gap);
        for ((&v, &y), &ly) in values.iter().zip(&tops).zip(&at) {
            let r = radius(v);
            items.push(item(Role::Legend, None, Shape::Circle(Circle { cx, cy: base - r, r, fill: None, stroke: Some(ring.clone()) })));
            items.push(item(Role::Legend, None, Shape::Polyline(Polyline { points: vec![(cx, y), (x1 - gap, y), (x1, ly)], stroke: ring.clone() })));
            items.push(item(Role::Legend, None, ctx.text(x1 + lg.gap / 2.0, ly, &fmt.format(v), Anchor::Start, Baseline::Middle, lg.size, false, &lg.color)));
        }
    }

    // --- Legend and frame -----------------------------------------------------------------
    let legend = if p.legend.unwrap_or(k >= 2) {
        let swatch = |s: usize| mark_shape(slot(s), Dot { cx: 0.0, cy: 0.0, r: pt.radius }, with_alpha(&fills[s], opacity), pt.ring, &surface);
        (0..k).map(|s| LegendEntry { series: s, name: all[s].name.to_string(), fill: fills[s].clone(), hatch: None, marker: Some(swatch(s)) }).collect()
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

    fn scene(yaml: &str) -> Scene {
        let theme = Theme::builtin("light").unwrap();
        crate::layout(&ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap()
    }

    fn circles(s: &Scene) -> Vec<(String, Circle)> {
        s.items
            .iter()
            .filter(|i| i.role == Role::Mark)
            .filter_map(|i| match &i.shape {
                Shape::Circle(c) => Some((i.name.as_deref().unwrap_or_default().to_string(), c.clone())),
                _ => None,
            })
            .collect()
    }

    fn axis_texts(s: &Scene) -> Vec<Text> {
        s.items
            .iter()
            .filter(|i| i.role == Role::Axis)
            .filter_map(|i| match &i.shape {
                Shape::Text(t) => Some(t.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn both_axes_are_nice_with_no_forced_zero() {
        let a = Axis::new(&[42.0, 450.0, 120.0], &[], &AxisDef::default(), 8.0, (0.0, 640.0));
        assert_eq!(a.domain, (0.0, 450.0));
        let a = Axis::new(&[1003.0, 1047.0], &[], &AxisDef::default(), 8.0, (0.0, 640.0));
        assert_eq!(a.domain, (1000.0, 1050.0), "zero is not pulled in");
        assert_eq!(a.labels.first().map(String::as_str), Some("1,000"));
        let s = scene("diagram_type: scatter\npoints: [[2.1, 98.2], [2.9, 99.6], [2.4, 98.9]]\n");
        let ticks: Vec<String> = axis_texts(&s).into_iter().map(|t| t.text).collect();
        assert!(ticks.contains(&"98.2".to_string()) && !ticks.contains(&"0".to_string()), "{ticks:?}");
    }

    #[test]
    fn a_log_axis_ticks_at_powers_of_ten() {
        assert_eq!(log_ticks(1.0, 100.0, 8.0), [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0]);
        assert_eq!(log_ticks(1.0, 1e6, 8.0), [1.0, 10.0, 100.0, 1e3, 1e4, 1e5, 1e6]);
        assert_eq!(log_ticks(0.01, 1e10, 4.0), [0.01, 10.0, 1e4, 1e7, 1e10]);
        let def = AxisDef { log: true, ..AxisDef::default() };
        let a = Axis::new(&[1.0, 80.0], &[], &def, 8.0, (0.0, 300.0));
        assert_eq!(a.domain, (1.0, 100.0));
        assert_eq!(a.labels, ["1", "2", "5", "10", "20", "50", "100"]);
        assert!((a.map(10.0) - 150.0).abs() < 1e-9 && (a.map(100.0) - 300.0).abs() < 1e-9, "equal ratios, equal distances");
        // The domain ends at the nearest 1-2-5 values, not whole decades.
        let a = Axis::new(&[9.0, 820.0], &[], &def, 8.0, (0.0, 300.0));
        assert_eq!(a.domain, (5.0, 1000.0));
        assert_eq!(a.labels, ["5", "10", "20", "50", "100", "200", "500", "1,000"]);
        let a = Axis::new(&[0.01, 1e6], &[], &def, 8.0, (0.0, 300.0));
        assert_eq!(a.labels, ["0.01", "0.1", "1", "10", "100", "1,000", "10K", "100K", "1M"]);
    }

    #[test]
    fn bubble_area_is_proportional_to_size() {
        let s = scene("diagram_type: bubble\npoints: [{x: 1, y: 1, size: 100}, {x: 2, y: 2, size: 400}, {x: 3, y: 3, size: 25}]\n");
        let theme = Theme::builtin("light").unwrap();
        let pt = &theme.chart.point;
        let cs = circles(&s);
        // Drawn largest first; drawn radius less the half ring is the mark's.
        let r: Vec<f64> = cs.iter().map(|(_, c)| c.r - pt.ring / 2.0).collect();
        assert!((r[0] - pt.bubble_max).abs() < 1e-9 && r[0] > r[1] && r[1] > r[2], "{r:?}");
        let area = |r: f64| r * r;
        assert!((area(r[0]) / area(r[1]) - 4.0).abs() < 1e-9);
        assert!((area(r[1]) / area(r[2]) - 4.0).abs() < 1e-9);
        // A size legend with nice reference values.
        let legend: Vec<String> = s.items.iter().filter(|i| i.role == Role::Legend).filter_map(|i| match &i.shape {
            Shape::Text(t) => Some(t.text.clone()),
            _ => None,
        }).collect();
        assert_eq!(legend, ["200", "50", "10"]);
        assert_eq!(size_legend_values(3200.0), [2000.0, 500.0, 100.0]);
    }

    #[test]
    fn each_axis_ends_on_a_tick_with_every_mark_inside() {
        let theme = Theme::builtin("light").unwrap();
        let (pw, ph) = (theme.chart.plot.width, theme.chart.plot.height);
        let bubbles = "diagram_type: bubble\npoints: [{x: 4.5, y: 31, size: 1850}, {x: 35, y: -6, size: 95}, {x: -3, y: 5, size: 430}, {x: 2.1, y: 12, size: 1240}]\n";
        let log = "diagram_type: scatter\nx: {log: true}\npoints: [[3, 0.1], [2900000, 2.4]]\n";
        for yaml in [bubbles, log, "diagram_type: scatter\npoints: [[2.1, 98.2], [2.9, 99.6], [2.4, 98.9]]\n"] {
            let s = scene(yaml);
            let grid: Vec<Line> = s.items.iter().filter(|i| i.role == Role::Grid).filter_map(|i| match &i.shape {
                Shape::Line(l) => Some(l.clone()),
                _ => None,
            }).collect();
            let (xs, ys): (Vec<&Line>, Vec<&Line>) = grid.iter().partition(|l| l.x1 == l.x2);
            let (left, right) = (xs.iter().map(|l| l.x1).fold(f64::INFINITY, f64::min), xs.iter().map(|l| l.x1).fold(f64::NEG_INFINITY, f64::max));
            let (top, bottom) = (ys.iter().map(|l| l.y1).fold(f64::INFINITY, f64::min), ys.iter().map(|l| l.y1).fold(f64::NEG_INFINITY, f64::max));
            assert!((right - left - pw).abs() < 1e-6 && (bottom - top - ph).abs() < 1e-6, "the outer gridlines are the plot's edges: {yaml}");
            for (name, c) in circles(&s) {
                // The drawn circle's outer edge: its radius and half its ring.
                let r = c.r + c.stroke.as_ref().map_or(0.0, |s| s.width / 2.0);
                assert!(c.cx - r >= left - 1e-6 && c.cx + r <= right + 1e-6 && c.cy - r >= top - 1e-6 && c.cy + r <= bottom + 1e-6, "{name} spills out of the plot: {yaml}");
            }
        }
    }

    #[test]
    fn size_legend_labels_stand_a_line_and_a_gap_apart() {
        let theme = Theme::builtin("light").unwrap();
        let lg = &theme.chart.legend;
        let s = scene("diagram_type: bubble\npoints: [{x: 1, y: 1, size: 1850}, {x: 2, y: 2, size: 95}]\n");
        let ys: Vec<f64> = s.items.iter().filter(|i| i.role == Role::Legend).filter_map(|i| match &i.shape {
            Shape::Text(t) => Some(t.y),
            _ => None,
        }).collect();
        assert_eq!(ys.len(), 3);
        let line = crate::chrome::Ctx::new(&theme).line_height(lg.size);
        assert!(ys.windows(2).all(|w| w[1] - w[0] >= line + lg.gap - 1e-9), "{ys:?}");
    }

    #[test]
    fn points_are_translucent_dots_in_a_surface_ring() {
        let s = scene("diagram_type: scatter\nseries: [{name: a, points: [[1, 2], {x: 3, y: 4, label: top}]}, {name: b, points: [[2, 3]]}]\n");
        let theme = Theme::builtin("light").unwrap();
        let cs = circles(&s);
        assert_eq!(cs.len(), 2, "the first series' points are dots");
        let (name, c) = &cs[1];
        assert_eq!(name, "a: top: (3, 4)");
        assert_eq!(c.fill.as_deref(), Some(format!("{}d9", theme.chart.palette[0]).as_str()));
        let ring = c.stroke.as_ref().unwrap();
        assert_eq!((ring.color.as_str(), ring.width), (theme.canvas.background.as_str(), theme.chart.point.ring));
        assert_eq!(c.r, theme.chart.point.radius + theme.chart.point.ring / 2.0);
        assert!(s.items.iter().any(|i| i.role == Role::Legend), "two series get a legend");
    }

    /// The glyph of a mark or swatch: `None` for a dot.
    fn glyph_of(shape: &Shape) -> Option<Glyph> {
        match shape {
            Shape::Circle(_) => None,
            Shape::Marker(m) => Some(m.glyph),
            other => panic!("not a point mark: {other:?}"),
        }
    }

    #[test]
    fn series_differ_by_marker_shape_and_each_legend_swatch_matches() {
        let yaml = "diagram_type: scatter\nseries: [{name: a, points: [[1, 2], [2, 3]]}, {name: b, points: [[2, 2], [3, 1]]}, {name: c, points: [[1, 3], [3, 3]]}]\n";
        for name in ["light", "dark", "mono-light", "mono-dark"] {
            let theme = Theme::builtin(name).unwrap();
            let s = crate::layout(&ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap();
            let mut seen = Vec::new();
            for k in 0..3 {
                let marks: Vec<Option<Glyph>> = s.items.iter().filter(|i| i.role == Role::Mark && i.series == Some(k)).map(|i| glyph_of(&i.shape)).collect();
                assert_eq!(marks.len(), 2);
                assert!(marks.iter().all(|g| *g == marks[0]), "{name}: one series, one shape");
                let swatch = s.items.iter().find(|i| i.role == Role::Legend && i.series == Some(k) && !matches!(i.shape, Shape::Text(_))).expect("a swatch");
                assert_eq!(glyph_of(&swatch.shape), marks[0], "{name}: series {k}'s swatch shows its marker");
                seen.push(marks[0]);
            }
            assert_eq!(seen, [None, Some(Glyph::Square), Some(Glyph::Triangle)], "{name}");
        }
        assert_eq!(glyph(3), Some(Glyph::Diamond));
        assert_eq!(glyph(4), None, "the order repeats");
    }

    #[test]
    fn every_marker_is_at_least_the_dot_across_and_about_its_area() {
        let d = Dot { cx: 50.0, cy: 20.0, r: 4.0 };
        let dot = PI * d.r * d.r;
        for g in [Glyph::Square, Glyph::Triangle, Glyph::Diamond] {
            let m = marker(g, d, 0.0, String::new(), None);
            assert!(m.w >= 2.0 * d.r - 1e-9 && m.h >= 2.0 * d.r - 1e-9, "{g:?} is {} x {}", m.w, m.h);
            let c = m.corners();
            // Shoelace area, and the centroid on the point.
            let area = c.iter().zip(c.iter().cycle().skip(1)).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f64>().abs() / 2.0;
            match g {
                Glyph::Square => assert!((area - 4.0 * d.r * d.r).abs() < 1e-9, "as wide as the dot"),
                _ => assert!((area - dot).abs() < 1e-9, "{g:?} has the dot's area: {area} vs {dot}"),
            }
            let n = c.len() as f64;
            let (mx, my) = (c.iter().map(|p| p.0).sum::<f64>() / n, c.iter().map(|p| p.1).sum::<f64>() / n);
            assert!((mx - d.cx).abs() < 1e-9 && (my - d.cy).abs() < 1e-9, "{g:?} centres on its point");
            // The ring's outline, `out` px off each side, holds the fill.
            let ringed = marker(g, d, 1.0, String::new(), None);
            assert!(ringed.x < m.x && ringed.y < m.y && ringed.x + ringed.w > m.x + m.w && ringed.y + ringed.h > m.y + m.h);
        }
    }

    #[test]
    fn bubbles_stay_dots_whatever_the_series() {
        let s = scene("diagram_type: bubble\nseries: [{name: a, points: [{x: 1, y: 1, size: 4}]}, {name: b, points: [{x: 2, y: 2, size: 9}]}]\n");
        let marks: Vec<&Item> = s.items.iter().filter(|i| i.role == Role::Mark || (i.role == Role::Legend && i.series.is_some() && !matches!(i.shape, Shape::Text(_)))).collect();
        assert_eq!(marks.len(), 4);
        assert!(marks.iter().all(|i| matches!(i.shape, Shape::Circle(_))), "an area is shown fairly only by a dot");
    }

    /// A deterministic xorshift for the property test.
    fn rng(seed: &mut u64) -> f64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        (*seed >> 11) as f64 / (1u64 << 53) as f64
    }

    #[test]
    fn placed_labels_never_overlap_points_or_each_other() {
        let mut seed = 0x9e37_79b9_7f4a_7c15;
        for round in 0..40 {
            let n = 5 + round;
            let dots: Vec<Dot> = (0..n).map(|_| Dot { cx: rng(&mut seed) * 400.0, cy: rng(&mut seed) * 240.0, r: 3.0 + rng(&mut seed) * 12.0 }).collect();
            let wanted: Vec<Wanted> = (0..n).map(|i| Wanted { dot: i, w: 20.0 + rng(&mut seed) * 60.0, h: 15.0 }).collect();
            let blocked = [(0.0, 0.0, 80.0, 16.0)];
            let bounds = (0.0, 0.0, 400.0, 240.0);
            for far in [false, true] {
                let placed = place_labels(&dots, &wanted, bounds, &blocked, 4.0, far);
                let boxes: Vec<Bounds> = placed.iter().zip(&wanted).filter_map(|(p, w)| p.map(|p| (p.x, p.y, p.x + w.w, p.y + w.h))).collect();
                assert!(!boxes.is_empty());
                for (i, &b) in boxes.iter().enumerate() {
                    assert!(b.0 >= 0.0 && b.1 >= 0.0 && b.2 <= 400.0 && b.3 <= 240.0, "inside the plot");
                    assert!(!dots.iter().any(|&d| box_meets_dot(b, d)), "a label over a point");
                    assert!(!boxes_meet(b, blocked[0], 0.0));
                    assert!(boxes[i + 1..].iter().all(|&o| !boxes_meet(b, o, 0.0)), "two labels overlap");
                }
            }
        }
    }

    #[test]
    fn a_label_tries_right_then_left_then_above() {
        let dots = [Dot { cx: 100.0, cy: 50.0, r: 6.0 }, Dot { cx: 120.0, cy: 50.0, r: 6.0 }];
        let wanted = [Wanted { dot: 0, w: 30.0, h: 14.0 }];
        let placed = place_labels(&dots, &wanted, (0.0, 0.0, 300.0, 100.0), &[], 4.0, false);
        // Right is blocked by the second dot: the label goes left of its point.
        assert_eq!(placed[0], Some(Placement { x: 100.0 - 6.0 - 4.0 - 30.0, y: 43.0, leader: false }));
    }

    #[test]
    fn validation_names_the_field() {
        let p = ChartPayload::from_yaml("diagram_type: scatter\nseries:\n  - {name: a, points: [{x: 1, y: 2, size: 4}, [0, 3]]}\nx: {log: true}\nsplit: {x: 1}\n").unwrap();
        let paths: Vec<String> = issues(&p, 3).into_iter().filter(|i| i.error).map(|i| i.path).collect();
        assert_eq!(paths, ["split", "series[0].points[1].x", "series[0].points[1].size"]);
        // x as written must read as a number; a null y is no gap here.
        let p = ChartPayload::from_yaml("diagram_type: scatter\npoints: [[2026-01-05, 1], [2, null]]\n").unwrap();
        let e: Vec<(String, String)> = issues(&p, 3).into_iter().map(|i| (i.path, i.message)).collect();
        assert_eq!(e, [("points[0].x".to_string(), "`2026-01-05` is not a finite number".to_string()), ("points[1].y".into(), "`null` is not a finite number".into())]);
        let p = ChartPayload::from_yaml("diagram_type: scatter\nseries: [{name: a, points: [[1, 1]]}, {name: b, points: [[1, 1]]}, {name: c, points: [[1, 1]]}, {name: d, points: [[1, 1]]}]\n").unwrap();
        let e = issues(&p, 3);
        assert_eq!(e[0].path, "series");
        assert!(e[0].hint.as_deref().unwrap().contains("small multiples"));
    }

    #[test]
    fn a_trend_line_follows_least_squares() {
        let s = scene("diagram_type: scatter\ntrend: true\nseries: [{name: a, points: [[0, 1], [1, 3], [2, 5]]}]\n");
        let line = s.items.iter().find_map(|i| match (&i.shape, i.role) {
            (Shape::Line(l), Role::Mark) => Some(l.clone()),
            _ => None,
        });
        let l = line.expect("a trend line");
        let cs = circles(&s);
        // y = 1 + 2x passes through every point: the line runs from the first to the last.
        assert!((l.x1 - cs[0].1.cx).abs() < 1e-9 && (l.y1 - cs[0].1.cy).abs() < 1e-9);
        assert!((l.x2 - cs[2].1.cx).abs() < 1e-9 && (l.y2 - cs[2].1.cy).abs() < 1e-9);
        assert!(l.stroke.dash.is_some());
    }
}
