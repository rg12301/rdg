//! Line and area charts over a time, number or category x axis.
//!
//! Lines are 2 px polylines through the points, straight between them and broken at a
//! gap (`null`); their value axis is made round and need not hold zero. Areas fill down
//! to zero, so theirs always does: unstacked at a wash of the series colour under a 2 px
//! top line, stacked opaque with a surface-coloured line between bands (`percent`
//! stacks each x to 100%). Up to four series are named at their right ends, placed apart
//! by isotonic regression with a leader when a name had to move; more, or names that
//! cannot fit the plot's height, take the legend. Gridlines run across only; a time or
//! number x axis has tick marks, a category axis only its labels.

use rdg_schema::chart::{ChartPayload, Labels, Orientation, Sort, Stack};

use crate::Issue;
use crate::axis::ValueAxis;
use crate::chrome::{Ctx, Header, LegendEntry, assemble};
use crate::format::Format;
use crate::labels::spread;
use crate::scale::{Band, Linear, tick_step, ticks};
use crate::scene::{Anchor, Baseline, Circle, Guide, GuideSeries, Item, Line, Name, Path, Polyline, Role, Scene, Seg, Shape, Stroke, with_alpha};
use crate::time;

/// How the x values read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum XKind {
    /// ISO dates (and bare four-digit years 1000–2999), in seconds.
    Time,
    Number,
    /// Anything else: the categories in order, evenly spaced.
    Category,
}

struct SeriesData {
    name: String,
    color: Option<String>,
    /// x in the axis's own unit (seconds, the number, the category index), ascending.
    xs: Vec<f64>,
    /// NaN is a gap.
    ys: Vec<f64>,
    /// The x as written, for names.
    texts: Vec<String>,
    /// No value was given here (a stack draws it as 0).
    gaps: Vec<bool>,
}

struct Data {
    kind: XKind,
    categories: Vec<String>,
    series: Vec<SeriesData>,
}

/// A date by the rule above: anything [`time::parse`] reads, except that a bare number
/// is a year only from 1000 to 2999 (so 4096 stays a number).
fn is_date(s: &str) -> bool {
    let s = s.trim();
    time::parse(s).is_some() && (s.contains('-') || s.parse::<u32>().is_ok_and(|y| (1000..=2999).contains(&y)))
}

fn x_kind(texts: &[&str]) -> XKind {
    if texts.is_empty() {
        XKind::Category
    } else if texts.iter().all(|t| is_date(t)) {
        XKind::Time
    } else if texts.iter().all(|t| t.trim().parse::<f64>().is_ok_and(f64::is_finite)) {
        XKind::Number
    } else {
        XKind::Category
    }
}

/// One raw point: x as written, y, and the YAML paths of both.
struct Raw {
    x: String,
    y: f64,
    x_path: String,
    y_path: String,
}

impl Data {
    /// The data and every problem with it; `stacked`: the area stacks.
    fn read(p: &ChartPayload, stacked: bool) -> (Data, Vec<Issue>) {
        let mut issues = Vec::new();
        let mut categories = p.categories.clone();
        // (name, colour, points, uses points)
        let mut raw: Vec<(String, Option<String>, Vec<Raw>, bool)> = Vec::new();
        if let Some(map) = &p.data {
            if !p.series.is_empty() {
                issues.push(Issue::error("data", "give either `data` or `series`, not both"));
            }
            if !p.categories.is_empty() {
                issues.push(Issue::error("categories", "`data` names its own categories; drop `categories`"));
            }
            categories.clear();
            let mut pts = Vec::new();
            for (k, v) in map {
                let Some(key) = k.as_str().map(str::to_string).or_else(|| k.as_f64().map(|n| n.to_string())) else {
                    issues.push(Issue::error("data", "every key of `data` is an x value (a label, number or date)"));
                    continue;
                };
                let y = match v {
                    serde_yaml::Value::Null => f64::NAN,
                    v => v.as_f64().unwrap_or_else(|| {
                        issues.push(Issue::error(&format!("data.{key}"), "expected a number (or null for a gap)"));
                        0.0
                    }),
                };
                pts.push(Raw { x: key.clone(), y, x_path: "data".into(), y_path: format!("data.{key}") });
                categories.push(key);
            }
            raw.push((String::new(), None, pts, false));
        } else if p.series.is_empty() {
            issues.push(Issue::error("series", "a line chart needs `series` (with `values` per category, or `points`), or `data` (x: value)"));
        }
        for (i, s) in p.series.iter().enumerate() {
            let path = format!("series[{i}]");
            let uses_points = !s.points.is_empty();
            if uses_points && !s.values.is_empty() {
                issues.push(Issue::error(&path, "give `values` (one per category) or `points` ([x, y] pairs), not both"));
            } else if !uses_points && s.values.is_empty() {
                issues.push(Issue::error(&path, "a series needs `values` (one per category) or `points` ([x, y] pairs)"));
            } else if !uses_points && p.categories.is_empty() {
                issues.push(Issue::error("categories", &format!("`{path}.values` needs `categories`: one x per value (or give the series `points`)")));
            } else if !uses_points && s.values.len() != p.categories.len() {
                issues.push(Issue::error(&format!("{path}.values"), &format!("{} value(s) for {} categories", s.values.len(), p.categories.len())));
            }
            if s.name.is_empty() && p.series.len() > 1 {
                issues.push(Issue::warning(&format!("{path}.name"), "a series without a name has no end label or legend entry"));
            }
            let pts = if uses_points {
                s.points.iter().enumerate().map(|(j, q)| Raw { x: q.x.clone(), y: q.y, x_path: format!("{path}.points[{j}][0]"), y_path: format!("{path}.points[{j}][1]") }).collect()
            } else {
                p.categories.iter().zip(&s.values).enumerate().map(|(j, (x, y))| Raw { x: x.clone(), y: *y, x_path: format!("categories[{j}]"), y_path: format!("{path}.values[{j}]") }).collect()
            };
            raw.push((s.name.clone(), s.color.clone(), pts, uses_points));
        }

        let texts: Vec<&str> = categories.iter().map(String::as_str).chain(raw.iter().filter(|r| r.3).flat_map(|r| r.2.iter().map(|q| q.x.as_str()))).collect();
        let kind = x_kind(&texts);
        if kind == XKind::Category {
            // Name the first x that is neither a number nor a date (or the first, when the
            // mix of the two is the problem).
            let point_xs = || raw.iter().filter(|r| r.3).flat_map(|r| &r.2);
            let odd = point_xs().find(|q| !is_date(&q.x) && q.x.trim().parse::<f64>().is_err());
            if let Some(q) = odd.or_else(|| point_xs().next()) {
                issues.push(Issue { error: true, path: q.x_path.clone(), message: format!("`{}`: the points' x values must all be numbers or all be ISO dates", q.x), hint: Some("write dates as YYYY, YYYY-MM, YYYY-MM-DD or YYYY-MM-DDTHH:MM, or give `values` per category".into()) });
            }
        }
        let x_of = |s: &str| match kind {
            XKind::Time => time::parse(s).map_or(0.0, |t| t as f64),
            XKind::Number => s.trim().parse().unwrap_or(0.0),
            XKind::Category => categories.iter().position(|c| c == s).unwrap_or(0) as f64,
        };
        if kind != XKind::Category {
            for (j, c) in categories.iter().enumerate() {
                if categories[..j].iter().any(|d| x_of(d) == x_of(c)) {
                    issues.push(Issue::error(&format!("categories[{j}]"), &format!("`{c}` is the same x as an earlier category")));
                }
            }
        }

        let mut series = Vec::new();
        for (i, (name, color, pts, uses_points)) in raw.into_iter().enumerate() {
            let mut pts: Vec<(f64, Raw)> = if uses_points || kind != XKind::Category {
                pts.into_iter().map(|q| (x_of(&q.x), q)).collect()
            } else {
                pts.into_iter().enumerate().map(|(j, q)| (j as f64, q)).collect()
            };
            pts.sort_by(|a, b| a.0.total_cmp(&b.0));
            for w in pts.windows(2).filter(|w| uses_points && w[0].0 == w[1].0) {
                issues.push(Issue::error(&w[1].1.x_path, &format!("two points at x = {}", w[1].1.x)));
            }
            let gaps = pts.iter().map(|(_, q)| q.y.is_nan()).collect();
            for (_, q) in &mut pts {
                if q.y.is_infinite() {
                    issues.push(Issue::error(&q.y_path, &format!("`{}` is not a finite number", q.y)));
                } else if stacked && q.y < 0.0 {
                    issues.push(Issue::error(&q.y_path, "stacked areas add up shares: values must be 0 or more"));
                } else if stacked && q.y.is_nan() {
                    issues.push(Issue::warning(&q.y_path, "a gap in a stack counts as 0"));
                    q.y = 0.0;
                }
            }
            if !pts.is_empty() && pts.iter().all(|(_, q)| q.y.is_nan()) {
                issues.push(Issue::warning(&format!("series[{i}]"), "every value is a gap: the series draws nothing"));
            }
            series.push(SeriesData { name, color, xs: pts.iter().map(|(x, _)| *x).collect(), ys: pts.iter().map(|(_, q)| q.y).collect(), texts: pts.into_iter().map(|(_, q)| q.x).collect(), gaps });
        }
        if stacked {
            if let Some(i) = series.iter().position(|s| s.xs != series[0].xs) {
                issues.push(Issue::error(&format!("series[{i}]"), "a stacked area needs every series at the same x values"));
            }
        }
        (Data { kind, categories, series }, issues)
    }

