//! Venn diagrams: two or three sets as overlapping circles.
//!
//! With a `size` on every set the circles are area-proportional, laid out as venn.js
//! does (Frederickson): each pair's centre distance is found by bisection so their lens
//! has the overlap's area, a third circle is placed from those distances, and
//! Nelder–Mead then moves the circles to the least squared error over every given
//! overlap. Three circles cannot always match three sets exactly, so the drawing measures
//! its own regions and says when one is off by more than [`FIT_NOTE`] of the whole. With
//! no sizes the classic symmetric drawing is used. Circles are translucent palette fills,
//! each outlined in its set's ink after every fill (dashed past the first set where the
//! theme hatches); set names sit outside their circles, region labels at the point of
//! their region farthest from every edge (on a sample grid), or outside on a leader when
//! they do not fit.

use std::f64::consts::{PI, TAU};

use rdg_schema::chart::{ChartPayload, Labels, NumberFormat, Orientation, Sort, Stack};

use crate::Issue;
use crate::chrome::{Ctx, Header, LegendEntry, assemble};
use crate::format::Format;
use crate::mindmap::{graphic_ink, tint};
use crate::scene::{Anchor, Baseline, Circle, Item, Lights, Line, Name, Role, Scene, Shape, Stroke, with_alpha};

/// Area-proportional circles are solved for two or three sets only: past three, circles
/// cannot show every overlap.
const MAX_SETS: usize = 3;

/// The drawing notes when a region's share of the whole is off by more than this.
const FIT_NOTE: f64 = 0.01;

/// A circle.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Disc {
    x: f64,
    y: f64,
    r: f64,
}

impl Disc {
    fn dist(&self, o: &Disc) -> f64 {
        (self.x - o.x).hypot(self.y - o.y)
    }

    /// How far inside (positive) or outside the edge `(x, y)` is.
    fn depth(&self, (x, y): (f64, f64)) -> f64 {
        self.r - (x - self.x).hypot(y - self.y)
    }
}

/// The area circles of radii `r1` and `r2` share with centres `d` apart.
fn lens(r1: f64, r2: f64, d: f64) -> f64 {
    if d >= r1 + r2 {
        return 0.0;
    }
    if d <= (r1 - r2).abs() {
        return PI * r1.min(r2).powi(2);
    }
    let a1 = ((d * d + r1 * r1 - r2 * r2) / (2.0 * d * r1)).clamp(-1.0, 1.0).acos();
    let a2 = ((d * d + r2 * r2 - r1 * r1) / (2.0 * d * r2)).clamp(-1.0, 1.0).acos();
    let kite = ((-d + r1 + r2) * (d + r1 - r2) * (d - r1 + r2) * (d + r1 + r2)).max(0.0).sqrt();
    r1 * r1 * a1 + r2 * r2 * a2 - kite / 2.0
}

/// The centre distance at which circles of radii `r1` and `r2` share `area`, by
/// bisection (the shared area falls as they part). A set wholly inside the other sits
/// halfway between concentric and touching, so no two edges meet at a point.
fn distance_for(r1: f64, r2: f64, area: f64) -> f64 {
    let (mut lo, mut hi) = ((r1 - r2).abs(), r1 + r2);
    if area <= 0.0 {
        return hi;
    }
    if area >= PI * r1.min(r2).powi(2) {
        return lo / 2.0;
    }
    for _ in 0..100 {
        let mid = (lo + hi) / 2.0;
        if lens(r1, r2, mid) > area { lo = mid } else { hi = mid }
    }
    (lo + hi) / 2.0
}

/// Where two circles' edges cross.
fn crossings(a: Disc, b: Disc) -> Vec<(f64, f64)> {
    let d = a.dist(&b);
    if d == 0.0 || d > a.r + b.r || d < (a.r - b.r).abs() {
        return Vec::new();
    }
    let along = (a.r * a.r - b.r * b.r + d * d) / (2.0 * d);
    let h = (a.r * a.r - along * along).max(0.0).sqrt();
    let (ux, uy) = ((b.x - a.x) / d, (b.y - a.y) / d);
    let (px, py) = (a.x + along * ux, a.y + along * uy);
    vec![(px - h * uy, py + h * ux), (px + h * uy, py - h * ux)]
}

/// The area all three circles share: the polygon of the pairwise crossings that lie in
/// the third circle, plus the circular segment beyond each of its edges (venn.js's
/// `intersectionArea`, for three circles).
fn common3(c: &[Disc; 3]) -> f64 {
    let tol = 1e-9 * c.iter().map(|d| d.r).fold(0.0, f64::max);
    // Each corner with the circles it lies on (a bit each); coincident corners merge.
    let mut corners: Vec<((f64, f64), u8)> = Vec::new();
    for (i, j, k) in [(0, 1, 2), (0, 2, 1), (1, 2, 0)] {
        for p in crossings(c[i], c[j]) {
            if c[k].depth(p) < -tol {
                continue;
            }
            let on = (1 << i) | (1 << j);
            match corners.iter_mut().find(|(q, _)| (q.0 - p.0).hypot(q.1 - p.1) <= tol) {
                Some((_, bits)) => *bits |= on,
                None => corners.push((p, on)),
            }
        }
    }
    if corners.len() < 2 {
        // No edge: the smallest circle lies inside both others, or nothing is shared.
        let small = c.iter().copied().fold(c[0], |a, b| if b.r < a.r { b } else { a });
        return if c.iter().all(|o| small.dist(o) + small.r <= o.r + tol) { PI * small.r * small.r } else { 0.0 };
    }
    let n = corners.len() as f64;
    let (mx, my) = corners.iter().fold((0.0, 0.0), |(x, y), ((px, py), _)| (x + px / n, y + py / n));
    corners.sort_by(|a, b| (a.0.1 - my).atan2(a.0.0 - mx).total_cmp(&(b.0.1 - my).atan2(b.0.0 - mx)));
    let mut area = 0.0;
    for (k, &(p1, on1)) in corners.iter().enumerate() {
        let (p2, on2) = corners[(k + 1) % corners.len()];
        area += (p1.0 * p2.1 - p2.0 * p1.1) / 2.0;
        // The edge from p1 to p2 is an arc of a circle both lie on, run the way the
        // corners are sorted: the one whose arc stays inside all three.
        let segment = (0..3)
            .filter(|i| on1 & on2 & (1 << i) != 0)
            .filter_map(|i| {
                let d = c[i];
                let a1 = (p1.1 - d.y).atan2(p1.0 - d.x);
                let sweep = ((p2.1 - d.y).atan2(p2.0 - d.x) - a1).rem_euclid(TAU);
                let mid = (d.x + d.r * (a1 + sweep / 2.0).cos(), d.y + d.r * (a1 + sweep / 2.0).sin());
                c.iter().all(|o| o.depth(mid) >= -tol).then_some(d.r * d.r / 2.0 * (sweep - sweep.sin()))
            })
            .fold(f64::INFINITY, f64::min);
        if segment.is_finite() {
            area += segment;
        }
    }
    area.max(0.0)
}

