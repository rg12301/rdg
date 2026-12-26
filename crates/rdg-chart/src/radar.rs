//! Radar (spider) charts: one spoke per axis from a shared centre, the first at 12
//! o'clock and the rest clockwise, and each series a closed polygon through its values.
//!
//! The centre is zero on every spoke, so a value is a distance from it on one shared,
//! nice'd scale (or a spoke's own `max`). The grid is concentric polygons at the scale's
//! ticks, each labelled once, in the gap between two spokes that the data leaves clear.
//! A series is an outline in its colour over a light translucent fill, with a dot at
//! each value; spoke names sit outside the rim, anchored away from it by their angle.

use std::f64::consts::TAU;

use rdg_layout::wrap_label;
use rdg_schema::chart::{ChartPayload, ColorScale, Labels, NumberFormat, Stack};

use crate::Issue;
use crate::chrome::{Ctx, Header, LegendEntry, MIN_CONTRAST, assemble, contrast};
use crate::format::Format;
use crate::labels::spread;
use crate::mindmap::tint;
use crate::scale::{nice, tick_step, ticks};
use crate::scene::{Anchor, Baseline, Card, Circle, Item, Line, Path, Role, Scene, Seg, Shape, Stroke, Text, split_alpha, with_alpha};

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

/// Whether `p` lies inside the polygon through `pts` (even-odd).
fn inside(pts: &[(f64, f64)], p: (f64, f64)) -> bool {
    pts.iter().zip(pts.iter().cycle().skip(1)).filter(|(a, b)| (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) * (b.0 - a.0) / (b.1 - a.1)).count() % 2 == 1
}

/// Where each series' dots stand: on its values, except where dots of two or more series
/// on one spoke come closer than `apart`, so one would cover part of another's coloured
/// core. Those stand side by side across the spoke, `apart` from centre to centre, each
/// turned about the centre so it keeps its own distance from it (its value), and each on
/// the side its own outline leans to, so a dot sits by its own lines. A dot too near the
/// centre to turn that far across stays on its value.
fn dot_places(shapes: &[Vec<(f64, f64)>], n: usize, apart: f64) -> Vec<Vec<(f64, f64)>> {
    let mut places = shapes.to_vec();
    for j in 0..n {
        let turn = j as f64 / n as f64;
        // Clockwise across the spoke.
        let across = polar(1.0, turn + 0.25);
        let mut by_radius: Vec<(usize, f64)> = shapes.iter().enumerate().map(|(s, pts)| (s, pts[j].0.hypot(pts[j].1))).collect();
        by_radius.sort_by(|a, b| a.1.total_cmp(&b.1));
        // Runs of dots each within `apart` of the next one out.
        let mut runs: Vec<Vec<(usize, f64)>> = Vec::new();
        for d in by_radius {
            match runs.last_mut() {
                Some(run) if d.1 - run.last().expect("runs are never empty").1 < apart => run.push(d),
                _ => runs.push(vec![d]),
            }
        }
        for mut run in runs.into_iter().filter(|run| run.len() > 1) {
            // How far a series' outline leans across the spoke, from its value to its two neighbours.
            let lean = |s: usize| {
                let (p, a, b) = (shapes[s][j], shapes[s][(j + n - 1) % n], shapes[s][(j + 1) % n]);
                (a.0 + b.0 - 2.0 * p.0) * across.0 + (a.1 + b.1 - 2.0 * p.1) * across.1
            };
            run.sort_by(|a, b| lean(a.0).total_cmp(&lean(b.0)).then(a.0.cmp(&b.0)));
            let mid = (run.len() - 1) as f64 / 2.0;
            for (i, &(s, r)) in run.iter().enumerate() {
                let o = (i as f64 - mid) * apart;
                // Within `o` of the centre no turn reaches that far across: the dot stays,
                // among the dots of every spoke that crowd the centre anyway.
                if o.abs() < r {
                    places[s][j] = polar(r, turn + (o / r).asin() / TAU);
                }
            }
        }
    }
    places
}

/// A straight piece of the drawing, from one end to the other.
type Piece = ((f64, f64), (f64, f64));

/// The least distance from `p` to the box of `c`: 0 inside it.
fn to_point(c: &Card, p: (f64, f64)) -> f64 {
    let dx = (c.x - p.0).max(p.0 - c.x - c.w).max(0.0);
    let dy = (c.y - p.1).max(p.1 - c.y - c.h).max(0.0);
    dx.hypot(dy)
}