    /// The lowest and highest defined y.
    fn y_extent(&self) -> Option<(f64, f64)> {
        let ys = self.series.iter().flat_map(|s| &s.ys).filter(|y| !y.is_nan());
        ys.fold(None, |acc, &y| Some(acc.map_or((y, y), |(lo, hi): (f64, f64)| (lo.min(y), hi.max(y)))))
    }
}

/// Every problem with a line or area payload; `palette` is the theme's series limit.
pub(crate) fn issues(p: &ChartPayload, palette: usize, area: bool) -> Vec<Issue> {
    let stacked = area && p.stack != Stack::None;
    let (data, mut issues) = Data::read(p, stacked);
    let kind = if area { "area" } else { "line" };
    if data.series.len() > palette {
        issues.push(Issue {
            error: true,
            path: "series".into(),
            message: format!("{} series, but the theme's palette has {palette} colours", data.series.len()),
            hint: Some(format!("keep the {} that matter and fold the rest into one \"Other\" series", palette - 1)),
        });
    }
    if !area && p.stack != Stack::None {
        issues.push(Issue { error: true, path: "stack".into(), message: "a line chart does not stack".into(), hint: Some("use `diagram_type: area` to stack series".into()) });
    }
    for (i, s) in p.series.iter().enumerate() {
        for (j, q) in s.points.iter().enumerate() {
            for (f, set) in [("label", q.label.is_some()), ("size", q.size.is_some()), ("color", q.color.is_some())] {
                if set {
                    issues.push(Issue::error(&format!("series[{i}].points[{j}].{f}"), &format!("`{f}` is a scatter point field; a {kind} chart's point is its x and y")));
                }
            }
        }
    }
    if p.orientation == Some(Orientation::Horizontal) {
        issues.push(Issue::error("direction", &format!("a {kind} chart runs along x; only bar charts turn (`direction: lr`)")));
    }
    if p.sort.is_some_and(|s| s != Sort::None) {
        issues.push(Issue::error("sort", &format!("a {kind} chart keeps its x order; `sort` is for bar charts")));
    }
    if p.labels == Labels::On {
        issues.push(Issue::warning("labels", &format!("a {kind} chart names series at their ends, not values; `labels` is ignored")));
    }
    if let Some(x) = &p.x {
        for (field, set) in [("min", x.min.is_some()), ("max", x.max.is_some()), ("format", x.format.is_some())] {
            if set {
                issues.push(Issue::error(&format!("x.{field}"), "the x axis takes a title only: it spans the data"));
            }
        }
    }
    let Some(y) = &p.y else { return issues };
    if p.stack == Stack::Percent && area && (y.min.is_some() || y.max.is_some()) {
        issues.push(Issue::warning("y", "a percent stack always runs from 0% to 100%; `y.min` and `y.max` are ignored"));
        return issues;
    }
    let (lo, hi) = if issues.iter().any(|i| i.error) { (0.0, 0.0) } else { extent(&data, area, p.stack).0 };
    let cuts = |v: f64, reach: f64| format!("{v} cuts off values that reach {reach}");
    if let Some(min) = y.min {
        if area && min > 0.0 {
            issues.push(Issue::error("y.min", &format!("an area fills down to zero: the value axis must include 0 (min is {min})")));
        } else if min > lo {
            issues.push(Issue::error("y.min", &cuts(min, lo)));
        }
    }
    if let Some(max) = y.max {
        if area && max < 0.0 {
            issues.push(Issue::error("y.max", &format!("an area fills up to zero: the value axis must include 0 (max is {max})")));
        } else if max < hi {
            issues.push(Issue::error("y.max", &cuts(max, hi)));
        }
    }
    if let (Some(min), Some(max)) = (y.min, y.max) {
        if min >= max {
            issues.push(Issue::error("y", &format!("min ({min}) must be below max ({max})")));
        }
    }
    issues
}

