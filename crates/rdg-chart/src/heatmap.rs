//! Heatmaps: a matrix of values, each cell coloured by its value.
//!
//! Rows and columns are bands with no padding; cells are parted by the theme's surface
//! gap, never stroked. Colour comes from the theme's ramps, interpolated in OKLab
//! between their stops: `sequential` (one hue, light low to dark high) for magnitude,
//! `diverging` (two hues, the neutral at `midpoint`, equal value distances either side
//! drawing equal colour distances) for above or below a baseline. The domain is the
//! data's extent made round (d3's `nice`) unless the author sets `min` and `max`.
//! Column labels sit on top and row labels at the left, right-aligned, with no ticks or
//! gridlines; values are printed in the cells that hold them, in the fill's more
//! legible ink, one number format for every cell. A gradient legend with a few round
//! ticks sits over the matrix; a cell with no data is drawn empty and outlined.

use rdg_schema::chart::{ChartPayload, ColorScale, Labels, NumberFormat};

use crate::Issue;
use crate::chrome::{Ctx, Header, assemble, contrast};
use crate::format::Format;
use crate::mindmap::rgb;
use crate::scale::{nice, tick_step, ticks};
use crate::scene::{Anchor, BASELINE, Baseline, Card, Corners, Gradient, Hatch, HatchKind, Item, Lights, Line, Name, Path, Rect, Role, Scene, Seg, Shape, Stroke};

/// A colour in OKLab: lightness, then the green–red and blue–yellow axes.
type Lab = [f64; 3];