/// The area of each region (exactly the sets of its bit mask, index = mask) by
/// inclusion–exclusion from `shared(mask)`, the area every set of `mask` covers.
fn regions_of(n: usize, shared: impl Fn(u8) -> f64) -> Vec<f64> {
    let all = (1u8 << n) - 1;
    (0..=all)
        .map(|m| {
            if m == 0 {
                return 0.0;
            }
            (m..=all).filter(|s| s & m == m).map(|s| if (s.count_ones() - m.count_ones()) % 2 == 0 { shared(s) } else { -shared(s) }).sum()
        })
        .collect()
}

/// The area every disc of `mask` covers.
fn shared_area(d: &[Disc], mask: u8) -> f64 {
    let idx: Vec<usize> = (0..d.len()).filter(|i| mask & (1 << i) != 0).collect();
    match *idx.as_slice() {
        [i] => PI * d[i].r * d[i].r,
        [i, j] => lens(d[i].r, d[j].r, d[i].dist(&d[j])),
        [i, j, k] => common3(&[d[i], d[j], d[k]]),
        _ => 0.0,
    }
}

/// The worst difference between a region's share of the drawing and its share of the
/// data (eulerr's `diagError`), that region's mask, and its drawn area in data units.
fn fit_error(d: &[Disc], wanted: &[f64]) -> (f64, u8, f64) {
    let drawn = regions_of(d.len(), |m| shared_area(d, m));
    let (dt, wt) = (drawn.iter().map(|a| a.max(0.0)).sum::<f64>(), wanted.iter().map(|a| a.max(0.0)).sum::<f64>());
    drawn
        .iter()
        .zip(wanted)
        .enumerate()
        .skip(1)
        .map(|(m, (a, w))| ((a.max(0.0) / dt - w.max(0.0) / wt).abs(), m as u8, a.max(0.0) * wt / dt))
        .fold((0.0, 0, 0.0), |best, e| if e.0 > best.0 { e } else { best })
}

/// The minimum of `f` near `start` (Nelder–Mead, the standard coefficients).
fn nelder_mead<const N: usize>(f: impl Fn(&[f64; N]) -> f64, start: [f64; N], step: f64) -> [f64; N] {
    let mut simplex: Vec<([f64; N], f64)> = (0..=N)
        .map(|i| {
            let mut p = start;
            if i > 0 {
                p[i - 1] += step;
            }
            (p, f(&p))
        })
        .collect();
    let lerp = |a: &[f64; N], b: &[f64; N], t: f64| std::array::from_fn::<f64, N, _>(|k| a[k] + t * (b[k] - a[k]));
    for _ in 0..2000 {
        simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
        let (best, worst) = (simplex[0].1, simplex[N].1);
        if (worst - best).abs() <= 1e-14 * (1.0 + best.abs()) {
            break;
        }
        let centroid: [f64; N] = std::array::from_fn(|k| simplex[..N].iter().map(|(p, _)| p[k]).sum::<f64>() / N as f64);
        let w = simplex[N].0;
        let reflected = lerp(&centroid, &w, -1.0);
        let fr = f(&reflected);
        if fr < best {
            let expanded = lerp(&centroid, &w, -2.0);
            let fe = f(&expanded);
            simplex[N] = if fe < fr { (expanded, fe) } else { (reflected, fr) };
        } else if fr < simplex[N - 1].1 {
            simplex[N] = (reflected, fr);
        } else {
            let contracted = if fr < worst { lerp(&centroid, &reflected, 0.5) } else { lerp(&centroid, &w, 0.5) };
            let fc = f(&contracted);
            if fc < fr.min(worst) {
                simplex[N] = (contracted, fc);
            } else {
                let b = simplex[0].0;
                for (p, v) in simplex.iter_mut().skip(1) {
                    *p = lerp(&b, p, 0.5);
                    *v = f(p);
                }
            }
        }
    }
    simplex.into_iter().min_by(|a, b| a.1.total_cmp(&b.1)).map_or(start, |(p, _)| p)
}

/// What the payload asks to draw: the sets' sizes (all or none), the area each pair and
/// the triple share (`None`: not given), and the labelled regions.
struct Model {
    sizes: Option<Vec<f64>>,
    shared: Vec<Option<f64>>,
    /// With sizes: each region's area as the data asks (index = mask).
    wanted: Option<Vec<f64>>,
    regions: Vec<Region>,
}

struct Region {
    mask: u8,
    label: Option<String>,
    /// How many items are in exactly these sets.
    size: Option<f64>,
}

/// The bit mask of the named sets (`None` if one is unknown, which `issues` refuses).
fn mask_of(p: &ChartPayload, sets: &[String]) -> Option<u8> {
    sets.iter().map(|id| p.sets.iter().position(|s| s.id == *id)).try_fold(0u8, |m, i| i.map(|i| m | (1 << i)))
}

fn model(p: &ChartPayload) -> Model {
    let n = p.sets.len();
    let sizes: Option<Vec<f64>> = p.sets.iter().map(|s| s.size).collect();
    let mut shared = vec![None; 1 << n];
    let mut regions = Vec::new();
    for o in &p.overlaps {
        let Some(mask) = mask_of(p, &o.sets) else { continue };
        shared[usize::from(mask)] = o.size;
        if o.label.is_some() || o.size.is_some() {
            regions.push(Region { mask, label: o.label.clone(), size: o.size });
        }
    }
    // A pair's region is drawn without what all three share, so it counts without it.
    let triple = p.overlaps.iter().find(|o| mask_of(p, &o.sets) == Some(7)).and_then(|o| o.size);
    for r in regions.iter_mut().filter(|r| r.mask != 7) {
        r.size = r.size.map(|s| s - triple.unwrap_or(0.0));
    }
    let wanted = sizes.as_ref().map(|s| {
        for (i, v) in s.iter().enumerate() {
            shared[1 << i] = Some(*v);
        }
        // Sets whose overlap is not listed share nothing.
        for m in [3usize, 5, 6, 7].into_iter().filter(|&m| m < 1 << n) {
            shared[m] = shared[m].or(Some(0.0));
        }
        let wanted = regions_of(n, |mask| shared[usize::from(mask)].unwrap_or(0.0));
        // Every region with items shows how many: a set's own part too.
        for i in 0..n {
            if wanted[1 << i] > 0.0 {
                regions.push(Region { mask: 1 << i, label: None, size: Some(wanted[1 << i]) });
            }
        }
        wanted
    });
    Model { sizes, shared, wanted, regions }
}