/// A stacked series' band: its lower and upper value at each x.
type Layer = (Vec<f64>, Vec<f64>);

/// The value extent to show and the stacked bands (one per series) when the area
/// stacks. Areas hold zero; a line of one value shows zero too.
fn extent(data: &Data, area: bool, stack: Stack) -> ((f64, f64), Option<Vec<Layer>>) {
    if !area || stack == Stack::None {
        let (lo, hi) = data.y_extent().unwrap_or((0.0, 1.0));
        let (lo, hi) = if area || lo == hi { (lo.min(0.0), hi.max(0.0)) } else { (lo, hi) };
        return ((lo, hi), None);
    }
    let n = data.series.first().map_or(0, |s| s.ys.len());
    let totals: Vec<f64> = (0..n).map(|i| data.series.iter().map(|s| s.ys[i]).sum()).collect();
    let mut acc = vec![0.0; n];
    let bands = data
        .series
        .iter()
        .map(|s| {
            let lower = acc.clone();
            for (i, a) in acc.iter_mut().enumerate() {
                *a += if stack == Stack::Percent { if totals[i] > 0.0 { s.ys[i] / totals[i] } else { 0.0 } } else { s.ys[i] };
            }
            (lower, acc.clone())
        })
        .collect();
    let top = if stack == Stack::Percent { 1.0 } else { acc.iter().fold(0.0, |m: f64, v| m.max(*v)) };
    ((0.0, top), Some(bands))
}

/// Whether labels of `widths` centred at `xs` (ascending) stand at least `gap` apart.
fn fit(xs: &[f64], widths: &[f64], gap: f64) -> bool {
    xs.windows(2).zip(widths.windows(2)).all(|(x, w)| x[0] + w[0] / 2.0 + gap <= x[1] - w[1] / 2.0)
}

