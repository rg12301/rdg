//! Histograms: raw numbers counted into bins on round edges.
//!
//! The bins are d3-array's `bin()`: about `bins` (default Sturges' rule,
//! `ceil(log₂ n) + 1`) on the d3 ticks of the data's niced extent, the top edge pushed
//! out one step when the largest value sits on it, so every bin is the same width and
//! half-open `[lo, hi)`; or `bin_width` wide, edges on its multiples. The x axis is
//! continuous, ticked and labelled on bin edges (every 1st, 2nd, 5th… so labels never
//! touch); the count axis is the bar chart's value axis from zero. Bars touch but for
//! the bar gap and round at their data end only.

use rdg_schema::chart::{ChartPayload, Labels, NumberFormat};

use crate::Issue;
use crate::axis::ValueAxis;
use crate::bar::zero_axis_issues;
use crate::chrome::{Ctx, Header, assemble};
use crate::format::Format;
use crate::scale::{Linear, nice, tick_increment, ticks};
use crate::scene::{Anchor, BASELINE, Baseline, Corners, Item, Line, Name, Rect, Role, Scene, Shape, Side, Stroke};

/// The most bins a histogram draws (a guard against a `bin_width` far finer than the data).
const MAX_BINS: usize = 200;

/// Bins: `edges` (one more than `counts`), each bin `[edges[i], edges[i + 1])`.
#[derive(Debug, PartialEq)]
struct Bins {
    edges: Vec<f64>,
    counts: Vec<usize>,
}

/// The values as numbers, and every problem with them.
fn read(p: &ChartPayload) -> (Vec<f64>, Vec<Issue>) {
    let mut issues = Vec::new();
    let [row] = p.values.as_slice() else {
        let msg = if p.values.is_empty() { "a histogram needs `values`: the raw numbers, one flat list" } else { "a histogram counts one flat list of numbers, not rows" };
        return (Vec::new(), vec![Issue::error("values", msg)]);
    };
    let mut values = Vec::new();
    for (i, v) in row.iter().enumerate() {
        match v {
            Some(v) if v.is_finite() => values.push(*v),
            Some(v) => issues.push(Issue::error(&format!("values[{i}]"), &format!("`{v}` is not a finite number"))),
            None => issues.push(Issue::error(&format!("values[{i}]"), "a histogram counts numbers; drop the null")),
        }
    }
    if row.is_empty() {
        issues.push(Issue::error("values", "a histogram needs at least one number"));
    }
    (values, issues)
}

/// d3-array `thresholdSturges`: `ceil(log₂ n) + 1` bins.
fn sturges(n: usize) -> usize {
    ((n as f64).log2().ceil() as usize + 1).max(1)
}

/// `values` (not empty) binned by `bins` (about that many, d3-array's `bin()`) or
/// `width`; `None` when `width` would make more than [`MAX_BINS`].
fn bin(values: &[f64], bins: Option<usize>, width: Option<f64>) -> Option<Bins> {
    let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let edges = match width {
        Some(w) => {
            // A width whose reciprocal is whole (0.1, 0.25) divides by it, so its edges
            // are the doubles nearest k / 10, as d3's ticks are.
            let inv = 1.0 / w;
            let r = inv.round();
            let reciprocal = r >= 1.0 && (inv - r).abs() <= 1e-9 * r;
            let (k0, k1) = if reciprocal { ((lo * r).floor(), (hi * r).floor() + 1.0) } else { ((lo / w).floor(), (hi / w).floor() + 1.0) };
            if k1 - k0 > MAX_BINS as f64 {
                return None;
            }
            (0..=(k1 - k0) as usize).map(|i| if reciprocal { (k0 + i as f64) / r } else { (k0 + i as f64) * w }).collect()
        }
        None if lo == hi => vec![lo.floor(), lo.floor() + 1.0],
        None => {
            let count = bins.unwrap_or_else(|| sturges(values.len())) as f64;
            let (x0, mut x1) = nice((lo, hi), count);
            let mut tz = ticks(x0, x1, count);
            if tz.last().is_some_and(|&t| t >= x1) {
                if hi >= x1 {
                    let step = tick_increment(x0, x1, count);
                    if step > 0.0 {
                        x1 = ((x1 / step).floor() + 1.0) * step;
                    } else if step < 0.0 {
                        x1 = ((x1 * -step).ceil() + 1.0) / -step;
                    }
                } else {
                    tz.pop();
                }
            }
            tz.retain(|&t| t > x0 && t <= x1);
            std::iter::once(x0).chain(tz).chain(std::iter::once(x1)).collect::<Vec<f64>>()
        }
    };
    let inner = &edges[1..edges.len() - 1];
    let mut counts = vec![0; edges.len() - 1];
    for &v in values {
        counts[inner.partition_point(|&t| t <= v)] += 1;
    }
    Some(Bins { edges, counts })
}

