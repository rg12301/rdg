//! Pie and donut charts: the parts of one whole.
//!
//! Slices start at 12 o'clock and run clockwise, largest first unless the author's order
//! is asked for, with "Other" always last in the theme's neutral grey. Colours follow the
//! slice, never its rank: the kept slices take palette slots in author order. A surface
//! coloured separator parts the slices. Every slice is labelled with its name and percent
//! (largest-remainder percentages, so they add up to 100): inside the wedge, mid-width, when
//! the text fits there and reads on the fill, else outside with a leader that leaves the arc,
//! bends once and runs level to a label column; the outside labels of each side are
//! stacked apart by [`spread`]. A donut's hole holds the total.

use rdg_schema::chart::{ChartKind, ChartPayload, Labels, NumberFormat, Orientation, Sort, Stack};

use crate::Issue;
use crate::chrome::{Ctx, Header, LegendEntry, MIN_CONTRAST, assemble, contrast};
use crate::format::Format;
use crate::labels::spread;
use crate::scene::{Anchor, Baseline, Item, Name, Polyline, Role, Scene, Shape, Stroke, Wedge};

/// A pie should read at a glance: past this many slices it warns.
const MANY_SLICES: usize = 6;
/// The name an author gives the catch-all slice, and the one a fold makes.
const OTHER: &str = "Other";

/// One slice as written: its label, value, own colour and place in the author's order.
#[derive(Debug, Clone)]
struct Slice {
    label: String,
    value: f64,
    color: Option<String>,
    /// Index in the author's order.
    index: usize,
}

/// The slices as written, and every problem with them.
fn read(p: &ChartPayload) -> (Vec<Slice>, Vec<Issue>) {
    let mut issues = Vec::new();
    let mut slices = Vec::new();
    match (&p.data, p.slices.is_empty()) {
        (Some(_), false) => issues.push(Issue::error("data", "give either `data` (label: value) or `slices`, not both")),
        (None, true) => issues.push(Issue::error("data", "a pie needs `data` (label: value) or `slices` ({label, value})")),
        _ => {}
    }
    if let Some(map) = &p.data {
        for (k, v) in map {
            let label = match k {
                serde_yaml::Value::String(s) => s.clone(),
                serde_yaml::Value::Number(n) => n.to_string(),
                _ => {
                    issues.push(Issue::error("data", "every key of `data` is a slice label"));
                    continue;
                }
            };
            let value = v.as_f64().unwrap_or_else(|| {
                issues.push(Issue::error(&format!("data.{label}"), "expected a number"));
                0.0
            });
            slices.push(Slice { label, value, color: None, index: slices.len() });
        }
    }
    for s in &p.slices {
        slices.push(Slice { label: s.label.clone(), value: s.value, color: s.color.clone(), index: slices.len() });
    }
    let path = |s: &Slice| if p.data.is_some() { format!("data.{}", s.label) } else { format!("slices[{}].value", s.index) };
    for s in &slices {
        if !s.value.is_finite() {
            issues.push(Issue::error(&path(s), &format!("`{}` is not a finite number", s.value)));
        } else if s.value < 0.0 {
            issues.push(Issue::error(&path(s), "a slice is a share of a whole: values must be 0 or more"));
        }
    }
    (slices, issues)
}

