//! Bar and column charts: grouped, stacked or stacked to 100%, vertical or horizontal.
//!
//! Every bar grows from one baseline at zero (negatives downward or leftward, stacked
//! negatives below zero on their own, d3's `stackOffsetDiverging`). A bar, or a band's
//! group of bars, fills its band less the theme's `bar.padding` (Vega-Lite's and Plot's
//! band padding), up to `bar.max_thickness`, a guard against slabs. Touching bars
//! and stack segments are parted by the `bar.gap` surface gap, and only a bar's data
//! end is rounded. Gridlines run along the value axis only; the category axis has
//! labels and nothing else. A vertical chart whose widest category label is wider than
//! its bars' band is drawn horizontally instead: labels are never rotated.

use rdg_schema::chart::{ChartPayload, Labels, NumberFormat, Orientation, Sort, Stack};

use crate::Issue;
use crate::chrome::{Ctx, Header, LegendEntry, assemble};
use crate::format::Format;
use crate::scale::{Band, Linear, nice, tick_step, ticks};
use crate::scene::{Anchor, Baseline, Corners, Item, Line, Rect, Role, Scene, Shape, Side, Stroke};

/// The data, normalised from either `categories` + `series` or `data`.
struct Data {
    categories: Vec<String>,
    series: Vec<SeriesData>,
}

struct SeriesData {
    name: String,
    values: Vec<f64>,
    color: Option<String>,
}

impl Data {
    /// The data and every problem with its shape.
    fn read(p: &ChartPayload) -> (Data, Vec<Issue>) {
        let mut issues = Vec::new();
        let mut data = Data { categories: p.categories.clone(), series: Vec::new() };
        match &p.data {
            Some(map) => {
                if !p.series.is_empty() {
                    issues.push(Issue::error("data", "give either `data` or `categories` + `series`, not both"));
                }
                if !p.categories.is_empty() {
                    issues.push(Issue::error("categories", "`data` names its own categories; drop `categories`"));
                }
                data.categories.clear();
                let mut values = Vec::new();
                for (k, v) in map {
                    let key = match k {
                        serde_yaml::Value::String(s) => s.clone(),
                        serde_yaml::Value::Number(n) => n.to_string(),
                        _ => {
                            issues.push(Issue::error("data", "every key of `data` is a category label"));
                            continue;
                        }
                    };
                    match v.as_f64() {
                        Some(x) => values.push(x),
                        None => {
                            issues.push(Issue::error(&format!("data.{key}"), "expected a number"));
                            values.push(0.0);
                        }
                    }
                    data.categories.push(key);
                }
                data.series.push(SeriesData { name: String::new(), values, color: None });
            }
            None => {
                if p.series.is_empty() {
                    issues.push(Issue::error("series", "a bar chart needs `categories` + `series`, or `data` (category: value)"));
                } else if p.categories.is_empty() {
                    issues.push(Issue::error("categories", "`series` needs `categories`: one label per value"));
                }
                for (i, s) in p.series.iter().enumerate() {
                    if s.values.len() != p.categories.len() && !p.categories.is_empty() {
                        issues.push(Issue::error(&format!("series[{i}].values"), &format!("{} value(s) for {} categories", s.values.len(), p.categories.len())));
                    }
                    if s.name.is_empty() && p.series.len() > 1 {
                        issues.push(Issue::warning(&format!("series[{i}].name"), "a series without a name has an empty legend entry"));
                    }
                }
                data.series = p.series.iter().map(|s| SeriesData { name: s.name.clone(), values: s.values.clone(), color: s.color.clone() }).collect();
            }
        }
        for (i, s) in data.series.iter().enumerate() {
            for (j, v) in s.values.iter().enumerate() {
                let path = if p.data.is_some() { format!("data.{}", data.categories[j]) } else { format!("series[{i}].values[{j}]") };
                if !v.is_finite() {
                    issues.push(Issue::error(&path, &format!("`{v}` is not a finite number")));
                } else if p.stack == Stack::Percent && *v < 0.0 {
                    issues.push(Issue::error(&path, "a percent stack shows shares of a whole: values must be 0 or more"));
                }
            }
        }
        (data, issues)
    }

