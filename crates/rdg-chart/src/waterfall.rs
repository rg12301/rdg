//! Waterfalls: each change floats from the running total, each total stands on zero.
//!
//! A step is a change (a bar from the running total to the total after it, in the
//! theme's increase or decrease colour) or a `total` (a bar from zero to the running
//! total, in the neutral colour). A thin connector runs from each bar's end to the next
//! bar's start at the level they share. Every bar is labelled past its outer end: a
//! change with its sign (`+12`, `−8`), a total with its value. The value axis, band,
//! data-end rounding and gaps are the bar chart's; category labels wrap at spaces and
//! never rotate, and the plot widens only when one word is wider than its band.

use rdg_layout::wrap_label;
use rdg_schema::chart::{ChartPayload, Labels};

use crate::Issue;
use crate::axis::ValueAxis;
use crate::bar::zero_axis_issues;
use crate::chrome::{Ctx, Header, LegendEntry, assemble};
use crate::scale::Band;
use crate::scene::{Anchor, BASELINE, Baseline, Corners, Item, Line, Name, Rect, Role, Scene, Shape, Side, Stroke};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Increase,
    Decrease,
    Total,
}

impl Kind {
    /// Legend order, and the hatch slot each kind takes in hatched themes.
    const ALL: [Kind; 3] = [Kind::Increase, Kind::Decrease, Kind::Total];

    fn slot(self) -> usize {
        match self {
            Kind::Total => 0,
            Kind::Increase => 1,
            Kind::Decrease => 2,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Increase => "Increase",
            Kind::Decrease => "Decrease",
            Kind::Total => "Total",
        }
    }
}

/// One bar: from `start` to `end` (a total's start is 0).
#[derive(Debug, Clone, PartialEq)]
struct Step {
    label: String,
    start: f64,
    end: f64,
    kind: Kind,
}

impl Step {
    /// What its label shows: the change, or the total.
    fn value(&self) -> f64 {
        self.end - self.start
    }
}

/// The steps with their running totals, and every problem with them.
fn read(p: &ChartPayload) -> (Vec<Step>, Vec<Issue>) {
    let mut issues = Vec::new();
    let mut steps = Vec::new();
    let mut running = 0.0;
    for (i, s) in p.steps.iter().enumerate() {
        let path = format!("steps[{i}]");
        if s.label.trim().is_empty() {
            issues.push(Issue::error(&format!("{path}.label"), "a step needs a label"));
        }
        match s.value {
            Some(v) if !v.is_finite() => {
                issues.push(Issue::error(&format!("{path}.value"), &format!("`{v}` is not a finite number")));
                continue;
            }
            // The first step's stated total is the opening balance.
            Some(v) if s.total && i == 0 => running = v,
            Some(v) if s.total && (v - running).abs() > 1e-9 * running.abs().max(1.0) => {
                let message = format!("`{}` states {v}, but the steps before it sum to {running}", s.label);
                issues.push(Issue { error: true, path: format!("{path}.value"), message, hint: Some("drop the total's `value` (it is the running total) or fix a step".into()) });
            }
            Some(_) if s.total => {}
            None if s.total => {}
            None => {
                issues.push(Issue::error(&format!("{path}.value"), "a change needs a `value` (or mark the step `total: true`)"));
                continue;
            }
            Some(v) => {
                let kind = if v < 0.0 { Kind::Decrease } else { Kind::Increase };
                steps.push(Step { label: s.label.clone(), start: running, end: running + v, kind });
                running += v;
                continue;
            }
        }
        steps.push(Step { label: s.label.clone(), start: 0.0, end: running, kind: Kind::Total });
    }
    (steps, issues)
}

/// The bars' extent, both ends including zero.
fn extent(steps: &[Step]) -> (f64, f64) {
    steps.iter().flat_map(|s| [s.start, s.end]).fold((0.0, 0.0), |(lo, hi), v| (lo.min(v), hi.max(v)))
}