/// Every problem with a venn payload.
pub(crate) fn issues(p: &ChartPayload) -> Vec<Issue> {
    let mut out = crate::not_for(
        "venn",
        &[
            ("categories", !p.categories.is_empty()),
            ("series", !p.series.is_empty()),
            ("data", p.data.is_some()),
            ("stack", p.stack != Stack::None),
            ("orientation", p.orientation.is_some_and(|o| o != Orientation::Vertical)),
            ("sort", p.sort.is_some_and(|s| s != Sort::None)),
            ("labels", p.labels != Labels::Auto),
            ("markers", p.markers != Labels::Auto),
            ("x", p.x.is_some()),
            ("y", p.y.is_some()),
            ("rows", !p.rows.is_empty()),
            ("columns", !p.columns.is_empty()),
            ("depth", p.depth.is_some()),
        ],
    );
    let n = p.sets.len();
    if n > MAX_SETS {
        out.push(Issue {
            hint: Some("show which sets share items as an UpSet-style bar chart: one bar per combination (`diagram_type: bar`)".into()),
            ..Issue::error("sets", &format!("a venn draws 2 or 3 sets, not {n}: past 3, circles cannot show every overlap, and area-proportional venn diagrams of 4 or more sets are an unsolved problem"))
        });
        return out;
    }
    if n < 2 {
        out.push(Issue { hint: Some("sets: [{id: fe, label: Frontend, size: 12}, {id: be, label: Backend, size: 15}]".into()), ..Issue::error("sets", "a venn needs 2 or 3 `sets`") });
        return out;
    }
    let sized = p.sets.iter().filter(|s| s.size.is_some()).count();
    for (i, s) in p.sets.iter().enumerate() {
        if p.sets[..i].iter().any(|t| t.id == s.id) {
            out.push(Issue::error(&format!("sets[{i}].id"), &format!("`{}` names two sets", s.id)));
        }
        match s.size {
            Some(v) if !v.is_finite() || v <= 0.0 => out.push(Issue::error(&format!("sets[{i}].size"), &format!("{v} is not a count above 0: a circle needs an area"))),
            None if sized > 0 => out.push(Issue {
                hint: Some("give every set a size (circles sized by them), or none (the classic drawing)".into()),
                ..Issue::error(&format!("sets[{i}].size"), &format!("`{}` has no size, but other sets do", s.label))
            }),
            _ => {}
        }
    }
    let ids: Vec<&str> = p.sets.iter().map(|s| s.id.as_str()).collect();
    let mut seen: Vec<u8> = Vec::new();
    for (i, o) in p.overlaps.iter().enumerate() {
        let path = format!("overlaps[{i}]");
        let mut ok = true;
        if !(2..=n).contains(&o.sets.len()) {
            out.push(Issue::error(&format!("{path}.sets"), &format!("an overlap names 2 to {n} sets, not {}", o.sets.len())));
            ok = false;
        }
        for (k, id) in o.sets.iter().enumerate() {
            if !ids.contains(&id.as_str()) {
                let hint = rdg_schema::closest_match(id, ids.iter().copied()).map(|m| format!("did you mean `{m}`?"));
                out.push(Issue { hint, ..Issue::error(&format!("{path}.sets[{k}]"), &format!("`{id}` is not a set ({})", ids.join(", "))) });
                ok = false;
            } else if o.sets[..k].contains(id) {
                out.push(Issue::error(&format!("{path}.sets[{k}]"), &format!("`{id}` is named twice")));
                ok = false;
            }
        }
        let Some(mask) = mask_of(p, &o.sets).filter(|_| ok) else { continue };
        if seen.contains(&mask) {
            out.push(Issue::error(&format!("{path}.sets"), "these sets' overlap is given twice"));
        }
        seen.push(mask);
        match o.size {
            Some(v) if !v.is_finite() || v < 0.0 => out.push(Issue::error(&format!("{path}.size"), &format!("{v} is not a count of 0 or more"))),
            Some(v) => {
                for s in p.sets.iter().enumerate().filter(|(k, _)| mask & (1 << k) != 0).map(|(_, s)| s) {
                    if s.size.is_some_and(|size| v > size) {
                        out.push(Issue::error(&format!("{path}.size"), &format!("{v} is larger than set `{}` ({})", s.id, s.size.unwrap_or_default())));
                    }
                }
            }
            None if sized == n => out.push(Issue { hint: Some("give it a `size`, or leave the overlap out if the sets share nothing".into()), ..Issue::error(&format!("{path}.size"), "the sets have sizes, so the overlap needs one too") }),
            None => {}
        }
    }
    if out.iter().any(|i| i.error) || sized < n {
        return out;
    }
    // The sizes must leave every region at 0 or more: a triple within each of its pairs,
    // a set at least what its overlaps take from it.
    let m = model(p);
    let given = |mask: usize| m.shared[mask].unwrap_or(0.0);
    if n == 3 && m.shared[7].is_some() {
        for (pair, (a, b)) in [(3, (0, 1)), (5, (0, 2)), (6, (1, 2))] {
            if given(7) > given(pair) {
                out.push(Issue::error("overlaps", &format!("all three sets share {}, more than `{}` and `{}` share ({})", given(7), ids[a], ids[b], given(pair))));
            }
        }
    }
    let wanted = regions_of(n, |mask| given(usize::from(mask)));
    for (i, s) in p.sets.iter().enumerate() {
        let only = wanted[1 << i];
        if only < -1e-9 * s.size.unwrap_or(1.0) {
            out.push(Issue::error(&format!("sets[{i}].size"), &format!("`{}` holds {}, but its overlaps take {} of it", s.id, s.size.unwrap_or_default(), s.size.unwrap_or_default() - only)));
        }
    }
    out
}