    /// Value extents `(low, high)` of what is drawn, both including zero.
    fn extent(&self, stack: Stack) -> (f64, f64) {
        let n = self.categories.len();
        match stack {
            Stack::Percent => (0.0, 1.0),
            Stack::Stacked => (0..n).fold((0.0, 0.0), |(lo, hi), c| {
                let col = self.series.iter().filter_map(|s| s.values.get(c));
                let pos: f64 = col.clone().filter(|v| **v > 0.0).sum();
                let neg: f64 = col.filter(|v| **v < 0.0).sum();
                (lo.min(neg), hi.max(pos))
            }),
            Stack::None => self.series.iter().flat_map(|s| &s.values).fold((0.0, 0.0), |(lo, hi), v| (lo.min(*v), hi.max(*v))),
        }
    }
}

/// Every problem with a bar payload; `palette` is the theme's series limit.
pub(crate) fn issues(p: &ChartPayload, palette: usize) -> Vec<Issue> {
    let (data, mut issues) = Data::read(p);
    if data.series.len() > palette {
        issues.push(Issue {
            error: true,
            path: "series".into(),
            message: format!("{} series, but the theme's palette has {palette} colours", data.series.len()),
            hint: Some(format!("keep the {} that matter and fold the rest into one \"Other\" series", palette - 1)),
        });
    }
    if let Some(x) = &p.x {
        for (field, set) in [("min", x.min.is_some()), ("max", x.max.is_some()), ("format", x.format.is_some())] {
            if set {
                issues.push(Issue::error(&format!("x.{field}"), "the category axis has labels, not numbers (the value axis is `y`, also for horizontal bars)"));
            }
        }
    }
    let Some(y) = &p.y else { return issues };
    if p.stack == Stack::Percent && (y.min.is_some() || y.max.is_some()) {
        issues.push(Issue::warning("y", "a percent stack always runs from 0% to 100%; `y.min` and `y.max` are ignored"));
        return issues;
    }
    let (lo, hi) = if issues.iter().any(|i| i.error) { (0.0, 0.0) } else { data.extent(p.stack) };
    if let Some(min) = y.min {
        if min > 0.0 {
            issues.push(Issue::error("y.min", &format!("bars start at zero: the value axis must include 0 (min is {min})")));
        } else if min > lo {
            issues.push(Issue::error("y.min", &format!("{min} cuts off bars that reach {lo}")));
        }
    }
    if let Some(max) = y.max {
        if max < 0.0 {
            issues.push(Issue::error("y.max", &format!("bars start at zero: the value axis must include 0 (max is {max})")));
        } else if max < hi {
            issues.push(Issue::error("y.max", &format!("{max} cuts off bars that reach {hi}")));
        }
    }
    if let (Some(min), Some(max)) = (y.min, y.max) {
        if min >= max {
            issues.push(Issue::error("y", &format!("min ({min}) must be below max ({max})")));
        }
    }
    issues
}

/// One drawn bar or stack segment before it is placed: its series, category, value,
/// and distances from the baseline (px) of its two ends.
struct Seg {
    series: usize,
    category: usize,
    value: f64,
    near: f64,
    far: f64,
    positive: bool,
    outermost: bool,
    /// Offset of the bar's leading edge within its band, and its thickness.
    offset: f64,
    thickness: f64,
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    // `crate::layout` refused any payload with errors.
    let (mut data, _) = Data::read(p);
    let c = &ctx.theme.chart;
    let (ax, bar) = (&c.axis, &c.bar);
    let mut notes = Vec::new();

    // --- Order and values ---------------------------------------------------------------
    if p.sort != Sort::None {
        let total = |c: usize| data.series.iter().map(|s| s.values[c]).sum::<f64>();
        let mut order: Vec<usize> = (0..data.categories.len()).collect();
        // A stable sort: equal totals keep author order either way.
        order.sort_by(|&a, &b| {
            let o = total(a).total_cmp(&total(b));
            if p.sort == Sort::Desc { o.reverse() } else { o }
        });
        data.categories = order.iter().map(|&i| data.categories[i].clone()).collect();
        for s in &mut data.series {
            s.values = order.iter().map(|&i| s.values[i]).collect();
        }
    }
    if p.stack == Stack::Percent {
        for c in 0..data.categories.len() {
            let sum: f64 = data.series.iter().map(|s| s.values[c]).sum();
            for s in &mut data.series {
                s.values[c] = if sum > 0.0 { s.values[c] / sum } else { 0.0 };
            }
        }
    }
    let n = data.categories.len();
    let k = data.series.len();
    let stacked = p.stack != Stack::None;
    let fills: Vec<String> = data
        .series
        .iter()
        .enumerate()
        .map(|(i, s)| s.color.clone().filter(|_| ctx.theme.custom_colors).unwrap_or_else(|| c.palette[i].clone()))
        .collect();

