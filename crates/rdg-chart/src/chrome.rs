//! What every chart shares: text measured like the graph kinds measure it, the header
//! (title, description, legend, the rule under them) and the canvas around the plot.
//!
//! The header matches the graph kinds' (`rdg_render_core::frame`): the same fonts,
//! sizes and colours, title lines at the title line height, the description a quarter
//! unit under them, the legend two units under that, the rule a unit and a half under
//! the band and the drawing three units under the rule; margins are the design tokens'.

use rdg_layout::{DesignTokens, wrap_label};
use rdg_render_core::theme::Theme;

use crate::scene::{Anchor, Baseline, Corners, Hatch, HatchKind, Item, Lights, Line, Rect, Role, Scene, Shape, Stroke, Text};

/// WCAG AA contrast for small text.
pub(crate) const MIN_CONTRAST: f64 = 4.5;

/// Theme plus the design tokens the graph kinds size text and margins with.
pub(crate) struct Ctx<'a> {
    pub theme: &'a Theme,
    pub tokens: DesignTokens,
}

impl<'a> Ctx<'a> {
    pub fn new(theme: &'a Theme) -> Self {
        let mut tokens = DesignTokens::default();
        theme.apply_to_tokens(&mut tokens);
        Ctx { theme, tokens }
    }

    /// Estimated width of `s` at `size` (characters × size × the theme's width ratio).
    pub fn text_width(&self, s: &str, size: f64) -> f64 {
        s.chars().count() as f64 * self.tokens.char_width(size)
    }

    pub fn line_height(&self, size: f64) -> f64 {
        self.tokens.line_height(size)
    }

    #[expect(clippy::too_many_arguments, reason = "one text's whole look; every caller sets each")]
    pub fn text(&self, x: f64, y: f64, s: &str, anchor: Anchor, baseline: Baseline, size: f64, bold: bool, color: &str) -> Shape {
        Shape::Text(Text {
            x,
            y,
            text: s.to_string(),
            anchor,
            baseline,
            size,
            bold,
            color: color.to_string(),
            rotate: 0.0,
            width: self.text_width(s, size),
            height: self.line_height(size),
        })
    }

    /// The hatch of series `i`, when the theme hatches: none, 45°, 135°, both, repeating.
    pub fn hatch(&self, i: usize, fill: &str) -> Option<Hatch> {
        let c = &self.theme.chart;
        if !c.hatch {
            return None;
        }
        let kind = match i % 4 {
            1 => HatchKind::Forward,
            2 => HatchKind::Back,
            3 => HatchKind::Cross,
            _ => return None,
        };
        Some(Hatch { kind, color: self.ink_on(fill).to_string(), spacing: c.hatch_spacing, width: c.hatch_width })
    }

    /// The theme's text colour for text on `fill`: whichever of `on_dark` and `on_light`
    /// contrasts more with it. When even that one falls under 4.5:1 (a mid-tone fill),
    /// pure black or pure white, whichever contrasts more: on any fill one of them
    /// reaches 4.58:1.
    pub fn ink_on(&self, fill: &str) -> &str {
        let v = &self.theme.chart.value_label;
        let lum = |c: &str| relative_luminance(c).unwrap_or(0.0);
        let ratio = |a: f64, b: f64| (a.max(b) + 0.05) / (a.min(b) + 0.05);
        let f = lum(fill);
        let (dark, light) = (ratio(f, lum(&v.on_dark)), ratio(f, lum(&v.on_light)));
        match dark.max(light) {
            best if best >= MIN_CONTRAST => if dark >= light { &v.on_dark } else { &v.on_light },
            _ => if ratio(f, 1.0) >= ratio(f, 0.0) { "#ffffff" } else { "#000000" },
        }
    }
}