/// `#rgb` / `#rrggbb` in OKLab (Ottosson 2020).
fn oklab(hex: &str) -> Option<Lab> {
    let lin = |c: f64| {
        let c = c / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let [r, g, b] = rgb(hex)?.map(lin);
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    Some([
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    ])
}

/// An OKLab colour as `#rrggbb`, each channel clamped into sRGB.
fn hex([ll, a, b]: Lab) -> String {
    let l = (ll + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let m = (ll - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let s = (ll - 0.089_484_177_5 * a - 1.291_485_548_0 * b).powi(3);
    let lin = [
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
    ];
    let enc = |c: f64| {
        let c = c.clamp(0.0, 1.0);
        let v = if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    };
    let [r, g, b] = lin.map(enc);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// A theme ramp: its stops spread evenly over `t` in `[0, 1]`, mixed in OKLab between
/// neighbours.
pub(crate) struct Ramp {
    stops: Vec<Lab>,
}

impl Ramp {
    /// `None` unless there are two or more stops, all hex.
    pub(crate) fn new(stops: &[String]) -> Option<Ramp> {
        let stops: Vec<Lab> = stops.iter().map(|s| oklab(s)).collect::<Option<_>>()?;
        (stops.len() >= 2).then_some(Ramp { stops })
    }

    /// Where stop `k` sits on `t`.
    fn stop_t(&self, k: usize) -> f64 {
        k as f64 / (self.stops.len() - 1) as f64
    }

    pub(crate) fn at(&self, t: f64) -> String {
        let n = self.stops.len() - 1;
        let x = t.clamp(0.0, 1.0) * n as f64;
        let k = (x.floor() as usize).min(n - 1);
        let f = x - k as f64;
        let (a, b) = (self.stops[k], self.stops[k + 1]);
        hex([0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * f))
    }
}

/// The colour domain, its legend ticks and the number format of ticks and cells.
struct Scale {
    domain: (f64, f64),
    /// The neutral value of a diverging scale.
    mid: Option<f64>,
    ticks: Vec<f64>,
    format: Format,
}

impl Scale {
    /// The data's extent made round (d3's `nice` for about `most_ticks` ticks; a
    /// diverging domain symmetric about its midpoint, its arm made round); the author's
    /// `min` and `max` replace the round ends. The legend's ticks are the most round
    /// values, up to `most_ticks`, inside the domain.
    fn new(p: &ChartPayload, values: &[f64], most_ticks: usize) -> Scale {
        let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let most = most_ticks.max(1);
        let mid = (p.scale == ColorScale::Diverging).then(|| p.midpoint.unwrap_or(0.0));
        let round = match mid {
            Some(m) => {
                let arm = (lo - m).abs().max((hi - m).abs());
                let arm = if arm > 0.0 { nice((0.0, arm), most as f64).1 } else { 1.0 };
                (m - arm, m + arm)
            }
            None if lo < hi => nice((lo, hi), most as f64),
            // One value: a domain from zero to it (or to 1 when it is zero).
            None => (lo.min(0.0), if hi.max(0.0) > lo.min(0.0) { hi.max(0.0) } else { 1.0 }),
        };
        let domain = (p.min.unwrap_or(round.0), p.max.unwrap_or(round.1));
        let count = (1..=most).rev().map(|c| c as f64).find(|&c| ticks(domain.0, domain.1, c).len() <= most).unwrap_or(1.0);
        let step = tick_step(domain.0, domain.1, count).abs();
        let format = Format::for_ticks(step, domain.0.abs().max(domain.1.abs()), p.format.unwrap_or(NumberFormat::Auto), false);
        Scale { domain, mid, ticks: ticks(domain.0, domain.1, count), format }
    }

    /// Where `v` sits on the ramp, 0 to 1 (a diverging scale's midpoint at ½).
    fn t(&self, v: f64) -> f64 {
        let (d0, d1) = self.domain;
        let t = match self.mid {
            Some(m) if v < m => 0.5 * (v - d0) / (m - d0),
            Some(m) => 0.5 + 0.5 * (v - m) / (d1 - m),
            None => (v - d0) / (d1 - d0),
        };
        t.clamp(0.0, 1.0)
    }

    /// The value at ramp position `t` (inverse of [`Scale::t`]).
    fn value(&self, t: f64) -> f64 {
        let (d0, d1) = self.domain;
        match self.mid {
            Some(m) if t < 0.5 => d0 + t / 0.5 * (m - d0),
            Some(m) => m + (t - 0.5) / 0.5 * (d1 - m),
            None => d0 + t * (d1 - d0),
        }
    }
}

/// The grey nearest `fill` on `ink`'s side that still stands 3:1 off it, the contrast a
/// mark that carries meaning needs (WCAG 1.4.11); `ink` itself when no grey does.
fn faint_ink(fill: &str, ink: &str) -> String {
    let lum = |c: &str| contrast(c, "#000000");
    let ink_darker = lum(ink) < lum(fill);
    (0..=255u8)
        .map(|g| format!("#{g:02x}{g:02x}{g:02x}"))
        .filter(|g| (lum(g) < lum(fill)) == ink_darker && contrast(g, fill) >= 3.0)
        .min_by(|a, b| contrast(a, fill).total_cmp(&contrast(b, fill)))
        .unwrap_or_else(|| ink.to_string())
}

/// The theme ramp `p.scale` draws with.
fn ramp_of<'a>(p: &ChartPayload, ctx: &'a Ctx) -> (&'static str, &'a [String]) {
    let c = &ctx.theme.chart;
    match p.scale {
        ColorScale::Sequential => ("sequential", &c.sequential),
        ColorScale::Diverging => ("diverging", &c.diverging),
    }
}

/// Every problem with a heatmap payload drawn in `ctx`'s theme.
pub(crate) fn issues(p: &ChartPayload, ctx: &Ctx) -> Vec<Issue> {
    let mut issues = Vec::new();
    let other_fields = [
        ("categories", !p.categories.is_empty()),
        ("series", !p.series.is_empty()),
        ("data", p.data.is_some()),
        ("slices", !p.slices.is_empty()),
        ("root", p.root.is_some()),
        ("x", p.x.is_some()),
        ("y", p.y.is_some()),
    ];
    for (field, set) in other_fields {
        if set {
            issues.push(Issue::error(field, &format!("`{field}` is not a heatmap field; a heatmap is drawn from `rows`, `columns` and `values`")));
        }
    }
    let (name, stops) = ramp_of(p, ctx);
    if Ramp::new(stops).is_none() || (p.scale == ColorScale::Diverging && stops.len() % 2 == 0) {
        let need = if p.scale == ColorScale::Diverging { "an odd number of hex colours, the neutral in the middle" } else { "two or more hex colours" };
        issues.push(Issue::error("theme", &format!("the theme's `chart.{name}` ramp needs {need}")));
    }
    if p.rows.is_empty() {
        issues.push(Issue::error("rows", "a heatmap needs `rows`: one label per list in `values`"));
    }
    if p.columns.is_empty() {
        issues.push(Issue::error("columns", "a heatmap needs `columns`: one label per value in a row"));
    }
    if p.values.is_empty() {
        issues.push(Issue::error("values", "a heatmap needs `values`: one list per row, one number (or null) per column"));
        return issues;
    }
    if !p.rows.is_empty() && p.values.len() != p.rows.len() {
        issues.push(Issue::error("values", &format!("{} row(s) of values for {} rows", p.values.len(), p.rows.len())));
    }
    for (i, row) in p.values.iter().enumerate() {
        if !p.columns.is_empty() && row.len() != p.columns.len() {
            issues.push(Issue::error(&format!("values[{i}]"), &format!("{} value(s) for {} columns", row.len(), p.columns.len())));
        }
        for (j, v) in row.iter().enumerate() {
            if v.is_some_and(|v| !v.is_finite()) {
                issues.push(Issue::error(&format!("values[{i}][{j}]"), "expected a finite number, or null for no data"));
            }
        }
    }
    let values: Vec<f64> = p.values.iter().flatten().flatten().copied().filter(|v| v.is_finite()).collect();
    if values.is_empty() {
        issues.push(Issue::error("values", "every cell is null: there is nothing to colour"));
    }
    if p.scale == ColorScale::Sequential && p.midpoint.is_some() {
        issues.push(Issue::warning("midpoint", "only `scale: diverging` has a midpoint; it is ignored"));
    }
    if let (Some(min), Some(max)) = (p.min, p.max) {
        if min >= max {
            issues.push(Issue::error("min", &format!("min ({min}) must be below max ({max})")));
        }
    }
    if p.scale == ColorScale::Diverging {
        let m = p.midpoint.unwrap_or(0.0);
        if p.min.is_some_and(|min| min >= m) || p.max.is_some_and(|max| max <= m) {
            issues.push(Issue::error("midpoint", &format!("the midpoint ({m}) must lie between `min` and `max`")));
        }
    }
    if values.iter().any(|v| p.min.is_some_and(|m| *v < m) || p.max.is_some_and(|m| *v > m)) {
        issues.push(Issue::warning("values", "some values lie beyond `min`/`max`; they take the colour at the ramp's end"));
    }
    if !p.columns.is_empty() {
        let ax = &ctx.theme.chart.axis;
        let widest = p.columns.iter().map(|c| ctx.text_width(&c.name, ax.label_size)).fold(0.0, f64::max);
        let room = ctx.theme.chart.plot.width / p.columns.len() as f64;
        if widest + ax.label_gap > room {
            issues.push(Issue {
                error: false,
                path: "columns".into(),
                message: format!("the widest column label needs {:.0} px, but {} columns leave {:.0} px each: the labels run into each other", widest + ax.label_gap, p.columns.len(), room),
                hint: Some("shorten the column labels (abbreviate, or name the unit in `description`); labels never rotate".into()),
            });
        }
    }
    issues
}

/// The side of a cell's band: square cells as big as the theme's plot allows (up to
/// `max_cell`); a column widens only to hold its label and values (never past an equal
/// share of the plot's width), a row only to hold a line of its label (the plot grows
/// down for it).
fn cell_size(ctx: &Ctx, p: &ChartPayload, value_width: f64) -> (f64, f64) {
    let c = &ctx.theme.chart;
    let (ax, hm) = (&c.axis, &c.heatmap);
    let (cols, rows) = (p.columns.len() as f64, p.rows.len() as f64);
    let base = (c.plot.width / cols).min(c.plot.height / rows).min(hm.max_cell);
    let label_w = p.columns.iter().map(|s| ctx.text_width(&s.name, ax.label_size)).fold(0.0, f64::max) + ax.label_gap;
    let w = base.max(label_w).max(value_width + hm.gap).min(c.plot.width / cols);
    let h = base.max(ctx.line_height(ax.label_size));
    (w, h)
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    // `crate::layout` refused any payload with errors, so the matrix is whole and the
    // ramp parses.
    let c = &ctx.theme.chart;
    let (ax, hm, vl, lg) = (&c.axis, &c.heatmap, &c.value_label, &c.legend);
    let ramp = Ramp::new(ramp_of(p, ctx).1).expect("validated: the ramp has two or more hex stops");
    let values: Vec<f64> = p.values.iter().flatten().flatten().copied().collect();
    let scale = Scale::new(p, &values, hm.legend_ticks);
    let fmt = scale.format.for_values(&values);
    let mut notes = Vec::new();
    // Where the theme hatches (mono), its greys cannot tell a diverging ramp's two arms
    // apart, so both arms run to one grey and the arm above the midpoint carries the
    // 45° hatch: the sign is read from the pattern, the size from the lightness. The
    // hatch is the faintest grey that still marks it, so it shifts its cell's tone as
    // little as it can.
    let hatch_above = |v: f64, fill: &str| {
        let color = || faint_ink(fill, ctx.ink_on(fill));
        scale.mid.filter(|&m| c.hatch && v > m).map(|_| Hatch { kind: HatchKind::Forward, color: color(), spacing: c.hatch_spacing, width: c.hatch_width })
    };

    // --- Cells and their labels ---------------------------------------------------------
    let widest_value = values.iter().map(|&v| ctx.text_width(&fmt.format(v), vl.size)).fold(0.0, f64::max);
    let value_room = if p.labels == Labels::Off { 0.0 } else { widest_value + 2.0 * vl.padding };
    let (w, h) = cell_size(ctx, p, value_room);
    // The smallest a cell comes out once its edges are on whole pixels.
    let (cw, ch) = (w.floor() - hm.gap, h.floor() - hm.gap);
    let lh = ctx.line_height(vl.size);
    let fits = |v: f64| ctx.text_width(&fmt.format(v), vl.size) + 2.0 * vl.padding <= cw && lh <= ch;
    let cells = p.rows.len() * p.columns.len();
    let show = match p.labels {
        Labels::Off => false,
        Labels::On => true,
        Labels::Auto => {
            let (big, all_fit) = (cw.min(ch) >= hm.label_min_cell && cells <= hm.label_max_cells, values.iter().all(|&v| fits(v)));
            if !big {
                notes.push(format!("cells are under {} px or more than {}, so their values are left off (`labels: true` prints them)", hm.label_min_cell, hm.label_max_cells));
            } else if !all_fit {
                notes.push("some values are wider than their cells, so values are left off".to_string());
            }
            big && all_fit
        }
    };

    let mut items: Vec<Item> = Vec::new();
    let item = |role, shape| Item { role, series: None, name: None, datum: None, shape };
    let text = |x, y, s: &str, anchor, baseline, size, color: &str| ctx.text(x, y, s, anchor, baseline, size, false, color);
    let lh_axis = ctx.line_height(ax.label_size);
    let row_gutter = p.rows.iter().map(|r| ctx.text_width(r, ax.label_size)).fold(0.0, f64::max) + ax.label_gap;
    let surface = p.canvas.as_ref().and_then(|c| c.background.as_deref()).unwrap_or(&ctx.theme.canvas.background);
    let empty_stroke = Stroke { dash: Some(hm.empty_dash.clone()), ..ctx.telling_stroke(surface, &[]) };
    // An outlined, unfilled box, its stroke inside `(x, y, w, h)`.
    let outline = |x: f64, y: f64, w: f64, h: f64| {
        let i = empty_stroke.width / 2.0;
        let (x0, y0, x1, y1) = (x + i, y + i, x + w - i, y + h - i);
        Shape::Path(Path { segs: vec![Seg::Move(x0, y0), Seg::Line(x1, y0), Seg::Line(x1, y1), Seg::Line(x0, y1), Seg::Close], fill: None, stroke: Some(empty_stroke.clone()) })
    };

    // --- Legend: title, gradient bar, ticks, and a no-data key --------------------------
    let mut top = 0.0;
    let has_empty = p.values.iter().flatten().any(Option::is_none);
    if p.legend.unwrap_or(true) {
        let left = -row_gutter;
        let mut y = 0.0;
        if let Some(t) = p.legend_title.as_deref() {
            let title_lh = ctx.line_height(ax.title_size);
            items.push(item(Role::Legend, text(left, y, t, Anchor::Start, Baseline::Hanging, ax.title_size, &ax.title_color)));
            y += title_lh + ax.label_gap / 2.0;
        }
        let width = hm.legend_width;
        let (d0, d1) = scale.domain;
        let along = |v: f64| (v - d0) / (d1 - d0) * width;
        // Half a tick label reaches past its tick: the no-data key clears the last one.
        let reach = |t: Option<&f64>, from_end: bool| {
            t.map_or(0.0, |&t| {
                let inset = if from_end { width - along(t) } else { along(t) };
                (ctx.text_width(&scale.format.format(t), ax.label_size) / 2.0 - inset).max(0.0)
            })
        };
        // The bar and the first label both start at the title's left edge: that label is
        // drawn off its tick's centre by the half that would reach out, as far as the
        // second label leaves room; only what is left over moves the bar in.
        let over = reach(scale.ticks.first(), false);
        let nudge = match scale.ticks[..] {
            [a, b, ..] => {
                let labels = [a, b].map(|t| ctx.text_width(&scale.format.format(t), ax.label_size));
                over.min((along(b) - along(a) - (labels[0] + labels[1]) / 2.0 - ax.label_gap).max(0.0))
            }
            _ => over,
        };
        let x0 = (left + over - nudge).round();
        let at = |v: f64| x0 + along(v);
        // One shape: pieces would show the canvas at their joins at a fractional zoom.
        let stops = (0..ramp.stops.len()).map(|k| ramp.stop_t(k)).map(|t| (along(scale.value(t)) / width, ramp.at(t))).collect();
        items.push(item(Role::Legend, Shape::Gradient(Gradient { x: x0, y, w: width, h: hm.legend_height, stops })));
        // The hatched arm's hatch over the bar, as on the cells: its ink follows the
        // fill, so the bar's arm is cut into pieces a hatch spacing wide, each taking the
        // hatch of the value at its middle.
        if let Some(m) = scale.mid.filter(|_| c.hatch) {
            let (xa, xb) = (at(m).round(), at(d1).round());
            let pieces = ((xb - xa) / c.hatch_spacing).ceil().max(1.0);
            for k in 0..pieces as usize {
                let (pa, pb) = ((xa + (xb - xa) * k as f64 / pieces).round(), (xa + (xb - xa) * (k + 1) as f64 / pieces).round());
                let v = d0 + ((pa + pb) / 2.0 - x0) / width * (d1 - d0);
                let hatch = hatch_above(v, &ramp.at(scale.t(v)));
                items.push(item(Role::Legend, Shape::Rect(Rect { x: pa, y, w: pb - pa, h: hm.legend_height, fill: "none".into(), corners: Corners::default(), hatch })));
            }
        }
        let bar_bottom = y + hm.legend_height;
        let tick_stroke = Stroke { color: ax.color.clone(), width: ax.width, dash: None };
        for (k, &t) in scale.ticks.iter().enumerate() {
            let x = at(t).round();
            items.push(item(Role::Legend, Shape::Line(Line { x1: x, y1: bar_bottom, x2: x, y2: bar_bottom + ax.tick_length, stroke: tick_stroke.clone() })));
            let label_top = bar_bottom + ax.tick_length + hm.legend_label_gap;
            let label_x = if k == 0 { x + nudge } else { x };
            items.push(item(Role::Legend, text(label_x, label_top, &scale.format.format(t), Anchor::Middle, Baseline::Hanging, ax.label_size, &ax.label_color)));
        }
        if has_empty {
            let mid = y + hm.legend_height / 2.0;
            let sx = (x0 + width + reach(scale.ticks.last(), true) + lg.item_gap).round();
            items.push(item(Role::Legend, outline(sx, (mid - lg.swatch / 2.0).round(), lg.swatch, lg.swatch)));
            items.push(item(Role::Legend, text(sx + lg.swatch + lg.gap, mid, "No data", Anchor::Start, Baseline::Middle, lg.size, &lg.color)));
        }
        top = (bar_bottom + ax.tick_length + hm.legend_label_gap + lh_axis + ctx.tokens.px(2.0)).round();
    }

    // --- Column labels on top, row labels at the left -----------------------------------
    // Band edges on whole pixels, so cells are crisp and every gap is the same.
    let edge = |k: usize, size: f64| (k as f64 * size).round();
    let col_bottom = top + lh_axis;
    for (j, col) in p.columns.iter().enumerate() {
        let x = (edge(j, w) + edge(j + 1, w)) / 2.0;
        items.push(item(Role::Axis, text(x, col_bottom - (1.0 - BASELINE) * lh_axis, &col.name, Anchor::Middle, Baseline::Alphabetic, ax.label_size, &ax.label_color)).of(cells + p.rows.len() + j));
    }
    let grid_top = (col_bottom + ax.label_gap).round();
    for (i, row) in p.rows.iter().enumerate() {
        items.push(item(Role::Axis, text(-ax.label_gap, grid_top + (edge(i, h) + edge(i + 1, h)) / 2.0, row, Anchor::End, Baseline::Middle, ax.label_size, &ax.label_color)).of(cells + i));
    }

    // --- The matrix -----------------------------------------------------------------------
    for (i, row) in p.values.iter().enumerate() {
        for (j, v) in row.iter().enumerate() {
            let (x, y) = (edge(j, w) + hm.gap / 2.0, grid_top + edge(i, h) + hm.gap / 2.0);
            let (cw, ch) = (edge(j + 1, w) - edge(j, w) - hm.gap, edge(i + 1, h) - edge(i, h) - hm.gap);
            let datum = i * row.len() + j;
            let place = format!("{} · {}", p.rows[i], p.columns[j].name);
            let Some(v) = *v else {
                items.push(Item { role: Role::Mark, series: None, name: Some(Name::new(&place, ": ", "no data")), datum: Some(datum), shape: outline(x, y, cw, ch) });
                continue;
            };
            let fill = ramp.at(scale.t(v));
            let label = fmt.format(v);
            let hatch = hatch_above(v, &fill);
            let hatched = hatch.is_some();
            let rect = Rect { x, y, w: cw, h: ch, fill: fill.clone(), corners: Corners::uniform(hm.radius), hatch };
            items.push(Item { role: Role::Mark, series: None, name: Some(Name::new(&place, ": ", &label)), datum: Some(datum), shape: Shape::Rect(rect) });
            if show && fits(v) {
                let value = text(x + cw / 2.0, y + ch / 2.0, &label, Anchor::Middle, Baseline::Middle, vl.size, ctx.ink_on(&fill));
                match value {
                    // On a hatched cell the value sits on a chip of the plain fill, so the
                    // hatch never runs through its text.
                    Shape::Text(t) if hatched => {
                        let (chip_w, chip_h) = ((t.width + 2.0 * vl.padding).round().min(cw), (lh + vl.padding).round().min(ch));
                        let (chip_x, chip_y) = ((x + (cw - chip_w) / 2.0).round(), (y + (ch - chip_h) / 2.0).round());
                        let chip = Card { x: chip_x, y: chip_y, w: chip_w, h: chip_h, fill: Some(fill), radius: 0.0, underline: None, lines: vec![t] };
                        items.push(item(Role::Label, Shape::Card(chip)).of(datum));
                    }
                    value => items.push(item(Role::Label, value).of(datum)),
                }
            }
        }
    }

    let header = Header { title: p.title.as_deref(), description: p.description.as_deref(), legend: Vec::new() };
    let canvas = p.canvas.as_ref();
    let lights = Lights::Cross { rows: p.rows.len(), columns: p.columns.len() };
    Scene { lights, ..assemble(ctx, items, &header, canvas.and_then(|c| c.margin), canvas.and_then(|c| c.background.as_deref()), notes) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Text;
    use rdg_render_core::theme::Theme;

    fn payload(yaml: &str) -> ChartPayload {
        ChartPayload::from_yaml(yaml).unwrap()
    }

    fn scene_in(yaml: &str, theme: &str) -> Scene {
        crate::layout(&payload(yaml), &Theme::builtin(theme).unwrap()).unwrap()
    }

    fn scene(yaml: &str) -> Scene {
        scene_in(yaml, "light")
    }

    fn cells(s: &Scene) -> Vec<&Item> {
        s.items.iter().filter(|i| i.role == Role::Mark).collect()
    }

    fn fill(i: &Item) -> Option<&str> {
        match &i.shape {
            Shape::Rect(r) => Some(&r.fill),
            Shape::Path(p) => p.fill.as_deref(),
            _ => None,
        }
    }

    const SEQ: &str = "diagram_type: heatmap\nrows: [Mon, Tue]\ncolumns: [a, b, c]\nvalues: [[0, 5, 10], [20, 30, 40]]\n";
    const DIV: &str = "diagram_type: heatmap\nscale: diverging\nrows: [x]\ncolumns: [a, b, c]\nvalues: [[-40, 0, 25]]\n";

    #[test]
    fn the_data_are_the_cells_then_the_row_and_column_labels() {
        let s = scene(SEQ);
        assert_eq!(s.lights, Lights::Cross { rows: 2, columns: 3 });
        assert_eq!(cells(&s).iter().filter_map(|i| i.datum).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5]);
        let label = |d: usize| s.items.iter().find_map(|i| if let (Some(datum), Shape::Text(t)) = (i.datum, &i.shape) { (datum == d).then_some(t.text.as_str()) } else { None });
        assert_eq!([6, 7, 8, 9, 10].map(label), [Some("Mon"), Some("Tue"), Some("a"), Some("b"), Some("c")]);
    }

    #[test]
    fn min_midpoint_and_max_take_the_ramp_ends_and_the_neutral() {
        let theme = Theme::builtin("light").unwrap();
        let (seq, div) = (&theme.chart.sequential, &theme.chart.diverging);
        let s = scene(SEQ);
        let fills: Vec<&str> = cells(&s).into_iter().filter_map(fill).collect();
        assert_eq!(fills[0], seq[0], "0 is the domain's low end");
        assert_eq!(fills[5], seq[seq.len() - 1], "40 is the domain's high end");
        let s = scene(DIV);
        let fills: Vec<&str> = cells(&s).into_iter().filter_map(fill).collect();
        assert_eq!(fills, [div[0].as_str(), div[1].as_str(), fills[2]], "−40 is the low pole, 0 the neutral");
        // The domain is symmetric, so 25 of 40 is short of the high pole.
        assert_ne!(fills[2], div[2]);
    }

    #[test]
    fn a_diverging_domain_is_symmetric_about_its_midpoint() {
        let s = Scale::new(&payload(DIV), &[-40.0, 0.0, 25.0], 5);
        assert_eq!(s.domain, (-40.0, 40.0));
        assert_eq!(s.t(0.0), 0.5);
        let s = Scale::new(&payload(&format!("{DIV}midpoint: 10\n")), &[-40.0, 0.0, 25.0], 5);
        assert!((s.domain.0 + s.domain.1) / 2.0 == 10.0 && s.domain.0 <= -40.0, "{:?}", s.domain);
        assert_eq!(s.t(10.0), 0.5);
    }

    #[test]
    fn the_legend_has_three_to_five_round_ticks_and_hugs_the_data() {
        for (lo, hi) in [(0.0, 30.0), (1.0, 31.0), (0.0, 1.1), (-3.0, 870.0), (0.2, 0.9)] {
            let s = Scale::new(&payload(SEQ), &[lo, hi], 5);
            assert!((3..=5).contains(&s.ticks.len()), "{lo}..{hi}: {:?}", s.ticks);
            assert!(s.domain.0 <= lo && s.domain.1 >= hi);
        }
        let s = Scale::new(&payload(SEQ), &[0.0, 41.0], 5);
        assert_eq!((s.domain, s.ticks.as_slice()), ((0.0, 50.0), &[0.0, 20.0, 40.0][..]), "the domain hugs the data");
        let s = Scale::new(&payload(DIV), &[-31.0, 41.2], 5);
        assert_eq!((s.domain, s.ticks.as_slice()), ((-50.0, 50.0), &[-40.0, -20.0, 0.0, 20.0, 40.0][..]));
    }

    #[test]
    fn oklab_interpolation_is_monotonic_in_lightness() {
        for theme in ["light", "dark", "mono-light", "mono-dark"] {
            let t = Theme::builtin(theme).unwrap();
            let ramp = Ramp::new(&t.chart.sequential).unwrap();
            let l: Vec<f64> = (0..=200).map(|i| oklab(&ramp.at(f64::from(i) / 200.0)).unwrap()[0]).collect();
            let rising = l[200] > l[0];
            assert!(l.windows(2).all(|p| if rising { p[1] >= p[0] - 1e-3 } else { p[1] <= p[0] + 1e-3 }), "{theme}: {l:?}");
            // Each arm of the diverging ramp runs one way from its pole to the neutral.
            let div = Ramp::new(&t.chart.diverging).unwrap();
            for (a, b) in [(0, 100), (100, 200)] {
                let l: Vec<f64> = (a..=b).map(|i| oklab(&div.at(f64::from(i) / 200.0)).unwrap()[0]).collect();
                let rising = l[l.len() - 1] > l[0];
                assert!(l.windows(2).all(|p| if rising { p[1] >= p[0] - 1e-3 } else { p[1] <= p[0] + 1e-3 }), "{theme} diverging arm");
            }
        }
        // A stop comes back as itself, so the ends are exact.
        for c in ["#cce3fd", "#0e3d7e", "#efefef", "#dd3f40", "#262626"] {
            assert_eq!(hex(oklab(c).unwrap()), c);
        }
    }

    #[test]
    fn a_cell_label_flips_to_white_on_a_dark_cell() {
        let theme = Theme::builtin("light").unwrap();
        let s = scene(SEQ);
        let labels: Vec<&Text> = s.items.iter().filter(|i| i.role == Role::Label).filter_map(|i| if let Shape::Text(t) = &i.shape { Some(t) } else { None }).collect();
        assert_eq!(labels.len(), 6, "every cell is big enough for its value");
        let (low, high) = (labels.iter().find(|t| t.text == "0").unwrap(), labels.iter().find(|t| t.text == "40").unwrap());
        assert_eq!(low.color, theme.chart.value_label.on_light);
        assert_eq!(high.color, theme.chart.value_label.on_dark);
    }

    #[test]
    fn a_null_cell_has_no_fill_and_no_label() {
        let s = scene("diagram_type: heatmap\nrows: [a, b]\ncolumns: [x, y]\nvalues: [[1, null], [3, 4]]\n");
        let cells = cells(&s);
        assert_eq!(cells.len(), 4);
        let empty = cells.iter().find(|i| i.name.as_deref() == Some("a · y: no data")).unwrap();
        let Shape::Path(p) = &empty.shape else { panic!("an empty cell is an outline") };
        assert!(p.fill.is_none() && p.stroke.is_some());
        assert_eq!(s.items.iter().filter(|i| i.role == Role::Label).count(), 3);
        assert!(s.items.iter().any(|i| matches!(&i.shape, Shape::Text(t) if t.text == "No data")), "the legend explains the empty cell");
    }

    #[test]
    fn a_matrix_of_the_wrong_shape_names_the_row() {
        let theme = Theme::builtin("light").unwrap();
        let p = payload("diagram_type: heatmap\nrows: [a, b, c, d]\ncolumns: [x, y]\nvalues: [[1, 2], [3, 4], [5, 6], [7]]\n");
        let issues = crate::validate(&p, &theme);
        assert!(issues.iter().any(|i| i.error && i.path == "values[3]" && i.message.contains("1 value(s) for 2 columns")), "{issues:?}");
        let p = payload("diagram_type: heatmap\nrows: [a, b]\ncolumns: [x]\nvalues: [[1]]\n");
        assert!(crate::validate(&p, &theme).iter().any(|i| i.error && i.path == "values"));
        assert!(crate::layout(&p, &theme).is_err());
    }

    #[test]
    fn cells_are_square_and_parted_by_the_surface_gap() {
        let theme = Theme::builtin("light").unwrap();
        let s = scene(SEQ);
        let boxes: Vec<(f64, f64, f64, f64)> = cells(&s).iter().map(|i| i.shape.bounds()).collect();
        let (a, b, d) = (boxes[0], boxes[1], boxes[3]);
        assert_eq!(b.0 - a.2, theme.chart.heatmap.gap, "neighbours in a row");
        assert_eq!(d.1 - a.3, theme.chart.heatmap.gap, "neighbours in a column");
        assert_eq!(a.2 - a.0, a.3 - a.1, "square");
        assert_eq!(a.2 - a.0, theme.chart.heatmap.max_cell - theme.chart.heatmap.gap, "a small matrix takes the largest cell");
    }

    #[test]
    fn column_labels_sit_on_top_and_row_labels_right_aligned_at_the_left() {
        let s = scene(SEQ);
        let first = cells(&s)[0].shape.bounds();
        let axis: Vec<&Text> = s.items.iter().filter(|i| i.role == Role::Axis).filter_map(|i| if let Shape::Text(t) = &i.shape { Some(t) } else { None }).collect();
        let col = axis.iter().find(|t| t.text == "a").unwrap();
        assert!(col.top() + col.height < first.1 && (col.x - (first.0 + first.2) / 2.0).abs() <= 1.0);
        let row = axis.iter().find(|t| t.text == "Mon").unwrap();
        assert!(row.anchor == Anchor::End && row.x < first.0);
        assert!(!s.items.iter().any(|i| i.role == Role::Grid), "no gridlines");
    }

    #[test]
    fn the_colour_scale_is_one_bar_with_a_stop_per_ramp_colour() {
        let theme = Theme::builtin("light").unwrap();
        for (yaml, ramp) in [(SEQ, &theme.chart.sequential), (DIV, &theme.chart.diverging)] {
            let s = scene(yaml);
            let bars: Vec<&Gradient> = s.items.iter().filter_map(|i| if let Shape::Gradient(g) = &i.shape { Some(g) } else { None }).collect();
            assert_eq!(bars.len(), 1, "one shape has no join to show a seam");
            assert_eq!(bars[0].w, theme.chart.heatmap.legend_width);
            assert_eq!(bars[0].stops.iter().map(|(_, c)| c).collect::<Vec<_>>(), ramp.iter().collect::<Vec<_>>());
            let last = (ramp.len() - 1) as f64;
            assert!(bars[0].stops.iter().enumerate().all(|(k, (at, _))| (at - k as f64 / last).abs() < 1e-9), "{:?}", bars[0].stops);
        }
        // A midpoint off the middle of the domain takes its neutral stop with it.
        let s = scene(&format!("{DIV}min: -50\nmax: 150\n"));
        assert!(s.items.iter().any(|i| matches!(&i.shape, Shape::Gradient(g) if (g.stops[1].0 - 0.25).abs() < 1e-9)));
        assert!(scene(&format!("{SEQ}legend: false\n")).items.iter().all(|i| i.role != Role::Legend));
    }

    #[test]
    fn the_colour_scale_and_its_first_label_start_under_the_legend_title() {
        // The last: tick labels so wide that the first has room to give way only in part.
        let close = "diagram_type: heatmap\nrows: [x]\ncolumns: [a, b]\n";
        for (yaml, flush) in [(SEQ.to_string(), true), (DIV.to_string(), true), (format!("{close}values: [[100, 300]]\n"), true), (format!("{close}values: [[1000, 3000]]\n"), false)] {
            let s = scene(&format!("{yaml}legend_title: Deploys\n"));
            let texts: Vec<&Text> = s.items.iter().filter(|i| i.role == Role::Legend).filter_map(|i| if let Shape::Text(t) = &i.shape { Some(t) } else { None }).collect();
            let bar = s.items.iter().find_map(|i| if let Shape::Gradient(g) = &i.shape { Some(g) } else { None }).unwrap();
            assert!((bar.x - texts[0].left()).abs() <= 0.5 || !flush, "the bar at {} under a title at {}: {yaml}", bar.x, texts[0].left());
            assert!(texts[1].left() >= texts[0].left() - 0.5, "the first label stays right of the title's edge: {yaml}");
            let gap = |a: &Text, b: &Text| b.left() - a.left() - a.width;
            assert!(gap(texts[1], texts[2]) >= gap(texts[2], texts[3]).min(5.0), "the first label keeps clear of the second: {yaml}");
        }
    }

    #[test]
    fn values_are_left_off_cells_too_small_to_hold_them() {
        let cols: Vec<String> = (0..60).map(|i| i.to_string()).collect();
        let yaml = format!("diagram_type: heatmap\nrows: [a]\ncolumns: [{}]\nvalues: [[{}]]\n", cols.join(", "), cols.join(", "));
        let s = scene(&yaml);
        assert!(s.items.iter().all(|i| i.role != Role::Label) && !s.notes.is_empty());
    }

    #[test]
    fn column_labels_too_wide_for_the_plot_warn() {
        let theme = Theme::builtin("light").unwrap();
        let cols: Vec<String> = (0..12).map(|i| format!("a long column {i}")).collect();
        let p = payload(&format!("diagram_type: heatmap\nrows: [a]\ncolumns: [{}]\nvalues: [[{}]]\n", cols.join(", "), ["1"; 12].join(", ")));
        let issues = crate::validate(&p, &theme);
        assert!(issues.iter().any(|i| !i.error && i.path == "columns" && i.hint.is_some()), "{issues:?}");
    }

    #[test]
    fn in_mono_a_diverging_cell_carries_its_sign_in_a_hatch() {
        let yaml = "diagram_type: heatmap\nscale: diverging\nrows: [x]\ncolumns: [a, b, c, d]\nvalues: [[-20, 20, -35, 35]]\n";
        for theme in ["mono-light", "mono-dark"] {
            let s = scene_in(yaml, theme);
            let rects: Vec<&Rect> = cells(&s).into_iter().filter_map(|i| if let Shape::Rect(r) = &i.shape { Some(r) } else { None }).collect();
            for pair in rects.chunks(2) {
                let (below, above) = (pair[0], pair[1]);
                assert_eq!(below.fill, above.fill, "{theme}: equal distances from the midpoint get equal lightness");
                assert!(below.hatch.is_none() && above.hatch.is_some(), "{theme}: only the arm above the midpoint is hatched");
                let h = above.hatch.as_ref().unwrap();
                assert!(contrast(&h.color, &above.fill) >= 3.0, "{theme}: the hatch stands 3:1 off its cell");
            }
            // The value on a hatched cell sits on a chip of the plain fill, inside the cell.
            let chips: Vec<&Card> = s.items.iter().filter_map(|i| if let Shape::Card(c) = &i.shape { Some(c) } else { None }).collect();
            assert_eq!(chips.len(), 2, "{theme}");
            for (chip, cell) in chips.iter().zip([rects[1], rects[3]]) {
                let t = &chip.lines[0];
                assert!(chip.fill.as_deref() == Some(cell.fill.as_str()) && t.left() >= chip.x && t.left() + t.width <= chip.x + chip.w, "{theme}: the text is on its chip");
                assert!(chip.x >= cell.x && chip.x + chip.w <= cell.x + cell.w && chip.y >= cell.y && chip.y + chip.h <= cell.y + cell.h, "{theme}: the chip is inside its cell");
            }
            // The legend's bar shows the same cue: hatched right of the midpoint only.
            let mid = s.items.iter().find_map(|i| if let Shape::Text(t) = &i.shape { (i.role == Role::Legend && t.text == "0").then_some(t.x) } else { None }).unwrap();
            let keys: Vec<&Rect> = s.items.iter().filter(|i| i.role == Role::Legend).filter_map(|i| if let Shape::Rect(r) = &i.shape { Some(r) } else { None }).collect();
            assert!(!keys.is_empty() && keys.iter().all(|r| r.hatch.is_some() && r.x >= mid - 1.0), "{theme}: {keys:?}");
        }
        // The colour themes tell the arms apart by hue: no hatch.
        for theme in ["light", "dark"] {
            assert!(cells(&scene_in(yaml, theme)).iter().all(|i| !matches!(&i.shape, Shape::Rect(r) if r.hatch.is_some())), "{theme}");
        }
        // A sequential scale has one arm, so nothing to sign.
        assert!(cells(&scene_in(SEQ, "mono-light")).iter().all(|i| !matches!(&i.shape, Shape::Rect(r) if r.hatch.is_some())));
    }

    #[test]
    fn a_dark_theme_starts_the_ramp_from_the_canvas() {
        let theme = Theme::builtin("dark").unwrap();
        let s = scene_in(SEQ, "dark");
        let low = cells(&s).into_iter().find_map(fill).unwrap();
        let canvas = oklab(&theme.canvas.background).unwrap()[0];
        let (l_low, l_high) = (oklab(low).unwrap()[0], oklab(&theme.chart.sequential[6]).unwrap()[0]);
        assert!((l_low - canvas).abs() < (l_high - canvas).abs(), "low values recede toward the dark canvas");
    }
}
