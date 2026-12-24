//! Funnels: stages narrowing from the first, one row each.
//!
//! Each stage is a bar centred on one vertical axis, as wide as its value against the
//! largest, in a row of `funnel.row` px parted from the next by the bar gap; bars, not
//! trapezoids, so a stage's width is its value and nothing between stages is drawn that
//! the data does not hold. Stages are an ordinal sequence, so they step along the
//! theme's sequential ramp (dataviz's ordinal job). A stage's name stands left of the
//! widest bar, its value inside its bar where it fits (else just past its end), and two
//! columns right of the plot give its share of the first stage and of the one before.

use rdg_schema::chart::{ChartPayload, NumberFormat};

use crate::Issue;
use crate::bar::data_map;
use crate::chrome::{Ctx, Header, assemble};
use crate::format::Format;
use crate::heatmap::Ramp;
use crate::scene::{Anchor, BASELINE, Baseline, Corners, Item, Rect, Role, Scene, Shape};

/// The stages as `(label, value, path of the value)`, from `data` or `steps`, and every
/// problem with them.
fn read(p: &ChartPayload) -> (Vec<(String, f64, String)>, Vec<Issue>) {
    let mut issues = Vec::new();
    let mut stages = Vec::new();
    match (&p.data, p.steps.is_empty()) {
        (Some(_), false) => issues.push(Issue::error("data", "give either `data` (stage: value) or `steps`, not both")),
        (None, true) => issues.push(Issue::error("data", "a funnel needs `data` (stage: value) or `steps` ({label, value})")),
        (Some(map), true) => {
            let (labels, values, map_issues) = data_map(map);
            issues.extend(map_issues);
            stages = labels.into_iter().zip(values).map(|(l, v)| (l.clone(), v, format!("data.{l}"))).collect();
        }
        (None, false) => {
            for (i, s) in p.steps.iter().enumerate() {
                if s.total {
                    issues.push(Issue::error(&format!("steps[{i}].total"), "a funnel stage has no total (`total` is a waterfall field)"));
                }
                match s.value {
                    Some(v) => stages.push((s.label.clone(), v, format!("steps[{i}].value"))),
                    None => issues.push(Issue::error(&format!("steps[{i}].value"), "a stage needs a `value`")),
                }
            }
        }
    }
    for (i, (label, v, path)) in stages.iter().enumerate() {
        if !v.is_finite() {
            issues.push(Issue::error(path, &format!("`{v}` is not a finite number")));
        } else if *v < 0.0 {
            issues.push(Issue::error(path, "a stage counts what reached it: 0 or more"));
        } else if i > 0 && *v > stages[i - 1].1 {
            issues.push(Issue::warning(path, &format!("`{label}` is larger than the stage before it: a funnel narrows")));
        }
    }
    if let Some((_, v, path)) = stages.first().filter(|s| s.1 == 0.0) {
        issues.push(Issue::error(path, &format!("the first stage is {v}, so no stage has a share of it")));
    }
    (stages, issues)
}

/// Every problem with a funnel payload.
pub(crate) fn issues(p: &ChartPayload) -> Vec<Issue> {
    let mut issues = crate::not_for(
        "funnel",
        &[
            ("categories", !p.categories.is_empty()),
            ("series", !p.series.is_empty()),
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
            ("x", p.x.is_some()),
            ("y", p.y.is_some()),
            ("orientation", p.orientation.is_some()),
            ("sort", p.sort.is_some()),
        ],
    );
    issues.extend(read(p).1);
    issues
}