    // --- Plot size and orientation ------------------------------------------------------
    let (pi, po) = (bar.padding, bar.padding / 2.0);
    let cat_size = ax.label_size;
    let widest = data.categories.iter().map(|l| ctx.text_width(l, cat_size)).fold(0.0, f64::max);
    let mut horizontal = p.orientation == Orientation::Horizontal;
    if !horizontal && widest > Band::new(n, (0.0, c.plot.width), pi, po).bandwidth {
        horizontal = true;
        notes.push("category labels are wider than their columns, so the bars are drawn horizontally".to_string());
    }
    // A horizontal plot grows past the theme's height only where its bars would be
    // thinner than a line of value-label (or category-label) text.
    let per_band = if stacked { 1.0 } else { k as f64 };
    let least = per_band * ctx.line_height(c.value_label.size.max(cat_size)) + (per_band - 1.0) * bar.gap;
    let ph = if horizontal { c.plot.height.max(Band::length_for(n, least, pi, po).ceil()) } else { c.plot.height };
    let pw = c.plot.width;
    let band = Band::new(n, (0.0, if horizontal { ph } else { pw }), pi, po);

    // --- Value scale --------------------------------------------------------------------
    let count = if horizontal { pw / ax.tick_spacing_x } else { ph / ax.tick_spacing_y }.max(2.0);
    let (lo, hi) = data.extent(p.stack);
    let y = p.y.clone().unwrap_or_default();
    let mut domain = if lo == hi { (0.0, 1.0) } else { nice((lo, hi), count) };
    if p.stack != Stack::Percent {
        domain = (y.min.unwrap_or(domain.0), y.max.unwrap_or(domain.1));
    }
    let tick_values = ticks(domain.0, domain.1, count);
    let step = tick_step(domain.0, domain.1, count).abs();
    let axis_fmt = Format::for_ticks(step, domain.0.abs().max(domain.1.abs()), y.format.unwrap_or(NumberFormat::Auto), p.stack == Stack::Percent);
    let value_fmt = axis_fmt.for_values(&data.series.iter().flat_map(|s| s.values.iter().copied()).collect::<Vec<_>>());
    let scale = Linear { domain, range: if horizontal { (0.0, pw) } else { (ph, 0.0) } };
    let zero = scale.map(0.0);
    let dist = |v: f64| (scale.map(v) - zero).abs();

    // --- Bars ---------------------------------------------------------------------------
    let thickness = bar.max_thickness.min((band.bandwidth - (per_band - 1.0) * bar.gap) / per_band);
    let group = if stacked { thickness } else { k as f64 * thickness + (k as f64 - 1.0) * bar.gap };
    let lead = (band.bandwidth - group) / 2.0;
    let mut segs = Vec::new();
    for cat in 0..n {
        if !stacked {
            for (s, series) in data.series.iter().enumerate() {
                let v = series.values[cat];
                let offset = lead + s as f64 * (thickness + bar.gap);
                segs.push(Seg { series: s, category: cat, value: v, near: 0.0, far: dist(v), positive: v >= 0.0, outermost: true, offset, thickness });
            }
            continue;
        }
        for positive in [true, false] {
            let members: Vec<usize> = (0..k).filter(|&s| data.series[s].values[cat] != 0.0 && (data.series[s].values[cat] > 0.0) == positive).collect();
            let mut acc = 0.0;
            for (m, &s) in members.iter().enumerate() {
                let v = data.series[s].values[cat];
                let (near, far) = (dist(acc), dist(acc + v));
                acc += v;
                // Inner boundaries give half the gap to each side.
                let near = if m > 0 { near + bar.gap / 2.0 } else { near };
                let outermost = m + 1 == members.len();
                let far = if outermost { far } else { far - bar.gap / 2.0 };
                segs.push(Seg { series: s, category: cat, value: v, near, far, positive, outermost, offset: lead, thickness });
            }
        }
    }