/// Every problem with a pie or donut payload; `palette` is the theme's colour count.
pub(crate) fn issues(p: &ChartPayload, kind: ChartKind, palette: usize) -> Vec<Issue> {
    let (slices, mut issues) = read(p);
    let field = if p.data.is_some() { "data" } else { "slices" };
    for (name, set) in [("categories", !p.categories.is_empty()), ("series", !p.series.is_empty())] {
        if set {
            issues.push(Issue { hint: Some("write the slices as `data: {label: value, …}`".into()), ..Issue::error(name, "a pie draws one series of slices") });
        }
    }
    for (name, set) in [("stack", p.stack != Stack::None), ("orientation", p.orientation == Some(Orientation::Horizontal)), ("x", p.x.is_some()), ("y", p.y.is_some())] {
        if set {
            issues.push(Issue::error(name, &format!("`{name}` is a bar chart field; a pie has no axes")));
        }
    }
    if kind == ChartKind::Pie {
        for (name, set) in [("center", p.center.is_some()), ("center_label", p.center_label.is_some())] {
            if set {
                issues.push(Issue { hint: Some("use `diagram_type: donut`".into()), ..Issue::error(name, "only a donut has a centre") });
            }
        }
    }
    if p.sort == Some(Sort::Asc) {
        issues.push(Issue { hint: Some("`desc` (largest first) or `none` (author order)".into()), ..Issue::error("sort", "a pie runs largest first or in author order") });
    }
    match p.other {
        Some(0) => issues.push(Issue::error("other", "keep at least one slice before \"Other\"")),
        Some(n) if n > palette => issues.push(Issue::error("other", &format!("{n} kept slices, but the theme's palette has {palette} colours"))),
        _ => {}
    }
    if issues.iter().any(|i| i.error) {
        return issues;
    }
    if slices.iter().map(|s| s.value).sum::<f64>() <= 0.0 {
        issues.push(Issue::error(field, "the slices add up to 0: there is no whole to divide"));
    }
    let drawn = slices.iter().filter(|s| s.value > 0.0).count();
    if drawn > MANY_SLICES && p.other.is_none() {
        let auto = if drawn > palette { format!("; past {palette} the rest folds into \"Other\" by itself") } else { String::new() };
        issues.push(Issue {
            hint: Some(format!("add `other: {}` to fold the small ones into \"Other\", or draw a bar chart", MANY_SLICES - 1)),
            ..Issue::warning(field, &format!("{drawn} slices: a pie reads at a glance up to {MANY_SLICES}{auto}"))
        });
    }
    issues
}

/// Pie and donut fields on a bar chart.
pub(crate) fn fields_on_bar(p: &ChartPayload) -> Vec<Issue> {
    [("slices", !p.slices.is_empty()), ("center", p.center.is_some()), ("center_label", p.center_label.is_some()), ("other", p.other.is_some())]
        .into_iter()
        .filter(|(_, set)| *set)
        .map(|(name, _)| Issue::error(name, &format!("`{name}` is a pie and donut field")))
        .collect()
}

/// One drawn slice: what it shows and which colour slot it takes (`None`: "Other").
#[derive(Debug, Clone, PartialEq)]
struct Part {
    label: String,
    value: f64,
    color: Option<String>,
    slot: Option<usize>,
}

/// The slices to draw, in drawing order, and a note when the palette forced a fold.
/// Zero slices are dropped; the largest `keep` (or as many as the palette holds) stay,
/// in order (largest first unless `sort: none`), and the rest fold into "Other", last.
fn arrange(slices: &[Slice], sort: Sort, keep: Option<usize>, palette: usize) -> (Vec<Part>, Option<String>) {
    let is_other = |s: &Slice| s.label.eq_ignore_ascii_case(OTHER);
    let mut rest: Vec<&Slice> = slices.iter().filter(|s| s.value > 0.0 && !is_other(s)).collect();
    let authored_other: f64 = slices.iter().filter(|s| s.value > 0.0 && is_other(s)).map(|s| s.value).sum();
    // Stable: equal values keep author order.
    rest.sort_by(|a, b| b.value.total_cmp(&a.value));
    let mut note = None;
    let keep = keep.unwrap_or_else(|| {
        let shown = rest.len() + usize::from(authored_other > 0.0);
        if shown > palette {
            note = Some(format!("{shown} slices, but the palette has {palette} colours: the smallest {} fold into \"Other\"", rest.len() + 1 - palette));
            palette - 1
        } else {
            usize::MAX
        }
    });
    let folded: f64 = rest.iter().skip(keep).map(|s| s.value).sum();
    rest.truncate(keep);
    if sort == Sort::None {
        rest.sort_by_key(|s| s.index);
    }
    // Colours follow the slice: slots go to the kept slices in author order.
    let mut by_author: Vec<usize> = rest.iter().map(|s| s.index).collect();
    by_author.sort_unstable();
    let mut parts: Vec<Part> = rest
        .iter()
        .map(|s| Part { label: s.label.clone(), value: s.value, color: s.color.clone(), slot: by_author.iter().position(|&i| i == s.index) })
        .collect();
    if authored_other + folded > 0.0 {
        let label = slices.iter().find(|s| is_other(s)).map_or(OTHER.to_string(), |s| s.label.clone());
        parts.push(Part { label, value: authored_other + folded, color: None, slot: None });
    }
    (parts, note)
}