/// The least distance between the box of `c` and the piece `a`..`b`: 0 when they meet.
fn to_piece(c: &Card, (a, b): Piece) -> f64 {
    // Liang-Barsky: the piece enters the box when its clipped stretch is not empty.
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    let enters = [(-dx, a.0 - c.x), (dx, c.x + c.w - a.0), (-dy, a.1 - c.y), (dy, c.y + c.h - a.1)].into_iter().all(|(p, q)| {
        if p.abs() < 1e-12 {
            return q >= 0.0;
        }
        if p < 0.0 { t0 = t0.max(q / p) } else { t1 = t1.min(q / p) }
        t0 <= t1
    });
    if enters {
        return 0.0;
    }
    let len2 = (dx * dx + dy * dy).max(1e-12);
    let to_corner = |(x, y): (f64, f64)| {
        let t = (((x - a.0) * dx + (y - a.1) * dy) / len2).clamp(0.0, 1.0);
        (x - a.0 - t * dx).hypot(y - a.1 - t * dy)
    };
    [(c.x, c.y), (c.x + c.w, c.y), (c.x, c.y + c.h), (c.x + c.w, c.y + c.h)].into_iter().map(to_corner).chain([to_point(c, a), to_point(c, b)]).fold(f64::INFINITY, f64::min)
}

/// What a ring value must not meet, each with the clearance it keeps: the series'
/// outlines (half their stroke and a gap), their dots (the surface ring and a gap),
/// the spokes and the spoke names.
struct Obstacles {
    outlines: Vec<Piece>,
    dots: Vec<(f64, f64)>,
    spokes: Vec<Piece>,
    /// Left, top, right, bottom.
    names: Vec<(f64, f64, f64, f64)>,
    outline: f64,
    dot: f64,
    spoke: f64,
    name: f64,
}

impl Obstacles {
    /// How many of them `c` meets.
    fn met(&self, c: &Card) -> usize {
        let pieces = |all: &[Piece], clear: f64| all.iter().filter(|&&s| to_piece(c, s) < clear).count();
        let g = self.name;
        let names = self.names.iter().filter(|&&(l, t, r, b)| c.x < r + g && l < c.x + c.w + g && c.y < b + g && t < c.y + c.h + g).count();
        pieces(&self.outlines, self.outline) + self.hidden(c) + pieces(&self.spokes, self.spoke) + names
    }

    /// How many dots `c` meets: data it would hide, where an outline it crosses only
    /// passes under it for a few pixels.
    fn hidden(&self, c: &Card) -> usize {
        self.dots.iter().filter(|&&d| to_point(c, d) < self.dot).count()
    }
}

/// The ring values' column as placed in one gap: its chips in ring order, how many
/// parts of the drawing they meet and how many of those are dots, how many chips had to give up a dot's reach from
/// the spokes, and how far chips slid off the straight column, in px all told.
struct Column {
    chips: Vec<Card>,
    met: usize,
    hidden: usize,
    compromises: usize,
    slid: f64,
}

/// Everything that places the ring values' chips, in whichever gap between two
/// neighbouring spokes.
struct RingValues<'a> {
    ctx: &'a Ctx<'a>,
    n: usize,
    radius: f64,
    /// Each ring's radius in px and its value as written, from the centre out.
    rings: Vec<(f64, String)>,
    size: f64,
    ink: &'a str,
    surface: &'a str,
    /// A chip's own padding either side of its text, and the least it may shrink to.
    pad: f64,
    floor: f64,
    /// The room a chip keeps from both spokes: a dot's reach, or failing that the
    /// spoke line's own clearance.
    reach: f64,
    near: f64,
    /// How far into a chip its own ring's line must run.
    cover: f64,
    obstacles: Obstacles,
}