    let mut items: Vec<Item> = Vec::new();
    let item = |role, series, shape| Item { role, series, name: None, shape };
    let grid = Stroke { color: c.grid.color.clone(), width: c.grid.width, dash: None };
    let axis_stroke = Stroke { color: ax.color.clone(), width: ax.width, dash: None };
    // A value position as a line across (or down) the plot, reaching `tick_length` out
    // toward the value labels.
    let across = |v: f64, stroke: &Stroke| {
        let at = scale.map(v);
        let (x1, y1, x2, y2) = if horizontal { (at, 0.0, at, ph + ax.tick_length) } else { (-ax.tick_length, at, pw, at) };
        Shape::Line(Line { x1, y1, x2, y2, stroke: stroke.clone() })
    };
    for &t in tick_values.iter().filter(|t| **t != 0.0) {
        items.push(item(Role::Grid, None, across(t, &grid)));
    }

    // Value position (px along the value axis) at distance `d` from the baseline.
    let at = |d: f64, positive: bool| {
        let dir = if horizontal { 1.0 } else { -1.0 };
        zero + if positive { dir } else { -dir } * d
    };
    for sg in &segs {
        let length = sg.far - sg.near;
        if length <= 0.0 {
            continue;
        }
        let (p0, p1) = (at(sg.near, sg.positive), at(sg.far, sg.positive));
        let a = band.at(sg.category) + sg.offset;
        let (x, y, w, h) = if horizontal { (p0.min(p1), a, length, sg.thickness) } else { (a, p0.min(p1), sg.thickness, length) };
        let side = match (horizontal, sg.positive) {
            (false, true) => Side::Top,
            (false, false) => Side::Bottom,
            (true, true) => Side::Right,
            (true, false) => Side::Left,
        };
        let r = if sg.outermost { bar.radius.min(sg.thickness / 2.0).min(length) } else { 0.0 };
        let fill = fills[sg.series].clone();
        let hatch = ctx.hatch(sg.series, &fill);
        let (series_name, cat) = (&data.series[sg.series].name, &data.categories[sg.category]);
        let value = value_fmt.format(sg.value);
        let name = if series_name.is_empty() { format!("{cat}: {value}") } else { format!("{series_name} · {cat}: {value}") };
        items.push(Item { role: Role::Mark, series: Some(sg.series), name: Some(name), shape: Shape::Rect(Rect { x, y, w, h, fill, corners: Corners::data_end(r, side), hatch }) });
    }
    items.push(item(Role::Axis, None, across(0.0, &axis_stroke)));

    // --- Value labels -------------------------------------------------------------------
    let show = match p.labels {
        Labels::On => true,
        Labels::Off => false,
        Labels::Auto => k <= 1 && n * k <= 12,
    };
    let vl = &c.value_label;
    // How far value labels of negative bars reach past the plot's low edge, where the
    // category labels stand: those move out by as much.
    let mut overhang: f64 = 0.0;
    if show && !stacked {
        let room = if k == 1 { band.step } else { thickness + bar.gap };
        let lh = ctx.line_height(vl.size);
        let crowded = segs.iter().any(|s| if horizontal { lh > room } else { ctx.text_width(&value_fmt.format(s.value), vl.size) > room });
        if crowded {
            notes.push("value labels are wider than their bars, so they are left off".to_string());
        } else {
            for sg in &segs {
                let mid = band.at(sg.category) + sg.offset + sg.thickness / 2.0;
                let end = at(sg.far + vl.gap, sg.positive);
                let (x, y, anchor, baseline) = match (horizontal, sg.positive) {
                    (false, true) => (mid, end, Anchor::Middle, Baseline::Alphabetic),
                    (false, false) => (mid, end, Anchor::Middle, Baseline::Hanging),
                    (true, true) => (end, mid, Anchor::Start, Baseline::Middle),
                    (true, false) => (end, mid, Anchor::End, Baseline::Middle),
                };
                let y = if baseline == Baseline::Alphabetic { y - (1.0 - crate::scene::BASELINE) * lh } else { y };
                if !sg.positive {
                    overhang = overhang.max(if horizontal { -(x - ctx.text_width(&value_fmt.format(sg.value), vl.size)) } else { y + lh - ph });
                }
                items.push(item(Role::Label, Some(sg.series), ctx.text(x, y, &value_fmt.format(sg.value), anchor, baseline, vl.size, false, &vl.color)));
            }
        }
    } else if show {
        for sg in &segs {
            let label = value_fmt.format(sg.value);
            let (along, across_room) = (sg.far - sg.near, sg.thickness);
            let (w, h) = (ctx.text_width(&label, vl.size), ctx.line_height(vl.size));
            let (need_along, need_across) = if horizontal { (w, h) } else { (h, w) };
            if need_along + 2.0 * vl.padding > along || need_across + 2.0 * vl.padding > across_room {
                continue;
            }
            let mid_band = band.at(sg.category) + sg.offset + sg.thickness / 2.0;
            let mid_value = at((sg.near + sg.far) / 2.0, sg.positive);
            let (x, y) = if horizontal { (mid_value, mid_band) } else { (mid_band, mid_value) };
            items.push(item(Role::Label, Some(sg.series), ctx.text(x, y, &label, Anchor::Middle, Baseline::Middle, vl.size, false, ctx.ink_on(&fills[sg.series]))));
        }
    }