/// Whole percents of `values` that add up to 100 (largest remainder: floor each share,
/// then give the missing points to the largest remainders, earlier first on a tie).
fn percents(values: &[f64]) -> Vec<u32> {
    let total: f64 = values.iter().sum();
    let exact: Vec<f64> = values.iter().map(|v| v / total * 100.0).collect();
    let mut out: Vec<u32> = exact.iter().map(|e| e.floor() as u32).collect();
    let missing = 100u32.saturating_sub(out.iter().sum());
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&a, &b| (exact[b] - exact[b].floor()).total_cmp(&(exact[a] - exact[a].floor())));
    for &i in order.iter().take(missing as usize) {
        out[i] += 1;
    }
    out
}

/// True when the text box `(x0, y0, x1, y1)` lies in the slice with `pad` to spare on
/// every side (the separator's half included): its outline is walked every `step` px.
fn fits_in(w: &Wedge, (x0, y0, x1, y1): (f64, f64, f64, f64), pad: f64, step: f64) -> bool {
    let turn = std::f64::consts::TAU;
    // Distance from a point to the ray from the centre at angle `t`.
    let to_ray = |x: f64, y: f64, t: f64| {
        let (dx, dy) = ((t * turn).sin(), -(t * turn).cos());
        let (px, py) = (x - w.cx, y - w.cy);
        let along = px * dx + py * dy;
        if along <= 0.0 { px.hypot(py) } else { (px * dy - py * dx).abs() }
    };
    let inside = |x: f64, y: f64| {
        let d = (x - w.cx).hypot(y - w.cy);
        if d > w.r - pad || d < w.inner + pad {
            return false;
        }
        if w.is_full() {
            return true;
        }
        let a = ((x - w.cx).atan2(-(y - w.cy)) / turn).rem_euclid(1.0);
        let within = (a - w.start).rem_euclid(1.0) <= w.end - w.start;
        within && to_ray(x, y, w.start) >= pad && to_ray(x, y, w.end) >= pad
    };
    let n = (((x1 - x0).max(y1 - y0)) / step).ceil().max(1.0) as usize;
    (0..=n).all(|i| {
        let f = i as f64 / n as f64;
        let (x, y) = (x0 + f * (x1 - x0), y0 + f * (y1 - y0));
        inside(x, y0) && inside(x, y1) && inside(x0, y) && inside(x1, y)
    })
}