impl RingValues<'_> {
    /// A chip for `label` centred at `(x, y)`, `pad` either side of its text.
    fn card(&self, (x, y): (f64, f64), label: &str, pad: f64) -> Card {
        let Shape::Text(text) = self.ctx.text(x, y, label, Anchor::Middle, Baseline::Middle, self.size, false, self.ink) else { unreachable!("ctx.text makes text") };
        Card { x: text.left() - pad, y: text.top(), w: text.width + 2.0 * pad, h: text.height, fill: Some(self.surface.to_string()), radius: pad, underline: None, lines: vec![text] }
    }

    /// The column placed in gap `g`, between spokes `g` and `g + 1`. Rings go from the
    /// rim in, so a chip pushed outward knows the chip it must not reach.
    fn in_gap(&self, g: usize) -> Column {
        let n = self.n as f64;
        let (t0, t1) = (g as f64 / n, (g + 1) as f64 / n);
        let (s0, s1) = (polar(1.0, t0), polar(1.0, t1));
        let len = (s0.0 - s1.0).hypot(s0.1 - s1.1);
        let gap = Gap {
            spokes: [((0.0, 0.0), polar(self.radius, t0)), ((0.0, 0.0), polar(self.radius, t1))],
            out: polar(1.0, (t0 + t1) / 2.0),
            along: ((s0.0 - s1.0) / len, (s0.1 - s1.1) / len),
            cos: (0.5 / n * TAU).cos(),
        };
        let mut chips: Vec<Option<Card>> = vec![None; self.rings.len()];
        let mut column = Column { chips: Vec::new(), met: 0, hidden: 0, compromises: 0, slid: 0.0 };
        for i in (0..self.rings.len()).rev() {
            let placed = self.place(&gap, i, chips.get(i + 1).and_then(Option::as_ref));
            column.met += placed.met;
            column.hidden += self.obstacles.hidden(&placed.chip);
            column.slid += placed.slid;
            column.compromises += usize::from(placed.tier > 0);
            chips[i] = Some(placed.chip);
        }
        column.chips = chips.into_iter().flatten().collect();
        column
    }

    /// Ring `i`'s chip in `gap`, clear of `outer`, the next ring's chip.
    fn place(&self, gap: &Gap, i: usize, outer: Option<&Card>) -> Placed {
        let (rt, label) = &self.rings[i];
        let [s0, s1] = gap.spokes;
        let room = |c: &Card| to_piece(c, s0).min(to_piece(c, s1));
        // Every ring's edge in a gap stands square to its bisector, this far out.
        let line = rt * gap.cos;
        let next = self.rings.get(i + 1).map(|(rn, _)| rn * gap.cos);
        // A chip reads as its own ring's value while that ring's line runs `cover` into
        // it and the next ring's line stays clear of it, as does the next chip.
        let reads = |c: &Card| {
            let (lo, hi) = gap.depth(c);
            lo <= line - self.cover && next.is_none_or(|l| hi < l) && outer.is_none_or(|o| c.x >= o.x + o.w || o.x >= c.x + c.w || c.y >= o.y + o.h || o.y >= c.y + c.h)
        };
        // Pushed `push` out along the bisector, then slid along the edge to where it has
        // equal room from both spokes: the room from one only shrinks as the room from
        // the other grows, so halving finds it.
        let at = |push: f64, pad: f64| {
            let base = (gap.out.0 * (line + push), gap.out.1 * (line + push));
            let shifted = |d: f64| self.card((base.0 + d * gap.along.0, base.1 + d * gap.along.1), label, pad);
            let (mut lo, mut hi) = (-self.radius, self.radius);
            for _ in 0..48 {
                let d = (lo + hi) / 2.0;
                let c = shifted(d);
                if to_piece(&c, s0) > to_piece(&c, s1) { lo = d } else { hi = d }
            }
            shifted((lo + hi) / 2.0)
        };
        // Slid along its ring's edge, towards either spoke, the least way that clears what
        // it meets, keeping `clear` from both spokes; with how far it went.
        let slide = |chip: Card, clear: f64, strict: bool| {
            if self.obstacles.met(&chip) == 0 {
                return (chip, 0.0);
            }
            let (ax, ay) = gap.along;
            let moved = |d: f64| Card { x: chip.x + d * ax, y: chip.y + d * ay, lines: chip.lines.iter().map(|t| Text { x: t.x + d * ax, y: t.y + d * ay, ..t.clone() }).collect(), ..chip.clone() };
            for k in 1_u32.. {
                let mut open = false;
                for d in [f64::from(k) / 2.0, -f64::from(k) / 2.0] {
                    let c = moved(d);
                    let left = room(&c);
                    if left < clear || left <= 0.0 {
                        continue;
                    }
                    open = true;
                    if (!strict || reads(&c)) && self.obstacles.met(&c) == 0 {
                        return (c, d.abs());
                    }
                }
                if !open {
                    break;
                }
            }
            (chip, 0.0)
        };
        // Up the ladder, a dot's reach from the spokes first and then only the spoke
        // line's clearance: centred with its own padding, then with less down to the
        // floor, then pushed outward with the floor's as long as its ring's line still
        // runs `cover` into it. Each place that fits is slid clear if it can be; the
        // first that meets nothing wins, else the first that meets the least.
        let mut best: Option<Placed> = None;
        for (tier, clear) in [(0, self.reach), (1, self.near)] {
            let centred = [self.pad, (self.pad + self.floor) / 2.0, self.floor].map(|pad| at(0.0, pad));
            let pushed = (1..).map(|k| at(f64::from(k) / 2.0, self.floor)).take_while(|c| gap.depth(c).0 <= line - self.cover);
            for c in centred.into_iter().chain(pushed) {
                if !reads(&c) || room(&c) < clear {
                    continue;
                }
                let (chip, slid) = slide(c, clear, true);
                let met = self.obstacles.met(&chip);
                if best.as_ref().is_none_or(|b| met < b.met) {
                    best = Some(Placed { chip, met, tier, slid });
                }
                if met == 0 {
                    return best.expect("just set");
                }
            }
        }
        // Past the ladder: centred on its ring with the floor's padding, wherever the spokes are.
        best.unwrap_or_else(|| {
            let (chip, slid) = slide(at(0.0, self.floor), 0.0, false);
            Placed { met: self.obstacles.met(&chip), chip, tier: 2, slid }
        })
    }
}