/// The x scale over `domain` and its tick positions (px) and labels: about one per
/// `tick_spacing_x`, fewer while neighbours would touch; a category axis labels every
/// category, or every k-th. A time axis runs from the first datum to the last. When its
/// data starts just past a tick ([`time::just_past_tick`]), the third value names the
/// period it starts in, for the plot's left edge, unless that would touch the first tick's.
fn x_axis(data: &Data, domain: (f64, f64), points: &Band, ctx: &Ctx, pw: f64) -> (Linear, Vec<(f64, String)>, Option<String>) {
    let ax = &ctx.theme.chart.axis;
    let width = |s: &String| ctx.text_width(s, ax.label_size);
    let fits = |t: &[(f64, String)]| fit(&t.iter().map(|t| t.0).collect::<Vec<_>>(), &t.iter().map(|t| width(&t.1)).collect::<Vec<_>>(), ax.label_gap);
    let (d0, d1) = domain;
    if data.kind == XKind::Category {
        let all: Vec<(f64, String)> = data.categories.iter().enumerate().map(|(i, c)| (points.at(i), c.clone())).collect();
        let t = (1..=all.len().max(1)).map(|k| all.iter().step_by(k).cloned().collect::<Vec<_>>()).find(|t| fits(t)).unwrap_or_default();
        return (Linear { domain, range: (0.0, pw) }, t, None);
    }
    let finest = time::precision(&data.series.iter().flat_map(|s| s.xs.iter().map(|&x| x as i64)).collect::<Vec<_>>());
    let scale = Linear { domain, range: (0.0, pw) };
    let mut count = (pw / ax.tick_spacing_x).max(2.0);
    loop {
        let t: Vec<(f64, String)> = if data.kind == XKind::Time {
            let start = d0 as i64;
            let iv = time::interval(start, d1 as i64, count, finest);
            let ts = time::ticks_of(start, d1 as i64, iv);
            let labelled = |ts: &[i64]| ts.iter().map(|&t| scale.map(t as f64)).zip(time::tick_labels(ts, iv.unit)).collect::<Vec<_>>();
            if time::just_past_tick(start, iv) {
                let mut named = labelled(&[&[start], ts.as_slice()].concat());
                if fits(&named) {
                    let (_, name) = named.remove(0);
                    return (scale, named, Some(name));
                }
            }
            labelled(&ts)
        } else {
            let vs = ticks(d0, d1, count);
            let f = Format::for_ticks(tick_step(d0, d1, count).abs(), d0.abs().max(d1.abs()), rdg_schema::chart::NumberFormat::Auto, false);
            vs.iter().map(|&v| (scale.map(v), f.format(v))).collect()
        };
        if fits(&t) || count <= 1.0 {
            return (scale, t, None);
        }
        count = (count * 0.75).max(1.0);
    }
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx, area: bool) -> Scene {
    // `crate::layout` refused any payload with errors.
    let stacked = area && p.stack != Stack::None;
    let (data, _) = Data::read(p, stacked);
    let c = &ctx.theme.chart;
    let (ax, ln, vl) = (&c.axis, &c.line, &c.value_label);
    let (pw, ph) = (c.plot.width, c.plot.height);
    let k = data.series.len();
    let surface = p.canvas.as_ref().and_then(|c| c.background.as_deref()).unwrap_or(&ctx.theme.canvas.background).to_string();
    let fills: Vec<String> = data.series.iter().enumerate().map(|(i, s)| s.color.clone().filter(|_| ctx.theme.custom_colors).unwrap_or_else(|| c.palette[i].clone())).collect();
    let mut notes = Vec::new();

    // --- Scales -------------------------------------------------------------------------
    let (value_extent, bands) = extent(&data, area, p.stack);
    let y = p.y.clone().unwrap_or_default();
    let axis = ValueAxis::new(value_extent, (ph / ax.tick_spacing_y).max(2.0), &y, p.stack == Stack::Percent && area, (ph, 0.0));
    let ypx = |v: f64| axis.scale.map(v);
    let xs = data.series.iter().flat_map(|s| s.xs.iter().copied());
    let (x0, x1) = xs.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
    let pad = if data.kind == XKind::Time { 86_400.0 } else { 1.0 };
    let points = Band::point(data.categories.len(), (0.0, pw), ln.point_padding);
    let (xscale, x_ticks, x_start) = x_axis(&data, if x0 < x1 { (x0, x1) } else { (x0 - pad, x0 + pad) }, &points, ctx, pw);
    let xpx = |x: f64| if data.kind == XKind::Category { points.at(x as usize) } else { xscale.map(x) };
    let value_fmt = axis.format.for_values(&data.series.iter().flat_map(|s| s.ys.iter().copied().filter(|y| !y.is_nan())).collect::<Vec<_>>());

    // Per series: each point's x px and the y px of its line (a band's top when stacked).
    let tops: Vec<Vec<(f64, f64)>> = data
        .series
        .iter()
        .enumerate()
        .map(|(s, sd)| sd.xs.iter().enumerate().map(|(i, &x)| (xpx(x), bands.as_ref().map_or(sd.ys[i], |b| b[s].1[i]))).map(|(x, v)| (x, if v.is_nan() { f64::NAN } else { ypx(v) })).collect())
        .collect();
    // Runs of defined points between gaps.
    let runs = |pts: &[(f64, f64)]| -> Vec<Vec<(f64, f64)>> { pts.split(|p| p.1.is_nan()).filter(|r| !r.is_empty()).map(<[_]>::to_vec).collect() };

    let mut items: Vec<Item> = Vec::new();
    let item = |role, series, name: Option<Name>, shape| Item { role, series, name, datum: None, shape };
    let grid = Stroke { color: c.grid.color.clone(), width: c.grid.width, dash: None };
    let axis_stroke = Stroke { color: ax.color.clone(), width: ax.width, dash: None };
    let (d0, d1) = axis.scale.domain;
    let zero_line = d0.min(d1) <= 0.0 && d0.max(d1) >= 0.0;
    for &t in axis.ticks.iter().filter(|t| !(zero_line && **t == 0.0)) {
        items.push(item(Role::Grid, None, None, axis.rule(ctx, t, pw, &grid)));
    }

    // --- Areas --------------------------------------------------------------------------
    if area {
        let zero = ypx(0.0);
        for (s, sd) in data.series.iter().enumerate() {
            let shapes: Vec<Vec<Seg>> = match &bands {
                Some(b) => {
                    let lower = sd.xs.iter().zip(&b[s].0).map(|(&x, &v)| (xpx(x), ypx(v))).rev();
                    let mut segs: Vec<Seg> = tops[s].iter().enumerate().map(|(i, &(x, y))| if i == 0 { Seg::Move(x, y) } else { Seg::Line(x, y) }).collect();
                    segs.extend(lower.map(|(x, y)| Seg::Line(x, y)));
                    vec![segs]
                }
                None => runs(&tops[s])
                    .into_iter()
                    .filter(|r| r.len() > 1)
                    .map(|r| {
                        let (first, last) = (r[0].0, r[r.len() - 1].0);
                        let mut segs = vec![Seg::Move(first, zero)];
                        segs.extend(r.iter().map(|&(x, y)| Seg::Line(x, y)));
                        segs.push(Seg::Line(last, zero));
                        segs
                    })
                    .collect(),
            };
            let fill = if stacked { fills[s].clone() } else { with_alpha(&fills[s], ln.area_opacity) };
            for mut segs in shapes {
                segs.push(Seg::Close);
                items.push(item(Role::Mark, Some(s), Some(sd.name.clone().into()), Shape::Path(Path { segs, fill: Some(fill.clone()), stroke: None })).of(s));
            }
        }
        if stacked {
            for (s, top) in tops.iter().enumerate().take(k.saturating_sub(1)) {
                items.push(item(Role::Mark, Some(s), None, Shape::Polyline(Polyline { points: top.clone(), stroke: Stroke { color: surface.clone(), width: ln.gap, dash: None } })).of(s));
            }
        }
    }
    if zero_line {
        items.push(item(Role::Axis, None, None, axis.rule(ctx, 0.0, pw, &axis_stroke)));
    }

    // --- Lines --------------------------------------------------------------------------
    if !stacked {
        for (s, sd) in data.series.iter().enumerate() {
            for run in runs(&tops[s]).into_iter().filter(|r| r.len() > 1) {
                items.push(item(Role::Mark, Some(s), Some(sd.name.clone().into()), Shape::Polyline(Polyline { points: run, stroke: Stroke { color: fills[s].clone(), width: ln.width, dash: None } })).of(s));
            }
        }
    }

    let markers = match p.markers {
        Labels::On => true,
        Labels::Off => false,
        Labels::Auto => data.series.iter().all(|s| s.xs.len() <= ln.max_markers),
    };

    // --- End labels or legend -----------------------------------------------------------
    let lh = ctx.line_height(vl.size);
    let gap = lh + 2.0;
    // Where each series ends: its last defined point, and the y its name aims at (the
    // middle of its band when stacked).
    let ends: Vec<Option<(f64, f64, f64)>> = (0..k)
        .map(|s| {
            let i = tops[s].iter().rposition(|p| !p.1.is_nan())?;
            let (x, y) = tops[s][i];
            Some((x, y, bands.as_ref().map_or(y, |b| (y + ypx(b[s].0[i])) / 2.0)))
        })
        .collect();
    let wants_labels = k >= 2 && k <= ln.end_labels && p.legend != Some(true) && data.series.iter().all(|s| !s.name.is_empty());
    let room = (k.saturating_sub(1)) as f64 * gap <= ph;
    let end_labels = wants_labels && room && ends.iter().all(Option::is_some);
    if wants_labels && !room {
        notes.push("the series names do not fit beside the line ends, so a legend names them".to_string());
    }
    let mut leaders = Vec::new();
    let mut labels = Vec::new();
    if end_labels {
        let mut order: Vec<usize> = (0..k).collect();
        let target = |s: usize| ends[s].map_or(0.0, |e| e.2);
        order.sort_by(|&a, &b| target(a).total_cmp(&target(b)));
        let wanted: Vec<f64> = order.iter().map(|&s| target(s)).collect();
        // The x axis's last position: names stand a gap right of it.
        let x_end = tops.iter().filter_map(|t| t.last()).fold(0.0, |m: f64, p| m.max(p.0));
        // Clear of the last markers, when they show.
        let kx = x_end + ln.end_gap + if markers { ln.marker_radius + ln.marker_ring } else { 0.0 };
        for (&s, pos) in order.iter().zip(spread(&wanted, gap, 0.0, ph)) {
            let Some((x, y, aim)) = ends[s] else { continue };
            if (pos - aim).abs() > lh / 2.0 || x < x_end - 0.5 {
                let from = if stacked { (x, aim) } else { (x, y) };
                leaders.push(item(Role::Label, Some(s), None, Shape::Line(Line { x1: from.0, y1: from.1, x2: kx, y2: pos, stroke: Stroke { color: fills[s].clone(), width: ln.leader_width, dash: None } })).of(s));
            }
            let key = Shape::Line(Line { x1: kx, y1: pos, x2: kx + ln.key_length, y2: pos, stroke: Stroke { color: fills[s].clone(), width: ln.width, dash: None } });
            labels.push(item(Role::Label, Some(s), None, key).of(s));
            let text = ctx.text(kx + ln.key_length + ln.key_gap, pos, &data.series[s].name, Anchor::Start, Baseline::Middle, vl.size, false, &vl.color);
            labels.push(item(Role::Label, Some(s), None, text).of(s));
        }
    }
    items.extend(leaders);

    // --- Markers ------------------------------------------------------------------------
    let mut marks = k..;
    // A point's value as shown: a percent stack's is its share.
    let shown = |s: usize, i: usize| {
        value_fmt.format(match (&bands, p.stack) {
            (Some(b), Stack::Percent) => b[s].1[i] - b[s].0[i],
            _ => data.series[s].ys[i],
        })
    };
    for (s, sd) in data.series.iter().enumerate() {
        let pts = &tops[s];
        for (i, &(x, y)) in pts.iter().enumerate() {
            let alone = !y.is_nan() && (i == 0 || pts[i - 1].1.is_nan()) && pts.get(i + 1).is_none_or(|q| q.1.is_nan());
            if y.is_nan() || !(markers || alone) {
                continue;
            }
            let x_text = if data.kind == XKind::Category { &data.categories[sd.xs[i] as usize] } else { &sd.texts[i] };
            let who = if sd.name.is_empty() { x_text.clone() } else { format!("{} · {x_text}", sd.name) };
            let name = Name::new(&who, ": ", &shown(s, i));
            let ring = Stroke { color: surface.clone(), width: ln.marker_ring, dash: None };
            items.push(item(Role::Mark, Some(s), Some(name), Shape::Circle(Circle { cx: x, cy: y, r: ln.marker_radius, fill: Some(fills[s].clone()), stroke: Some(ring) })).of(marks.next().expect("endless")));
        }
    }
    items.extend(labels);

    // --- Axes ---------------------------------------------------------------------------
    for &t in &axis.ticks {
        items.push(axis.left_label(ctx, t));
    }
    let ticked = data.kind != XKind::Category;
    let label_top = ph + if ticked { ax.tick_length } else { 0.0 } + ax.label_gap;
    let x_text = |x: f64, text: &str| item(Role::Axis, None, None, ctx.text(x, label_top, text, Anchor::Middle, Baseline::Hanging, ax.label_size, false, &ax.label_color));
    // No tick mark: the period began before the data.
    items.extend(x_start.map(|text| x_text(0.0, &text)));
    for (x, text) in x_ticks {
        if ticked {
            items.push(item(Role::Axis, None, None, Shape::Line(Line { x1: x, y1: ph, x2: x, y2: ph + ax.tick_length, stroke: axis_stroke.clone() })));
        }
        items.push(x_text(x, &text));
    }
    if let Some(t) = y.title.as_deref() {
        items.push(axis.left_title(ctx, t));
    }
    if let Some(t) = p.x.as_ref().and_then(|x| x.title.as_deref()) {
        let top = label_top + ctx.line_height(ax.label_size) + ax.label_gap;
        items.push(item(Role::Axis, None, None, ctx.text(pw / 2.0, top, t, Anchor::Middle, Baseline::Hanging, ax.title_size, false, &ax.title_color)));
    }

    // --- Legend and frame ---------------------------------------------------------------
    let legend = if !end_labels && p.legend.unwrap_or(k >= 2) {
        (0..k).map(|s| LegendEntry { series: s, name: data.series[s].name.clone(), fill: fills[s].clone(), hatch: None, marker: None }).collect()
    } else {
        Vec::new()
    };
    let header = Header { title: p.title.as_deref(), description: p.description.as_deref(), legend };
    let canvas = p.canvas.as_ref();
    let total = |i: usize| value_fmt.format(data.series.iter().map(|s| s.ys[i]).sum());
    let mut guide = guide(&data, &tops, &fills, (pw, ph), xpx, shown, (stacked && p.stack != Stack::Percent).then_some(&total));
    // `assemble` moves the plot under the header, and its last item stays the last.
    let corner = |items: &[Item]| items.last().map_or((0.0, 0.0), |it| (it.shape.bounds().0, it.shape.bounds().1));
    let (x, y) = corner(&items);
    let mut scene = assemble(ctx, items, &header, canvas.and_then(|c| c.margin), canvas.and_then(|c| c.background.as_deref()), notes);
    let (moved_x, moved_y) = corner(&scene.items);
    guide.translate(moved_x - x, moved_y - y);
    scene.guide = Some(guide).filter(|g| !g.stops.is_empty());
    scene
}