/// Where a `tw` by `lh` label stands inside its slice: at each radius from the middle of
/// the band outward it takes the middle of the run it can slide along at that height, and
/// the radius with the longest run wins, the first on a tie. `None`: it fits nowhere.
fn inside_spot(w: &Wedge, tw: f64, lh: f64, pad: f64, step: f64) -> Option<(f64, f64)> {
    let slide = step / 8.0;
    let mut best: Option<(f64, (f64, f64))> = None;
    let mut rm = (w.inner + w.r) / 2.0;
    while rm <= w.r - pad {
        let (bx, y) = w.point(rm, (w.start + w.end) / 2.0);
        // `k` slides from the bisector.
        let x = |k: i32| bx + f64::from(k) * slide;
        let fits = |k: i32| fits_in(w, (x(k) - tw / 2.0, y - lh / 2.0, x(k) + tw / 2.0, y + lh / 2.0), pad, step / 2.0);
        let most = (2.0 * w.r / slide) as i32;
        // The fit nearest the bisector: a donut's hole can part the height into two runs.
        if let Some(near) = (0..=most).flat_map(|k| [k, -k]).find(|&k| fits(k)) {
            let last = (near..).take_while(|&k| fits(k)).last().unwrap_or(near);
            let first = (0..).map(|d| near - d).take_while(|&k| fits(k)).last().unwrap_or(near);
            let run = f64::from(last - first) * slide;
            if best.is_none_or(|(b, _)| run > b) {
                best = Some((run, ((x(first) + x(last)) / 2.0, y)));
            }
        }
        rm += step;
    }
    best.map(|(_, at)| at)
}