/// The circles in layout units (a set's area is its size): area-proportional when sized,
/// else the classic drawing. Set 0 is on the left, set 1 level with it on the right, a
/// third below them.
fn solve(m: &Model, n: usize) -> Vec<Disc> {
    let (Some(sizes), Some(wanted)) = (&m.sizes, &m.wanted) else {
        return if n == 2 {
            vec![Disc { x: 0.0, y: 0.0, r: 1.0 }, Disc { x: 1.0, y: 0.0, r: 1.0 }]
        } else {
            vec![Disc { x: 0.0, y: 0.0, r: 1.0 }, Disc { x: 1.0, y: 0.0, r: 1.0 }, Disc { x: 0.5, y: 3f64.sqrt() / 2.0, r: 1.0 }]
        };
    };
    let r: Vec<f64> = sizes.iter().map(|s| (s / PI).sqrt()).collect();
    let pair = |i: usize, j: usize| m.shared[(1 << i) | (1 << j)].unwrap_or(0.0);
    // Sets that share nothing stand a little apart rather than touching.
    let apart = 0.15 * r.iter().copied().fold(f64::INFINITY, f64::min);
    let dist = |i: usize, j: usize| if pair(i, j) > 0.0 { distance_for(r[i], r[j], pair(i, j)) } else { r[i] + r[j] + apart };
    let d01 = dist(0, 1);
    if n == 2 {
        return vec![Disc { x: 0.0, y: 0.0, r: r[0] }, Disc { x: d01, y: 0.0, r: r[1] }];
    }
    // The third circle from its two distances (the nearest point when they cannot meet).
    let (d02, d12) = (dist(0, 2), dist(1, 2));
    let cx = if d01 > 0.0 { (d01 * d01 + d02 * d02 - d12 * d12) / (2.0 * d01) } else { d02 };
    let cy = (d02 * d02 - cx * cx).max(0.0).sqrt();
    let discs = |q: &[f64; 3]| [Disc { x: 0.0, y: 0.0, r: r[0] }, Disc { x: q[0], y: 0.0, r: r[1] }, Disc { x: q[1], y: q[2], r: r[2] }];
    let total: f64 = sizes.iter().sum();
    // The squared error over every region, as eulerr minimises.
    let loss = |q: &[f64; 3]| {
        let d = discs(q);
        let drawn = regions_of(3, |mask| shared_area(&d, mask));
        drawn.iter().zip(wanted).map(|(a, w)| ((a - w) / total).powi(2)).sum::<f64>()
    };
    let mut q = [d01, cx, cy];
    for _ in 0..3 {
        q = nelder_mead(loss, q, 0.1 * r[0].max(r[1]).max(r[2]));
    }
    let mut d = discs(&q).to_vec();
    // Third circle below the other two (y grows down the canvas).
    if d[2].y < 0.0 {
        d[2].y = -d[2].y;
    }
    d
}

/// Farthest and nearest points of the box `(x0, y0, x1, y1)` from `(cx, cy)`.
fn far_near((x0, y0, x1, y1): (f64, f64, f64, f64), (cx, cy): (f64, f64)) -> (f64, f64) {
    let far = (cx - x0).abs().max((cx - x1).abs()).hypot((cy - y0).abs().max((cy - y1).abs()));
    let near = (x0 - cx).max(cx - x1).max(0.0).hypot((y0 - cy).max(cy - y1).max(0.0));
    (far, near)
}

/// How far a `w` × `h` box centred on `p` keeps inside every circle of `mask` and
/// outside the others (negative: it crosses an edge).
fn margin(d: &[Disc], mask: u8, (px, py): (f64, f64), w: f64, h: f64) -> f64 {
    let b = (px - w / 2.0, py - h / 2.0, px + w / 2.0, py + h / 2.0);
    d.iter()
        .enumerate()
        .map(|(i, c)| {
            let (far, near) = far_near(b, (c.x, c.y));
            if mask & (1 << i) != 0 { c.r - far } else { near - c.r }
        })
        .fold(f64::INFINITY, f64::min)
}

/// The centre for a `w` × `h` box in region `mask` that keeps farthest from every edge
/// (for an empty box, the region's pole of inaccessibility), on a grid over the region's
/// bounds refined once around the best cell, and that margin.
fn best_spot(d: &[Disc], mask: u8, w: f64, h: f64) -> Option<((f64, f64), f64)> {
    let inside: Vec<&Disc> = d.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, c)| c).collect();
    let (x0, y0, x1, y1) = inside.iter().fold((f64::NEG_INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY), |(a, b, c, e), k| (a.max(k.x - k.r), b.max(k.y - k.r), c.min(k.x + k.r), e.min(k.y + k.r)));
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let search = |(x0, y0, x1, y1): (f64, f64, f64, f64), steps: usize| {
        let mut best: Option<((f64, f64), f64)> = None;
        for i in 0..=steps {
            for j in 0..=steps {
                let p = (x0 + (x1 - x0) * i as f64 / steps as f64, y0 + (y1 - y0) * j as f64 / steps as f64);
                let m = margin(d, mask, p, w, h);
                if best.is_none_or(|(_, b)| m > b) {
                    best = Some((p, m));
                }
            }
        }
        best
    };
    const STEPS: usize = 80;
    let ((bx, by), _) = search((x0, y0, x1, y1), STEPS)?;
    let (sx, sy) = ((x1 - x0) / STEPS as f64, (y1 - y0) / STEPS as f64);
    search((bx - sx, by - sy, bx + sx, by + sy), 16)
}

/// A block of text lines `(text, size, bold, colour)`: its size.
fn block_size(ctx: &Ctx, lines: &[(String, f64, bool, String)]) -> (f64, f64) {
    lines.iter().fold((0.0, 0.0), |(w, h), (t, size, bold, _)| (w.max(ctx.tokens.text_width(t, *size, *bold)), h + ctx.line_height(*size)))
}

/// The text items of a block centred on `(cx, cy)`, each line aligned by `anchor`
/// within the block.
fn block_items(ctx: &Ctx, lines: &[(String, f64, bool, String)], (cx, cy): (f64, f64), anchor: Anchor, series: Option<usize>, datum: usize) -> Vec<Item> {
    let (w, h) = block_size(ctx, lines);
    let x = match anchor {
        Anchor::Start => cx - w / 2.0,
        Anchor::Middle => cx,
        Anchor::End => cx + w / 2.0,
    };
    let mut y = cy - h / 2.0;
    lines
        .iter()
        .map(|(t, size, bold, color)| {
            let shape = ctx.text(x, y, t, anchor, Baseline::Hanging, *size, *bold, color);
            y += ctx.line_height(*size);
            Item { role: Role::Label, series, name: None, datum: Some(datum), shape }
        })
        .collect()
}

type Box4 = (f64, f64, f64, f64);