/// One gap between neighbouring spokes: the two spokes, unit vectors out along its
/// bisector and along a ring's edge from the second spoke to the first, and the cosine
/// of half its angle (how far out a ring's edge stands, per px of the ring's radius).
struct Gap {
    spokes: [Piece; 2],
    out: (f64, f64),
    along: (f64, f64),
    cos: f64,
}

impl Gap {
    /// How far out along the bisector a chip's nearest and farthest corners reach.
    fn depth(&self, c: &Card) -> (f64, f64) {
        let ps = [(c.x, c.y), (c.x + c.w, c.y), (c.x, c.y + c.h), (c.x + c.w, c.y + c.h)].map(|(x, y)| x * self.out.0 + y * self.out.1);
        (ps.iter().copied().fold(f64::INFINITY, f64::min), ps.iter().copied().fold(f64::NEG_INFINITY, f64::max))
    }
}

/// A ring value's chip as placed: how many parts of the drawing it meets, the rung of
/// the ladder it took (0 a dot's reach from the spokes, 1 the spoke line's clearance,
/// 2 neither), and how far it slid along its ring's edge.
struct Placed {
    chip: Card,
    met: usize,
    tier: usize,
    slid: f64,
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
    let item = |role, series, name: Option<crate::scene::Name>, shape| Item { role, series, name, datum: None, shape };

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
    let mut name_boxes = Vec::new();
    for (j, nm) in names.iter().enumerate() {
        let who = Some(crate::scene::Name::from(p.axes[j].name.clone()));
        let mut y = nm.mid - nm.h / 2.0;
        let mut texts = Vec::new();
        for line in &nm.lines {
            texts.push(ctx.text(nm.x, y, line, nm.anchor, Baseline::Hanging, rd.label_size, false, &c.value_label.color));
            y += lh;
        }
        if let Some(rim) = &nm.rim {
            texts.push(ctx.text(nm.x, y, rim, nm.anchor, Baseline::Hanging, ax.label_size, false, &ax.label_color));
        }
        for shape in texts {
            if let Shape::Text(t) = &shape {
                name_boxes.push((t.left(), t.top(), t.left() + t.width, t.top() + t.height));
            }
            items.push(item(Role::Axis, None, who.clone(), shape));
        }
    }

    // --- Series: polygons (largest first, so smaller ones lie on top), then dots ------------
    let shapes: Vec<Vec<(f64, f64)>> = p.series.iter().map(|s| s.values.iter().enumerate().map(|(j, &v)| polar(r * v / rims[j], turn(j))).collect()).collect();
    let mut order: Vec<usize> = (0..k).collect();
    order.sort_by(|&a, &b| area(&shapes[b]).total_cmp(&area(&shapes[a])));
    for &s in &order {
        let outline = Stroke { color: fills[s].clone(), width: ln.width, dash: None };
        let shape = Shape::Path(Path { segs: polygon(&shapes[s]), fill: Some(with_alpha(&fills[s], rd.fill_opacity)), stroke: Some(outline) });
        items.push(item(Role::Mark, Some(s), Some(p.series[s].name.clone().into()), shape).of(s));
    }
    // Dots that would hide one another stand side by side across their spoke; the outlines
    // keep the true points.
    let dots = dot_places(&shapes, n, 2.0 * ln.marker_radius);
    if p.markers != Labels::Off {
        let ring = Stroke { color: surface.clone(), width: ln.marker_ring, dash: None };
        for (s, sd) in p.series.iter().enumerate() {
            for (j, (&v, &(cx, cy))) in sd.values.iter().zip(&dots[s]).enumerate() {
                let fmt = if own_scales { Format::for_ticks(1.0, rims[j], mode, false) } else { shared.format };
                let value = fmt.for_values(&[v]).format(v);
                let who = [sd.name.as_str(), &p.axes[j].name].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                items.push(item(Role::Mark, Some(s), Some(crate::scene::Name::new(&who, ": ", &value)), Shape::Circle(Circle { cx, cy, r: ln.marker_radius, fill: Some(fills[s].clone()), stroke: Some(ring.clone()) })).of(k + s * n + j));
            }
        }
    }

