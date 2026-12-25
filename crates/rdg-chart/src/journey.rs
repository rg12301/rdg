//! User journeys: what a user does, step by step, and how each step felt.
//!
//! The steps run left to right in equal columns, grouped under their sections' bands
//! (neutral, since the palette's colours name the actors), with a wider gap between
//! sections. Under the bands is the score track: five levels, 5 at the top, a line
//! through every step's score and a dot on it in the theme's five-step diverging ramp
//! (negative red to positive blue, the neutral grey at 3), the score printed in the dot,
//! so colour is never the only cue. Under the track each step is a card: its label,
//! wrapped, over a chip per actor in the actor's palette colour (hatched in the mono
//! themes), named in the legend in order of first appearance. In draw.io a card is a
//! container, its chips its children.

use rdg_layout::wrap_label;
use rdg_schema::chart::{ChartPayload, JourneyStep};

use crate::Issue;
use crate::chrome::{Ctx, Header, LegendEntry, assemble};
use crate::mindmap::rgb;
use crate::scene::{Anchor, Baseline, Card, Circle, Corners, Frame, Item, Line, Name, Polyline, Rect, Role, Scene, Shape, Stroke, Text};

/// Every problem with a journey payload; `palette` is the theme's actor limit.
pub(crate) fn issues(p: &ChartPayload, ctx: &Ctx) -> Vec<Issue> {
    let palette = ctx.theme.chart.palette.len();
    let mut issues = crate::not_for(
        "journey",
        &[
            ("categories", !p.categories.is_empty()),
            ("series", !p.series.is_empty()),
            ("data", p.data.is_some()),
            ("x", p.x.is_some()),
            ("y", p.y.is_some()),
            ("slices", !p.slices.is_empty()),
            ("root", p.root.is_some()),
            ("tasks", !p.tasks.is_empty()),
            ("events", !p.events.is_empty()),
            ("links", !p.links.is_empty()),
            ("rows", !p.rows.is_empty()),
            ("columns", !p.columns.is_empty()),
            ("values", !p.values.is_empty()),
            ("items", !p.items.is_empty()),
            ("people", !p.people.is_empty()),
        ],
    );
    let ramp = &ctx.theme.chart.journey.ramp;
    if ramp.len() != 5 || ramp.iter().any(|c| rgb(c).is_none()) {
        issues.push(Issue::error("theme", "the theme's `chart.journey.ramp` needs five hex colours, for scores 1 to 5"));
    }
    if p.sections.iter().all(|s| s.steps.is_empty()) {
        issues.push(Issue::error("sections", "a journey needs `sections`, each a `name` with its `steps` (label, score 1 to 5, actors)"));
    }
    for (s, sec) in p.sections.iter().enumerate() {
        if !sec.tasks.is_empty() {
            issues.push(Issue::error(&format!("sections[{s}].tasks"), "`tasks` is a gantt field; a journey section has `steps`"));
        }
        if sec.steps.is_empty() {
            issues.push(Issue::warning(&format!("sections[{s}].steps"), "a section without steps is left out"));
        }
        for (i, step) in sec.steps.iter().enumerate() {
            let path = format!("sections[{s}].steps[{i}]");
            let name = step.label.trim();
            if name.is_empty() {
                issues.push(Issue::error(&format!("{path}.label"), "a step needs a label"));
            }
            match step.score {
                None => issues.push(Issue { error: true, path: format!("{path}.score"), message: format!("step `{name}` has no score"), hint: Some("give `score`, a whole number from 1 (bad) to 5 (good)".into()) }),
                Some(v) if !(1.0..=5.0).contains(&v) || v.fract() != 0.0 => {
                    issues.push(Issue { error: true, path: format!("{path}.score"), message: format!("step `{name}` scores {v}, outside 1..5"), hint: Some("a score is a whole number from 1 (bad) to 5 (good), 3 neutral".into()) });
                }
                Some(_) => {}
            }
        }
    }
    let actors = actor_order(p);
    if actors.len() > palette {
        issues.push(Issue {
            error: true,
            path: "sections".into(),
            message: format!("{} actors, but the theme's palette has {palette} colours", actors.len()),
            hint: Some(format!("keep at most {palette} actors; fold the rest into one, such as \"Others\"")),
        });
    }
    if p.legend == Some(true) && actors.is_empty() {
        issues.push(Issue::warning("legend", "no step names an actor, so there is no legend"));
    }
    issues
}

/// The journey fields on a gantt, whose sections hold tasks.
pub(crate) fn steps_on_gantt(p: &ChartPayload) -> Vec<Issue> {
    let on = p.sections.iter().enumerate().filter(|(_, s)| !s.steps.is_empty());
    on.map(|(s, _)| Issue::error(&format!("sections[{s}].steps"), "`steps` is a journey field; a gantt section has `tasks`")).collect()
}