    // --- Axis labels and titles ---------------------------------------------------------
    let (gap, lh) = (ax.label_gap, ctx.line_height(ax.label_size));
    let label = |x, y, s: &str, anchor, baseline| item(Role::Axis, None, ctx.text(x, y, s, anchor, baseline, ax.label_size, false, &ax.label_color));
    for &t in &tick_values {
        let s = axis_fmt.format(t);
        items.push(if horizontal {
            label(scale.map(t), ph + ax.tick_length + gap, &s, Anchor::Middle, Baseline::Hanging)
        } else {
            label(-ax.tick_length - gap, scale.map(t), &s, Anchor::End, Baseline::Middle)
        });
    }
    for (i, cat) in data.categories.iter().enumerate() {
        let mid = band.at(i) + band.bandwidth / 2.0;
        items.push(if horizontal { label(-gap - overhang, mid, cat, Anchor::End, Baseline::Middle) } else { label(mid, ph + gap + overhang, cat, Anchor::Middle, Baseline::Hanging) });
    }
    let title_lh = ctx.line_height(ax.title_size);
    let title = |x, y, s: &str, anchor, baseline| item(Role::Axis, None, ctx.text(x, y, s, anchor, baseline, ax.title_size, false, &ax.title_color));
    // The side axis's title starts over the left edge of its label column and reaches
    // right over the plot, so the gutter is the widest label plus its padding and no
    // wider; the bottom axis's title is centred under its labels.
    let over = |bottom: f64| bottom - (1.0 - crate::scene::BASELINE) * title_lh;
    let under_bottom_labels = ph + if horizontal { ax.tick_length } else { overhang } + gap + lh + gap;
    let (value_title, category_title) = (y.title.as_deref(), p.x.as_ref().and_then(|x| x.title.as_deref()));
    if horizontal {
        if let Some(t) = value_title {
            items.push(title(pw / 2.0, under_bottom_labels, t, Anchor::Middle, Baseline::Hanging));
        }
        if let Some(t) = category_title {
            let widest = data.categories.iter().map(|c| ctx.text_width(c, ax.label_size)).fold(0.0, f64::max);
            items.push(title(-gap - overhang - widest, over(-gap), t, Anchor::Start, Baseline::Alphabetic));
        }
    } else {
        if let Some(t) = value_title {
            let top_label = tick_values.iter().map(|&t| scale.map(t) - lh / 2.0).fold(0.0, f64::min);
            let widest = tick_values.iter().map(|&t| ctx.text_width(&axis_fmt.format(t), ax.label_size)).fold(0.0, f64::max);
            items.push(title(-ax.tick_length - gap - widest, over(top_label - gap), t, Anchor::Start, Baseline::Alphabetic));
        }
        if let Some(t) = category_title {
            items.push(title(pw / 2.0, under_bottom_labels, t, Anchor::Middle, Baseline::Hanging));
        }
    }

