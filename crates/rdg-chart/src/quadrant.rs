//! Quadrant charts: labelled points on a square cut into four named quadrants.
//!
//! The plot is square, its axes run over `[min, max]` (0 to 1 unless given) with no
//! numbers unless `ticks: true`: the `low` and `high` words sit at each axis' ends and
//! its title in the middle, as in strategy charts. Two dividers in the axis colour cross
//! at `split` (each axis' middle unless given). Each quadrant is tinted very lightly and
//! named in muted text in its outer corner, out of the way of the points, which are
//! drawn as scatter points are. Every point is labelled: beside it where there is room,
//! else a little further out with a leader; the points themselves never move.

use rdg_schema::chart::{AxisDef, ChartPayload, Labels, NumberFormat, Orientation, Sort, Stack};

use crate::Issue;
use crate::chrome::{Ctx, Header, assemble};
use crate::format::Format;
use crate::mindmap::tint;
use crate::scale::{Linear, tick_step, ticks};
use crate::scatter::{Bounds, Dot, Placement, Wanted, dot_shape, leader, place_labels, x_of};
use crate::scene::{Anchor, Baseline, Corners, Item, Line, Name, Rect, Role, Scene, Shape, Stroke, with_alpha};

/// The `[min, max]` of an axis: 0 to 1 unless given.
fn range(def: &AxisDef) -> (f64, f64) {
    (def.min.unwrap_or(0.0), def.max.unwrap_or(1.0))
}