    // --- Ring values, in the gap the data leaves clear -----------------------------------------
    // One column of chips, each on its ring's edge in one gap between neighbouring spokes,
    // at the point with equal room from both, on a chip of the colour behind it drawn over
    // the series. Every gap is tried; the one whose chips hide the fewest dots wins, then
    // the one whose chips meet the fewest outlines, dots, spokes and names, then the one
    // whose chips all keep a dot's reach from the spokes, then the straightest column,
    // then the first clockwise from 12 o'clock.
    if !own_scales {
        let pad = ctx.tokens.px(0.25);
        let values = RingValues {
            ctx,
            n,
            radius: r,
            rings: shared.rings.iter().map(|&t| (r * t / shared.max, shared.format.format(t))).collect(),
            size: ax.label_size,
            ink: &ax.label_color,
            surface: &surface,
            pad,
            floor: ctx.tokens.px(0.125),
            reach: ln.marker_radius + ln.marker_ring / 2.0 + rd.tick_gap,
            near: c.grid.width / 2.0 + rd.tick_gap,
            cover: ln.width,
            obstacles: Obstacles {
                outlines: shapes.iter().flat_map(|pts| pts.iter().zip(pts.iter().cycle().skip(1)).map(|(&a, &b)| (a, b))).collect(),
                dots: if p.markers == Labels::Off { Vec::new() } else { dots.concat() },
                spokes: (0..n).map(|j| ((0.0, 0.0), polar(r, turn(j)))).collect(),
                names: name_boxes,
                outline: ln.width / 2.0 + pad,
                dot: ln.marker_radius + ln.marker_ring / 2.0 + pad,
                spoke: c.grid.width / 2.0 + rd.tick_gap,
                name: pad,
            },
        };
        let best = (0..n)
            .map(|g| values.in_gap(g))
            .min_by(|a, b| (a.hidden, a.met, a.compromises).cmp(&(b.hidden, b.met, b.compromises)).then(a.slid.total_cmp(&b.slid)))
            .expect("a radar has at least 3 spokes");
        let mut chips = best.chips;
        // One padding for the column: the least any of its chips had to shrink to.
        let pad = chips.iter().map(|c| c.radius).fold(f64::INFINITY, f64::min);
        for chip in &mut chips {
            let trim = chip.radius - pad;
            (chip.x, chip.w, chip.radius) = (chip.x + trim, chip.w - 2.0 * trim, pad);
            // The canvas under every series' fill that covers the chip's centre, so the chip
            // hides its ring's line and cuts no hole in a tinted shape.
            let at = (chip.x + chip.w / 2.0, chip.y + chip.h / 2.0);
            let under = order.iter().filter(|&&s| inside(&shapes[s], at)).fold(surface.clone(), |under, &s| {
                let fill = with_alpha(&fills[s], rd.fill_opacity);
                let (color, alpha) = split_alpha(&fill);
                tint(color, &under, alpha.unwrap_or(1.0))
            });
            chip.fill = Some(under);
        }
        // One ink for the column: the axis ink, moved toward the text ink until it reads on
        // every chip.
        let grounds: Vec<String> = chips.iter().filter_map(|c| c.fill.clone()).collect();
        let reads = |ink: &str| grounds.iter().all(|g| contrast(ink, g) >= MIN_CONTRAST);
        if !reads(&ax.label_color) {
            let strong = ctx.ink_on(&surface);
            let ink = (1..=50).map(|k| tint(strong, &ax.label_color, f64::from(k) / 50.0)).find(|c| reads(c)).unwrap_or_else(|| strong.to_string());
            chips.iter_mut().flat_map(|c| &mut c.lines).for_each(|t| t.color.clone_from(&ink));
        }
        items.extend(chips.into_iter().map(|chip| item(Role::Axis, None, None, Shape::Card(chip))));
    }