/// What the guide reads at each x some series has a value at, in the plot's own px (its
/// width and height are `plot`).
/// `xpx` places an x; `shown` and `total` write a series' value and a stack's total at a
/// point (a stack's series share their x values).
fn guide(data: &Data, tops: &[Vec<(f64, f64)>], fills: &[String], plot: (f64, f64), xpx: impl Fn(f64) -> f64, shown: impl Fn(usize, usize) -> String, total: Option<&dyn Fn(usize) -> String>) -> Guide {
    let mut points: Vec<(f64, &str)> = data.series.iter().flat_map(|s| s.xs.iter().copied().zip(&s.texts).zip(&s.gaps).filter(|(_, gap)| !**gap).map(|((x, text), _)| (x, text.as_str()))).collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points.dedup_by_key(|p| p.0);
    let unit = time::precision(&points.iter().map(|p| p.0 as i64).collect::<Vec<_>>());
    let label = |x: f64, text: &str| match data.kind {
        XKind::Time => {
            let (own, context) = time::label_parts(x as i64, unit);
            time::join_label(&own, &context, unit)
        }
        XKind::Number => text.trim().to_string(),
        XKind::Category => text.to_string(),
    };
    let at = |sd: &SeriesData, x: f64| Some(sd.xs.partition_point(|&v| v < x)).filter(|&i| sd.xs.get(i) == Some(&x));
    let series = data.series.iter().enumerate().map(|(s, sd)| {
        let value = |x: f64| at(sd, x).filter(|&i| !sd.gaps[i]).map(|i| (tops[s][i].1, shown(s, i)));
        GuideSeries { name: sd.name.clone(), color: fills[s].clone(), values: points.iter().map(|p| value(p.0)).collect() }
    });
    Guide {
        plot: (0.0, 0.0, plot.0, plot.1),
        stops: points.iter().map(|&(x, text)| (xpx(x), label(x, text))).collect(),
        series: series.collect(),
        totals: total.map(|t| points.iter().filter_map(|p| at(&data.series[0], p.0)).map(t).collect()),
    }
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

    fn errors(yaml: &str) -> Vec<String> {
        let theme = Theme::builtin("light").unwrap();
        crate::validate(&ChartPayload::from_yaml(yaml).unwrap(), &theme).into_iter().filter(|i| i.error).map(|i| i.path).collect()
    }

    fn lines(s: &Scene) -> Vec<(usize, Vec<(f64, f64)>)> {
        s.items.iter().filter(|i| i.role == Role::Mark).filter_map(|i| match &i.shape {
            Shape::Polyline(p) if i.name.is_some() => Some((i.series.unwrap(), p.points.clone())),
            _ => None,
        }).collect()
    }

    #[test]
    fn the_guide_reads_each_series_at_every_x_where_it_is_drawn() {
        let s = scene("diagram_type: line\ntitle: T\nseries:\n  - {name: a, points: [[2026-01-01, 1500], [2026-02-01, null], [2026-03-01, 4], [2026-04-01, null]]}\n  - {name: b, points: [[2026-01-01, 7], [2026-02-01, 8]]}\n");
        let g = s.guide.as_ref().unwrap();
        assert_eq!(g.stops.iter().map(|s| s.1.as_str()).collect::<Vec<_>>(), ["Jan 2026", "Feb 2026", "Mar 2026"], "no stop where nothing has a value");
        let values = |s: usize| g.series[s].values.iter().map(|v| v.as_ref().map(|v| v.1.as_str())).collect::<Vec<_>>();
        assert_eq!(values(0), [Some("1,500"), None, Some("4")]);
        assert_eq!(values(1), [Some("7"), Some("8"), None]);
        assert_eq!(g.totals, None);
        // Its dots lie on the drawn markers, moved with the plot under the title.
        for (i, series) in g.series.iter().enumerate() {
            let dots: Vec<(f64, f64)> = s.items.iter().filter(|it| it.role == Role::Mark && it.series == Some(i)).filter_map(|it| match &it.shape { Shape::Circle(c) => Some((c.cx, c.cy)), _ => None }).collect();
            let read: Vec<(f64, f64)> = g.stops.iter().zip(&series.values).filter_map(|(stop, v)| Some((stop.0, v.as_ref()?.0))).collect();
            assert_eq!(dots.len(), 2);
            assert!(dots.iter().zip(&read).all(|(d, r)| (d.0 - r.0).abs() < 1e-6 && (d.1 - r.1).abs() < 1e-6), "{dots:?} {read:?}");
        }
        let (x, y, w, h) = g.plot;
        assert!(y > 40.0 && g.stops[0].0 >= x && g.stops[2].0 <= x + w && g.series[0].values[2].as_ref().unwrap().0 <= y + h, "{:?}", g.plot);
    }

    #[test]
    fn the_guide_of_a_stack_totals_values_and_of_a_percent_stack_shows_shares() {
        let chart = |stack: &str| scene(&format!("diagram_type: area\nstack: {stack}\ncategories: [q, r]\nseries: [{{name: a, values: [1, null]}}, {{name: b, values: [3, 4]}}]\n")).guide.unwrap();
        let values = |g: &Guide| g.series.iter().map(|s| s.values.iter().map(|v| v.as_ref().map(|v| v.1.clone())).collect::<Vec<_>>()).collect::<Vec<_>>();
        let text = |s: &str| Some(s.to_string());
        let stacked = chart("stacked");
        assert_eq!(values(&stacked), [[text("1"), None], [text("3"), text("4")]], "a gap is not a 0");
        assert_eq!(stacked.totals, Some(vec!["4".to_string(), "4".to_string()]));
        assert!(stacked.series[1].values[0].as_ref().unwrap().0 < stacked.series[0].values[0].as_ref().unwrap().0, "a band's top, not its value");
        let percent = chart("percent");
        assert_eq!(values(&percent), [[text("25%"), None], [text("75%"), text("100%")]]);
        assert_eq!(percent.totals, None);
        assert_eq!(chart("none").totals, None);
    }

    fn areas(s: &Scene) -> Vec<(usize, Path)> {
        s.items.iter().filter_map(|i| match &i.shape {
            Shape::Path(p) => Some((i.series.unwrap(), p.clone())),
            _ => None,
        }).collect()
    }

    fn baseline_y(s: &Scene) -> Option<f64> {
        s.items.iter().filter(|i| i.role == Role::Axis).find_map(|i| match &i.shape {
            Shape::Line(l) if l.y1 == l.y2 => Some(l.y1),
            _ => None,
        })
    }

    fn texts(s: &Scene, role: Role) -> Vec<Text> {
        s.items.iter().filter(|i| i.role == role).filter_map(|i| match &i.shape {
            Shape::Text(t) => Some(t.clone()),
            _ => None,
        }).collect()
    }

    #[test]
    fn a_null_breaks_the_line() {
        let s = scene("diagram_type: line\ncategories: [a, b, c, d, e]\nseries: [{name: x, values: [1, 2, null, 4, 5]}]\n");
        let runs = lines(&s);
        assert_eq!(runs.len(), 2, "two runs either side of the gap");
        assert_eq!((runs[0].1.len(), runs[1].1.len()), (2, 2));
        assert!(runs[0].1[1].0 < runs[1].1[0].0, "the gap's x is skipped");
        // A point alone between gaps still shows, as a marker.
        let s = scene("diagram_type: line\nmarkers: false\ncategories: [a, b, c, d, e]\nseries: [{name: x, values: [1, null, 3, null, 5]}]\n");
        assert!(lines(&s).is_empty());
        assert_eq!(s.items.iter().filter(|i| matches!(i.shape, Shape::Circle(_))).count(), 3);
    }

    #[test]
    fn a_line_need_not_hold_zero_but_an_area_must() {
        let yaml = "categories: [2026-01, 2026-02, 2026-03]\nseries: [{name: x, values: [520, 560, 610]}]\n";
        let line = scene(&format!("diagram_type: line\n{yaml}"));
        assert_eq!(baseline_y(&line), None, "no zero on a line's axis");
        let ticks: Vec<String> = texts(&line, Role::Axis).into_iter().map(|t| t.text).collect();
        assert!(ticks.contains(&"520".to_string()) && !ticks.contains(&"0".to_string()), "{ticks:?}");
        let area = scene(&format!("diagram_type: area\n{yaml}"));
        let zero = baseline_y(&area).expect("an area's axis holds zero");
        let (_, fill) = &areas(&area)[0];
        let (_, _, _, bottom) = fill.bounds().unwrap();
        assert!((bottom - zero).abs() < 1e-9, "the fill reaches down to zero");
        assert!(fill.fill.as_deref().unwrap().len() == 9, "unstacked areas are translucent");
        assert_eq!(errors(&format!("diagram_type: area\n{yaml}y: {{min: 100}}\n")), ["y.min"]);
        assert_eq!(errors(&format!("diagram_type: line\n{yaml}y: {{min: 530}}\n")), ["y.min"]);
        assert!(errors(&format!("diagram_type: line\n{yaml}y: {{min: 500}}\n")).is_empty());
    }

    #[test]
    fn stacked_bands_are_contiguous_and_percent_fills_the_plot() {
        let yaml = "diagram_type: area\nstack: stacked\ncategories: [a, b, c]\nseries: [{name: x, values: [1, 2, 3]}, {name: y, values: [2, 0, 1]}, {name: z, values: [1, 1, null]}]\n";
        let s = scene(yaml);
        let bands = areas(&s);
        assert_eq!(bands.len(), 3);
        let edge = |p: &Path, lower: bool| -> Vec<(f64, f64)> {
            let pts: Vec<(f64, f64)> = p.segs.iter().filter_map(|g| match *g {
                Seg::Move(x, y) | Seg::Line(x, y) => Some((x, y)),
                _ => None,
            }).collect();
            let (top, bottom) = pts.split_at(pts.len() / 2);
            if lower { bottom.iter().rev().copied().collect() } else { top.to_vec() }
        };
        for w in bands.windows(2) {
            assert_eq!(edge(&w[0].1, false), edge(&w[1].1, true), "each band starts where the one below ends");
            assert!(w[0].1.fill.as_deref().unwrap().len() == 7, "stacked bands are opaque");
        }
        let zero = baseline_y(&s).unwrap();
        assert!(edge(&bands[0].1, true).iter().all(|p| (p.1 - zero).abs() < 1e-9), "the first band sits on zero");
        // The gap line between bands is the surface colour.
        let theme = Theme::builtin("light").unwrap();
        let gaps = s.items.iter().filter(|i| matches!(&i.shape, Shape::Polyline(p) if p.stroke.color == theme.canvas.background)).count();
        assert_eq!(gaps, 2);
        let pct = scene(&yaml.replace("stacked", "percent"));
        let top = edge(&areas(&pct)[2].1, false);
        assert!(top.windows(2).all(|w| (w[0].1 - w[1].1).abs() < 1e-9), "every x stacks to 100%");
        assert!(texts(&pct, Role::Axis).iter().any(|t| t.text == "100%"));
    }

    #[test]
    fn end_labels_keep_their_order_apart_and_lead_back_when_moved() {
        let s = scene("diagram_type: line\ncategories: [a, b]\nseries: [{name: low, values: [1, 50]}, {name: mid, values: [2, 50.5]}, {name: high, values: [3, 51]}]\n");
        assert!(texts(&s, Role::Legend).is_empty(), "named at their ends instead of a legend");
        let labels = texts(&s, Role::Label);
        let ys: Vec<f64> = ["high", "mid", "low"].iter().map(|n| labels.iter().find(|t| t.text == *n).unwrap().y).collect();
        let gap = labels[0].height + 2.0;
        assert!(ys.windows(2).all(|w| w[1] - w[0] >= gap - 1e-9), "top to bottom by value, a line apart: {ys:?}");
        let leaders = s.items.iter().filter(|i| i.role == Role::Label && matches!(&i.shape, Shape::Line(l) if l.y1 != l.y2)).count();
        assert_eq!(leaders, 2, "the two names that moved lead back to their lines");
        // Five series take the legend.
        let many: String = (0..5).map(|i| format!("{{name: s{i}, values: [{i}, {i}]}}")).collect::<Vec<_>>().join(", ");
        let s = scene(&format!("diagram_type: line\ncategories: [a, b]\nseries: [{many}]\n"));
        assert!(texts(&s, Role::Label).is_empty());
        assert_eq!(texts(&s, Role::Legend).len(), 5);
    }

    #[test]
    fn a_time_axis_has_ticks_and_no_vertical_grid() {
        let s = scene("diagram_type: line\nseries: [{name: x, points: [[2024-01, 1], [2025-12, 2]]}]\n");
        let vertical = |role| s.items.iter().filter(|i| i.role == role).filter(|i| matches!(&i.shape, Shape::Line(l) if l.x1 == l.x2)).count();
        assert_eq!(vertical(Role::Grid), 0);
        assert_eq!(vertical(Role::Axis), 8, "a tick mark per quarter");
        let labels: Vec<String> = texts(&s, Role::Axis).into_iter().map(|t| t.text).collect();
        assert!(labels.contains(&"Jan 2024".to_string()) && labels.contains(&"Apr".to_string()) && labels.contains(&"Jan 2025".to_string()), "{labels:?}");
        // Markers: on up to 12 points a series.
        assert_eq!(s.items.iter().filter(|i| matches!(i.shape, Shape::Circle(_))).count(), 2);
    }

    #[test]
    fn a_time_axis_runs_from_its_first_point_to_its_last_and_names_the_first_month() {
        // Weekly from Monday 5 January: monthly ticks, and January is named at the plot's left edge.
        let s = scene("diagram_type: line\ncategories: [2026-01-05, 2026-01-12, 2026-01-19, 2026-01-26, 2026-02-02, 2026-02-09, 2026-02-16, 2026-02-23, 2026-03-02, 2026-03-09, 2026-03-16, 2026-03-23, 2026-03-30, 2026-04-06, 2026-04-13, 2026-04-20]\nseries: [{name: p50, values: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]}]\n");
        // The plot's right edge is where a gridline ends.
        let right = s.items.iter().filter(|i| i.role == Role::Grid).find_map(|i| match &i.shape {
            Shape::Line(l) if l.y1 == l.y2 => Some(l.x1.max(l.x2)),
            _ => None,
        }).unwrap();
        let left = right - Theme::builtin("light").unwrap().chart.plot.width;
        let labels = texts(&s, Role::Axis);
        let first = labels.iter().filter(|t| t.text.contains("2026")).min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        assert_eq!(first.text, "Jan 2026", "{:?}", labels.iter().map(|t| &t.text).collect::<Vec<_>>());
        let first_tick = s.items.iter().filter(|i| i.role == Role::Axis).filter_map(|i| match &i.shape {
            Shape::Line(l) if l.x1 == l.x2 => Some(l.x1),
            _ => None,
        }).fold(f64::INFINITY, f64::min);
        let line = &lines(&s)[0].1;
        assert!((line[0].0 - left).abs() < 1e-9 && (line.last().unwrap().0 - right).abs() < 1e-9, "no empty plot at either end: {line:?} in {left}..{right}");
        assert!((first.x - left).abs() < 1e-9, "January is named where the data starts");
        // The first tick mark is February's: 1 January is before the data.
        let feb = labels.iter().find(|t| t.text == "Feb").unwrap();
        assert!((first_tick - feb.x).abs() < 1e-9 && first_tick > left + 1.0);
    }

    #[test]
    fn a_first_period_with_no_room_for_its_name_leaves_the_year_to_the_first_tick() {
        // Daily from a Thursday: weekly ticks, the next Monday too close for both dates.
        let days: Vec<String> = (5..=31).map(|d| format!("2026-03-{d:02}")).chain((1..=26).map(|d| format!("2026-04-{d:02}"))).collect();
        let values = vec!["1"; days.len()].join(", ");
        let s = scene(&format!("diagram_type: line\ncategories: [{}]\nseries: [{{name: a, values: [{values}]}}]\n", days.join(", ")));
        let labels: Vec<String> = texts(&s, Role::Axis).into_iter().map(|t| t.text).filter(|t| t.contains("Mar")).collect();
        assert_eq!(labels, ["Mar 9, 2026", "Mar 16", "Mar 23", "Mar 30"]);
    }

    #[test]
    fn validation_names_the_field() {
        assert_eq!(errors("diagram_type: line\nseries: [{name: a, points: [[1, 2]]}, {name: b, points: [[Q1, 2]]}]\n"), ["series[1].points[0][0]"]);
        assert_eq!(errors("diagram_type: line\nstack: stacked\ncategories: [a]\nseries: [{name: a, values: [1]}]\n"), ["stack"]);
        assert_eq!(errors("diagram_type: area\nstack: stacked\nseries: [{name: a, points: [[1, 2], [2, 3]]}, {name: b, points: [[1, 2]]}]\n"), ["series[1]"]);
        assert_eq!(errors("diagram_type: line\ncategories: [a, b]\nseries: [{name: a, values: [1]}]\n"), ["series[0].values"]);
        assert_eq!(errors("diagram_type: line\nseries: [{name: a, points: [[1, 2], [1, 3]]}]\n"), ["series[0].points[1][0]"]);
        // Scatter and quadrant fields are refused, not dropped.
        assert_eq!(errors("diagram_type: line\ntrend: true\nx: {log: true}\nseries: [{name: a, points: [{x: 1, y: 2, label: a}, [2, 3]]}]\n"), ["series[0].points[0].label", "trend", "x.log"]);
        assert_eq!(errors("diagram_type: pie\ndata: {a: 1}\npoints: [[1, 2]]\n"), ["points"]);
        assert_eq!(errors("diagram_type: scatter\npoints: [[1, 2]]\nslices: [{label: a, value: 1}]\n"), ["slices"]);
        let nine: String = (0..9).map(|i| format!("{{name: s{i}, values: [1]}}")).collect::<Vec<_>>().join(", ");
        assert_eq!(errors(&format!("diagram_type: line\ncategories: [a]\nseries: [{nine}]\n")), ["series"]);
        // Four-digit whole numbers are years; 4096 is not.
        assert_eq!(x_kind(&["2024", "2025"]), XKind::Time);
        assert_eq!(x_kind(&["1024", "4096"]), XKind::Number);
        assert_eq!(x_kind(&["Q1", "2025"]), XKind::Category);
    }
}