/// Every problem with a quadrant payload.
pub(crate) fn issues(p: &ChartPayload) -> Vec<Issue> {
    let mut out = crate::not_for(
        "quadrant",
        &[
            ("series", !p.series.is_empty()),
            ("categories", !p.categories.is_empty()),
            ("data", p.data.is_some()),
            ("stack", p.stack != Stack::None),
            ("orientation", p.orientation.is_some_and(|o| o != Orientation::Vertical)),
            ("sort", p.sort.is_some_and(|s| s != Sort::None)),
            ("labels", p.labels != Labels::Auto),
            ("trend", p.trend),
            ("size", p.size.is_some()),
        ],
    );
    let (x, y) = (p.x.clone().unwrap_or_default(), p.y.clone().unwrap_or_default());
    for (name, def) in [("x", &x), ("y", &y)] {
        out.extend(crate::not_for("quadrant", &[(&format!("{name}.log"), def.log)]));
        let (lo, hi) = range(def);
        if lo >= hi {
            out.push(Issue::error(name, &format!("min ({lo}) must be below max ({hi})")));
        }
    }
    let split = p.split.clone().unwrap_or_default();
    for (name, at, def) in [("split.x", split.x, &x), ("split.y", split.y, &y)] {
        let (lo, hi) = range(def);
        if let Some(v) = at.filter(|v| !(*v > lo && *v < hi)) {
            out.push(Issue::error(name, &format!("{v} is not inside the axis range ({lo} to {hi})")));
        }
    }
    match &p.points {
        None => out.push(Issue::error("points", "a quadrant chart needs `points`: {label, x, y}")),
        Some(pts) if pts.is_empty() => out.push(Issue::error("points", "no points")),
        Some(pts) => {
            for (i, q) in pts.iter().enumerate() {
                if q.label.as_deref().is_none_or(|l| l.trim().is_empty()) {
                    out.push(Issue::error(&format!("points[{i}].label"), "every quadrant point is labelled"));
                }
                if q.size.is_some() {
                    out.push(Issue::error(&format!("points[{i}].size"), "quadrant points are all one size (bubbles are a scatter chart)"));
                }
                let y_text = if q.y.is_nan() { "null".to_string() } else { q.y.to_string() };
                for (f, v, text, def) in [("x", q.x_number().unwrap_or(f64::NAN), q.x.as_str(), &x), ("y", q.y, y_text.as_str(), &y)] {
                    let (lo, hi) = range(def);
                    if v.is_nan() {
                        out.push(Issue::error(&format!("points[{i}].{f}"), &format!("`{text}` is not a number")));
                    } else if !(v >= lo && v <= hi) {
                        out.push(Issue {
                            error: true,
                            path: format!("points[{i}].{f}"),
                            message: format!("{v} is outside the {f} axis ({lo} to {hi})"),
                            hint: Some(format!("move the point, or widen the axis with `{f}: {{min: …, max: …}}`")),
                        });
                    }
                }
            }
        }
    }
    out
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    // `crate::layout` refused any payload with errors.
    let c = &ctx.theme.chart;
    let (ax, pt, qt) = (&c.axis, &c.point, &c.quadrant);
    let (xdef, ydef) = (p.x.clone().unwrap_or_default(), p.y.clone().unwrap_or_default());
    let points = p.points.as_deref().unwrap_or_default();
    let surface = p.canvas.as_ref().and_then(|c| c.background.clone()).unwrap_or_else(|| ctx.theme.canvas.background.clone());
    let s = qt.size;
    let (xr, yr) = (range(&xdef), range(&ydef));
    let xs = Linear { domain: xr, range: (0.0, s) };
    let ys = Linear { domain: yr, range: (s, 0.0) };
    let split = p.split.clone().unwrap_or_default();
    let sx = xs.map(split.x.unwrap_or((xr.0 + xr.1) / 2.0));
    let sy = ys.map(split.y.unwrap_or((yr.0 + yr.1) / 2.0));
    let mut notes = Vec::new();
    let mut items: Vec<Item> = Vec::new();
    let item = |role, shape| Item { role, series: None, name: None, datum: None, shape };

    // --- Quadrants, dividers, names -----------------------------------------------------
    let names = p.quadrants.clone().unwrap_or_default();
    // Reading order: top left, top right, bottom left, bottom right.
    let quads = [(0.0, 0.0, sx, sy, names.top_left), (sx, 0.0, s, sy, names.top_right), (0.0, sy, sx, s, names.bottom_left), (sx, sy, s, s, names.bottom_right)];
    for (i, (x0, y0, x1, y1, _)) in quads.iter().enumerate() {
        let fill = with_alpha(&c.palette[i], qt.tint);
        items.push(item(Role::Grid, Shape::Rect(Rect { x: *x0, y: *y0, w: x1 - x0, h: y1 - y0, fill, corners: Corners::default(), hatch: None })));
    }
    let divider = Stroke { color: ax.color.clone(), width: qt.divider_width, dash: None };
    // Labels keep off the dividers as they keep off points.
    let half = qt.divider_width / 2.0 + pt.label_gap / 2.0;
    let mut blocked: Vec<Bounds> = vec![(sx - half, 0.0, sx + half, s), (0.0, sy - half, s, sy + half)];
    items.push(item(Role::Axis, Shape::Line(Line { x1: sx, y1: 0.0, x2: sx, y2: s, stroke: divider.clone() })));
    items.push(item(Role::Axis, Shape::Line(Line { x1: 0.0, y1: sy, x2: s, y2: sy, stroke: divider })));
    let name_h = ctx.line_height(qt.name_size);
    for (i, (_, _, _, _, name)) in quads.iter().enumerate() {
        let Some(name) = name.as_deref() else { continue };
        let (left, top) = (i % 2 == 0, i < 2);
        let x = if left { qt.name_inset } else { s - qt.name_inset };
        let y = if top { qt.name_inset } else { s - qt.name_inset - name_h };
        let shape = ctx.text(x, y, name, if left { Anchor::Start } else { Anchor::End }, Baseline::Hanging, qt.name_size, false, &qt.name_color);
        blocked.push(shape.bounds());
        items.push(item(Role::Label, shape));
    }

    // --- Points and their labels --------------------------------------------------------
    let fill = &c.palette[0];
    let fmt = |def: &AxisDef, vals: Vec<f64>| Format::for_ticks(1.0, 1.0, def.format.unwrap_or(NumberFormat::Auto), false).for_values(&vals);
    let (fx, fy) = (fmt(&xdef, points.iter().map(x_of).collect()), fmt(&ydef, points.iter().map(|q| q.y).collect()));
    let dots: Vec<Dot> = points.iter().map(|q| Dot { cx: xs.map(x_of(q)), cy: ys.map(q.y), r: pt.radius }).collect();
    for (i, (q, &d)) in points.iter().zip(&dots).enumerate() {
        let color = q.color.as_deref().filter(|_| ctx.theme.custom_colors).unwrap_or(fill);
        let name = Name::new(q.label.as_deref().unwrap_or_default(), ": ", &format!("({}, {})", fx.format(x_of(q)), fy.format(q.y)));
        items.push(Item { role: Role::Mark, series: Some(0), name: Some(name), datum: Some(i), shape: dot_shape(d, with_alpha(color, pt.opacity), pt.ring, &surface) });
    }
    let vl = &c.value_label;
    let ringed: Vec<Dot> = dots.iter().map(|d| Dot { r: d.r + pt.ring, ..*d }).collect();
    let lh = ctx.line_height(vl.size);
    let wanted: Vec<Wanted> = points.iter().enumerate().map(|(i, q)| Wanted { dot: i, w: ctx.text_width(q.label.as_deref().unwrap_or_default(), vl.size), h: lh }).collect();
    let placed = place_labels(&ringed, &wanted, (0.0, 0.0, s, s), &blocked, pt.label_gap, true);
    let tints: Vec<String> = c.palette.iter().take(quads.len()).map(|col| tint(col, &surface, qt.tint)).collect();
    let leader_stroke = ctx.telling_stroke(&surface, &tints);
    let mut crowded = Vec::new();
    for ((q, w), spot) in points.iter().zip(&wanted).zip(&placed) {
        let d = ringed[w.dot];
        let text = q.label.as_deref().unwrap_or_default();
        // Every point is labelled: one with no clear spot keeps the first one (right of
        // the point, or left at the plot's right edge) and is reported.
        let at = spot.unwrap_or_else(|| {
            crowded.push(text);
            let right = d.cx + d.r + pt.label_gap;
            let x = if right + w.w <= s { right } else { d.cx - d.r - pt.label_gap - w.w };
            Placement { x, y: d.cy - w.h / 2.0, leader: false }
        });
        if at.leader {
            items.push(Item { role: Role::Label, series: Some(0), name: None, datum: Some(w.dot), shape: leader(d, at, w.w, w.h, leader_stroke.clone()) });
        }
        items.push(Item { role: Role::Label, series: Some(0), name: None, datum: Some(w.dot), shape: ctx.text(at.x, at.y, text, Anchor::Start, Baseline::Hanging, vl.size, false, &vl.color) });
    }
    if !crowded.is_empty() {
        notes.push(format!("{} point label(s) found no clear spot and may overlap: {}", crowded.len(), crowded.join(", ")));
    }

    // --- Axes ---------------------------------------------------------------------------
    let (gap, label_lh, title_lh) = (ax.label_gap, ctx.line_height(ax.label_size), ctx.line_height(ax.title_size));
    let word = |x, y, t: &str, anchor, baseline| item(Role::Axis, ctx.text(x, y, t, anchor, baseline, ax.label_size, false, &ax.label_color));
    let title = |x, y, t: &str, anchor, baseline| item(Role::Axis, ctx.text(x, y, t, anchor, baseline, ax.title_size, false, &ax.title_color));
    // Numeric ticks, when asked for, sit between the plot and the axis words.
    let (mut bottom, mut left) = (s + gap, -gap);
    if p.ticks {
        let tick = Stroke { color: ax.color.clone(), width: ax.width, dash: None };
        let count = (s / ax.tick_spacing_x).max(2.0);
        let labelled = |(lo, hi): (f64, f64), def: &AxisDef| {
            let f = Format::for_ticks(tick_step(lo, hi, count).abs(), lo.abs().max(hi.abs()), def.format.unwrap_or(NumberFormat::Auto), false);
            ticks(lo, hi, count).into_iter().map(|t| (t, f.format(t))).collect::<Vec<_>>()
        };
        for (t, l) in labelled(xr, &xdef) {
            let x = xs.map(t);
            items.push(item(Role::Axis, Shape::Line(Line { x1: x, y1: s, x2: x, y2: s + ax.tick_length, stroke: tick.clone() })));
            items.push(word(x, s + ax.tick_length + gap, &l, Anchor::Middle, Baseline::Hanging));
        }
        let mut widest: f64 = 0.0;
        for (t, l) in labelled(yr, &ydef) {
            let y = ys.map(t);
            widest = widest.max(ctx.text_width(&l, ax.label_size));
            items.push(item(Role::Axis, Shape::Line(Line { x1: -ax.tick_length, y1: y, x2: 0.0, y2: y, stroke: tick.clone() })));
            items.push(word(-ax.tick_length - gap, y, &l, Anchor::End, Baseline::Middle));
        }
        bottom += ax.tick_length + label_lh + gap;
        left -= ax.tick_length + widest + 2.0 * gap;
    }
    // Under the plot: low at the left end, high at the right end, the title between.
    if let Some(t) = xdef.low.as_deref() {
        items.push(word(0.0, bottom, t, Anchor::Start, Baseline::Hanging));
    }
    if let Some(t) = xdef.high.as_deref() {
        items.push(word(s, bottom, t, Anchor::End, Baseline::Hanging));
    }
    if let Some(t) = xdef.title.as_deref() {
        items.push(title(s / 2.0, bottom, t, Anchor::Middle, Baseline::Hanging));
    }
    // Left of the plot, right-aligned: high at the top, low at the bottom, the title in
    // the middle (text is never rotated).
    if let Some(t) = ydef.high.as_deref() {
        items.push(word(left, 0.0, t, Anchor::End, Baseline::Hanging));
    }
    if let Some(t) = ydef.low.as_deref() {
        items.push(word(left, s - label_lh, t, Anchor::End, Baseline::Hanging));
    }
    if let Some(t) = ydef.title.as_deref() {
        items.push(title(left, s / 2.0 - title_lh / 2.0, t, Anchor::End, Baseline::Hanging));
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

    fn lines(s: &Scene, role: Role) -> Vec<Line> {
        s.items
            .iter()
            .filter(|i| i.role == role)
            .filter_map(|i| match &i.shape {
                Shape::Line(l) => Some(l.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_dividers_cross_at_the_split_on_a_square_plot() {
        let s = scene("diagram_type: quadrant\nx: {min: 0, max: 10}\nsplit: {x: 2.5, y: 0.75}\npoints: [{label: a, x: 1, y: 0.5}]\n");
        let d = lines(&s, Role::Axis);
        let (v, h) = (&d[0], &d[1]);
        let tints: Vec<Rect> = s.items.iter().filter(|i| i.role == Role::Grid).filter_map(|i| match &i.shape {
            Shape::Rect(r) => Some(r.clone()),
            _ => None,
        }).collect();
        let (x0, y0) = (tints[0].x, tints[0].y);
        let side = tints[0].w + tints[1].w;
        assert!((side - (tints[0].h + tints[2].h)).abs() < 1e-9, "the plot is square");
        assert!((v.x1 - x0 - side / 4.0).abs() < 1e-9 && v.x1 == v.x2, "x split at 2.5 of 0..10");
        assert!((h.y1 - y0 - side / 4.0).abs() < 1e-9 && h.y1 == h.y2, "y split at 0.75 of 0..1, from the top");
        assert_eq!((v.y1 - y0, v.y2 - y0), (0.0, side));
        // The tints are faint: palette slot colours at the theme's tint opacity.
        let theme = Theme::builtin("light").unwrap();
        assert_eq!(tints[0].fill, with_alpha(&theme.chart.palette[0], theme.chart.quadrant.tint));
    }

    #[test]
    fn every_point_is_labelled_and_no_number_is_shown_by_default() {
        let pts: Vec<String> = (0..12).map(|i| format!("{{label: Feature {i}, x: {}, y: {}}}", 0.4 + 0.01 * f64::from(i), 0.5 + 0.01 * f64::from(i))).collect();
        let s = scene(&format!("diagram_type: quadrant\nx: {{title: Effort, low: Low, high: High}}\npoints: [{}]\n", pts.join(", ")));
        let texts: Vec<String> = s.items.iter().filter_map(|i| match &i.shape {
            Shape::Text(t) => Some(t.text.clone()),
            _ => None,
        }).collect();
        for i in 0..12 {
            assert!(texts.contains(&format!("Feature {i}")), "Feature {i} unlabelled");
        }
        assert!(texts.iter().all(|t| t.parse::<f64>().is_err()), "no numeric ticks: {texts:?}");
        assert!(["Effort", "Low", "High"].iter().all(|w| texts.contains(&w.to_string())));
        // A crowded cluster takes leaders rather than moving its points.
        assert!(!lines(&s, Role::Label).is_empty());
    }

    #[test]
    fn ticks_true_shows_numbers() {
        let s = scene("diagram_type: quadrant\nticks: true\npoints: [{label: a, x: 0.3, y: 0.6}]\n");
        assert!(s.items.iter().any(|i| matches!(&i.shape, Shape::Text(t) if t.text == "0.4")));
    }

    #[test]
    fn an_out_of_range_point_is_rejected_with_its_path() {
        let p = ChartPayload::from_yaml("diagram_type: quadrant\npoints: [{label: a, x: 0.5, y: 0.5}, {label: b, x: 1.2, y: 0.5}, {x: 0.1, y: 0.1}]\nsplit: {y: 1}\n").unwrap();
        let errors: Vec<Issue> = issues(&p).into_iter().filter(|i| i.error).collect();
        let paths: Vec<&str> = errors.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(paths, ["split.y", "points[1].x", "points[2].label"]);
        assert!(errors[1].hint.as_deref().unwrap().contains("max"));
    }
}