    let mut notes = Vec::new();
    if own_scales {
        notes.push("spokes have their own scales, so the rings mark shares of each rim and each spoke names its rim value".to_string());
    }
    let legend = if p.legend.unwrap_or(k >= 2) {
        (0..k).map(|s| LegendEntry { series: s, name: p.series[s].name.clone(), fill: fills[s].clone(), hatch: None, marker: None }).collect()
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
        // A profile that leaves the first gap clear keeps the values there: each centred
        // on its ring's edge between spokes 0 and 1, within a few px of their bisector
        // (30 degrees round).
        let clear = scene("diagram_type: radar\nmax: 5\naxes: [Read, Write, Scale, Ops, Ecosystem, Cost]\nseries: [{name: P, values: [0.5, 0.5, 4, 4, 4, 4]}]\n");
        let (cx, cy) = centre(&clear);
        let labels = texts(&clear, Role::Axis).into_iter().filter(|t| t.text.parse::<f64>().is_ok()).collect::<Vec<_>>();
        assert_eq!(labels.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["1", "2", "3", "4", "5"]);
        let b = ((TAU / 12.0).sin(), -(TAU / 12.0).cos());
        for (k, t) in labels.iter().enumerate().skip(1) {
            let (x, y) = (t.x - cx, t.y - cy);
            let on = r * (k + 1) as f64 / 5.0 * (TAU / 12.0).cos();
            assert!((x * b.0 + y * b.1 - on).abs() < 1e-6 && t.anchor == Anchor::Middle, "{} off its ring at ({x}, {y})", t.text);
            assert!((x * b.1 - y * b.0).abs() < 4.0, "{} strays from the bisector: ({x}, {y})", t.text);
        }
        // The database profiles cross that gap, so the values take the one they leave clear.
        assert_eq!(chips(&s).len(), 5);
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
        // Up to 8 spokes, past which a radar warns: with a dot on the first ring of every
        // spoke, as here, a wedge of 9 or more is too narrow for that ring's value anywhere.
        for (n, vs) in (3..=8).flat_map(|n| [(n, [1, 2, 3]), (n, [3, 4, 5])]) {
            // A dot on every ring value of the first two spokes: where the values used to sit.
            let axes = (0..n).map(|j| format!("A{j}")).collect::<Vec<_>>().join(", ");
            let series: String = vs.iter().map(|v| format!("  - {{name: S{v}, values: [{v}, {v}{}]}}\n", ", 1".repeat(n - 2))).collect();
            let s = scene(&format!("diagram_type: radar\nmax: 5\naxes: [{axes}]\nseries:\n{series}"));
            let (cx, cy) = centre(&s);
            let cards = chips(&s);
            assert_eq!(cards.len(), 5, "{n} spokes keep every ring value");
            // All in one gap between neighbouring spokes.
            let wedge = TAU / n as f64;
            let gap_of = |c: &Card| ((c.x + c.w / 2.0 - cx).atan2(cy - c.y - c.h / 2.0).rem_euclid(TAU) / wedge).floor();
            let g = gap_of(&cards[0]);
            for c in &cards {
                assert!((gap_of(c) - g).abs() < 1e-9, "{n} spokes: chip {} not in gap {g}", c.lines[0].text);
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

    /// Radars of 3 to 8 spokes and 1 to 3 series, on scales written with one to three
    /// digits. The first series runs along a ring between the first two spokes, right
    /// through where that ring's value used to stand; every series dips near the centre
    /// on two neighbouring spokes past those, so one gap is always left clear; the rest
    /// come from a fixed sequence. (A profile can cross every gap's column, most easily
    /// on three or four spokes, whose chips stand edge to edge; then nothing is clear.)
    fn generated() -> Vec<String> {
        let mut seed = 7_u64;
        let mut next = move || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) % 44 + 6) as f64 / 10.0
        };
        let mut out = Vec::new();
        for n in 3..=8 {
            let quiet = if n == 3 { [1, 2] } else { [2, 3] };
            for k in 1..=3 {
                for (along, unit) in [(3.0, 1.0), (2.0, 1.0), (4.0, 20.0), (1.0, 20.0)] {
                    let axes = (0..n).map(|j| format!("A{j}")).collect::<Vec<_>>().join(", ");
                    let series: String = (0..k)
                        .map(|s| {
                            let values: Vec<String> = (0..n)
                                .map(|j| {
                                    if quiet.contains(&j) {
                                        0.1 * unit
                                    } else if s == 0 && j < 2 {
                                        along * unit
                                    } else {
                                        (next() * unit * 10.0).round() / 10.0
                                    }
                                })
                                .map(|v| v.to_string())
                                .collect();
                            format!("  - {{name: S{s}, values: [{}]}}\n", values.join(", "))
                        })
                        .collect();
                    out.push(format!("diagram_type: radar\nmax: {}\naxes: [{axes}]\nseries:\n{series}", 5.0 * unit));
                }
            }
        }
        out
    }

    #[test]
    fn no_ring_value_meets_a_series_outline_or_dot() {
        let line = Theme::builtin("light").unwrap().chart.line;
        for yaml in generated() {
            let s = scene(&yaml);
            let outlines: Vec<&Path> = s.items.iter().filter(|i| i.role == Role::Mark).filter_map(|i| if let Shape::Path(p) = &i.shape { Some(p) } else { None }).collect();
            let dots: Vec<&Circle> = s.items.iter().filter_map(|i| if let Shape::Circle(c) = &i.shape { Some(c) } else { None }).collect();
            for c in chips(&s) {
                let gap = |x: f64, y: f64| (x.clamp(c.x, c.x + c.w) - x).hypot(y.clamp(c.y, c.y + c.h) - y);
                for p in &outlines {
                    let pts: Vec<(f64, f64)> = p.segs.iter().filter_map(|s| match *s { Seg::Move(x, y) | Seg::Line(x, y) => Some((x, y)), _ => None }).collect();
                    for (a, b) in pts.iter().zip(pts.iter().cycle().skip(1)) {
                        // Every quarter pixel of the outline, at its stroke's width.
                        let steps = ((b.0 - a.0).hypot(b.1 - a.1) * 4.0).ceil().max(1.0) as usize;
                        for k in 0..=steps {
                            let f = k as f64 / steps as f64;
                            let (x, y) = (a.0 + f * (b.0 - a.0), a.1 + f * (b.1 - a.1));
                            assert!(gap(x, y) > line.width / 2.0, "chip {} meets an outline at ({x:.1}, {y:.1}) in\n{yaml}", c.lines[0].text);
                        }
                    }
                }
                for d in &dots {
                    assert!(gap(d.cx, d.cy) > d.r + line.marker_ring / 2.0, "chip {} meets a dot at ({:.1}, {:.1}) in\n{yaml}", c.lines[0].text, d.cx, d.cy);
                }
            }
        }
    }

