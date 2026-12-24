//! Timelines: dated events along one proportional time axis.
//!
//! A point event is a dot on the axis with a stem to its label: its date (muted), its
//! name and any `detail` (muted, wrapped). A period (an event with `end`) is a rounded
//! bar on a lane of its own, its label under the bar. Across (the default) the labels
//! alternate above and below the axis and climb a level where they would overlap a
//! label or cross a stem; periods take lanes under the axis's tick labels. Down
//! (`direction: vertical`) the axis runs down the left, periods on lanes beside it,
//! and every label stands in one column right of them, moved apart by isotonic
//! regression. Sections take palette slots, with a legend from two on.

use rdg_layout::wrap_label;
use rdg_schema::chart::{ChartPayload, Orientation, Stack};

use crate::Issue;
use crate::chrome::{Ctx, Header, LegendEntry, assemble};
use crate::labels::spread;
use crate::scale::Linear;
use crate::scene::{Anchor, Baseline, Circle, Corners, Item, Line, Polyline, Rect, Role, Scene, Shape, Stroke};
use crate::time::{self, DAY, HOUR, Unit};

const DATE_HINT: &str = "write dates as YYYY, YYYY-MM, YYYY-MM-DD or YYYY-MM-DDTHH:MM";

#[derive(Debug, Clone)]
struct Event {
    label: String,
    detail: Option<String>,
    section: Option<usize>,
    start: i64,
    /// The unit the date was written to: `2019` a year, `2019-06` a month.
    unit: Unit,
    /// A period's end, and its unit.
    end: Option<(i64, Unit)>,
}

/// The unit a date is written to: `2019`, `2019-06`, `2019-06-14`, `…T09:30`.
fn written(s: &str) -> Unit {
    match s.trim().split_once(['T', ' ']) {
        Some((_, t)) if t.matches(':').count() >= 2 => Unit::Second,
        Some(_) => Unit::Minute,
        None => [Unit::Year, Unit::Month, Unit::Day][s.matches('-').count().min(2)],
    }
}

struct Events {
    sections: Vec<String>,
    /// By date (then author order).
    events: Vec<Event>,
}

impl Events {
    fn read(p: &ChartPayload) -> (Events, Vec<Issue>) {
        let mut issues = Vec::new();
        let mut sections: Vec<String> = Vec::new();
        let mut events = Vec::new();
        if p.events.is_empty() {
            issues.push(Issue::error("events", "a timeline needs `events`: each a `date` and a `label` (and an `end` for a period)"));
        }
        for (i, e) in p.events.iter().enumerate() {
            let path = format!("events[{i}]");
            let date = |field: &str, v: &str, issues: &mut Vec<Issue>| {
                let t = time::parse(v);
                if t.is_none() {
                    issues.push(Issue { error: true, path: format!("{path}.{field}"), message: format!("`{v}` is not an ISO date"), hint: Some(DATE_HINT.into()) });
                }
                t
            };
            let start = date("date", &e.date, &mut issues).unwrap_or(0);
            let mut end = e.end.as_deref().and_then(|v| Some((date("end", v, &mut issues)?, written(v))));
            if let Some((t, _)) = end {
                if t < start {
                    issues.push(Issue::error(&format!("{path}.end"), &format!("`{}` is before the event's date `{}`", e.end.as_deref().unwrap_or_default(), e.date)));
                } else if t == start {
                    issues.push(Issue::warning(&format!("{path}.end"), "a period that ends where it starts is drawn as a point"));
                    end = None;
                }
            }
            let section = e.section.as_ref().map(|name| {
                sections.iter().position(|s| s == name).unwrap_or_else(|| {
                    sections.push(name.clone());
                    sections.len() - 1
                })
            });
            events.push(Event { label: e.label.clone(), detail: e.detail.clone(), section, start, unit: written(&e.date), end });
        }
        events.sort_by_key(|e| e.start);
        (Events { sections, events }, issues)
    }
}

/// Every problem with a timeline payload; `palette` is the theme's section limit.
pub(crate) fn issues(p: &ChartPayload, palette: usize) -> Vec<Issue> {
    let (data, mut issues) = Events::read(p);
    if data.sections.len() > palette {
        issues.push(Issue {
            error: true,
            path: "events".into(),
            message: format!("{} sections, but the theme's palette has {palette} colours", data.sections.len()),
            hint: Some("merge sections, or leave the minor events without one".into()),
        });
    }
    let set = [
        ("categories", !p.categories.is_empty()),
        ("series", !p.series.is_empty()),
        ("data", p.data.is_some()),
        ("slices", !p.slices.is_empty()),
        ("sections", !p.sections.is_empty()),
        ("tasks", !p.tasks.is_empty()),
        ("today", p.today.is_some()),
        ("weekends", p.weekends),
        ("stack", p.stack != Stack::None),
        ("sort", p.sort.is_some()),
        ("x", p.x.is_some()),
        ("y", p.y.is_some()),
    ];
    issues.extend(set.into_iter().filter(|s| s.1).map(|(f, _)| Issue::error(f, &format!("a timeline has no `{f}`: it reads `events` and `direction`"))));
    issues
}