/// Every problem with a waterfall payload.
pub(crate) fn issues(p: &ChartPayload) -> Vec<Issue> {
    let mut issues = crate::not_for(
        "waterfall",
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
            ("values", !p.values.is_empty()),
            ("items", !p.items.is_empty()),
            ("people", !p.people.is_empty()),
            ("orientation", p.orientation.is_some()),
            ("sort", p.sort.is_some()),
        ],
    );
    if p.steps.is_empty() {
        issues.push(Issue::error("steps", "a waterfall needs `steps`: each a `label` with a `value` (a change), or `total: true`"));
        return issues;
    }
    let (steps, read_issues) = read(p);
    issues.extend(read_issues);
    if let Some(x) = &p.x {
        for (field, set) in [("min", x.min.is_some()), ("max", x.max.is_some()), ("format", x.format.is_some())] {
            if set {
                issues.push(Issue::error(&format!("x.{field}"), "the step axis has labels, not numbers (the value axis is `y`)"));
            }
        }
    }
    if let Some(y) = &p.y {
        let extent = if issues.iter().any(|i| i.error) { (0.0, 0.0) } else { extent(&steps) };
        issues.extend(zero_axis_issues(y, extent));
    }
    issues
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    // `crate::layout` refused any payload with errors.
    let (steps, _) = read(p);
    let c = &ctx.theme.chart;
    let (ax, bar, wf, vl) = (&c.axis, &c.bar, &c.waterfall, &c.value_label);
    let n = steps.len();
    let mut notes = Vec::new();

    // --- Plot size: one band per step, its bar as wide as the longest word of a label --
    // (labels wrap to the bar's width, so the band padding stays air between them).
    let (pi, po) = (bar.padding, bar.padding / 2.0);
    let word = steps.iter().flat_map(|s| s.label.split_whitespace()).map(|w| ctx.text_width(w, ax.label_size)).fold(0.0, f64::max);
    let pw = c.plot.width.max(Band::length_for(n, word, pi, po).ceil());
    let ph = c.plot.height;
    let band = Band::new(n, (0.0, pw), pi, po);

    // --- Value scale --------------------------------------------------------------------
    let y = p.y.clone().unwrap_or_default();
    let axis = ValueAxis::new(extent(&steps), (ph / ax.tick_spacing_y).max(2.0), &y, false, (ph, 0.0));
    let scale = axis.scale;
    let value_fmt = axis.format.for_values(&steps.iter().map(Step::value).collect::<Vec<_>>());
    let signed = |s: &Step| {
        let v = value_fmt.format(s.value());
        if s.kind == Kind::Increase { format!("+{v}") } else { v }
    };

    let mut items: Vec<Item> = Vec::new();
    let item = |role, series, shape| Item { role, series, name: None, datum: None, shape };
    let grid = Stroke { color: c.grid.color.clone(), width: c.grid.width, dash: None };
    let axis_stroke = Stroke { color: ax.color.clone(), width: ax.width, dash: None };
    for &t in axis.ticks.iter().filter(|t| **t != 0.0) {
        items.push(item(Role::Grid, None, axis.rule(ctx, t, pw, &grid)));
    }

    // --- Bars and connectors ------------------------------------------------------------
    let fill = |k: Kind| match k {
        Kind::Increase => &wf.increase,
        Kind::Decrease => &wf.decrease,
        Kind::Total => &wf.total,
    };
    for (i, s) in steps.iter().enumerate() {
        let (top, bottom) = (scale.map(s.start.max(s.end)), scale.map(s.start.min(s.end)));
        let h = bottom - top;
        if h > 0.0 {
            // The data end: where the bar ends, away from the running total it left.
            let up = if s.kind == Kind::Total { s.end >= 0.0 } else { s.end >= s.start };
            let r = bar.radius.min(band.bandwidth / 2.0).min(h);
            let corners = Corners::data_end(r, if up { Side::Top } else { Side::Bottom });
            let color = fill(s.kind).clone();
            let rect = Rect { x: band.at(i), y: top, w: band.bandwidth, h, hatch: ctx.hatch(s.kind.slot(), &color), fill: color, corners };
            let name = Name::new(&s.label, ": ", &signed(s));
            items.push(Item { role: Role::Mark, series: Some(s.kind.slot()), name: Some(name), datum: Some(i), shape: Shape::Rect(rect) });
        }
        if i + 1 < n {
            let at = scale.map(s.end);
            let line = Line { x1: band.at(i) + band.bandwidth, y1: at, x2: band.at(i + 1), y2: at, stroke: axis_stroke.clone() };
            items.push(item(Role::Mark, None, Shape::Line(line)).of(n + i));
        }
    }
    items.push(item(Role::Axis, None, axis.rule(ctx, 0.0, pw, &axis_stroke)));

    // --- Value labels: past the end each bar runs to (a fall's under it) ---------------
    let lh = ctx.line_height(vl.size);
    let fits = steps.iter().all(|s| ctx.text_width(&signed(s), vl.size) <= band.step);
    let show = match p.labels {
        Labels::Off => false,
        Labels::On | Labels::Auto => fits,
    };
    if !fits && p.labels != Labels::Off {
        notes.push("value labels are wider than their bars, so they are left off".to_string());
    }
    // How far labels under bars reach past the plot's bottom, where the step labels stand.
    let mut overhang: f64 = 0.0;
    if show {
        for (i, s) in steps.iter().enumerate() {
            let (hi, lo) = (s.start.max(s.end), s.start.min(s.end));
            let mid = band.at(i) + band.bandwidth / 2.0;
            let shape = if s.end < s.start {
                let y = scale.map(lo) + vl.gap;
                overhang = overhang.max(y + lh - ph);
                ctx.text(mid, y, &signed(s), Anchor::Middle, Baseline::Hanging, vl.size, false, &vl.color)
            } else {
                let bottom = scale.map(hi) - vl.gap;
                ctx.text(mid, bottom - (1.0 - BASELINE) * lh, &signed(s), Anchor::Middle, Baseline::Alphabetic, vl.size, false, &vl.color)
            };
            items.push(item(Role::Label, Some(s.kind.slot()), shape).of(i));
        }
    }

    // --- Axes ---------------------------------------------------------------------------
    for &t in &axis.ticks {
        items.push(axis.left_label(ctx, t));
    }
    let label_lh = ctx.line_height(ax.label_size);
    let per_line = (band.bandwidth / ctx.tokens.char_width(ax.label_size) + 1e-9).floor().max(1.0) as usize;
    let mut lines_most = 1;
    for (i, s) in steps.iter().enumerate() {
        let mid = band.at(i) + band.bandwidth / 2.0;
        let lines = wrap_label(&s.label, per_line);
        lines_most = lines_most.max(lines.len());
        for (l, line) in lines.iter().enumerate() {
            let y = ph + ax.label_gap + overhang + l as f64 * label_lh;
            items.push(item(Role::Axis, None, ctx.text(mid, y, line, Anchor::Middle, Baseline::Hanging, ax.label_size, false, &ax.label_color)));
        }
    }
    if let Some(t) = y.title.as_deref() {
        items.push(axis.left_title(ctx, t));
    }
    if let Some(t) = p.x.as_ref().and_then(|x| x.title.as_deref()) {
        let top = ph + overhang + ax.label_gap + lines_most as f64 * label_lh + ax.label_gap;
        items.push(item(Role::Axis, None, ctx.text(pw / 2.0, top, t, Anchor::Middle, Baseline::Hanging, ax.title_size, false, &ax.title_color)));
    }

    // --- Legend: the kinds drawn --------------------------------------------------------
    let legend = if p.legend.unwrap_or(true) {
        Kind::ALL
            .into_iter()
            .filter(|k| steps.iter().any(|s| s.kind == *k))
            .map(|k| LegendEntry { series: k.slot(), name: k.name().into(), fill: fill(k).clone(), hatch: ctx.hatch(k.slot(), fill(k)), marker: None })
            .collect()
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

    const PNL: &str = "diagram_type: waterfall\nsteps:\n  - {label: Revenue, value: 100, total: true}\n  - {label: Cost of sales, value: -40}\n  - {label: Other income, value: 15}\n  - {label: Gross profit, total: true}\n  - {label: Tax, value: -90}\n  - {label: Net, total: true}\n";

    fn scene(yaml: &str) -> Scene {
        let theme = Theme::builtin("light").unwrap();
        crate::layout(&ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap()
    }

    fn rects(s: &Scene) -> Vec<Rect> {
        s.items.iter().filter_map(|i| match &i.shape {
            Shape::Rect(r) if i.role == Role::Mark => Some(r.clone()),
            _ => None,
        }).collect()
    }

    fn texts(s: &Scene) -> Vec<Text> {
        s.items.iter().filter_map(|i| match &i.shape {
            Shape::Text(t) => Some(t.clone()),
            _ => None,
        }).collect()
    }

    #[test]
    fn changes_float_from_the_running_total_and_totals_stand_on_zero() {
        let (steps, issues) = read(&ChartPayload::from_yaml(PNL).unwrap());
        assert!(issues.is_empty(), "{issues:?}");
        let spans: Vec<(f64, f64, Kind)> = steps.iter().map(|s| (s.start, s.end, s.kind)).collect();
        assert_eq!(spans, [(0.0, 100.0, Kind::Total), (100.0, 60.0, Kind::Decrease), (60.0, 75.0, Kind::Increase), (0.0, 75.0, Kind::Total), (75.0, -15.0, Kind::Decrease), (0.0, -15.0, Kind::Total)]);
        let s = scene(PNL);
        let r = rects(&s);
        let theme = Theme::builtin("light").unwrap();
        let wf = &theme.chart.waterfall;
        assert_eq!([&r[0].fill, &r[1].fill, &r[2].fill], [&wf.total, &wf.decrease, &wf.increase]);
        // The decrease's top is the first total's top; the next total's bottom is zero.
        assert!((r[1].y - r[0].y).abs() < 1e-9);
        let zero = r[0].y + r[0].h;
        assert!((r[3].y + r[3].h - zero).abs() < 1e-9);
        // The final total hangs below zero, rounded at its bottom (its data end).
        assert!((r[5].y - zero).abs() < 1e-9 && r[5].corners.bl > 0.0 && r[5].corners.tl == 0.0);
    }

    #[test]
    fn a_connector_joins_each_end_to_the_next_start() {
        let s = scene(PNL);
        let r = rects(&s);
        let lines: Vec<Line> = s.items.iter().filter_map(|i| match &i.shape {
            Shape::Line(l) if i.role == Role::Mark => Some(l.clone()),
            _ => None,
        }).collect();
        assert_eq!(lines.len(), 5);
        // Revenue's top to the cost bar's top; cost's bottom to other income's bottom.
        assert!((lines[0].y1 - r[0].y).abs() < 1e-9 && (lines[0].x1 - (r[0].x + r[0].w)).abs() < 1e-9 && (lines[0].x2 - r[1].x).abs() < 1e-9);
        assert!((lines[1].y1 - (r[1].y + r[1].h)).abs() < 1e-9 && (lines[1].y1 - (r[2].y + r[2].h)).abs() < 1e-9);
        assert!(lines.iter().all(|l| l.y1 == l.y2), "level");
    }

    #[test]
    fn every_bar_is_labelled_signed_past_the_end_it_runs_to() {
        let s = scene(PNL);
        let t = texts(&s);
        for want in ["100", "\u{2212}40", "+15", "75", "\u{2212}90", "\u{2212}15"] {
            assert!(t.iter().any(|x| x.text == want), "{want} missing");
        }
        let r = rects(&s);
        let up = t.iter().find(|x| x.text == "+15").unwrap();
        assert!(up.top() + up.height <= r[2].y + 1e-9, "a rise is labelled above its end");
        let fall = t.iter().find(|x| x.text == "\u{2212}40").unwrap();
        assert!(fall.top() >= r[1].y + r[1].h - 1e-9, "a fall is labelled under its end");
        let below = t.iter().find(|x| x.text == "\u{2212}15").unwrap();
        assert!(below.top() >= r[5].y + r[5].h - 1e-9, "a bar under zero is labelled below it");
        // The labels under the plot move down past the hanging label.
        let net = t.iter().find(|x| x.text == "Net").unwrap();
        assert!(net.top() >= below.top() + below.height);
    }

    #[test]
    fn long_labels_wrap_at_spaces_and_a_long_word_widens_the_plot() {
        let s = scene("diagram_type: waterfall\nsteps: [{label: Opening cash balance for the year, value: 10, total: true}, {label: B, value: 3}, {label: C, value: 3}, {label: D, value: 3}, {label: E, value: 3}, {label: F, value: 3}, {label: G, value: 3}, {label: H, value: 3}]\n");
        let t = texts(&s);
        assert!(!t.iter().any(|x| x.text.contains("Opening cash balance for the year")), "wrapped");
        assert!(t.iter().filter(|x| ["Opening", "balance", "year"].iter().any(|w| x.text.contains(w))).count() >= 2);
        let s = scene("diagram_type: waterfall\nsteps: [{label: Supercalifragilisticexpialidociousness-adjustments, value: 1}, {label: B, value: 2}, {label: C, value: 3}, {label: D, value: 4}, {label: E, value: 5}, {label: F, value: 6}, {label: G, value: 7}, {label: H, value: 8}, {label: I, value: 9}, {label: J, value: 10}, {label: K, value: 11}, {label: L, value: 12}]\n");
        let r = rects(&s);
        let step = r[1].x - r[0].x;
        let long = texts(&s).into_iter().find(|x| x.text.starts_with("Super")).unwrap();
        assert!(long.width <= r[0].w + 1e-9, "{} px word over a {} px bar ({step} px band)", long.width, r[0].w);
    }

    #[test]
    fn validation_names_the_step() {
        let theme = Theme::builtin("light").unwrap();
        let errors = |yaml: &str| crate::validate(&ChartPayload::from_yaml(yaml).unwrap(), &theme).into_iter().filter(|i| i.error).map(|i| i.path).collect::<Vec<_>>();
        assert_eq!(errors("diagram_type: waterfall\nsteps: [{label: a, value: 5}, {label: b}, {label: c, value: 9, total: true}]\n"), ["steps[1].value", "steps[2].value"]);
        assert_eq!(errors("diagram_type: waterfall\nsteps: [{label: a, value: 5}]\ny: {min: 1}\n"), ["y.min"]);
        assert_eq!(errors("diagram_type: waterfall\nsteps: [{label: a, value: 5}, {label: b, value: 3, total: true}]\n"), ["steps[1].value"]);
        assert!(errors("diagram_type: waterfall\nsteps: [{label: a, value: 5}, {label: b, value: 5, total: true}]\n").is_empty());
        assert_eq!(errors("diagram_type: pie\ndata: {a: 1}\nsteps: [{label: a, value: 1}]\n"), ["steps"]);
    }
}