/// Every actor, in order of first appearance (its palette slot).
fn actor_order(p: &ChartPayload) -> Vec<&str> {
    let mut actors: Vec<&str> = Vec::new();
    for a in p.sections.iter().flat_map(|s| &s.steps).flat_map(|s| &s.actors) {
        let a = a.trim();
        if !actors.contains(&a) {
            actors.push(a);
        }
    }
    actors
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    let c = &ctx.theme.chart;
    let j = &c.journey;
    let ink = &ctx.theme.text;
    let ax = &c.axis;
    let background = p.canvas.as_ref().and_then(|c| c.background.clone()).unwrap_or_else(|| ctx.theme.canvas.background.clone());
    let actors = actor_order(p);
    let text = |x: f64, y: f64, s: &str, anchor: Anchor, baseline: Baseline, size: f64, bold: bool, color: &str| Text {
        x,
        y,
        text: s.to_string(),
        anchor,
        baseline,
        size,
        bold,
        color: color.to_string(),
        rotate: 0.0,
        width: ctx.tokens.text_width(s, size, bold),
        height: ctx.line_height(size),
    };

    // --- Columns: steps left to right, a wider gap between sections ----------------------
    let sections: Vec<(&str, &[JourneyStep])> = p.sections.iter().filter(|s| !s.steps.is_empty()).map(|s| (s.name.trim(), s.steps.as_slice())).collect();
    let mut steps: Vec<(f64, &JourneyStep)> = Vec::new();
    let mut spans: Vec<(f64, f64)> = Vec::new();
    let mut x = 0.0;
    for (s, (_, list)) in sections.iter().enumerate() {
        if s > 0 {
            x += j.section_gap;
        }
        let start = x;
        for step in *list {
            steps.push((x, step));
            x += j.step_width + j.step_gap;
        }
        spans.push((start, x - j.step_gap));
    }
    let right = x - j.step_gap;

    // --- Section bands: one height, a name wrapped to its band ---------------------------
    let name_lh = ctx.line_height(j.name_size);
    let names: Vec<Vec<String>> = sections
        .iter()
        .zip(&spans)
        .map(|((name, _), (a, b))| wrap_label(name, (((b - a - 2.0 * j.band_padding) / ctx.tokens.char_width(j.name_size)).floor() as usize).max(1)))
        .collect();
    let band_h = (names.iter().map(Vec::len).max().unwrap_or(1) as f64 * name_lh + 2.0 * j.band_padding).ceil();
    let mut items: Vec<Item> = Vec::new();
    for ((a, b), lines) in spans.iter().zip(&names) {
        let top = (band_h - lines.len() as f64 * name_lh) / 2.0;
        let lines = lines.iter().enumerate().map(|(r, l)| text((a + b) / 2.0, top + r as f64 * name_lh, l, Anchor::Middle, Baseline::Hanging, j.name_size, true, &ink.primary)).collect();
        let band = Card { x: *a, y: 0.0, w: b - a, h: band_h, fill: Some(j.band.clone()), radius: j.card_radius, underline: None, lines };
        items.push(Item { role: Role::Axis, series: None, name: None, datum: None, shape: Shape::Card(band) });
    }

    // --- The score track: five levels, 5 on top, the line through every score -----------
    let track_top = band_h + j.track_gap + j.dot_radius;
    let level = |score: f64| track_top + (5.0 - score) * j.level_gap;
    let grid = Stroke { color: c.grid.color.clone(), width: c.grid.width, dash: None };
    for s in 1..=5 {
        let y = level(f64::from(s));
        items.push(Item { role: Role::Grid, series: None, name: None, datum: None, shape: Shape::Line(Line { x1: 0.0, y1: y, x2: right, y2: y, stroke: grid.clone() }) });
        items.push(Item { role: Role::Axis, series: None, name: None, datum: None, shape: Shape::Text(text(-ax.label_gap, y, &s.to_string(), Anchor::End, Baseline::Middle, ax.label_size, false, &ax.label_color)) });
    }
    let centre = |x: f64| x + j.step_width / 2.0;
    let score = |s: &JourneyStep| s.score.expect("validated: every step has a score");
    let points: Vec<(f64, f64)> = steps.iter().map(|&(x, s)| (centre(x), level(score(s)))).collect();
    if points.len() > 1 {
        let stroke = Stroke { color: j.line_color.clone(), width: j.line_width, dash: None };
        items.push(Item { role: Role::Mark, series: None, name: None, datum: Some(steps.len()), shape: Shape::Polyline(Polyline { points: points.clone(), stroke }) });
    }
    let ring = Stroke { color: background.clone(), width: j.dot_ring, dash: None };
    for (i, (&(x, y), &(_, step))) in points.iter().zip(&steps).enumerate() {
        let v = score(step);
        let fill = &j.ramp[v as usize - 1];
        let name = Name::new(step.label.trim(), ": ", &v.to_string());
        items.push(Item { role: Role::Mark, series: None, name: Some(name), datum: Some(i), shape: Shape::Circle(Circle { cx: x, cy: y, r: j.dot_radius, fill: Some(fill.clone()), stroke: Some(ring.clone()) }) });
        items.push(Item { role: Role::Label, series: None, name: None, datum: Some(i), shape: Shape::Text(text(x, y, &v.to_string(), Anchor::Middle, Baseline::Middle, j.score_size, true, ctx.ink_on(fill))) });
    }

    // --- Step cards: label over the actors' chips, one height for all -------------------
    let label_lh = ctx.line_height(j.label_size);
    let inner = j.step_width - 2.0 * j.padding_x;
    let chars = ((inner / ctx.tokens.char_width(j.label_size)).floor() as usize).max(1);
    let per_row = (((inner + j.chip_gap) / (j.chip + j.chip_gap)).floor() as usize).max(1);
    let labels: Vec<Vec<String>> = steps.iter().map(|(_, s)| wrap_label(&s.label, chars)).collect();
    let chip_rows = |s: &JourneyStep| s.actors.len().div_ceil(per_row);
    let lines_max = labels.iter().map(Vec::len).max().unwrap_or(1) as f64;
    let rows_max = steps.iter().map(|(_, s)| chip_rows(s)).max().unwrap_or(0) as f64;
    let chips_h = if rows_max > 0.0 { j.padding_y + rows_max * j.chip + (rows_max - 1.0) * j.chip_gap } else { 0.0 };
    let card_h = (2.0 * j.padding_y + lines_max * label_lh + chips_h).ceil();
    let card_top = (level(1.0) + j.dot_radius + j.track_gap).round();
    for (i, ((x, step), label)) in steps.iter().zip(&labels).enumerate() {
        let lines = label.iter().enumerate().map(|(r, l)| text(x + j.step_width / 2.0, card_top + j.padding_y + r as f64 * label_lh, l, Anchor::Middle, Baseline::Hanging, j.label_size, false, &ink.primary)).collect();
        let mut chips: Vec<Item> = Vec::new();
        let chip_top = card_top + card_h - j.padding_y - chip_rows(step) as f64 * (j.chip + j.chip_gap) + j.chip_gap;
        for (k, a) in step.actors.iter().enumerate() {
            let slot = actors.iter().position(|n| *n == a.trim()).expect("every actor is in the order");
            let (row, col) = (k / per_row, k % per_row);
            let in_row = (step.actors.len() - row * per_row).min(per_row) as f64;
            let row_w = in_row * j.chip + (in_row - 1.0) * j.chip_gap;
            let cx = x + (j.step_width - row_w) / 2.0 + col as f64 * (j.chip + j.chip_gap);
            let fill = c.palette[slot].clone();
            let chip = Rect { x: cx, y: chip_top + row as f64 * (j.chip + j.chip_gap), w: j.chip, h: j.chip, fill: fill.clone(), corners: Corners::uniform(c.legend.radius), hatch: ctx.hatch(slot, &fill) };
            chips.push(Item { role: Role::Mark, series: Some(slot), name: Some(a.trim().into()), datum: Some(i), shape: Shape::Rect(chip) });
        }
        let card = items.len();
        let frame = Frame { card: Card { x: *x, y: card_top, w: j.step_width, h: card_h, fill: Some(j.card.clone()), radius: j.card_radius, underline: None, lines }, header: 0.0, members: (card + 1..=card + chips.len()).collect() };
        items.push(Item { role: Role::Mark, series: None, name: Some(step.label.trim().into()), datum: Some(i), shape: Shape::Frame(frame) });
        items.extend(chips);
    }

    let legend = if p.legend != Some(false) {
        actors.iter().enumerate().map(|(i, a)| LegendEntry { series: i, name: (*a).to_string(), fill: c.palette[i].clone(), hatch: ctx.hatch(i, &c.palette[i]), marker: None }).collect()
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
    use rdg_render_core::theme::Theme;

    const TRIP: &str = "diagram_type: journey\nsections:\n  - name: Arrive\n    steps:\n      - {label: Find the door, score: 5, actors: [Me]}\n      - {label: Wait in the queue, score: 1, actors: [Me, Cat]}\n  - name: Leave\n    steps:\n      - {label: Pay, score: 3, actor: Cat}\n";

    fn scene(yaml: &str) -> Scene {
        let theme = Theme::builtin("light").unwrap();
        crate::layout(&ChartPayload::from_yaml(yaml).unwrap(), &theme).unwrap()
    }

    fn errors(yaml: &str) -> Vec<Issue> {
        let theme = Theme::builtin("light").unwrap();
        crate::validate(&ChartPayload::from_yaml(yaml).unwrap(), &theme).into_iter().filter(|i| i.error).collect()
    }

    #[test]
    fn scores_sit_on_their_level_in_the_ramp_colour_with_the_number_printed() {
        let s = scene(TRIP);
        let ramp = &Theme::builtin("light").unwrap().chart.journey.ramp;
        let dots: Vec<&Circle> = s.items.iter().filter_map(|it| if let Shape::Circle(c) = &it.shape { Some(c) } else { None }).collect();
        assert_eq!(dots.len(), 3);
        assert!(dots[0].cy < dots[2].cy && dots[2].cy < dots[1].cy, "5 above 3 above 1");
        assert!((dots[2].cy - dots[0].cy - (dots[1].cy - dots[2].cy)).abs() < 1e-9, "levels evenly spaced");
        assert_eq!([&dots[0].fill, &dots[1].fill, &dots[2].fill].map(|f| f.clone().unwrap()), [ramp[4].clone(), ramp[0].clone(), ramp[2].clone()]);
        for d in &dots {
            assert!(s.items.iter().any(|it| matches!(&it.shape, Shape::Text(t) if (t.x, t.y) == (d.cx, d.cy) && t.text.parse::<u8>().is_ok())));
        }
        assert!(s.items.iter().any(|it| matches!(&it.shape, Shape::Polyline(p) if p.points.len() == 3)), "the line through every step");
        // A wider gap between sections than between steps.
        let xs: Vec<f64> = dots.iter().map(|d| d.cx).collect();
        assert!(xs[2] - xs[1] > xs[1] - xs[0]);
    }

    #[test]
    fn each_step_card_holds_a_chip_per_actor_named_in_the_legend() {
        let s = scene(TRIP);
        let cards: Vec<&Frame> = s.items.iter().filter_map(|it| if let Shape::Frame(f) = &it.shape { Some(f) } else { None }).collect();
        assert_eq!(cards.iter().map(|f| f.members.len()).collect::<Vec<_>>(), [1, 2, 1]);
        let chip = |f: &Frame, k: usize| s.items[f.members[k]].series;
        assert_eq!((chip(cards[1], 0), chip(cards[1], 1), chip(cards[2], 0)), (Some(0), Some(1), Some(1)), "an actor keeps its colour");
        let texts: Vec<&str> = s.items.iter().filter_map(|it| if let Shape::Text(t) = &it.shape { Some(t.text.as_str()) } else { None }).collect();
        assert!(texts.contains(&"Me") && texts.contains(&"Cat"), "{texts:?}");
    }

    #[test]
    fn a_score_outside_one_to_five_names_its_step() {
        let e = errors(&TRIP.replace("score: 3", "score: 7"));
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].path, "sections[1].steps[0].score");
        assert!(e[0].message.contains("`Pay`"), "{}", e[0].message);
        assert_eq!(errors(&TRIP.replace("score: 5, ", ""))[0].path, "sections[0].steps[0].score");
        assert_eq!(errors(&TRIP.replace("score: 1", "score: 2.5"))[0].path, "sections[0].steps[1].score");
        assert!(errors(TRIP).is_empty());
    }

    #[test]
    fn gantt_and_journey_sections_refuse_each_others_lists() {
        let gantt = "diagram_type: gantt\nsections:\n  - name: A\n    tasks: [{label: t, start: 2026-01-01, end: 2026-01-05}]\n    steps: [{label: s, score: 3}]\n";
        assert_eq!(errors(gantt).iter().map(|i| i.path.as_str()).collect::<Vec<_>>(), ["sections[0].steps"]);
        let journey = format!("{TRIP}    tasks: [{{label: t, start: 2026-01-01, end: 2026-01-05}}]\n");
        assert_eq!(errors(&journey).iter().map(|i| i.path.as_str()).collect::<Vec<_>>(), ["sections[1].tasks"]);
        // Top-level `steps` are a waterfall's or funnel's, a section's a journey's.
        assert_eq!(errors(&format!("{TRIP}steps: [{{label: a, value: 1}}]\n")).iter().map(|i| i.path.as_str()).collect::<Vec<_>>(), ["steps"]);
        let waterfall = "diagram_type: waterfall\nsteps: [{label: a, value: 1}]\nsections: [{name: A, steps: [{label: s, score: 3}]}]\n";
        assert_eq!(errors(waterfall).iter().map(|i| i.path.as_str()).collect::<Vec<_>>(), ["sections"]);
    }
}