/// The text lines of a label: (text, size, bold, colour).
type Lines = Vec<(String, f64, bool, String)>;

/// A label's lines and its box size.
struct Block {
    lines: Lines,
    w: f64,
    h: f64,
    /// From the block's top to the middle of the name line.
    aim: f64,
}

impl Block {
    /// `room`: a width the detail wraps to (no narrower than the date and the label),
    /// else the theme's wrap.
    fn new(ctx: &Ctx, date: String, e: &Event, room: Option<f64>) -> Block {
        let tl = &ctx.theme.chart.timeline;
        let mut lines: Lines = vec![(date, tl.date_size, false, tl.date_color.clone()), (e.label.clone(), tl.label_size, false, tl.label_color.clone())];
        if let Some(d) = &e.detail {
            let head = lines.iter().map(|l| ctx.text_width(&l.0, l.1)).fold(0.0, f64::max);
            let room = room.map(|r| r.max(head));
            let widest = |ls: &[String]| ls.iter().map(|l| ctx.text_width(l, tl.detail_size)).fold(0.0, f64::max);
            let mut wrapped = wrap_label(d, tl.wrap);
            if let Some(room) = room {
                for chars in (1..tl.wrap).rev() {
                    if widest(&wrapped) <= room {
                        break;
                    }
                    wrapped = wrap_label(d, chars);
                }
            }
            lines.extend(wrapped.into_iter().map(|l| (l, tl.detail_size, false, tl.detail_color.clone())));
        }
        let w = lines.iter().map(|l| ctx.text_width(&l.0, l.1)).fold(0.0, f64::max);
        let h = lines.iter().map(|l| ctx.line_height(l.1)).sum();
        let aim = ctx.line_height(tl.date_size) + ctx.line_height(tl.label_size) / 2.0;
        Block { lines, w, h, aim }
    }

    /// The lines as text items, left-aligned at `x` from `top`.
    fn items(&self, ctx: &Ctx, x: f64, top: f64, series: Option<usize>) -> Vec<Item> {
        let mut y = top;
        self.lines
            .iter()
            .map(|(text, size, bold, color)| {
                let shape = ctx.text(x, y, text, Anchor::Start, Baseline::Hanging, *size, *bold, color);
                y += ctx.line_height(*size);
                Item { role: Role::Label, series, name: None, shape }
            })
            .collect()
    }
}

/// Each event's date line: at its own precision (`2019`, `Jun 2019`, `Mar 14, 2021`), a
/// time of day naming its date at the first and wherever the date changes; a period
/// gives both ends.
fn date_lines(events: &[Event]) -> Vec<String> {
    let mut last_day: Option<String> = None;
    events
        .iter()
        .map(|e| {
            let (mut own, context) = time::label_parts(e.start, e.unit);
            let full = |own: &str| time::join_label(own, &context, e.unit);
            let mut tail = String::new();
            if let Some((end, unit)) = e.end {
                let (end_own, end_context) = time::label_parts(end, unit);
                if unit == e.unit && end_context == context {
                    // One context for both ends: `Jan – Sep 2022`, `Mar 14 – Apr 2, 2021`.
                    own = format!("{own} – {end_own}");
                } else {
                    tail = format!(" – {}", time::join_label(&end_own, &end_context, unit));
                }
            }
            let line = if e.unit < Unit::Day && last_day.as_ref() == Some(&context) { own.clone() } else { full(&own) };
            if e.unit < Unit::Day {
                last_day = Some(context.clone());
            }
            line + &tail
        })
        .collect()
}

/// First fit: the index of the first lane whose last item ends `gap` before `from`.
fn lane(ends: &mut Vec<f64>, from: f64, to: f64, gap: f64) -> usize {
    match ends.iter().position(|&e| e + gap <= from) {
        Some(i) => {
            ends[i] = to;
            i
        }
        None => {
            ends.push(to);
            ends.len() - 1
        }
    }
}