    // --- Legend and frame ---------------------------------------------------------------
    let legend = if p.legend.unwrap_or(k >= 2) {
        (0..k).map(|s| LegendEntry { series: s, name: data.series[s].name.clone(), fill: fills[s].clone(), hatch: ctx.hatch(s, &fills[s]) }).collect()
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
    use std::collections::BTreeSet;

    fn mark_series(s: &Scene) -> BTreeSet<usize> {
        s.items.iter().filter(|i| i.role == Role::Mark).filter_map(|i| i.series).collect()
    }

    fn scene(yaml: &str) -> Scene {
        let theme = Theme::builtin("light").unwrap();
        crate::layout(&ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap()
    }

    fn rects(s: &Scene) -> Vec<(usize, Rect)> {
        s.items
            .iter()
            .filter(|i| i.role == Role::Mark)
            .filter_map(|i| match &i.shape {
                Shape::Rect(r) => Some((i.series.unwrap(), r.clone())),
                _ => None,
            })
            .collect()
    }

    fn baseline(s: &Scene) -> Line {
        s.items
            .iter()
            .filter(|i| i.role == Role::Axis)
            .find_map(|i| match &i.shape {
                Shape::Line(l) => Some(l.clone()),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn bars_grow_from_the_zero_baseline_and_are_never_fat() {
        let s = scene("diagram_type: bar\ncategories: [A, B]\nseries: [{name: a, values: [10, -4]}, {name: b, values: [3, 7]}]\n");
        let cap = Theme::builtin("light").unwrap().chart.bar.max_thickness;
        let z = baseline(&s).y1;
        let bars = rects(&s);
        assert_eq!(bars.len(), 4);
        for (_, r) in &bars {
            assert!(r.w <= cap + 1e-9);
            assert!((r.y - z).abs() < 1e-9 || (r.y + r.h - z).abs() < 1e-9, "every bar touches the baseline");
        }
        // The negative bar extends below the baseline, rounded at its data end only.
        let neg = bars.iter().find(|(s, r)| *s == 0 && r.y >= z - 1e-9).unwrap().1.clone();
        assert!(neg.h > 0.0 && (neg.y - z).abs() < 1e-9);
        assert_eq!((neg.corners.tl, neg.corners.bl), (0.0, 4.0));
        // Bars of one band are parted by the surface gap.
        let (a, b) = (&bars[0].1, &bars[1].1);
        assert!((b.x - (a.x + a.w) - 2.0).abs() < 1e-9);
        assert_eq!(mark_series(&s), [0, 1].into());
    }

    #[test]
    fn a_bar_fills_most_of_its_band() {
        // Four categories on the 640 px plot: 160 px bands, so a bar is 128 px, not 24.
        let s = scene("diagram_type: bar\ncategories: [A, B, C, D]\nseries: [{name: a, values: [4, 6, 3, 5]}]\n");
        let bars = rects(&s);
        let step = bars[1].1.x - bars[0].1.x;
        assert!(bars.iter().all(|(_, r)| r.w >= 0.7 * step), "bar {} in a {step} px band", bars[0].1.w);
    }

    #[test]
    fn two_categories_are_capped_not_slabs() {
        let s = scene("diagram_type: bar\ncategories: [A, B]\nseries: [{name: a, values: [4, 6]}]\n");
        let cap = Theme::builtin("light").unwrap().chart.bar.max_thickness;
        let bars = rects(&s);
        assert!(bars.iter().all(|(_, r)| (r.w - cap).abs() < 1e-9));
    }

    #[test]
    fn stack_segments_are_contiguous_with_the_gap_and_negatives_stack_below() {
        let s = scene("diagram_type: bar\nstack: stacked\ncategories: [A]\nseries: [{name: a, values: [10]}, {name: b, values: [5]}, {name: c, values: [-3]}]\n");
        let z = baseline(&s).y1;
        let bars = rects(&s);
        let (a, b, c) = (&bars[0].1, &bars[1].1, &bars[2].1);
        assert!((a.y + a.h - z).abs() < 1e-9, "series 1 sits on the baseline");
        assert!((a.y - (b.y + b.h) - 2.0).abs() < 1e-9, "the next segment starts a gap above");
        assert!((c.y - z).abs() < 1e-9 && c.h > 0.0, "the negative segment hangs from zero");
        assert_eq!(a.corners.max(), 0.0);
        assert_eq!((b.corners.tl, b.corners.bl), (4.0, 0.0));
        // Heights are value-true up to the shared gap: 10 : 5.
        assert!(((a.h + 1.0) / (b.h + 1.0) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn long_category_labels_turn_the_chart_horizontal() {
        let cats: Vec<String> = (0..10).map(|i| format!("a rather long category name {i}")).collect();
        let yaml = format!("diagram_type: bar\ncategories: {cats:?}\nseries: [{{name: a, values: [1,2,3,4,5,6,7,8,9,10]}}]\n");
        let s = scene(&yaml);
        assert!(s.notes.iter().any(|n| n.contains("horizontal")));
        let bars = rects(&s);
        let z = baseline(&s).x1;
        assert!(bars.iter().all(|(_, r)| (r.x - z).abs() < 1e-9), "bars grow rightward from zero");
        // The band is vertical: each bar fills it less the padding, as columns do.
        let step = bars[1].1.y - bars[0].1.y;
        assert!(bars.iter().all(|(_, r)| (r.h / step - 0.8).abs() < 1e-9), "bar {} in a {step} px band", bars[0].1.h);
        // Category labels sit left of the bars, right-aligned.
        let label = s.items.iter().find_map(|i| match &i.shape {
            Shape::Text(t) if t.text == cats[0] => Some(t.clone()),
            _ => None,
        });
        let label = label.unwrap();
        assert_eq!(label.anchor, Anchor::End);
        assert!(label.x < z);
    }

    #[test]
    fn value_labels_of_negative_bars_push_the_category_labels_out() {
        let s = scene("diagram_type: bar\norientation: horizontal\nlabels: true\ncategories: [Sales, Engineering]\nseries: [{name: a, values: [4, -3]}, {name: b, values: [-2, 6]}]\n");
        let texts: Vec<Text> = s.items.iter().filter_map(|i| match &i.shape {
            Shape::Text(t) => Some(t.clone()),
            _ => None,
        }).collect();
        let value = texts.iter().find(|t| t.text == "\u{2212}3").unwrap();
        let category = texts.iter().find(|t| t.text == "Engineering").unwrap();
        assert!(category.x <= value.left() - 6.0 + 1e-9, "the category label stands clear of the value label");
    }

    #[test]
    fn the_gutter_is_the_widest_tick_label_plus_its_padding() {
        let s = scene("diagram_type: bar\ncategories: [A, B]\nseries: [{name: a, values: [4.2, 6.3]}]\ny: {title: A long value axis title}\n");
        let theme = Theme::builtin("light").unwrap();
        let ax = &theme.chart.axis;
        let texts: Vec<Text> = s.items.iter().filter_map(|i| match &i.shape {
            Shape::Text(t) if i.role == Role::Axis => Some(t.clone()),
            _ => None,
        }).collect();
        let tick = texts.iter().find(|t| t.text == "7").unwrap();
        let title = texts.iter().find(|t| t.text == "A long value axis title").unwrap();
        // The widest tick label sets the left edge; the title starts there and overhangs the plot.
        assert!((tick.left() - 24.0).abs() <= 0.5, "tick label at {}", tick.left());
        assert!((title.left() - tick.left()).abs() < 1e-9);
        let plot_left = baseline(&s).x1 + ax.tick_length;
        assert!((plot_left - tick.left() - (tick.width + ax.label_gap + ax.tick_length)).abs() < 1e-9);
    }

    #[test]
    fn percent_stacks_fill_to_one_hundred_percent() {
        let s = scene("diagram_type: bar\nstack: percent\ncategories: [A, B]\nseries: [{name: a, values: [1, 30]}, {name: b, values: [3, 10]}]\n");
        let texts: Vec<String> = s.items.iter().filter(|i| i.role == Role::Axis).filter_map(|i| match &i.shape {
            Shape::Text(t) => Some(t.text.clone()),
            _ => None,
        }).collect();
        assert!(texts.contains(&"0%".to_string()) && texts.contains(&"100%".to_string()));
        let bars = rects(&s);
        let top = bars.iter().map(|(_, r)| r.y).fold(f64::INFINITY, f64::min);
        let tops: Vec<f64> = (0..2).map(|c| bars.iter().filter(|(_, r)| (r.x - bars[c * 2].1.x).abs() < 1e-9).map(|(_, r)| r.y).fold(f64::INFINITY, f64::min)).collect();
        assert!(tops.iter().all(|t| (t - top).abs() < 1e-9), "every stack reaches 100%");
    }

    #[test]
    fn validation_names_the_field() {
        let p = ChartPayload::from_yaml("diagram_type: bar\ncategories: [A, B]\nseries: [{name: a, values: [1]}, {name: b, values: [1, .nan]}]\ny: {min: 5}\n").unwrap();
        let paths: Vec<String> = issues(&p, 8).into_iter().filter(|i| i.error).map(|i| i.path).collect();
        assert_eq!(paths, ["series[0].values", "series[1].values[1]", "y.min"]);
        let p = ChartPayload::from_yaml("diagram_type: bar\ncategories: [A]\nseries: [{name: a, values: [1]}, {name: b, values: [1]}, {name: c, values: [1]}]\n").unwrap();
        let e = issues(&p, 2);
        assert_eq!(e[0].path, "series");
        assert!(e[0].hint.as_deref().unwrap().contains("Other"));
    }
}