/// WCAG contrast ratio of two colours (1 to 21; 1 when either is not `#rgb`/`#rrggbb`).
pub(crate) fn contrast(a: &str, b: &str) -> f64 {
    let (Some(x), Some(y)) = (relative_luminance(a), relative_luminance(b)) else { return 1.0 };
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// WCAG relative luminance of `#rgb` / `#rrggbb`.
fn relative_luminance(c: &str) -> Option<f64> {
    let h = c.trim().strip_prefix('#')?;
    let h: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.get(..6)?.to_string() };
    let ch = |i: usize| -> Option<f64> {
        let v = f64::from(u8::from_str_radix(h.get(i..i + 2)?, 16).ok()?) / 255.0;
        Some(if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) })
    };
    Some(0.2126 * ch(0)? + 0.7152 * ch(2)? + 0.0722 * ch(4)?)
}

/// One legend entry: a swatch in the series' fill, then its name.
pub(crate) struct LegendEntry {
    pub series: usize,
    pub name: String,
    pub fill: String,
    pub hatch: Option<Hatch>,
    /// The series' point marker centred on `(0, 0)`, drawn in the swatch's place, for a
    /// kind whose marks differ by shape; `None` for the square swatch.
    pub marker: Option<Shape>,
}

/// The header above the plot.
pub(crate) struct Header<'a> {
    pub title: Option<&'a str>,
    pub description: Option<&'a str>,
    pub legend: Vec<LegendEntry>,
}

/// Header items laid out from `(x, y)` within `width` (the title never wraps; the
/// description and the legend wrap to the wider of the title and `width`). Returns the
/// items, the header's width and its bottom.
fn header_items(ctx: &Ctx, h: &Header, x: f64, y: f64, width: f64) -> (Vec<Item>, f64, f64) {
    let f = &ctx.theme.font;
    let mut items = Vec::new();
    let mut push = |role, series, shape| items.push(Item { role, series, name: None, datum: None, shape });
    let title_lines: Vec<&str> = h.title.map(|t| t.lines().collect()).unwrap_or_default();
    let title_w = title_lines.iter().map(|l| ctx.text_width(l, f.title_size)).fold(0.0, f64::max);
    let avail = width.max(title_w);
    let dcw = ctx.tokens.char_width(f.description_size);
    let description: Vec<String> = match h.description {
        Some(d) if d.chars().count() as f64 * dcw > avail => wrap_label(d, ((avail / dcw) as usize).max(24)),
        Some(d) => d.lines().map(str::to_string).collect(),
        None => Vec::new(),
    };
    let mut header_w = title_w;
    let mut cy = y;
    for line in &title_lines {
        push(Role::Title, None, ctx.text(x, cy, line, Anchor::Start, Baseline::Hanging, f.title_size, true, &ctx.theme.title.color));
        cy += ctx.line_height(f.title_size);
    }
    if !description.is_empty() {
        if !title_lines.is_empty() {
            cy += ctx.tokens.px(0.25);
        }
        for line in &description {
            header_w = header_w.max(ctx.text_width(line, f.description_size));
            push(Role::Description, None, ctx.text(x, cy, line, Anchor::Start, Baseline::Hanging, f.description_size, false, &ctx.theme.title.description_color));
            cy += ctx.line_height(f.description_size);
        }
    }
    if !h.legend.is_empty() {
        let l = &ctx.theme.chart.legend;
        if cy > y {
            cy += ctx.tokens.px(2.0);
        }
        let row_h = ctx.line_height(l.size).max(l.swatch);
        let mut lx = x;
        for e in &h.legend {
            let w = l.swatch + l.gap + ctx.text_width(&e.name, l.size);
            if lx > x && lx + w > x + avail {
                lx = x;
                cy += row_h;
            }
            let mid = cy + row_h / 2.0;
            let swatch = match &e.marker {
                Some(m) => {
                    let mut m = m.clone();
                    m.translate(lx + l.swatch / 2.0, mid);
                    m
                }
                None => Shape::Rect(Rect { x: lx, y: mid - l.swatch / 2.0, w: l.swatch, h: l.swatch, fill: e.fill.clone(), corners: Corners::uniform(l.radius), hatch: e.hatch.clone() }),
            };
            push(Role::Legend, Some(e.series), swatch);
            push(Role::Legend, Some(e.series), ctx.text(lx + l.swatch + l.gap, mid, &e.name, Anchor::Start, Baseline::Middle, l.size, false, &l.color));
            header_w = header_w.max(lx + w - x);
            lx += w + l.item_gap;
        }
        cy += row_h;
    }
    (items, header_w, cy)
}