/// A side (true: above) and a level for flags at `xs` (ascending) reaching `rights`.
/// Right to left, a flag takes on each side the level above every placed label it
/// would cover, so no label overlaps another on its level and no stem (rising to its
/// own level) crosses a lower label; it goes to the side where that level is lower,
/// alternating on a tie, and never below where `blocked`.
fn place(xs: &[f64], rights: &[f64], blocked: &[bool], gap: f64) -> Vec<(bool, usize)> {
    let mut out: Vec<(bool, usize)> = vec![(true, 0); xs.len()];
    let mut last_above = false;
    for i in (0..xs.len()).rev() {
        let level = |above: bool| (i + 1..xs.len()).filter(|&j| out[j].0 == above && xs[j] <= rights[i] + gap).map(|j| out[j].1 + 1).max().unwrap_or(0);
        let (up, down) = (level(true), level(false));
        let above = blocked[i] || up < down || (up == down && !last_above);
        out[i] = (above, if above { up } else { down });
        last_above = above;
    }
    out
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    // `crate::layout` refused any payload with errors.
    let (data, _) = Events::read(p);
    let c = &ctx.theme.chart;
    let (ax, tl) = (&c.axis, &c.timeline);
    let vertical = p.orientation == Some(Orientation::Vertical);
    let surface = p.canvas.as_ref().and_then(|c| c.background.as_deref()).unwrap_or(&ctx.theme.canvas.background).to_string();
    let color = |e: &Event| match e.section {
        Some(s) => c.palette[s].clone(),
        None if data.sections.is_empty() => c.palette[0].clone(),
        None => c.other.clone(),
    };
    let events = &data.events;
    let dates = date_lines(events);
    let mut blocks: Vec<Block> = events.iter().zip(&dates).map(|(e, d)| Block::new(ctx, d.clone(), e, None)).collect();

    // --- Time scale ---------------------------------------------------------------------
    let lo = events.iter().map(|e| e.start).min().unwrap_or(0);
    let hi = events.iter().map(|e| e.end.map_or(e.start, |t| t.0)).max().unwrap_or(0);
    let finest = events.iter().flat_map(|e| [Some(e.unit), e.end.map(|t| t.1)]).flatten().min().unwrap_or(Unit::Day);
    let pad = match finest {
        Unit::Year => 365 * DAY,
        Unit::Month => 31 * DAY,
        Unit::Week | Unit::Day => DAY,
        _ => HOUR,
    };
    let (lo, hi) = if lo < hi { (lo, hi) } else { (lo - pad, hi + pad) };
    let lh = ctx.line_height(ax.label_size);
    // The domain and ticks for an axis `length` long: the densest ticks whose labels fit.
    let fit = |length: f64| {
        let mut count = (length / if vertical { ax.tick_spacing_y.max(lh * 2.0) } else { ax.tick_spacing_x }).max(2.0);
        loop {
            let iv = time::interval(lo, hi, count, finest);
            let (d0, d1) = time::nice(lo, hi, iv);
            let ticks = time::ticks_of(d0, d1, iv);
            let text = time::tick_labels(&ticks, iv.unit);
            let step = length * (ticks.get(1).zip(ticks.first()).map_or(d1 - d0, |(b, a)| b - a) as f64) / (d1 - d0) as f64;
            let need = if vertical { lh } else { text.iter().map(|t| ctx.text_width(t, ax.label_size)).fold(0.0, f64::max) } + ax.label_gap;
            if need <= step || count <= 1.0 {
                return (Linear { domain: (d0 as f64, d1 as f64), range: (0.0, length) }, ticks, text);
            }
            count = (count * 0.75).max(1.0);
        }
    };
    // Down, every label stands in one column, as near its date as the others allow:
    // isotonic regression on the targets less the heights above them, the first name
    // no higher than the axis's top. Clipping the free solution is the bounded one (the
    // targets are ascending), and leaves the later labels in place.
    let above: Vec<f64> = blocks.iter().scan(0.0, |s, b| {
        let here = *s;
        *s += b.h + tl.label_spacing;
        Some(here)
    }).collect();
    let column_tops = |scale: &Linear| {
        let wanted: Vec<f64> = events.iter().zip(&blocks).zip(&above).map(|((e, b), s)| scale.map(e.start as f64) - b.aim - s).collect();
        let lo = -blocks.first().map_or(0.0, |b| b.aim);
        spread(&wanted, 0.0, f64::NEG_INFINITY, f64::INFINITY).into_iter().zip(&above).map(|(u, s)| u.max(lo) + s).collect::<Vec<f64>>()
    };
    // The axis's length: the plot's width across. Down, tall enough for every label,
    // then longer (to `stretch` plot heights) until each name is within a line of its date.
    let mut length = if vertical { c.plot.height.max(above.last().zip(blocks.last()).map_or(0.0, |(s, b)| s + b.h)) } else { c.plot.width };
    let mut tops = Vec::new();
    if vertical {
        let (cap, tolerance) = ((c.plot.height * tl.stretch).max(length), ctx.line_height(tl.label_size));
        loop {
            let scale = fit(length).0;
            tops = column_tops(&scale);
            let worst = events.iter().zip(&blocks).zip(&tops).map(|((e, b), t)| (t + b.aim - scale.map(e.start as f64)).abs()).fold(0.0, f64::max);
            if worst <= tolerance || length >= cap {
                break;
            }
            length = (length * 1.02).min(cap);
        }
    }
    let (scale, ticks, tick_text) = fit(length);
    let at = |t: i64| scale.map(t as f64);

    let mut items: Vec<Item> = Vec::new();
    let item = |role, series, name: Option<String>, shape| Item { role, series, name, shape };
    let axis_stroke = Stroke { color: ax.color.clone(), width: tl.axis_width, dash: None };
    let tick_stroke = Stroke { color: ax.color.clone(), width: ax.width, dash: None };
    let stem_stroke = Stroke { color: tl.stem_color.clone(), width: tl.stem_width, dash: None };
    let ring = Stroke { color: surface.clone(), width: tl.dot_ring, dash: None };
    let name_of = |i: usize| format!("{} · {}", events[i].label, dates[i]);
    let mut stems: Vec<Item> = Vec::new();
    let mut marks: Vec<Item> = Vec::new();
    let mut texts: Vec<Item> = Vec::new();
    let mut axis: Vec<Item> = Vec::new();
    // Down, a leader crosses the period lanes, so it is drawn over the bars, under its dot.
    let (mut leaders, mut dots): (Vec<Item>, Vec<Item>) = (Vec::new(), Vec::new());

    if !vertical {
        // --- Across ---------------------------------------------------------------------
        axis.push(item(Role::Axis, None, None, Shape::Line(Line { x1: 0.0, y1: 0.0, x2: length, y2: 0.0, stroke: axis_stroke })));
        let label_top = ax.tick_length + ax.label_gap / 2.0;
        let mut tick_boxes = Vec::new();
        for (&t, text) in ticks.iter().zip(&tick_text) {
            axis.push(item(Role::Axis, None, None, Shape::Line(Line { x1: at(t), y1: 0.0, x2: at(t), y2: ax.tick_length, stroke: tick_stroke.clone() })));
            let shape = ctx.text(at(t), label_top, text, Anchor::Middle, Baseline::Hanging, ax.label_size, false, &ax.label_color);
            tick_boxes.push(shape.bounds());
            axis.push(item(Role::Axis, None, None, shape));
        }
        // Periods: lanes under the tick labels, each a bar with its label under it.
        let lanes_top = label_top + lh + tl.lane_gap;
        let mut ends: Vec<f64> = Vec::new();
        let mut placed: Vec<(usize, usize)> = Vec::new();
        for (i, e) in events.iter().enumerate() {
            let Some((end, _)) = e.end else { continue };
            let (x0, x1) = (at(e.start), at(end));
            // A period's label keeps under its bar where it can, so dots beside it
            // may still stand below the axis.
            blocks[i] = Block::new(ctx, dates[i].clone(), e, Some(x1 - x0));
            placed.push((i, lane(&mut ends, x0, x1.max(x0 + blocks[i].w), tl.label_spacing)));
        }
        let lane_h: Vec<f64> = (0..ends.len()).map(|l| placed.iter().filter(|p| p.1 == l).map(|p| tl.period + tl.flag_gap / 2.0 + blocks[p.0].h).fold(0.0, f64::max)).collect();
        let lane_top = |l: usize| lanes_top + lane_h[..l].iter().map(|h| h + tl.lane_gap).sum::<f64>();
        let mut period_boxes = Vec::new();
        for &(i, l) in &placed {
            let (e, b) = (&events[i], &blocks[i]);
            let (x0, x1) = (at(e.start), at(e.end.map_or(e.start, |t| t.0)));
            let y = lane_top(l);
            let bar = Rect { x: x0, y, w: (x1 - x0).max(tl.period), h: tl.period, fill: color(e), corners: Corners::uniform(tl.period / 2.0), hatch: None };
            marks.push(item(Role::Mark, e.section, Some(name_of(i)), Shape::Rect(bar)));
            let top = y + tl.period + tl.flag_gap / 2.0;
            texts.extend(b.items(ctx, x0, top, e.section));
            period_boxes.push((x0, y, x1.max(x0 + b.w), top + b.h));
        }
        let lanes_bottom = if placed.is_empty() { label_top + lh } else { lane_top(lane_h.len() - 1) + lane_h[lane_h.len() - 1] };

        // Points: above or below, above where a stem below would cross a period.
        let points: Vec<usize> = (0..events.len()).filter(|&i| events[i].end.is_none()).collect();
        let xs: Vec<f64> = points.iter().map(|&i| at(events[i].start)).collect();
        let rights: Vec<f64> = points.iter().zip(&xs).map(|(&i, x)| x + tl.flag_gap + blocks[i].w).collect();
        let blocked: Vec<bool> = xs.iter().map(|&x| period_boxes.iter().any(|b| x >= b.0 - tl.flag_gap && x <= b.2 + tl.flag_gap)).collect();
        let spots = place(&xs, &rights, &blocked, tl.label_spacing);
        for above in [true, false] {
            let picked: Vec<usize> = (0..points.len()).filter(|&k| spots[k].0 == above).collect();
            let side: Vec<usize> = picked.iter().map(|&k| points[k]).collect();
            let xs: Vec<f64> = picked.iter().map(|&k| xs[k]).collect();
            let level: Vec<usize> = picked.iter().map(|&k| spots[k].1).collect();
            let depth = level.iter().max().map_or(0, |m| m + 1);
            let heights: Vec<f64> = (0..depth).map(|l| side.iter().zip(&level).filter(|p| *p.1 == l).map(|p| blocks[*p.0].h).fold(0.0, f64::max)).collect();
            let offset = |l: usize| heights[..l].iter().map(|h| h + tl.level_gap).sum::<f64>();
            let origin = if above { 0.0 } else { lanes_bottom };
            for ((&i, &x), &l) in side.iter().zip(&xs).zip(&level) {
                let b = &blocks[i];
                let (top, stem_from, stem_to) = if above {
                    let bottom = -(tl.stem + offset(l));
                    (bottom - b.h, -tl.dot_radius, bottom - b.h)
                } else {
                    let top = origin + tl.stem + offset(l);
                    (top, tl.dot_radius, top + b.h)
                };
                stems.push(item(Role::Label, events[i].section, None, Shape::Line(Line { x1: x, y1: stem_from, x2: x, y2: stem_to, stroke: stem_stroke.clone() })));
                texts.extend(b.items(ctx, x + tl.flag_gap, top, events[i].section));
                if !above {
                    // A tick label a stem passes keeps its text clear: a knock-out behind it.
                    for &(a, b0, c, d) in tick_boxes.iter().filter(|bx| x >= bx.0 - 1.0 && x <= bx.2 + 1.0) {
                        stems.push(item(Role::Axis, None, None, Shape::Rect(Rect { x: a - 2.0, y: b0, w: c - a + 4.0, h: d - b0, fill: surface.clone(), corners: Corners::default(), hatch: None })));
                    }
                }
            }
        }
        for &i in &points {
            let e = &events[i];
            marks.push(item(Role::Mark, e.section, Some(name_of(i)), Shape::Circle(Circle { cx: at(e.start), cy: 0.0, r: tl.dot_radius, fill: Some(color(e)), stroke: Some(ring.clone()) })));
        }
    } else {
        // --- Down -----------------------------------------------------------------------
        axis.push(item(Role::Axis, None, None, Shape::Line(Line { x1: 0.0, y1: 0.0, x2: 0.0, y2: length, stroke: axis_stroke })));
        for (&t, text) in ticks.iter().zip(&tick_text) {
            axis.push(item(Role::Axis, None, None, Shape::Line(Line { x1: -ax.tick_length, y1: at(t), x2: 0.0, y2: at(t), stroke: tick_stroke.clone() })));
            axis.push(item(Role::Axis, None, None, ctx.text(-ax.tick_length - ax.label_gap / 2.0, at(t), text, Anchor::End, Baseline::Middle, ax.label_size, false, &ax.label_color)));
        }
        // Periods on lanes right of the axis.
        let first_lane = tl.axis_width / 2.0 + tl.dot_radius + tl.lane_gap;
        let mut ends: Vec<f64> = Vec::new();
        let mut lane_of = vec![None; events.len()];
        for (i, e) in events.iter().enumerate() {
            if let Some((end, _)) = e.end {
                lane_of[i] = Some(lane(&mut ends, at(e.start), at(end), tl.lane_gap));
            }
        }
        let lane_x = |l: usize| first_lane + l as f64 * (tl.period + tl.lane_gap);
        let lanes_right = if ends.is_empty() { tl.dot_radius } else { lane_x(ends.len() - 1) + tl.period };
        // A leader's slant runs at least as far across as half its longest stray, so a
        // label set well off its date still reads as joined to it.
        let stray = events.iter().zip(&blocks).zip(&tops).map(|((e, b), t)| (t + b.aim - at(e.start)).abs()).fold(0.0, f64::max);
        let run = tl.stem.max(stray / 2.0);
        let column = lanes_right + tl.stem + run + tl.flag_gap;
        for (i, e) in events.iter().enumerate() {
            let (b, y) = (&blocks[i], at(e.start));
            let aim = tops[i] + b.aim;
            let from = match lane_of[i] {
                Some(l) => {
                    let (y0, y1) = (y, at(e.end.map_or(e.start, |t| t.0)));
                    let bar = Rect { x: lane_x(l), y: y0, w: tl.period, h: (y1 - y0).max(tl.period), fill: color(e), corners: Corners::uniform(tl.period / 2.0), hatch: None };
                    marks.push(item(Role::Mark, e.section, Some(name_of(i)), Shape::Rect(bar)));
                    (lane_x(l) + tl.period, y0 + tl.period / 2.0)
                }
                None => {
                    dots.push(item(Role::Mark, e.section, Some(name_of(i)), Shape::Circle(Circle { cx: 0.0, cy: y, r: tl.dot_radius, fill: Some(color(e)), stroke: Some(ring.clone()) })));
                    (tl.dot_radius, y)
                }
            };
            let knee = lanes_right + tl.stem;
            let end = (column - tl.flag_gap, aim);
            let points = if (aim - from.1).abs() < 0.5 { vec![(from.0, aim), end] } else { vec![from, (knee, from.1), end] };
            leaders.push(item(Role::Label, e.section, None, Shape::Polyline(Polyline { points, stroke: stem_stroke.clone() })));
            texts.extend(b.items(ctx, column, tops[i], e.section));
        }
    }

    items.extend(stems);
    items.extend(axis);
    items.extend(marks);
    items.extend(leaders);
    items.extend(dots);
    items.extend(texts);
    let legend = if data.sections.len() >= 2 && p.legend != Some(false) {
        data.sections.iter().enumerate().map(|(s, name)| LegendEntry { series: s, name: name.clone(), fill: c.palette[s].clone(), hatch: None }).collect()
    } else {
        Vec::new()
    };
    let header = Header { title: p.title.as_deref(), description: p.description.as_deref(), legend };
    let canvas = p.canvas.as_ref();
    assemble(ctx, items, &header, canvas.and_then(|c| c.margin), canvas.and_then(|c| c.background.as_deref()), Vec::new())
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

    fn texts(s: &Scene) -> Vec<Text> {
        s.items.iter().filter(|i| i.role == Role::Label).filter_map(|i| match &i.shape {
            Shape::Text(t) => Some(t.clone()),
            _ => None,
        }).collect()
    }

    fn overlap(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
        a.0 < b.2 - 1e-6 && b.0 < a.2 - 1e-6 && a.1 < b.3 - 1e-6 && b.1 < a.3 - 1e-6
    }

    /// A small xorshift, so the random events are the same on every run.
    fn rng(seed: &mut u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    }

    #[test]
    fn flags_alternate_then_climb_over_what_they_would_cover() {
        // Far apart: all on the first level, alternating from the right.
        assert_eq!(place(&[0.0, 100.0, 200.0], &[30.0, 130.0, 230.0], &[false; 3], 4.0), [(true, 0), (false, 0), (true, 0)]);
        // Four flags 10 apart, each 30 wide: two per side, each earlier one a level up.
        assert_eq!(place(&[0.0, 10.0, 20.0, 30.0], &[30.0, 40.0, 50.0, 60.0], &[false; 4], 4.0), [(false, 1), (true, 1), (false, 0), (true, 0)]);
        // Blocked below: all above, climbing.
        assert_eq!(place(&[0.0, 10.0, 20.0], &[30.0, 40.0, 50.0], &[true; 3], 4.0), [(true, 2), (true, 1), (true, 0)]);
    }

    #[test]
    fn labels_never_overlap_and_stems_never_cross_them() {
        let mut seed = 0x9e37_79b9_7f4a_7c15;
        for round in 0..20 {
            let n = 6 + (rng(&mut seed) % 14) as usize;
            let events: Vec<String> = (0..n)
                .map(|k| {
                    let day = 1 + rng(&mut seed) % 28;
                    let month = 1 + rng(&mut seed) % 12;
                    let words = 1 + rng(&mut seed) % 4;
                    let label = (0..words).map(|w| format!("word{w}")).collect::<Vec<_>>().join(" ");
                    let end = if k % 5 == 4 { format!(", end: 2025-{:02}-{:02}", (month % 12) + 1, day) } else { String::new() };
                    format!("  - {{date: 2024-{month:02}-{day:02}{end}, label: \"{label} {k}\", detail: \"some detail text {k}\"}}\n")
                })
                .collect();
            let s = scene(&format!("diagram_type: timeline\nevents:\n{}", events.concat()));
            let boxes: Vec<(f64, f64, f64, f64)> = texts(&s).iter().map(|t| Shape::Text(t.clone()).bounds()).collect();
            for (a, x) in boxes.iter().enumerate() {
                for y in &boxes[a + 1..] {
                    assert!(!overlap(*x, *y), "round {round}: {x:?} overlaps {y:?}");
                }
            }
            for stem in s.items.iter().filter_map(|i| match &i.shape {
                Shape::Line(l) if i.role == Role::Label => Some(l),
                _ => None,
            }) {
                for b in &boxes {
                    let crosses = stem.x1 > b.0 + 1e-6 && stem.x1 < b.2 - 1e-6 && stem.y1.min(stem.y2) < b.3 - 1e-6 && stem.y1.max(stem.y2) > b.1 + 1e-6;
                    assert!(!crosses, "round {round}: a stem at x {} crosses {b:?}", stem.x1);
                }
            }
        }
    }

    const HISTORY: &str = "diagram_type: timeline
events:
  - {date: 2019-06, label: First commit}
  - {date: 2021-03-14, label: v1.0 released, detail: after 18 months of beta}
  - {date: 2022-01, end: 2022-09, label: Rewrite in Rust, section: Engineering}
  - {date: 2023-05, label: Series A, section: Company}
";

    #[test]
    fn a_period_bar_spans_exactly_its_dates() {
        let s = scene(HISTORY);
        let bar = s.items.iter().find_map(|i| match &i.shape {
            Shape::Rect(r) if i.role == Role::Mark => Some(r.clone()),
            _ => None,
        }).expect("the period's bar");
        // The dots of the axis's own dates give the scale: 2019-06 and 2023-05.
        let dots: Vec<f64> = s.items.iter().filter_map(|i| match &i.shape {
            Shape::Circle(c) => Some(c.cx),
            _ => None,
        }).collect();
        let (t0, t1) = (time::parse("2019-06").unwrap() as f64, time::parse("2023-05").unwrap() as f64);
        let px = |t: &str| dots[0] + (time::parse(t).unwrap() as f64 - t0) * (dots[2] - dots[0]) / (t1 - t0);
        assert!((bar.x - px("2022-01")).abs() < 1e-6, "{} vs {}", bar.x, px("2022-01"));
        assert!((bar.x + bar.w - px("2022-09")).abs() < 1e-6);
        assert!(texts(&s).iter().any(|t| t.text == "Jan – Sep 2022"), "{:?}", texts(&s).iter().map(|t| &t.text).collect::<Vec<_>>());
        // Two sections: a legend.
        assert_eq!(s.items.iter().filter(|i| i.role == Role::Legend && matches!(i.shape, Shape::Text(_))).count(), 2);
    }

    #[test]
    fn vertical_and_horizontal_give_the_same_order() {
        let names = |s: &Scene, key: fn(&Text) -> f64| {
            let mut t: Vec<Text> = texts(s).into_iter().filter(|t| t.size == Theme::builtin("light").unwrap().chart.timeline.label_size && !t.text.contains(' ') || t.text.contains("released") || t.text.contains("Rust") || t.text.contains("Series") || t.text.contains("First")).collect();
            t.retain(|t| ["First commit", "v1.0 released", "Rewrite in Rust", "Series A"].contains(&t.text.as_str()));
            t.sort_by(|a, b| key(a).total_cmp(&key(b)));
            t.into_iter().map(|t| t.text).collect::<Vec<_>>()
        };
        let across = names(&scene(HISTORY), |t| t.x);
        let down = names(&scene(&format!("{HISTORY}direction: vertical\n")), |t| t.y);
        assert_eq!(across, ["First commit", "v1.0 released", "Rewrite in Rust", "Series A"]);
        assert_eq!(across, down);
    }

    #[test]
    fn labels_that_stray_far_keep_a_short_axis_and_leaders_that_slant_gently() {
        // Four labelled steps in four minutes, a long quiet hour, then the end: no axis a
        // page or two tall puts every label beside its dot, so the labels stray instead.
        let times = ["02:00", "02:01", "02:02", "02:03", "02:04", "03:30"];
        let events: String = times.iter().map(|t| format!("  - {{date: 2026-03-14T{t}, label: Step {t}, detail: two lines of detail under this step's name}}\n")).collect();
        let s = scene(&format!("diagram_type: timeline\ndirection: vertical\nevents:\n{events}"));
        let theme = Theme::builtin("light").unwrap();
        let plot = &theme.chart.plot;
        let axis = s.items.iter().find_map(|i| match &i.shape {
            Shape::Line(l) if i.role == Role::Axis && l.x1 == l.x2 && l.y2 - l.y1 > 100.0 => Some(l.clone()),
            _ => None,
        }).unwrap();
        assert!(axis.y2 - axis.y1 <= plot.height * 2.0, "the axis is {} tall", axis.y2 - axis.y1);
        let slants: Vec<(f64, f64)> = s.items.iter().filter_map(|i| match &i.shape {
            Shape::Polyline(p) if p.points.len() == 3 => Some((p.points[2].0 - p.points[1].0, (p.points[2].1 - p.points[1].1).abs())),
            _ => None,
        }).collect();
        assert!(slants.iter().any(|&(_, dy)| dy > 40.0), "some label strays: {slants:?}");
        assert!(slants.iter().all(|&(dx, dy)| dx >= dy / 2.0 - 1e-9), "a leader runs at least half its drop across: {slants:?}");
    }

    #[test]
    fn down_the_axis_grows_until_each_name_is_within_a_line_of_its_date() {
        // Six events ten minutes apart, then one at 04:00: at the plot's height the six
        // labels would push each other far from their dots.
        let times = ["02:00", "02:10", "02:20", "02:30", "02:40", "02:50", "04:00"];
        let events: String = times.iter().map(|t| format!("  - {{date: 2026-03-14T{t}, label: Step {t}}}\n")).collect();
        let s = scene(&format!("diagram_type: timeline\ndirection: vertical\nevents:\n{events}"));
        let theme = Theme::builtin("light").unwrap();
        let (tl, plot) = (&theme.chart.timeline, &theme.chart.plot);
        let axis = s.items.iter().find_map(|i| match &i.shape {
            Shape::Line(l) if i.role == Role::Axis && l.x1 == l.x2 && l.y2 - l.y1 > 100.0 => Some(l.clone()),
            _ => None,
        }).unwrap();
        assert!(axis.y2 - axis.y1 < plot.height * tl.stretch, "the cap is not reached");
        let line = crate::chrome::Ctx::new(&theme).line_height(tl.label_size);
        for t in times {
            let dot = s.items.iter().find_map(|i| match &i.shape {
                Shape::Circle(c) if i.name.as_deref().is_some_and(|n| n.starts_with(&format!("Step {t} "))) => Some(c.cy),
                _ => None,
            }).unwrap();
            let name = texts(&s).into_iter().find(|x| x.text == format!("Step {t}")).unwrap();
            let offset = (name.y + line / 2.0 - dot).abs();
            assert!(offset <= line, "Step {t} sits {offset} from its dot");
        }
    }

    #[test]
    fn the_domain_holds_every_date() {
        let mut seed = 42;
        for _ in 0..20 {
            let dates: Vec<String> = (0..5).map(|_| format!("{}-{:02}-{:02}", 1990 + rng(&mut seed) % 40, 1 + rng(&mut seed) % 12, 1 + rng(&mut seed) % 28)).collect();
            let yaml = format!("diagram_type: timeline\nevents:\n{}", dates.iter().map(|d| format!("  - {{date: {d}, label: x}}\n")).collect::<String>());
            let s = scene(&yaml);
            let axis = s.items.iter().find_map(|i| match &i.shape {
                Shape::Line(l) if i.role == Role::Axis && l.y1 == l.y2 && l.x2 - l.x1 > 100.0 => Some(l.clone()),
                _ => None,
            }).unwrap();
            for c in s.items.iter().filter_map(|i| match &i.shape {
                Shape::Circle(c) => Some(c),
                _ => None,
            }) {
                assert!(c.cx >= axis.x1 - 1e-6 && c.cx <= axis.x2 + 1e-6, "{yaml}");
            }
        }
    }

    #[test]
    fn times_of_day_name_their_date_once() {
        let events = |v: &[&str]| v.iter().map(|d| Event { label: String::new(), detail: None, section: None, start: time::parse(d).unwrap(), unit: written(d), end: None }).collect::<Vec<_>>();
        assert_eq!(date_lines(&events(&["2026-03-14T02:05", "2026-03-14T02:11", "2026-03-15T00:10"])), ["Mar 14 02:05", "02:11", "Mar 15 00:10"]);
        // `2022-01` is January, though it is also the first instant of 2022.
        assert_eq!(date_lines(&events(&["2019", "2022-01", "2021-03-14"])), ["2019", "Jan 2022", "Mar 14, 2021"]);
    }
}