/// Every problem with a histogram payload.
pub(crate) fn issues(p: &ChartPayload) -> Vec<Issue> {
    let mut issues = crate::not_for(
        "histogram",
        &[
            ("categories", !p.categories.is_empty()),
            ("series", !p.series.is_empty()),
            ("data", p.data.is_some()),
            ("slices", !p.slices.is_empty()),
            ("root", p.root.is_some()),
            ("sections", !p.sections.is_empty()),
            ("tasks", !p.tasks.is_empty()),
            ("events", !p.events.is_empty()),
            ("links", !p.links.is_empty()),
            ("rows", !p.rows.is_empty()),
            ("columns", !p.columns.is_empty()),
            ("items", !p.items.is_empty()),
            ("people", !p.people.is_empty()),
            ("orientation", p.orientation.is_some()),
            ("sort", p.sort.is_some()),
        ],
    );
    let (values, read_issues) = read(p);
    issues.extend(read_issues);
    match (p.bins, p.bin_width) {
        (Some(_), Some(_)) => issues.push(Issue::error("bins", "give either `bins` (about how many) or `bin_width`, not both")),
        (Some(0), None) => issues.push(Issue::error("bins", "a histogram needs at least 1 bin")),
        (None, Some(w)) if !(w.is_finite() && w > 0.0) => issues.push(Issue::error("bin_width", "expected a number above 0")),
        _ => {}
    }
    if let Some(x) = &p.x {
        for (field, set) in [("min", x.min.is_some()), ("max", x.max.is_some())] {
            if set {
                issues.push(Issue::error(&format!("x.{field}"), "the bin edges come from the data; set `bins` or `bin_width` instead"));
            }
        }
    }
    if issues.iter().any(|i| i.error && !i.path.starts_with("x.")) || values.is_empty() {
        return issues;
    }
    let Some(bins) = bin(&values, p.bins, p.bin_width) else {
        let message = format!("bin_width {} makes more than {MAX_BINS} bins", p.bin_width.unwrap_or_default());
        issues.push(Issue { error: true, path: "bin_width".into(), message, hint: Some("use a wider bin, or `bins` for about how many".into()) });
        return issues;
    };
    if let Some(y) = &p.y {
        issues.extend(zero_axis_issues(y, (0.0, bins.counts.iter().copied().max().unwrap_or(0) as f64)));
    }
    issues
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    // `crate::layout` refused any payload with errors.
    let (values, _) = read(p);
    let bins = bin(&values, p.bins, p.bin_width).expect("validated: at most MAX_BINS bins");
    let c = &ctx.theme.chart;
    let (ax, bar) = (&c.axis, &c.bar);
    let (pw, ph) = (c.plot.width, c.plot.height);
    let n = bins.counts.len();
    let most = bins.counts.iter().copied().max().unwrap_or(0) as f64;

    // Counts are whole, so the axis never asks for more ticks than the largest count.
    let y = p.y.clone().unwrap_or_default();
    let count = (ph / ax.tick_spacing_y).min(most).max(1.0);
    let axis = ValueAxis::new((0.0, most), count, &y, false, (ph, 0.0));
    let (first, last) = (bins.edges[0], bins.edges[n]);
    let xs = Linear { domain: (first, last), range: (0.0, pw) };
    let step = (last - first) / n as f64;

    let mut items: Vec<Item> = Vec::new();
    let item = |role, shape| Item { role, series: None, name: None, datum: None, shape };
    let grid = Stroke { color: c.grid.color.clone(), width: c.grid.width, dash: None };
    let axis_stroke = Stroke { color: ax.color.clone(), width: ax.width, dash: None };
    for &t in axis.ticks.iter().filter(|t| **t != 0.0) {
        items.push(item(Role::Grid, axis.rule(ctx, t, pw, &grid)));
    }

    // --- Bars ---------------------------------------------------------------------------
    let x_mode = p.x.as_ref().and_then(|x| x.format).unwrap_or(NumberFormat::Auto);
    let edge_fmt = Format::for_ticks(step, first.abs().max(last.abs()), x_mode, false);
    let zero = axis.scale.map(0.0);
    let fill = c.palette[0].clone();
    let width = pw / n as f64 - bar.gap;
    for (i, &k) in bins.counts.iter().enumerate() {
        let h = zero - axis.scale.map(k as f64);
        if k == 0 || width <= 0.0 {
            continue;
        }
        let x = xs.map(bins.edges[i]) + bar.gap / 2.0;
        let r = bar.radius.min(width / 2.0).min(h);
        let name = Name::new(&format!("{}–{}", edge_fmt.format(bins.edges[i]), edge_fmt.format(bins.edges[i + 1])), ": ", &k.to_string());
        let rect = Rect { x, y: zero - h, w: width, h, fill: fill.clone(), corners: Corners::data_end(r, Side::Top), hatch: None };
        items.push(Item { role: Role::Mark, series: Some(0), name: Some(name), datum: Some(i), shape: Shape::Rect(rect) });
    }
    items.push(item(Role::Axis, axis.rule(ctx, 0.0, pw, &axis_stroke)));

    // --- Count labels -------------------------------------------------------------------
    let vl = &c.value_label;
    let fits = bins.counts.iter().all(|k| ctx.text_width(&k.to_string(), vl.size) <= width);
    let mut notes = Vec::new();
    let show = match p.labels {
        Labels::On => fits,
        Labels::Off => false,
        Labels::Auto => fits && n <= 12,
    };
    if p.labels == Labels::On && !fits {
        notes.push("counts are wider than their bars, so they are left off".to_string());
    }
    if show {
        let lh = ctx.line_height(vl.size);
        for (i, &k) in bins.counts.iter().enumerate().filter(|(_, k)| **k > 0) {
            let mid = xs.map(bins.edges[i]) + pw / n as f64 / 2.0;
            let bottom = axis.scale.map(k as f64) - vl.gap;
            items.push(item(Role::Label, ctx.text(mid, bottom - (1.0 - BASELINE) * lh, &k.to_string(), Anchor::Middle, Baseline::Alphabetic, vl.size, false, &vl.color)).of(i));
        }
    }

    // --- Axes ---------------------------------------------------------------------------
    for &t in &axis.ticks {
        items.push(axis.left_label(ctx, t));
    }
    // Label every edge, or every 2nd, 5th, 10th… (on round multiples), so labels never touch.
    let bin_px = pw / n as f64;
    let widest = bins.edges.iter().map(|&e| ctx.text_width(&edge_fmt.format(e), ax.label_size)).fold(0.0, f64::max);
    let every = [1usize, 2, 5, 10, 20, 50, 100, 200].into_iter().find(|&k| widest + ax.label_gap <= k as f64 * bin_px).unwrap_or(MAX_BINS);
    let label_fmt = Format::for_ticks(step * every as f64, first.abs().max(last.abs()), x_mode, false);
    let label_top = ph + ax.tick_length + ax.label_gap;
    for &e in bins.edges.iter().filter(|&&e| ((e / step).round() as i64).rem_euclid(every as i64) == 0) {
        let x = xs.map(e);
        items.push(item(Role::Axis, Shape::Line(Line { x1: x, y1: ph, x2: x, y2: ph + ax.tick_length, stroke: axis_stroke.clone() })));
        items.push(item(Role::Axis, ctx.text(x, label_top, &label_fmt.format(e), Anchor::Middle, Baseline::Hanging, ax.label_size, false, &ax.label_color)));
    }
    if let Some(t) = y.title.as_deref() {
        items.push(axis.left_title(ctx, t));
    }
    if let Some(t) = p.x.as_ref().and_then(|x| x.title.as_deref()) {
        let top = label_top + ctx.line_height(ax.label_size) + ax.label_gap;
        items.push(item(Role::Axis, ctx.text(pw / 2.0, top, t, Anchor::Middle, Baseline::Hanging, ax.title_size, false, &ax.title_color)));
    }

    let header = Header { title: p.title.as_deref(), description: p.description.as_deref(), legend: Vec::new() };
    let canvas = p.canvas.as_ref();
    assemble(ctx, items, &header, canvas.and_then(|c| c.margin), canvas.and_then(|c| c.background.as_deref()), notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdg_render_core::theme::Theme;

    fn scene(yaml: &str) -> Scene {
        let theme = Theme::builtin("light").unwrap();
        crate::layout(&ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap()
    }

    fn bars(s: &Scene) -> Vec<Rect> {
        s.items
            .iter()
            .filter(|i| i.role == Role::Mark)
            .filter_map(|i| match &i.shape {
                Shape::Rect(r) => Some(r.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn sturges_bins_sit_on_round_edges_as_in_d3() {
        // d3.bin()([1, 2, 2, 3, 7, 9, 13, 21, 22, 34]): thresholdSturges gives 5, so
        // the niced domain [0, 35] ticks every 5 (34 is under the top edge: no push).
        let v = [1.0, 2.0, 2.0, 3.0, 7.0, 9.0, 13.0, 21.0, 22.0, 34.0];
        assert_eq!(sturges(v.len()), 5);
        let b = bin(&v, None, None).unwrap();
        assert_eq!(b, Bins { edges: vec![0.0, 5.0, 10.0, 15.0, 20.0, 25.0, 30.0, 35.0], counts: vec![4, 2, 1, 0, 2, 0, 1] });
        // The largest value on the top edge: d3 pushes the edge out a step, so 20 has a
        // bin of its own and every bin keeps its width.
        let b = bin(&[0.0, 5.0, 10.0, 20.0], Some(2), None).unwrap();
        assert_eq!(b, Bins { edges: vec![0.0, 10.0, 20.0, 30.0], counts: vec![2, 1, 1] });
        // Steps under one stay the doubles nearest the decimals (d3's reciprocal).
        let b = bin(&[0.11, 0.29, 0.3, 0.52], Some(4), None).unwrap();
        assert_eq!(b.edges, [0.1, 0.2, 0.3, 0.4, 0.5, 0.6]);
        assert_eq!(b.counts, [1, 1, 1, 0, 1]);
    }

    #[test]
    fn a_bin_width_puts_edges_on_its_multiples_half_open() {
        let b = bin(&[0.3, 0.35, 0.61], None, Some(0.1)).unwrap();
        assert_eq!(b.edges, [0.3, 0.4, 0.5, 0.6, 0.7]);
        assert_eq!(b.counts, [2, 0, 0, 1]);
        let b = bin(&[12.0, 37.0, 50.0], None, Some(25.0)).unwrap();
        assert_eq!((b.edges, b.counts), (vec![0.0, 25.0, 50.0, 75.0], vec![1, 1, 1]));
        assert!(bin(&[0.0, 1000.0], None, Some(1.0)).is_none(), "more than MAX_BINS");
    }

    #[test]
    fn bars_touch_but_for_the_gap_and_stand_on_zero() {
        let s = scene("diagram_type: histogram\nbin_width: 10\nvalues: [1, 2, 3, 12, 14, 25]\n");
        let gap = Theme::builtin("light").unwrap().chart.bar.gap;
        let b = bars(&s);
        assert_eq!(b.len(), 3);
        for w in b.windows(2) {
            assert!((w[1].x - (w[0].x + w[0].w) - gap).abs() < 1e-9, "neighbours {gap} px apart");
        }
        let bottom = b[0].y + b[0].h;
        assert!(b.iter().all(|r| (r.y + r.h - bottom).abs() < 1e-9), "one baseline");
        assert!(b.iter().all(|r| r.corners.tl > 0.0 && r.corners.bl == 0.0), "rounded at the data end only");
        // 3 : 1 counts, so 3 : 1 heights.
        assert!((b[0].h / b[2].h - 3.0).abs() < 1e-9);
    }

    #[test]
    fn edge_labels_thin_out_on_round_multiples_and_counts_are_whole() {
        let values: Vec<String> = (0..400).map(|i| ((i * 37) % 1000).to_string()).collect();
        let s = scene(&format!("diagram_type: histogram\nbin_width: 10\nvalues: [{}]\n", values.join(", ")));
        let axis_texts = |baseline| s.items.iter().filter(|i| i.role == Role::Axis).filter_map(move |i| match &i.shape {
            Shape::Text(t) if t.baseline == baseline => Some(t.text.clone()),
            _ => None,
        }).collect::<Vec<String>>();
        let (texts, counts) = (axis_texts(Baseline::Hanging), axis_texts(Baseline::Middle));
        // 100 bins of 6.4 px: every 10th edge is labelled.
        assert!(texts.contains(&"100".to_string()) && texts.contains(&"1,000".to_string()), "{texts:?}");
        assert!(!texts.contains(&"10".to_string()) && !texts.contains(&"50".to_string()), "{texts:?}");
        // Four values a bin: count ticks are whole numbers.
        assert!(counts.len() >= 3 && counts.iter().all(|t| t.parse::<f64>().is_ok_and(|v| v.fract() == 0.0)), "{counts:?}");
    }

    #[test]
    fn validation_names_the_field() {
        let theme = Theme::builtin("light").unwrap();
        let errors = |yaml: &str| crate::validate(&ChartPayload::from_yaml(yaml).unwrap(), &theme).into_iter().filter(|i| i.error).map(|i| i.path).collect::<Vec<_>>();
        assert_eq!(errors("diagram_type: histogram\nvalues: [1, null, .nan]\n"), ["values[1]", "values[2]"]);
        assert_eq!(errors("diagram_type: histogram\nvalues: [[1, 2], [3]]\n"), ["values"]);
        assert_eq!(errors("diagram_type: histogram\nvalues: [1]\nbins: 3\nbin_width: 2\n"), ["bins"]);
        assert_eq!(errors("diagram_type: histogram\nvalues: [1, 2]\nbin_width: 0.001\n"), ["bin_width"]);
        assert_eq!(errors("diagram_type: histogram\nvalues: [1, 2]\ny: {min: 1}\nx: {max: 3}\n"), ["x.max", "y.min"]);
        assert_eq!(errors("diagram_type: bar\ndata: {a: 1}\nbins: 3\n"), ["bins"]);
    }
}