pub(crate) fn layout(p: &ChartPayload, kind: ChartKind, ctx: &Ctx) -> Scene {
    // `crate::layout` refused any payload with errors.
    let (slices, _) = read(p);
    let c = &ctx.theme.chart;
    let (pie, vl) = (&c.pie, &c.value_label);
    let (parts, fold_note) = arrange(&slices, p.sort.unwrap_or(Sort::Desc), p.other, c.palette.len());
    let mut notes: Vec<String> = fold_note.into_iter().collect();
    let total: f64 = parts.iter().map(|s| s.value).sum();
    let pct = percents(&parts.iter().map(|s| s.value).collect::<Vec<_>>());
    let pct_text = |i: usize| if pct[i] == 0 { "<1%".to_string() } else { format!("{}%", pct[i]) };
    let base = Format::for_ticks(total, total, NumberFormat::Auto, false);
    let value_fmt = base.for_values(&parts.iter().map(|s| s.value).chain([total]).collect::<Vec<_>>());

    let r = pie.radius;
    let inner = if kind == ChartKind::Donut { pie.inner * r } else { 0.0 };
    let background = p.canvas.as_ref().and_then(|c| c.background.clone()).unwrap_or_else(|| ctx.theme.canvas.background.clone());
    let separator = Stroke { color: background.clone(), width: pie.separator, dash: None };

    // --- Wedges -------------------------------------------------------------------------
    let mut wedges = Vec::new();
    let mut acc = 0.0;
    for (i, s) in parts.iter().enumerate() {
        let start = acc / total;
        acc += s.value;
        let end = if i + 1 == parts.len() { 1.0 } else { acc / total };
        let fill = match s.slot {
            Some(k) => s.color.clone().filter(|_| ctx.theme.custom_colors).unwrap_or_else(|| c.palette[k].clone()),
            None => c.other.clone(),
        };
        let hatch = s.slot.and_then(|k| ctx.hatch(k, &fill));
        wedges.push(Wedge { cx: 0.0, cy: 0.0, r, inner, start, end, fill, stroke: Some(separator.clone()), hatch });
    }
    // "Other" takes the slot past the palette, as its legend row does.
    let slot = |s: &Part| Some(s.slot.unwrap_or(c.palette.len()));
    let mut items: Vec<Item> = parts
        .iter()
        .zip(&wedges)
        .enumerate()
        .map(|(i, (s, w))| Item { role: Role::Mark, series: slot(s), name: Some(Name::new(&s.label, ": ", &format!("{} ({})", value_fmt.format(s.value), pct_text(i)))), datum: Some(i), shape: Shape::Wedge(w.clone()) })
        .collect();

    // --- Slice labels -------------------------------------------------------------------
    let labelled = p.labels != Labels::Off;
    let lh = ctx.line_height(vl.size);
    let mut outside: Vec<usize> = Vec::new();
    let mut texts = Vec::new();
    if labelled {
        for (i, (s, w)) in parts.iter().zip(&wedges).enumerate() {
            let text = format!("{} {}", s.label, pct_text(i));
            let tw = ctx.text_width(&text, vl.size);
            let ink = ctx.ink_on(&w.fill);
            let legible = w.hatch.is_none() && contrast(ink, &w.fill) >= MIN_CONTRAST;
            let pad = vl.padding + pie.separator / 2.0;
            let spot = legible.then(|| inside_spot(w, tw, lh, pad, vl.padding.max(1.0))).flatten(); // a theme may set no padding
            match spot {
                Some((x, y)) => texts.push(Item { role: Role::Label, series: slot(s), name: None, datum: Some(i), shape: ctx.text(x, y, &text, Anchor::Middle, Baseline::Middle, vl.size, false, ink) }),
                None => outside.push(i),
            }
        }
    }

    // Outside labels: a column on each side, stacked apart, each with a leader.
    let reach = r + pie.elbow;
    let leader = ctx.telling_stroke(&background, &[]);
    for right in [true, false] {
        let mut side: Vec<(usize, f64)> = outside
            .iter()
            .map(|&i| (i, (wedges[i].start + wedges[i].end) / 2.0))
            .filter(|&(_, mid)| (mid < 0.5) == right)
            .map(|(i, mid)| (i, wedges[i].point(reach, mid).1))
            .collect();
        side.sort_by(|a, b| a.1.total_cmp(&b.1));
        let wanted: Vec<f64> = side.iter().map(|s| s.1).collect();
        let ys = spread(&wanted, lh + pie.label_spacing, -reach, reach);
        let dir = if right { 1.0 } else { -1.0 };
        let column = dir * (reach + pie.run);
        for (&(i, _), &y) in side.iter().zip(&ys) {
            let w = &wedges[i];
            let mid = (w.start + w.end) / 2.0;
            let from = w.point(r, mid);
            // The bend keeps outside the circle the elbow reaches.
            let radial = (mid * std::f64::consts::TAU).sin().abs() * reach;
            let bend_x = dir * radial.max((reach * reach - y * y).max(0.0).sqrt());
            let points = vec![from, (bend_x, y), (column, y)];
            items.push(Item { role: Role::Label, series: slot(&parts[i]), name: None, datum: Some(i), shape: Shape::Polyline(Polyline { points, stroke: leader.clone() }) });
            let text = format!("{} {}", parts[i].label, pct_text(i));
            let anchor = if right { Anchor::Start } else { Anchor::End };
            texts.push(Item { role: Role::Label, series: slot(&parts[i]), name: None, datum: Some(i), shape: ctx.text(column + dir * pie.label_gap, y, &text, anchor, Baseline::Middle, vl.size, false, &vl.color) });
        }
    }
    items.extend(texts);

    // --- The donut's centre -------------------------------------------------------------
    if kind == ChartKind::Donut {
        let figure = p.center.clone().unwrap_or_else(|| value_fmt.format(total));
        let small = p.center_label.clone().filter(|s| !s.is_empty());
        let ring_pad = vl.padding + pie.separator / 2.0;
        // Width of the hole at height `y` from the centre, less the padding.
        let room = |y: f64| 2.0 * ((inner - ring_pad).powi(2) - y * y).max(0.0).sqrt();
        let small_h = small.as_ref().map_or(0.0, |_| ctx.line_height(pie.center_label_size));
        if !figure.is_empty() {
            // The largest size up to `center_size` at which the figure fits the hole.
            let fit = |size: f64| {
                let h = ctx.line_height(size) + small_h;
                ctx.bold_width(&figure, size) <= room(h / 2.0)
            };
            let mut size = pie.center_size;
            while size > pie.center_label_size && !fit(size) {
                size -= 1.0;
            }
            if fit(size) {
                let h = ctx.line_height(size) + small_h;
                let y = -h / 2.0 + ctx.line_height(size) / 2.0;
                items.push(Item { role: Role::Label, series: None, name: None, datum: None, shape: ctx.text(0.0, y, &figure, Anchor::Middle, Baseline::Middle, size, true, &ctx.theme.title.color) });
                if let Some(s) = &small {
                    let fits = ctx.text_width(s, pie.center_label_size) <= room(h / 2.0);
                    if fits {
                        items.push(Item { role: Role::Label, series: None, name: None, datum: None, shape: ctx.text(0.0, h / 2.0 - small_h / 2.0, s, Anchor::Middle, Baseline::Middle, pie.center_label_size, false, &ctx.theme.title.description_color) });
                    } else {
                        notes.push(format!("the centre label \"{s}\" is wider than the hole, so it is left off"));
                    }
                }
            } else {
                notes.push(format!("the centre text \"{figure}\" is wider than the hole, so it is left off"));
            }
        }
    }

    // --- Legend and frame ---------------------------------------------------------------
    let legend = if p.legend.unwrap_or(!labelled) {
        parts
            .iter()
            .zip(&wedges)
            .map(|(s, w)| LegendEntry { series: s.slot.unwrap_or(c.palette.len()), name: s.label.clone(), fill: w.fill.clone(), hatch: w.hatch.clone(), marker: None })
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

    fn scene(yaml: &str) -> Scene {
        let theme = Theme::builtin("light").unwrap();
        crate::layout(&ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap()
    }

    fn wedges(s: &Scene) -> Vec<(Option<usize>, Wedge)> {
        s.items
            .iter()
            .filter_map(|i| match &i.shape {
                Shape::Wedge(w) => Some((i.series, w.clone())),
                _ => None,
            })
            .collect()
    }

    fn label_texts(s: &Scene) -> Vec<Text> {
        s.items
            .iter()
            .filter(|i| i.role == Role::Label)
            .filter_map(|i| match &i.shape {
                Shape::Text(t) => Some(t.clone()),
                _ => None,
            })
            .collect()
    }

    const SPEND: &str = "diagram_type: donut\ndata: {Support: 6, Compute: 48, Licences: 4, Storage: 21, Network: 12}\n";

    #[test]
    fn slices_turn_once_clockwise_from_twelve_o_clock() {
        let w = wedges(&scene(SPEND));
        assert_eq!(w[0].1.start, 0.0, "the first slice starts at 12 o'clock");
        assert!(w.windows(2).all(|p| p[0].1.end == p[1].1.start), "each slice starts where the last ended");
        assert_eq!(w.last().unwrap().1.end, 1.0, "the slices make one full turn");
        let spans: f64 = w.iter().map(|(_, w)| w.end - w.start).sum();
        assert!((spans - 1.0).abs() < 1e-12);
        // Compute is 48 of 91.
        assert!((w[0].1.end - 48.0 / 91.0).abs() < 1e-12);
    }

    #[test]
    fn largest_first_other_last_and_colours_follow_the_slice() {
        let s = scene("diagram_type: pie\ndata: {Other: 9, B: 5, A: 30, C: 12}\n");
        let w = wedges(&s);
        let names: Vec<&str> = s.items.iter().filter(|i| i.role == Role::Mark).filter_map(|i| i.name.as_deref()).map(|n| n.split(':').next().unwrap()).collect();
        assert_eq!(names, ["A", "C", "B", "Other"]);
        // Slots by author order (B, A, C), not by rank; Other is the neutral grey, numbered
        // past the palette.
        assert_eq!(w.iter().map(|(s, _)| *s).collect::<Vec<_>>(), [Some(1), Some(2), Some(0), Some(8)]);
        let theme = Theme::builtin("light").unwrap();
        assert_eq!(w[3].1.fill, theme.chart.other);
        // `sort: none` keeps the author's order, Other still last.
        let s = scene("diagram_type: pie\nsort: none\ndata: {Other: 9, B: 5, A: 30, C: 12}\n");
        let names: Vec<String> = s.items.iter().filter(|i| i.role == Role::Mark).map(|i| i.name.as_ref().unwrap().to_string()).collect();
        assert!(names[0].starts_with("B:") && names[3].starts_with("Other:"));
    }

    #[test]
    fn other_folds_the_tail_and_the_palette_forces_a_fold() {
        let slices: Vec<Slice> = (0..10).map(|i| Slice { label: format!("s{i}"), value: f64::from(10 - i), color: None, index: i as usize }).collect();
        let (parts, note) = arrange(&slices, Sort::Desc, Some(4), 8);
        assert_eq!(parts.len(), 5);
        assert_eq!((parts[4].label.as_str(), parts[4].value, parts[4].slot), ("Other", 6.0 + 5.0 + 4.0 + 3.0 + 2.0 + 1.0, None));
        assert!(note.is_none());
        let (parts, note) = arrange(&slices, Sort::Desc, None, 8);
        assert_eq!(parts.len(), 8, "seven slices and Other");
        assert!(note.unwrap().contains("fold into \"Other\""));
        assert!(parts.iter().filter_map(|p| p.slot).all(|k| k < 7));
        // `sort: none` keeps the largest, drawn in author order.
        let (parts, _) = arrange(&slices, Sort::None, Some(3), 8);
        assert_eq!(parts.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(), ["s0", "s1", "s2", "Other"]);
        let shuffled: Vec<Slice> = [("a", 1.0), ("b", 9.0), ("c", 3.0), ("d", 5.0)].iter().enumerate().map(|(i, &(l, v))| Slice { label: l.into(), value: v, color: None, index: i }).collect();
        let (parts, _) = arrange(&shuffled, Sort::None, Some(2), 8);
        assert_eq!(parts.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(), ["b", "d", "Other"]);
        // A zero slice draws nothing; an authored Other absorbs the fold.
        let slices = [("a", 5.0), ("b", 0.0), ("Other", 1.0), ("c", 2.0), ("d", 1.0)].map(|(l, v)| Slice { label: l.into(), value: v, color: None, index: 0 });
        let (parts, _) = arrange(&slices, Sort::Desc, Some(1), 8);
        assert_eq!(parts.iter().map(|p| (p.label.as_str(), p.value)).collect::<Vec<_>>(), [("a", 5.0), ("Other", 4.0)]);
    }

    #[test]
    fn largest_remainder_percents_add_up_to_one_hundred() {
        assert_eq!(percents(&[1.0, 1.0, 1.0]), [34, 33, 33]);
        assert_eq!(percents(&[48.0, 21.0, 12.0, 6.0, 4.0]), [53, 23, 13, 7, 4]);
        for n in 1..40 {
            let v: Vec<f64> = (1..=n).map(|i| f64::from(i * i % 17 + 1)).collect();
            assert_eq!(percents(&v).iter().sum::<u32>(), 100, "{n} slices");
        }
    }

    #[test]
    fn a_donut_ring_is_six_tenths_and_holds_the_total() {
        let s = scene(SPEND);
        let theme = Theme::builtin("light").unwrap();
        for (_, w) in wedges(&s) {
            assert!((w.inner / w.r - 0.6).abs() < 1e-12);
            assert_eq!(w.stroke.as_ref().unwrap().color, theme.canvas.background, "a surface-coloured separator");
        }
        let total = label_texts(&s).into_iter().find(|t| t.text == "91").expect("the total in the hole");
        let w = &wedges(&s)[0].1;
        assert!((total.x - w.cx).abs() < 1e-9 && total.bold);
        assert!(wedges(&scene("diagram_type: pie\ndata: {a: 1, b: 2}\n")).iter().all(|(_, w)| w.inner == 0.0));
    }

    #[test]
    fn every_slice_is_labelled_and_outside_labels_never_overlap() {
        let s = scene("diagram_type: pie\ndata: {Deploys: 41, Config: 22, Capacity: 9, Dependencies: 7, Network: 4, Certificates: 3, DNS: 2, Hardware: 1}\n");
        let texts = label_texts(&s);
        assert_eq!(texts.iter().filter(|t| t.text.ends_with('%')).count(), 8);
        let leaders = s.items.iter().filter(|i| matches!(i.shape, Shape::Polyline(_))).count();
        assert!(leaders >= 3, "the thin slices are labelled outside, {leaders} leaders");
        for (i, a) in texts.iter().enumerate() {
            for b in &texts[i + 1..] {
                let (ax0, ay0, ax1, ay1) = Shape::Text(a.clone()).bounds();
                let (bx0, by0, bx1, by1) = Shape::Text(b.clone()).bounds();
                assert!(ax1 <= bx0 || bx1 <= ax0 || ay1 <= by0 || by1 <= ay0, "{} overlaps {}", a.text, b.text);
            }
        }
        // A leader bends once and ends level with its label.
        let leader = s.items.iter().find_map(|i| match &i.shape {
            Shape::Polyline(p) => Some(p.clone()),
            _ => None,
        });
        let pts = leader.unwrap().points;
        assert_eq!(pts.len(), 3);
        assert!((pts[1].1 - pts[2].1).abs() < 1e-9);
    }

    #[test]
    fn a_label_inside_its_slice_stands_in_the_middle_of_the_width_there() {
        // "Other" runs from 10 to 12 o'clock: slanted on one side, upright on the other.
        let s = scene("diagram_type: pie\ndata: {Bad deploy: 38, Config change: 21, Capacity: 12, Dependency outage: 9, Other: 16}\n");
        let (_, w) = wedges(&s).pop().unwrap();
        let t = label_texts(&s).into_iter().find(|t| t.text == "Other 17%").unwrap();
        assert_eq!(t.anchor, Anchor::Middle, "inside its slice");
        let (y0, y1) = (t.y - t.height / 2.0 - w.cy, t.y + t.height / 2.0 - w.cy);
        // Left: the rim at the box's top or the slanted divider at its foot; right: 12 o'clock.
        let slant = (w.start * std::f64::consts::TAU).tan();
        let left = (-(w.r * w.r - y0 * y0).sqrt()).max(-y1 * slant);
        let (before, after) = (t.x - t.width / 2.0 - w.cx - left, w.cx - t.x - t.width / 2.0);
        assert!((before - after).abs() < 3.0, "{before:.1} px on its left, {after:.1} px on its right");
    }

    #[test]
    fn validation_names_the_field() {
        let theme = Theme::builtin("light").unwrap();
        let errors = |yaml: &str| -> Vec<String> { crate::validate(&ChartPayload::from_yaml(yaml).unwrap(), &theme).into_iter().filter(|i| i.error).map(|i| i.path).collect() };
        assert_eq!(errors("diagram_type: pie\ndata: {a: 3, b: -1}\n"), ["data.b"]);
        assert_eq!(errors("diagram_type: pie\nslices: [{label: a, value: .nan}]\n"), ["slices[0].value"]);
        assert_eq!(errors("diagram_type: pie\ndata: {a: 1}\ncenter: x\nstack: stacked\n"), ["stack", "center"]);
        assert_eq!(errors("diagram_type: donut\ndata: {a: 0}\n"), ["data"]);
        assert_eq!(errors("diagram_type: bar\ndata: {a: 1}\nother: 3\n"), ["other"]);
        let warn = crate::validate(&ChartPayload::from_yaml("diagram_type: pie\ndata: {a: 7, b: 6, c: 5, d: 4, e: 3, f: 2, g: 1}\n").unwrap(), &theme);
        assert!(warn.iter().all(|i| !i.error) && warn[0].hint.as_deref().unwrap().contains("other: 5"));
    }
}