    #[test]
    fn every_ring_value_has_its_chip() {
        let r = Theme::builtin("light").unwrap().chart.radar.radius;
        let scales = [("max: 5", 2.0), ("max: 100", 50.0), ("max: 3", 1.5), ("max: 1000", 700.0), ("max: 7", 4.0)];
        for (n, (max, v)) in (3..=12).flat_map(|n| scales.map(|s| (n, s))) {
            let axes = (0..n).map(|j| format!("A{j}")).collect::<Vec<_>>().join(", ");
            let values = vec![v.to_string(); n].join(", ");
            let yaml = format!("diagram_type: radar\n{max}\naxes: [{axes}]\nseries: [{{name: S, values: [{values}]}}]\n");
            let s = scene(&yaml);
            let (cx, cy) = centre(&s);
            // The rings, inside out, as polygons round the centre.
            let rings: Vec<Vec<(f64, f64)>> = shapes(&s, Role::Grid)
                .into_iter()
                .filter_map(|sh| match sh {
                    Shape::Path(p) => Some(p.segs.iter().filter_map(|s| match *s { Seg::Move(x, y) | Seg::Line(x, y) => Some((x - cx, y - cy)), _ => None }).collect()),
                    _ => None,
                })
                .collect();
            let cards = chips(&s);
            assert_eq!(cards.len(), rings.len(), "{n} spokes, {max}: one chip per ring, got {:?}", cards.iter().map(|c| &c.lines[0].text).collect::<Vec<_>>());
            for (c, ring) in cards.iter().zip(&rings) {
                // Its own ring's line runs under the chip.
                let under = ring.iter().zip(ring.iter().cycle().skip(1)).any(|(a, b)| {
                    (0..=200).any(|k| {
                        let f = f64::from(k) / 200.0;
                        let (x, y) = (cx + a.0 + f * (b.0 - a.0), cy + a.1 + f * (b.1 - a.1));
                        x > c.x && x < c.x + c.w && y > c.y && y < c.y + c.h
                    })
                });
                assert!(under, "{n} spokes, {max}: chip {} is off its ring (radius {r})", c.lines[0].text);
            }
        }
    }