fn boxes_meet(a: Box4, b: Box4, gap: f64) -> bool {
    a.0 < b.2 + gap && b.0 < a.2 + gap && a.1 < b.3 + gap && b.1 < a.3 + gap
}

/// True when a `w` × `h` box centred on `p` clears every circle and every placed box by
/// `gap`.
fn clear(d: &[Disc], placed: &[Box4], p: (f64, f64), w: f64, h: f64, gap: f64) -> bool {
    let b = (p.0 - w / 2.0, p.1 - h / 2.0, p.0 + w / 2.0, p.1 + h / 2.0);
    // A box set exactly `gap` off an edge clears it, whatever the rounding.
    d.iter().all(|c| far_near(b, (c.x, c.y)).1 >= c.r + gap - 1e-6) && !placed.iter().any(|q| boxes_meet(b, *q, gap))
}

/// Directions to try around `(ux, uy)`, nearest first, 5° apart.
fn fan((ux, uy): (f64, f64)) -> impl Iterator<Item = (f64, f64)> {
    let a0 = uy.atan2(ux);
    (0..72).map(move |k| {
        let turn = (k + 1) / 2 * if k % 2 == 0 { 1 } else { -1 };
        let a = a0 + f64::from(turn) * 5f64.to_radians();
        (a.cos(), a.sin())
    })
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    // `crate::layout` refused any payload with errors.
    let c = &ctx.theme.chart;
    let (v, vl, ax) = (&c.venn, &c.value_label, &c.axis);
    let n = p.sets.len();
    let m = model(p);
    let mut notes = Vec::new();
    let units_d = solve(&m, n);

    // Area-proportional: how far the drawn regions are from the data.
    if let Some(wanted) = &m.wanted {
        let (err, worst, drawn) = fit_error(&units_d, wanted);
        if err > FIT_NOTE {
            let names: Vec<&str> = p.sets.iter().enumerate().filter(|(i, _)| worst & (1 << i) != 0).map(|(_, s)| s.label.as_str()).collect();
            let region = match names.as_slice() {
                [one] => format!("{one} alone"),
                [a, b] if n == 3 => format!("{a} and {b} alone"),
                _ => "the region all sets share".into(),
            };
            notes.push(format!(
                "circles cannot match these sizes exactly: region areas are off by up to {:.1}% of the whole ({region} is drawn as {:.1}, not {})",
                err * 100.0,
                drawn,
                wanted[usize::from(worst)]
            ));
        }
    }

    // Scale into the plot.
    let (x0, y0, x1, y1) = units_d.iter().fold((f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), |(a, b, cc, e), k| (a.min(k.x - k.r), b.min(k.y - k.r), cc.max(k.x + k.r), e.max(k.y + k.r)));
    let k = (c.plot.width / (x1 - x0)).min(c.plot.height / (y1 - y0));
    let discs: Vec<Disc> = units_d.iter().map(|q| Disc { x: (q.x - x0) * k, y: (q.y - y0) * k, r: q.r * k }).collect();

    let surface = p.canvas.as_ref().and_then(|c| c.background.clone()).unwrap_or_else(|| ctx.theme.canvas.background.clone());
    let colors: Vec<String> = p.sets.iter().enumerate().map(|(i, s)| s.color.clone().filter(|_| ctx.theme.custom_colors).unwrap_or_else(|| c.palette[i].clone())).collect();
    let mode = p.format.unwrap_or(NumberFormat::Auto);
    let units = p.units.as_deref().map(|u| format!(" {u}")).unwrap_or_default();
    let number = |x: f64| Format::for_ticks(x, x, mode, false).for_values(&[x]).format(x);
    let value_text = |x: f64| format!("{}{units}", number(x));

    let mut items: Vec<Item> = Vec::new();
    for (i, (d, s)) in discs.iter().zip(&p.sets).enumerate() {
        let name = match s.size {
            Some(size) => Name::new(&s.label, ": ", &value_text(size)),
            None => s.label.clone().into(),
        };
        let shape = Shape::Circle(Circle { cx: d.x, cy: d.y, r: d.r, fill: Some(with_alpha(&colors[i], v.opacity)), stroke: None });
        items.push(Item { role: Role::Mark, series: Some(i), name: Some(name), datum: Some(i), shape });
    }
    // Every outline over every fill, so no circle's rim is painted over and none looks
    // picked out: the set's colour moved toward the text ink until it clears 3:1 on the
    // surface. Where the theme hatches, its greys are close, so every outline is one grey
    // of one weight, the canvas moved toward the ink until it clears 3:1 on the canvas and
    // on every set's fill (it crosses them all), and a dash per set tells them apart.
    let ink = ctx.ink_on(&surface);
    let tints: Vec<String> = colors.iter().map(|col| tint(col, &surface, v.opacity)).collect();
    let grey = graphic_ink(&surface, &std::iter::once(surface.as_str()).chain(tints.iter().map(String::as_str)).collect::<Vec<_>>(), ink);
    for (i, d) in discs.iter().enumerate() {
        let dash = (c.hatch && i > 0 && !v.hatch_dashes.is_empty()).then(|| v.hatch_dashes[(i - 1) % v.hatch_dashes.len()].clone());
        let color = if c.hatch { grey.clone() } else { graphic_ink(&colors[i], &[&surface], ink) };
        let stroke = Stroke { color, width: v.ring, dash };
        items.push(Item { role: Role::Mark, series: Some(i), name: None, datum: Some(i), shape: Shape::Circle(Circle { cx: d.x, cy: d.y, r: d.r, fill: None, stroke: Some(stroke) }) });
    }

    // Set names outside their circles, on the side away from the others.
    let (gx, gy) = discs.iter().fold((0.0, 0.0), |(x, y), d| (x + d.x / n as f64, y + d.y / n as f64));
    let mut placed: Vec<Box4> = Vec::new();
    for (i, (d, s)) in discs.iter().zip(&p.sets).enumerate() {
        let mut lines = vec![(s.label.clone(), v.name_size, true, vl.color.clone())];
        if let Some(size) = s.size {
            lines.push((value_text(size), v.region_size, false, ax.label_color.clone()));
        }
        let (w, h) = block_size(ctx, &lines);
        let away = (d.x - gx).hypot(d.y - gy);
        let out = if away > 1e-9 { ((d.x - gx) / away, (d.y - gy) / away) } else { (0.0, -1.0) };
        // The box stands beyond the tangent `gap` past the circle in direction `u`.
        let at = |(ux, uy): (f64, f64)| {
            let reach = d.r + v.gap + ux.abs() * w / 2.0 + uy.abs() * h / 2.0;
            (d.x + ux * reach, d.y + uy * reach)
        };
        let u = fan(out).find(|&u| clear(&discs, &placed, at(u), w, h, v.gap)).unwrap_or(out);
        let centre = at(u);
        placed.push((centre.0 - w / 2.0, centre.1 - h / 2.0, centre.0 + w / 2.0, centre.1 + h / 2.0));
        let anchor = if u.0 > 0.35 {
            Anchor::Start
        } else if u.0 < -0.35 {
            Anchor::End
        } else {
            Anchor::Middle
        };
        items.extend(block_items(ctx, &lines, centre, anchor, Some(i), i));
    }

    // Region labels inside their regions, else outside on a leader.
    // It leaves a region and may cross any other, so it reads on every overlap of the fills.
    let fills: Vec<String> = (1..1u32 << n).map(|mask| colors.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).fold(surface.clone(), |under, (_, col)| tint(col, &under, v.opacity))).collect();
    let leader = ctx.telling_stroke(&surface, &fills);
    let mut missing = Vec::new();
    for (datum, r) in (n..).zip(&m.regions) {
        let mut texts: Vec<String> = r.label.iter().cloned().collect();
        // The set names carry the units; region counts are bare, to fit.
        texts.extend(r.size.map(number));
        let names = || p.sets.iter().enumerate().filter(|(i, _)| r.mask & (1 << i) != 0).map(|(_, s)| s.label.as_str()).collect::<Vec<_>>().join(" ∩ ");
        let Some((pole, _)) = best_spot(&discs, r.mask, 0.0, 0.0).filter(|(_, depth)| *depth > 0.0) else {
            missing.push(names());
            continue;
        };
        let base: Vec<(String, f64, bool, String)> = texts.iter().map(|t| (t.clone(), v.region_size, false, String::new())).collect();
        let (w, h) = block_size(ctx, &base);
        let inside = best_spot(&discs, r.mask, w + 2.0 * v.padding, h + 2.0 * v.padding).filter(|(_, fit)| *fit >= 0.0);
        let ink = |at: (f64, f64)| {
            let under = discs.iter().zip(&colors).filter(|(d, _)| d.depth(at) > 0.0).fold(surface.clone(), |under, (_, col)| tint(col, &under, v.opacity));
            ctx.ink_on(&under).to_string()
        };
        match inside {
            Some((at, _)) => {
                let lines: Vec<_> = base.into_iter().map(|(t, s, b, _)| (t, s, b, ink(at))).collect();
                items.extend(block_items(ctx, &lines, at, Anchor::Middle, None, datum));
            }
            None => {
                let away = (pole.0 - gx).hypot(pole.1 - gy);
                let out = if away > 1e-9 { ((pole.0 - gx) / away, (pole.1 - gy) / away) } else { (0.0, -1.0) };
                let reach = discs.iter().map(|d| d.dist(&Disc { x: pole.0, y: pole.1, r: 0.0 }) + d.r).fold(0.0, f64::max) + w + h;
                let spot = fan(out).take(37).filter_map(|u| (1..).map(|t| f64::from(t) * 2.0).take_while(|t| *t <= reach).map(|t| (pole.0 + u.0 * t, pole.1 + u.1 * t)).find(|&q| clear(&discs, &placed, q, w, h, v.gap))).min_by(|a, b| (a.0 - pole.0).hypot(a.1 - pole.1).total_cmp(&(b.0 - pole.0).hypot(b.1 - pole.1)));
                let Some(at) = spot else {
                    missing.push(names());
                    continue;
                };
                placed.push((at.0 - w / 2.0, at.1 - h / 2.0, at.0 + w / 2.0, at.1 + h / 2.0));
                let end = (pole.0.clamp(at.0 - w / 2.0, at.0 + w / 2.0), pole.1.clamp(at.1 - h / 2.0, at.1 + h / 2.0));
                items.push(Item { role: Role::Label, series: None, name: None, datum: Some(datum), shape: Shape::Line(Line { x1: pole.0, y1: pole.1, x2: end.0, y2: end.1, stroke: leader.clone() }) });
                let lines: Vec<_> = base.into_iter().map(|(t, s, b, _)| (t, s, b, vl.color.clone())).collect();
                items.extend(block_items(ctx, &lines, at, Anchor::Middle, None, datum));
            }
        }
    }
    if !missing.is_empty() {
        notes.push(format!("{} region(s) have no area in the drawing, so their labels are left off: {}", missing.len(), missing.join(", ")));
    }

    let legend = if p.legend == Some(true) { p.sets.iter().enumerate().map(|(i, s)| LegendEntry { series: i, name: s.label.clone(), fill: with_alpha(&colors[i], v.opacity), hatch: None, marker: None }).collect() } else { Vec::new() };
    let header = Header { title: p.title.as_deref(), description: p.description.as_deref(), legend };
    let canvas = p.canvas.as_ref();
    let regions = (n..).zip(&m.regions).map(|(datum, r)| (datum, (0..n).filter(|i| r.mask & (1 << i) != 0).collect())).collect();
    Scene { lights: Lights::Sets(regions), ..assemble(ctx, items, &header, canvas.and_then(|c| c.margin), canvas.and_then(|c| c.background.as_deref()), notes) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdg_render_core::theme::Theme;

    fn payload(yaml: &str) -> ChartPayload {
        ChartPayload::from_yaml(yaml).unwrap()
    }

    fn scene(yaml: &str) -> Scene {
        let theme = Theme::builtin("light").unwrap();
        crate::layout(&payload(yaml), &theme).unwrap()
    }

    /// The filled circles, one per set.
    fn circles(s: &Scene) -> Vec<Circle> {
        s.items.iter().filter_map(|i| match &i.shape {
            Shape::Circle(c) if c.fill.is_some() => Some(c.clone()),
            _ => None,
        }).collect()
    }

    fn errors(yaml: &str) -> Vec<(String, String)> {
        issues(&payload(yaml)).into_iter().filter(|i| i.error).map(|i| (i.path, i.message)).collect()
    }

    #[test]
    fn the_lens_formula_matches_a_numeric_count() {
        // Points on a fine grid inside both circles.
        let (r1, r2, d): (f64, f64, f64) = (3.0, 2.0, 2.5);
        let step = 0.005;
        let mut count = 0usize;
        let mut y: f64 = -3.0;
        while y <= 3.0 {
            let mut x: f64 = -3.0;
            while x <= 4.5 {
                if x.hypot(y) <= r1 && (x - d).hypot(y) <= r2 {
                    count += 1;
                }
                x += step;
            }
            y += step;
        }
        let numeric = count as f64 * step * step;
        assert!((lens(r1, r2, d) - numeric).abs() / numeric < 2e-3, "{} vs {numeric}", lens(r1, r2, d));
        assert!((distance_for(r1, r2, lens(r1, r2, d)) - d).abs() < 1e-9, "bisection inverts the lens");
    }

    #[test]
    fn three_circles_share_what_a_grid_count_finds() {
        let c = [Disc { x: 0.0, y: 0.0, r: 2.0 }, Disc { x: 2.2, y: 0.0, r: 1.8 }, Disc { x: 1.0, y: 1.7, r: 1.5 }];
        let step = 0.004;
        let mut count = 0usize;
        let mut y = -2.0;
        while y <= 3.3 {
            let mut x = -2.0;
            while x <= 4.0 {
                if c.iter().all(|d| d.depth((x, y)) >= 0.0) {
                    count += 1;
                }
                x += step;
            }
            y += step;
        }
        let numeric = count as f64 * step * step;
        assert!((common3(&c) - numeric).abs() / numeric < 3e-3, "{} vs {numeric}", common3(&c));
        // A small circle inside both others is shared whole; one apart shares nothing.
        let inner = [Disc { x: 0.0, y: 0.0, r: 3.0 }, Disc { x: 1.0, y: 0.0, r: 3.0 }, Disc { x: 0.5, y: 0.0, r: 0.5 }];
        assert!((common3(&inner) - PI * 0.25).abs() < 1e-12);
        let apart = [Disc { x: 0.0, y: 0.0, r: 1.0 }, Disc { x: 1.0, y: 0.0, r: 1.0 }, Disc { x: 9.0, y: 0.0, r: 1.0 }];
        assert_eq!(common3(&apart), 0.0);
    }

    #[test]
    fn two_sets_overlap_by_their_size_within_half_a_percent() {
        let s = scene("diagram_type: venn\nsets: [{id: fe, label: Frontend, size: 120}, {id: be, label: Backend, size: 150}]\noverlaps: [{sets: [fe, be], size: 45, label: Full-stack}]\n");
        let c = circles(&s);
        let (a, b) = (&c[0], &c[1]);
        let d = (a.cx - b.cx).hypot(a.cy - b.cy);
        let lens_share = lens(a.r, b.r, d) / (PI * a.r * a.r);
        assert!((lens_share - 45.0 / 120.0).abs() / (45.0 / 120.0) < 0.005, "lens is {lens_share} of Frontend, wanted 0.375");
        assert!(((b.r / a.r).powi(2) - 150.0 / 120.0).abs() < 1e-9, "areas follow sizes");
        assert!(a.cx < b.cx && (a.cy - b.cy).abs() < 1e-9, "the first set on the left, level with the second");
    }

    #[test]
    fn three_sets_fit_their_overlaps_and_say_when_they_cannot() {
        // Sizes read off three real circles: the solver finds circles that match them.
        let truth = [Disc { x: 0.0, y: 0.0, r: 5.0 }, Disc { x: 6.0, y: 1.0, r: 4.0 }, Disc { x: 2.0, y: 5.5, r: 3.0 }];
        let area = |mask: u8| shared_area(&truth, mask);
        let p = payload(&format!(
            "diagram_type: venn\nsets: [{{id: a, size: {}}}, {{id: b, size: {}}}, {{id: c, size: {}}}]\noverlaps:\n  - {{sets: [a, b], size: {}}}\n  - {{sets: [a, c], size: {}}}\n  - {{sets: [b, c], size: {}}}\n  - {{sets: [a, b, c], size: {}}}\n",
            area(1),
            area(2),
            area(4),
            area(3),
            area(5),
            area(6),
            area(7)
        ));
        let m = model(&p);
        let d = solve(&m, 3);
        let (err, ..) = fit_error(&d, m.wanted.as_ref().unwrap());
        assert!(err < 1e-4, "sizes three circles can show are shown: {err}");
        assert!(d[2].y > d[0].y && d[2].y > d[1].y, "the third set sits below the first two");
        // Each pair shares only a little, yet all three share a lot: no three circles do.
        let theme = Theme::builtin("light").unwrap();
        let hard = crate::layout(&payload("diagram_type: venn\nsets: [{id: a, size: 10}, {id: b, size: 10}, {id: c, size: 10}]\noverlaps:\n  - {sets: [a, b], size: 4}\n  - {sets: [a, c], size: 4}\n  - {sets: [b, c], size: 4}\n  - {sets: [a, b, c], size: 4}\n"), &theme).unwrap();
        assert!(hard.notes.iter().any(|n| n.contains("cannot match")), "{:?}", hard.notes);
    }

    #[test]
    fn no_sizes_draws_the_classic_symmetric_venn() {
        let s = scene("diagram_type: venn\nsets: [Design, Engineering, Product]\noverlaps: [{sets: [Design, Engineering, Product], label: Shipped}]\n");
        let c = circles(&s);
        assert!(c.iter().all(|k| (k.r - c[0].r).abs() < 1e-9), "equal circles");
        let d = |i: usize, j: usize| (c[i].cx - c[j].cx).hypot(c[i].cy - c[j].cy);
        assert!((d(0, 1) - d(0, 2)).abs() < 1e-9 && (d(1, 2) - d(0, 1)).abs() < 1e-9, "centres on an equilateral triangle");
        assert!(s.items.iter().any(|i| matches!(&i.shape, Shape::Text(t) if t.text == "Shipped")));
    }

    #[test]
    fn every_circle_is_outlined_at_3_to_1_over_every_fill() {
        let yaml = "diagram_type: venn\nsets: [{id: a, size: 96}, {id: b, size: 71}, {id: c, size: 38}]\noverlaps: [{sets: [a, b], size: 44}, {sets: [b, c], size: 19}, {sets: [a, c], size: 23}, {sets: [a, b, c], size: 14}]\n";
        for name in ["light", "dark", "classic", "mono-light", "mono-dark"] {
            let theme = Theme::builtin(name).unwrap();
            let s = crate::layout(&payload(yaml), &theme).unwrap();
            let marks: Vec<(usize, &Circle)> = s.items.iter().enumerate().filter_map(|(k, i)| match &i.shape {
                Shape::Circle(c) => Some((k, c)),
                _ => None,
            }).collect();
            let fills: Vec<&(usize, &Circle)> = marks.iter().filter(|(_, c)| c.fill.is_some()).collect();
            let outlines: Vec<&(usize, &Circle)> = marks.iter().filter(|(_, c)| c.stroke.is_some()).collect();
            assert_eq!((fills.len(), outlines.len()), (3, 3), "{name}");
            for (i, ((_, f), (k, o))) in fills.iter().zip(&outlines).enumerate() {
                assert_eq!(f.fill.as_deref(), Some(with_alpha(&theme.chart.palette[i], theme.chart.venn.opacity).as_str()), "{name}: a translucent palette fill");
                assert_eq!((o.cx, o.cy, o.r), (f.cx, f.cy, f.r), "{name}: the outline is its circle's");
                let stroke = o.stroke.as_ref().unwrap();
                assert!(crate::chrome::contrast(&stroke.color, &theme.canvas.background) >= 3.0, "{name}: set {i}'s outline {} on {}", stroke.color, theme.canvas.background);
                assert!(fills.iter().all(|(fk, _)| fk < k), "{name}: set {i}'s outline comes after every fill");
            }
            // In a theme that hatches, no two outlines look alike.
            if theme.chart.hatch {
                let looks: Vec<(String, Option<String>)> = outlines.iter().map(|(_, o)| o.stroke.as_ref().map(|s| (s.color.clone(), s.dash.clone())).unwrap()).collect();
                assert!(looks.iter().enumerate().all(|(i, a)| looks[i + 1..].iter().all(|b| a != b)), "{name}: {looks:?}");
            }
        }
    }

    fn text_box(t: &crate::scene::Text) -> Box4 {
        (t.left(), t.top(), t.left() + t.width, t.top() + t.height)
    }

    #[test]
    fn set_names_stay_outside_every_circle_and_region_labels_inside_theirs() {
        let s = scene("diagram_type: venn\nsets: [{id: fe, label: Frontend, size: 96}, {id: be, label: Backend, size: 71}, {id: ops, label: DevOps, size: 38}]\noverlaps:\n  - {sets: [fe, be], size: 44, label: Full-stack}\n  - {sets: [be, ops], size: 19}\n  - {sets: [fe, ops], size: 23, label: Platform}\n  - {sets: [fe, be, ops], size: 14, label: Generalists}\n");
        let c: Vec<Disc> = circles(&s).iter().map(|k| Disc { x: k.cx, y: k.cy, r: k.r }).collect();
        let texts: Vec<&crate::scene::Text> = s.items.iter().filter_map(|i| match &i.shape {
            Shape::Text(t) if i.role == Role::Label => Some(t),
            _ => None,
        }).collect();
        for name in ["Frontend", "Backend", "DevOps"] {
            let t = texts.iter().find(|t| t.text == name).unwrap();
            let b = text_box(t);
            assert!(c.iter().all(|d| far_near(b, (d.x, d.y)).1 >= d.r), "{name} crosses a circle");
        }
        // A region counts only its own items: a pair without the triple, a set without
        // its overlaps.
        // (`Platform`, 9 in a thin sliver, is too wide for it and stands outside on a leader.)
        for (label, mask) in [("Full-stack", 0b011u8), ("30", 0b011), ("Generalists", 0b111), ("14", 0b111), ("43", 0b001)] {
            let t = texts.iter().find(|t| t.text == label).unwrap();
            let b = text_box(t);
            let centre = ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0);
            assert!(margin(&c, mask, centre, b.2 - b.0, b.3 - b.1) >= 0.0, "{label} leaves its region");
        }
        let platform = text_box(texts.iter().find(|t| t.text == "Platform").unwrap());
        assert!(c.iter().all(|d| far_near(platform, (d.x, d.y)).1 >= d.r), "Platform stands clear of every circle");
        assert!(s.items.iter().any(|i| i.role == Role::Label && matches!(i.shape, Shape::Line(_))), "on a leader");
    }

    #[test]
    fn a_region_too_small_for_its_label_takes_a_leader() {
        let s = scene("diagram_type: venn\nsets: [{id: a, label: Readers, size: 400}, {id: b, label: Writers, size: 300}]\noverlaps: [{sets: [a, b], size: 2, label: Both reviewers and authors}]\n");
        let leaders: Vec<&Line> = s.items.iter().filter_map(|i| match &i.shape {
            Shape::Line(l) if i.role == Role::Label => Some(l),
            _ => None,
        }).collect();
        assert_eq!(leaders.len(), 1, "one leader to the sliver");
        let c: Vec<Disc> = circles(&s).iter().map(|k| Disc { x: k.cx, y: k.cy, r: k.r }).collect();
        assert!(c.iter().all(|d| d.depth((leaders[0].x1, leaders[0].y1)) > 0.0), "the leader starts in the shared region");
    }

    #[test]
    fn four_sets_are_refused_with_the_reason_and_an_alternative() {
        let i = issues(&payload("diagram_type: venn\nsets: [a, b, c, d]\n"));
        assert_eq!(i[0].path, "sets");
        assert!(i[0].message.contains("unsolved") && i[0].hint.as_deref().is_some_and(|h| h.contains("UpSet")), "{i:?}");
    }

    #[test]
    fn an_overlap_larger_than_a_set_or_naming_an_unknown_one_is_refused() {
        let e = errors("diagram_type: venn\nsets: [{id: fe, size: 12}, {id: be, size: 15}]\noverlaps: [{sets: [fe, be], size: 13}]\n");
        assert_eq!(e, [("overlaps[0].size".to_string(), "13 is larger than set `fe` (12)".to_string())]);
        let i = issues(&payload("diagram_type: venn\nsets: [{id: fe, size: 12}, {id: be, size: 15}]\noverlaps: [{sets: [fe, bee], size: 3}]\n"));
        assert_eq!(i[0].path, "overlaps[0].sets[1]");
        assert_eq!(i[0].hint.as_deref(), Some("did you mean `be`?"));
    }

    #[test]
    fn sizes_that_leave_a_region_below_zero_are_refused() {
        let e = errors("diagram_type: venn\nsets: [{id: a, size: 10}, {id: b, size: 20}, {id: c, size: 20}]\noverlaps: [{sets: [a, b], size: 8}, {sets: [a, c], size: 8}, {sets: [b, c], size: 1}, {sets: [a, b, c], size: 1}]\n");
        assert_eq!(e.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["sets[0].size"], "{e:?}");
        let e = errors("diagram_type: venn\nsets: [{id: a, size: 10}, {id: b, size: 20}]\noverlaps: [{sets: [a, b]}]\n");
        assert_eq!(e[0].0, "overlaps[0].size");
        let e = errors("diagram_type: venn\nsets: [{id: a, size: 10}, b]\n");
        assert_eq!(e[0].0, "sets[1].size");
    }
}