/// A share in percent: whole from 10 %, one decimal under it, `<0.1%` for a sliver.
fn percent(share: f64) -> String {
    let v = share * 100.0;
    if v == 0.0 {
        "0%".into()
    } else if v < 0.05 {
        "<0.1%".into()
    } else if v < 9.95 {
        format!("{v:.1}%")
    } else {
        format!("{v:.0}%")
    }
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    // `crate::layout` refused any payload with errors.
    let (stages, _) = read(p);
    let c = &ctx.theme.chart;
    let (ax, bar, fun, vl) = (&c.axis, &c.bar, &c.funnel, &c.value_label);
    let n = stages.len();
    let pw = c.plot.width;
    let most = stages.iter().map(|s| s.1).fold(0.0, f64::max);
    let values: Vec<f64> = stages.iter().map(|s| s.1).collect();
    let fmt = Format::for_ticks(most, most, p.format.unwrap_or(NumberFormat::Full), false).for_values(&values);
    let ramp = Ramp::new(&c.sequential);

    let mut items: Vec<Item> = Vec::new();
    let item = |role, shape| Item { role, series: None, name: None, shape };
    let text = |x, y, s: &str, anchor, size, color: &str| ctx.text(x, y, s, anchor, Baseline::Middle, size, false, color);
    let row = |i: usize| i as f64 * (fun.row + bar.gap);
    let lh = ctx.line_height(vl.size);

    // --- Bars, values and names ---------------------------------------------------------
    for (i, (label, v, _)) in stages.iter().enumerate() {
        let t = if n > 1 { fun.first + (fun.last - fun.first) * i as f64 / (n - 1) as f64 } else { fun.first };
        let fill = ramp.as_ref().map_or_else(|| c.palette[0].clone(), |r| r.at(t));
        let w = v / most * pw;
        let (x, y, mid) = ((pw - w) / 2.0, row(i), row(i) + fun.row / 2.0);
        let value = fmt.format(*v);
        if w > 0.0 {
            let rect = Rect { x, y, w, h: fun.row, fill: fill.clone(), corners: Corners::uniform(bar.radius.min(w / 2.0)), hatch: None };
            items.push(Item { role: Role::Mark, series: Some(i), name: Some(format!("{label}: {value}")), shape: Shape::Rect(rect) });
        }
        let inside = ctx.text_width(&value, vl.size) + 2.0 * vl.padding <= w && lh + 2.0 * vl.padding <= fun.row;
        items.push(item(Role::Label, if inside {
            text(pw / 2.0, mid, &value, Anchor::Middle, vl.size, ctx.ink_on(&fill))
        } else {
            text(x + w + vl.gap, mid, &value, Anchor::Start, vl.size, &vl.color)
        }));
        items.push(item(Role::Axis, text(-ax.label_gap, mid, label, Anchor::End, ax.label_size, &ax.label_color)));
    }

    // --- Shares: of the first stage, and of the one before ------------------------------
    let first = stages[0].1;
    let of_first: Vec<String> = values.iter().map(|v| percent(v / first)).collect();
    let of_previous: Vec<String> = (0..n).map(|i| if i == 0 { String::new() } else if values[i - 1] > 0.0 { percent(values[i] / values[i - 1]) } else { "\u{2014}".into() }).collect();
    let mut right = pw;
    for (title, column) in [("% of first", &of_first), ("% of previous", &of_previous)] {
        let wide = column.iter().map(|s| ctx.text_width(s, vl.size)).fold(ctx.text_width(title, ax.title_size), f64::max);
        right += fun.column_gap + wide;
        let title_lh = ctx.line_height(ax.title_size);
        items.push(item(Role::Axis, ctx.text(right, -ax.label_gap - (1.0 - BASELINE) * title_lh, title, Anchor::End, Baseline::Alphabetic, ax.title_size, false, &ax.title_color)));
        for (i, s) in column.iter().enumerate().filter(|(_, s)| !s.is_empty()) {
            items.push(item(Role::Label, text(right, row(i) + fun.row / 2.0, s, Anchor::End, vl.size, &vl.color)));
        }
    }

    let header = Header { title: p.title.as_deref(), description: p.description.as_deref(), legend: Vec::new() };
    let canvas = p.canvas.as_ref();
    assemble(ctx, items, &header, canvas.and_then(|c| c.margin), canvas.and_then(|c| c.background.as_deref()), Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Text;
    use rdg_render_core::theme::Theme;

    const SIGNUP: &str = "diagram_type: funnel\ndata: {Visited: 12000, Signed up: 3000, Activated: 1200, Paid: 60}\n";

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
    fn stages_are_centred_bars_as_wide_as_their_values_a_gap_apart() {
        let s = scene(SIGNUP);
        let theme = Theme::builtin("light").unwrap();
        let r = rects(&s);
        assert_eq!(r.len(), 4);
        let centre = r[0].x + r[0].w / 2.0;
        assert!(r.iter().all(|b| (b.x + b.w / 2.0 - centre).abs() < 1e-9), "one axis");
        assert!((r[1].w / r[0].w - 0.25).abs() < 1e-9 && (r[3].w / r[0].w - 0.005).abs() < 1e-9);
        for w in r.windows(2) {
            assert!((w[1].y - (w[0].y + w[0].h) - theme.chart.bar.gap).abs() < 1e-9);
        }
        // An ordinal ramp: every stage a step lighter than the one before.
        let lum = |c: &str| u32::from_str_radix(&c[1..], 16).unwrap().to_be_bytes()[1..].iter().map(|b| u32::from(*b)).sum::<u32>();
        assert!(r.windows(2).all(|w| lum(&w[1].fill) > lum(&w[0].fill)), "{:?}", r.iter().map(|b| &b.fill).collect::<Vec<_>>());
    }

    #[test]
    fn each_stage_shows_its_value_and_its_shares_of_the_first_and_the_previous() {
        let s = scene(SIGNUP);
        let t: Vec<String> = texts(&s).into_iter().map(|t| t.text).collect();
        for want in ["12,000", "3,000", "% of first", "% of previous", "100%", "25%", "10%", "40%", "0.5%", "5.0%"] {
            assert!(t.contains(&want.to_string()), "{want} missing: {t:?}");
        }
        // The narrow last stage's value stands past its bar, in the text ink.
        let r = rects(&s);
        let paid = texts(&s).into_iter().find(|x| x.text == "60").unwrap();
        assert!(paid.left() >= r[3].x + r[3].w);
        assert_eq!(percent(0.0004), "<0.1%");
    }

    #[test]
    fn validation_names_the_stage() {
        let theme = Theme::builtin("light").unwrap();
        let issues = |yaml: &str| crate::validate(&ChartPayload::from_yaml(yaml).unwrap(), &theme);
        let errors = |yaml: &str| issues(yaml).into_iter().filter(|i| i.error).map(|i| i.path).collect::<Vec<_>>();
        assert_eq!(errors("diagram_type: funnel\nsteps: [{label: a, value: 5}, {label: b}, {label: c, value: -1, total: true}]\n"), ["steps[1].value", "steps[2].total", "steps[2].value"]);
        assert_eq!(errors("diagram_type: funnel\ndata: {a: 0, b: 0}\n"), ["data.a"]);
        assert_eq!(errors("diagram_type: funnel\ndata: {a: 1}\ny: {title: n}\n"), ["y"]);
        let warned = issues("diagram_type: funnel\ndata: {a: 5, b: 9}\n");
        assert!(warned.iter().any(|i| !i.error && i.path == "data.b"), "{warned:?}");
    }
}