    #[test]
    fn ring_values_share_one_pad_in_the_colour_behind_it_and_read_on_it() {
        let database = include_str!("../../../examples/radar_database_evaluation/radar_database_evaluation.yaml");
        let maturity = include_str!("../../../examples/radar_service_maturity/radar_service_maturity.yaml");
        for (theme, _) in rdg_render_core::theme::BUILTIN {
            let theme = Theme::builtin(theme).unwrap();
            let c = &theme.chart;
            // How many series' fills lie under each value, from the centre out.
            for (yaml, covered) in [(database, [2, 2, 1, 1, 0]), (maturity, [1, 1, 0, 0, 0])] {
                let s = crate::layout(&ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap();
                let cards = chips(&s);
                assert_eq!(cards.len(), covered.len());
                let pad = |c: &Card| ((c.w - c.lines[0].width) / 2.0, c.h, c.radius);
                for (chip, n) in cards.iter().zip(covered) {
                    let (a, b) = (pad(chip), pad(&cards[0]));
                    assert!((a.0 - b.0).abs() < 1e-9 && (a.1, a.2) == (b.1, b.2), "{}: {a:?} against {b:?}", chip.lines[0].text);
                    let fill = chip.fill.as_deref().unwrap();
                    let behind = c.palette[..n].iter().fold(s.background.clone(), |under, p| {
                        let shown = with_alpha(p, c.radar.fill_opacity);
                        let (color, alpha) = split_alpha(&shown);
                        tint(color, &under, alpha.unwrap())
                    });
                    assert_eq!(fill, behind, "{}", chip.lines[0].text);
                    assert!(contrast(&chip.lines[0].color, fill) >= MIN_CONTRAST, "{} on {fill}", chip.lines[0].text);
                    assert_eq!(chip.lines[0].color, cards[0].lines[0].color, "one ink for the column");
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
    fn no_dot_covers_another_series_dot_and_each_keeps_its_value() {
        let theme = Theme::builtin("light").unwrap();
        let (r, dot) = (theme.chart.radar.radius, theme.chart.line.marker_radius);
        // 3 to 8 spokes, 2 or 3 series: every series on one value at every spoke, then
        // series a step apart on each spoke, the steps under a dot's width.
        let mut seed = 11_u64;
        let mut next = move || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) % 30 + 10) as f64 / 10.0
        };
        let mut cases = Vec::new();
        for n in 3..=8 {
            for k in 2..=3 {
                for step in [0.0, 0.05, 0.1, 0.2] {
                    let base: Vec<f64> = (0..n).map(|_| if step == 0.0 { 3.5 } else { next() }).collect();
                    let series: String = (0..k).map(|s| format!("  - {{name: S{s}, values: [{}]}}\n", base.iter().map(|b| (b + s as f64 * step).to_string()).collect::<Vec<_>>().join(", "))).collect();
                    let axes = (0..n).map(|j| format!("A{j}")).collect::<Vec<_>>().join(", ");
                    cases.push(format!("diagram_type: radar\nmax: 5\naxes: [{axes}]\nseries:\n{series}"));
                }
            }
        }
        for yaml in cases {
            let s = scene(&yaml);
            let (cx, cy) = centre(&s);
            let payload = ChartPayload::from_yaml(&yaml).unwrap();
            let dots: Vec<(usize, &Circle)> = s.items.iter().filter_map(|i| if let Shape::Circle(c) = &i.shape { Some((i.series.unwrap(), c)) } else { None }).collect();
            let n = payload.axes.len();
            assert_eq!(dots.len(), n * payload.series.len());
            // A dot's coloured core (inside its surface ring) stays whole: no dot of another
            // series, ring and all, comes over it.
            for (i, (sa, a)) in dots.iter().enumerate() {
                for (sb, b) in &dots[i + 1..] {
                    if sa != sb {
                        let d = (a.cx - b.cx).hypot(a.cy - b.cy);
                        assert!(d > 2.0 * dot - 1e-6, "dots of S{sa} and S{sb} {d:.2} px apart at ({:.1}, {:.1}) in\n{yaml}", a.cx, a.cy);
                    }
                }
            }
            // Each dot keeps its value's distance from the centre, and each outline its true points.
            for (si, sd) in payload.series.iter().enumerate() {
                let mine: Vec<&Circle> = dots.iter().filter(|(s, _)| *s == si).map(|(_, c)| *c).collect();
                let Some(Shape::Path(outline)) = s.items.iter().find(|i| i.series == Some(si) && matches!(i.shape, Shape::Path(_))).map(|i| &i.shape) else { panic!("outline") };
                for (j, (&v, c)) in sd.values.iter().zip(&mine).enumerate() {
                    let want = r * v / 5.0;
                    assert!(((c.cx - cx).hypot(c.cy - cy) - want).abs() < 1e-9, "S{si} dot {j} off its value in\n{yaml}");
                    let (Seg::Move(x, y) | Seg::Line(x, y)) = outline.segs[j] else { panic!() };
                    let a = j as f64 / n as f64 * TAU;
                    assert!((x - cx - want * a.sin()).abs() < 1e-9 && (y - cy + want * a.cos()).abs() < 1e-9, "S{si} outline off its value");
                }
            }
        }
        // The database evaluation: both score 3.5 on Write throughput, and the two dots
        // stand side by side across that spoke, PostgreSQL's on the side of Read latency
        // (where its outline leans), CockroachDB's towards Horizontal scaling.
        let s = scene(TWO);
        let at: Vec<(usize, &Circle)> = s.items.iter().filter_map(|i| if let Shape::Circle(c) = &i.shape { Some((i.series.unwrap(), c)) } else { None }).collect();
        let (pg, cr) = (at.iter().filter(|d| d.0 == 0).nth(1).unwrap().1, at.iter().filter(|d| d.0 == 1).nth(1).unwrap().1);
        assert!(((pg.cx - cr.cx).hypot(pg.cy - cr.cy) - 2.0 * dot).abs() < 1e-6);
        assert!(pg.cy < cr.cy, "PostgreSQL's dot leans towards Read latency: {pg:?} {cr:?}");
    }

    #[test]
    fn spoke_names_sit_outside_the_rim_anchored_by_their_angle() {
        let theme = Theme::builtin("light").unwrap();
        let r = theme.chart.radar.radius;
        for yaml in [TWO, "diagram_type: radar\naxes: [Mean time to recovery after a regional failover, b, c, d, e, f, g, Deployment frequency per week]\nseries: [{values: [1, 2, 3, 4, 5, 6, 7, 8]}]\n"] {
            let s = scene(yaml);
            let (cx, cy) = centre(&s);
            let names: Vec<(String, Text)> = s.items.iter().filter(|i| i.role == Role::Axis && i.name.is_some()).filter_map(|i| if let Shape::Text(t) = &i.shape { Some((i.name.as_ref().unwrap().to_string(), t.clone())) } else { None }).collect();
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