/// The scene: `plot` (laid out at any origin) under the header, with the margins around
/// everything. The canvas grows to hold whatever is widest, so nothing is clipped.
pub(crate) fn assemble(ctx: &Ctx, plot: Vec<Item>, header: &Header, margin: Option<f64>, background: Option<&str>, notes: Vec<String>) -> Scene {
    let (mx, my) = margin.map_or((ctx.tokens.margin_x(), ctx.tokens.margin_y()), |m| (m, m));
    let (x0, y0, x1, y1) = plot.iter().map(|i| i.shape.bounds()).fold((f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), |(a, b, c, d), (e, f, g, h)| (a.min(e), b.min(f), c.max(g), d.max(h)));
    let (x0, y0, content_w, content_h) = if x0.is_finite() { (x0, y0, x1 - x0, y1 - y0) } else { (0.0, 0.0, 0.0, 0.0) };

    let (mut items, header_w, header_bottom) = header_items(ctx, header, mx, my, content_w);
    let width = content_w.max(header_w);
    let top = if items.is_empty() {
        my
    } else {
        let rule_y = (header_bottom + ctx.tokens.px(1.5)).round();
        let rule = Line { x1: mx, y1: rule_y, x2: (mx + width).round(), y2: rule_y, stroke: Stroke { color: ctx.theme.title.rule_color.clone(), width: 1.0, dash: None } };
        items.push(Item { role: Role::Rule, series: None, name: None, datum: None, shape: Shape::Line(rule) });
        rule_y + ctx.tokens.px(3.0)
    };
    let (dx, dy) = ((mx - x0).round(), (top - y0).round());
    // Links and arrows name plot items by index; the header now comes first.
    let base = items.len();
    for mut item in plot {
        item.shape.translate(dx, dy);
        match &mut item.shape {
            Shape::Link(l) => (l.from, l.to) = (l.from + base, l.to + base),
            Shape::Arrow(a) => (a.from, a.to) = (a.from.map(|i| i + base), a.to.map(|i| i + base)),
            Shape::Frame(f) => f.members.iter_mut().for_each(|m| *m += base),
            _ => {}
        }
        items.push(item);
    }
    Scene {
        width: (mx + width + mx).ceil(),
        height: (top + content_h + my).ceil(),
        background: background.unwrap_or(&ctx.theme.canvas.background).to_string(),
        font_family: ctx.theme.font.family.clone(),
        items,
        notes,
        tooltips: false,
        lights: Lights::Datum,
        guide: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_matches_the_graph_kinds() {
        let theme = Theme::builtin("light").unwrap();
        let ctx = Ctx::new(&theme);
        let plot = vec![Item { role: Role::Mark, series: Some(0), name: None, datum: None, shape: Shape::Rect(Rect { x: 5.0, y: 5.0, w: 100.0, h: 50.0, fill: "#000".into(), corners: Corners::default(), hatch: None }) }];
        let long = "A title much wider than the hundred pixel plot below it";
        let header = Header { title: Some(long), description: Some("Subtitle"), legend: Vec::new() };
        let s = assemble(&ctx, plot, &header, None, None, Vec::new());
        let title = s.items.iter().find(|i| i.role == Role::Title).unwrap();
        let Shape::Text(t) = &title.shape else { panic!() };
        assert_eq!((t.x, t.y, t.size, t.bold), (24.0, 28.0, theme.font.title_size, true));
        assert_eq!(t.color, theme.title.color);
        // The canvas grows for a long title instead of clipping it.
        assert!(s.width >= 24.0 + t.width + 24.0);
        let rule = s.items.iter().find(|i| i.role == Role::Rule).unwrap();
        let Shape::Line(r) = &rule.shape else { panic!() };
        assert_eq!(r.stroke.color, theme.title.rule_color);
        let mark = s.items.iter().find(|i| i.role == Role::Mark).unwrap();
        assert_eq!(mark.shape.bounds().1, r.y1 + 24.0, "the drawing starts three units under the rule");
    }

    #[test]
    fn every_builtin_theme_has_eight_series_colours() {
        for (name, _) in rdg_render_core::theme::BUILTIN {
            assert_eq!(Theme::builtin(name).unwrap().chart.palette.len(), 8, "{name}");
        }
    }

    #[test]
    fn ink_on_a_fill_is_the_more_legible_one() {
        let theme = Theme::builtin("light").unwrap();
        let ctx = Ctx::new(&theme);
        assert_eq!(ctx.ink_on("#1757ac"), theme.chart.value_label.on_dark);
        assert_eq!(ctx.ink_on("#f2a600"), theme.chart.value_label.on_light);
    }

    #[test]
    fn ink_on_any_fill_reaches_aa() {
        // Every colour on a 16-step grid, mid-tones included (#dc3c3d, #2778d6, #008871 sit
        // under 4.5:1 with both theme inks); a theme ink that passes is kept.
        let steps = (0..=255u8).step_by(17);
        for (name, _) in rdg_render_core::theme::BUILTIN {
            let theme = Theme::builtin(name).unwrap();
            let (ctx, v) = (Ctx::new(&theme), &theme.chart.value_label);
            for r in steps.clone() {
                for g in steps.clone() {
                    for b in steps.clone() {
                        let fill = format!("#{r:02x}{g:02x}{b:02x}");
                        let ink = ctx.ink_on(&fill);
                        assert!(contrast(ink, &fill) >= MIN_CONTRAST, "{name}: {ink} on {fill} is {:.2}:1", contrast(ink, &fill));
                        if contrast(&v.on_dark, &fill).max(contrast(&v.on_light, &fill)) >= MIN_CONTRAST {
                            assert!(ink == v.on_dark || ink == v.on_light, "{name}: {fill} keeps the theme's ink");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_series_colour_stands_off_its_canvas() {
        // A line, dot, lane or band edge needs 3:1 against the canvas (WCAG 1.4.11), and
        // must not take the axis or grid ink, or its marks read as chart furniture. The
        // light family keeps the validated reference palette, whose orange, aqua, yellow
        // and magenta sit under 3:1 on near-white by design: every series is also named
        // by a legend or a direct label (the relief rule).
        const RELIEVED: [&str; 4] = ["#f47230", "#00b894", "#f2a600", "#ee7fac"];
        for (name, _) in rdg_render_core::theme::BUILTIN {
            let theme = Theme::builtin(name).unwrap();
            let (c, bg) = (&theme.chart, &theme.canvas.background);
            for (i, slot) in c.palette.iter().enumerate() {
                let relieved = matches!(*name, "light" | "classic") && RELIEVED.contains(&slot.as_str());
                assert!(relieved || contrast(slot, bg) >= 3.0, "{name}: slot {i} {slot} is {:.2}:1 on {bg}", contrast(slot, bg));
                assert!(!slot.eq_ignore_ascii_case(&c.axis.color) && !slot.eq_ignore_ascii_case(&c.grid.color), "{name}: slot {i} {slot} is chart furniture's ink");
            }
        }
    }

    #[test]
    fn every_mark_setting_stands_off_its_surface() {
        // The colours a theme gives marks outside the series slots need the same 3:1 on
        // what they stand on: a kanban bar on its card, the over-limit pill on its lane,
        // the rest on the canvas. Out of scope, by their job: tints behind text (gantt
        // bands, lanes, cards, tree fills, journey bands, tag pills), the heatmap's
        // ramps (a cell is an area behind its value, and the low end and the diverging
        // midpoint mean "nothing"), and furniture (axis, grid, timeline stems, waterfall
        // connectors). A diverging score ramp drawn as dots holds every step to 3:1.
        // Light and classic keep these reference-palette settings under 3:1 by the user's
        // decision (section 227), like their four relieved series hues: the priorities
        // print their word, the journey dots their score, "Other" and the funnel stages
        // are named, and the lines are connectors.
        const RELIEVED: [&str; 10] = ["other", "funnel last stage", "gantt arrow", "gitgraph pick", "tree line", "journey line", "kanban high", "kanban medium", "kanban low", "journey score"];
        let mut misses = Vec::new();
        for (name, _) in rdg_render_core::theme::BUILTIN {
            let theme = Theme::builtin(name).unwrap();
            let (c, bg) = (&theme.chart, theme.canvas.background.as_str());
            let (g, k, j) = (&c.gantt, &c.kanban, &c.journey);
            let funnel = crate::heatmap::Ramp::new(&c.sequential).unwrap();
            let (stage_first, stage_last) = (funnel.at(c.funnel.first), funnel.at(c.funnel.last));
            let mut marks = vec![
                ("other", c.other.as_str(), bg),
                ("diverging low pole", &c.diverging[0], bg),
                ("diverging high pole", &c.diverging[c.diverging.len() - 1], bg),
                ("funnel first stage", &stage_first, bg),
                ("funnel last stage", &stage_last, bg),
                ("waterfall increase", &c.waterfall.increase, bg),
                ("waterfall decrease", &c.waterfall.decrease, bg),
                ("waterfall total", &c.waterfall.total, bg),
                ("gantt milestone", &g.milestone, bg),
                ("gantt arrow", &g.arrow_color, bg),
                ("gantt today", &g.today_color, bg),
                ("gitgraph pick", &c.gitgraph.pick_color, bg),
                ("tree line", &c.tree.line_color, bg),
                ("journey line", &j.line_color, bg),
                ("kanban urgent", &k.priority.urgent, &k.card),
                ("kanban high", &k.priority.high, &k.card),
                ("kanban medium", &k.priority.medium, &k.card),
                ("kanban low", &k.priority.low, &k.card),
                ("kanban over", &k.over, &k.lane),
            ];
            marks.extend(j.ramp.iter().map(|s| ("journey score", s.as_str(), bg)));
            for (what, mark, surface) in marks {
                let ratio = contrast(mark, surface);
                let relieved = matches!(*name, "light" | "classic") && RELIEVED.contains(&what);
                if ratio < 3.0 && !relieved {
                    misses.push(format!("{name}: {what} {mark} is {ratio:.2}:1 on {surface}"));
                }
            }
            // An ordered scale stays ordered. Where the palette is greys (the hatching
            // themes) lightness is the only cue, so each priority stands further off its card.
            let p = [&k.priority.urgent, &k.priority.high, &k.priority.medium, &k.priority.low].map(|s| contrast(s, &k.card));
            if c.hatch && !p.windows(2).all(|w| w[0] > w[1]) {
                misses.push(format!("{name}: priorities out of order, {p:.2?}"));
            }
        }
        assert!(misses.is_empty(), "{misses:#?}");
    }

    #[test]
    fn the_header_rule_is_a_hairline_on_every_theme() {
        for (name, _) in rdg_render_core::theme::BUILTIN {
            let theme = Theme::builtin(name).unwrap();
            let ratio = contrast(&theme.title.rule_color, &theme.canvas.background);
            assert!((1.1..=2.0).contains(&ratio), "{name}: rule {} is {ratio:.2}:1 on its canvas", theme.title.rule_color);
        }
    }
}
