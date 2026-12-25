//! What every chart shares: text measured like the graph kinds measure it, the header
//! (title, description, legend, the rule under them) and the canvas around the plot.
//!
//! The header matches the graph kinds' (`rdg_render_core::frame`): the same fonts,
//! sizes and colours, title lines at the title line height, the description a quarter
//! unit under them, the legend two units under that, the rule a unit and a half under
//! the band and the drawing three units under the rule; margins are the design tokens'.

use rdg_layout::{DesignTokens, fill_lines};
use rdg_render_core::theme::Theme;

use crate::mindmap::graphic_ink;
use crate::scene::{Anchor, Baseline, Corners, Hatch, HatchKind, Item, Lights, Line, Rect, Role, Scene, Shape, Stroke, Text, split_alpha};

/// WCAG AA contrast for small text.
pub(crate) const MIN_CONTRAST: f64 = 4.5;

/// Air between a label and the ends of the gridline broken for it, px.
const MASK_PAD: f64 = 2.0;

/// The longest piece of gridline between a label and its own mark that goes with the break, px.
const MASK_JOIN: f64 = 8.0;

/// Left, top, right, bottom.
type Bounds = (f64, f64, f64, f64);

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

    /// Width of `s` at `size` in the theme's family, regular weight.
    pub fn text_width(&self, s: &str, size: f64) -> f64 {
        self.tokens.text_width(s, size, false)
    }

    /// Width of `s` at `size` in bold.
    pub fn bold_width(&self, s: &str, size: f64) -> f64 {
        self.tokens.text_width(s, size, true)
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
            width: self.tokens.text_width(s, size, bold),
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

    /// The stroke of a neutral line that carries meaning by itself (a leader from a label to
    /// its mark, a size legend's ring, the outline of a cell with no data): the axis stroke,
    /// its colour moved toward the text ink until it stands 3:1 off `surface` and every one of
    /// `tints` it crosses. Axis lines, gridlines and ticks keep the theme's quiet colours.
    pub fn telling_stroke(&self, surface: &str, tints: &[String]) -> Stroke {
        let ax = &self.theme.chart.axis;
        let under: Vec<&str> = std::iter::once(surface).chain(tints.iter().map(String::as_str)).collect();
        Stroke { color: graphic_ink(&ax.color, &under, self.ink_on(surface)), width: ax.width, dash: None }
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
    let title_w = title_lines.iter().map(|l| ctx.bold_width(l, f.title_size)).fold(0.0, f64::max);
    let avail = width.max(title_w);
    let description = h.description.map_or(Vec::new(), |d| fill_lines(d, avail, |l| ctx.text_width(l, f.description_size)));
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

/// A pad in the surface colour under each label whose letters a gridline would run through
/// (docs section 410). The pads belong right after the grid, under everything else, so
/// none can hide a mark or a word, and a translucent mark tints its pad as it tints the
/// canvas. They are part of the grid, not of their label: an interactive chart raises a
/// lit label over the marks, and a pad raised with it would cover them.
fn grid_masks(plot: &[Item], surface: &str) -> Vec<Item> {
    let grid = || plot.iter().filter(|i| i.role == Role::Grid);
    let lines: Vec<Bounds> = grid()
        .filter_map(|i| if let Shape::Line(l) = &i.shape { Some((i.shape.bounds(), l.stroke.width / 2.0)) } else { None })
        .map(|((x0, y0, x1, y1), half)| (x0 - half, y0 - half, x1 + half, y1 + half))
        .collect();
    let meet = |a: &Bounds, b: &Bounds| a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3;
    let mut masks = Vec::new();
    for label in plot.iter().filter(|i| i.role == Role::Label) {
        let Shape::Text(t) = &label.shape else { continue };
        let (x0, top, x1, bottom) = label.shape.bounds();
        // The letters, from ascender to descender, and a pixel of air.
        let ink = (x0 - 1.0, t.baseline_y() - 0.75 * t.size - 1.0, x1 + 1.0, t.baseline_y() + 0.22 * t.size + 1.0);
        let crossing: Vec<_> = lines.iter().filter(|l| meet(l, &ink)).collect();
        if crossing.is_empty() || plot.iter().any(|i| i.role == Role::Mark && hides(&i.shape, ink)) {
            continue;
        }
        // The line box, and the whole width of each line it breaks.
        let mut pad = (x0 - MASK_PAD, top, x1 + MASK_PAD, bottom);
        let upright = |l: &Bounds| l.2 - l.0 < l.3 - l.1;
        for l in &crossing {
            if upright(l) {
                (pad.0, pad.2) = (pad.0.min(l.0), pad.2.max(l.2));
            } else {
                (pad.1, pad.3) = (pad.1.min(l.1), pad.3.max(l.3));
            }
        }
        let mut pad = (pad.0.floor(), pad.1.floor(), pad.2.ceil(), pad.3.ceil());
        // No crumb of a broken line is left between the label and its own mark.
        for mark in plot.iter().filter(|i| i.role == Role::Mark && i.datum.is_some() && i.datum == label.datum) {
            for l in &crossing {
                let Some((from, to)) = span(&mark.shape, l, upright(l)) else { continue };
                let (lo, hi) = if upright(l) { (&mut pad.1, &mut pad.3) } else { (&mut pad.0, &mut pad.2) };
                if (0.0..MASK_JOIN).contains(&(*lo - to)) {
                    *lo = to;
                }
                if (0.0..MASK_JOIN).contains(&(from - *hi)) {
                    *hi = from;
                }
            }
        }
        // A line that clears the letters stays whole: the pad stops short of it.
        for l in &lines {
            if !meet(l, &pad) {
                continue;
            }
            if upright(l) && l.2 <= ink.0 {
                pad.0 = l.2;
            } else if upright(l) && l.0 >= ink.2 {
                pad.2 = l.0;
            } else if !upright(l) && l.3 <= ink.1 {
                pad.1 = l.3;
            } else if !upright(l) && l.1 >= ink.3 {
                pad.3 = l.1;
            }
        }
        let rect = |(x0, y0, x1, y1): Bounds, fill: &str| {
            let r = Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0, fill: fill.to_string(), corners: Corners::default(), hatch: None };
            Item { role: Role::Grid, series: None, name: None, datum: None, shape: Shape::Rect(r) }
        };
        masks.push(rect(pad, surface));
        // Bands under the grid (a gantt's sections and weekends) go on under the label.
        for band in grid() {
            let Shape::Rect(b) = &band.shape else { continue };
            let part = (pad.0.max(b.x), pad.1.max(b.y), pad.2.min(b.x + b.w), pad.3.min(b.y + b.h));
            if part.0 < part.2 && part.1 < part.3 {
                masks.push(rect(part, &b.fill));
            }
        }
    }
    masks
}

/// Where the line `l` enters and leaves `mark`, along itself; `None` when it misses it.
fn span(mark: &Shape, l: &Bounds, upright: bool) -> Option<(f64, f64)> {
    let turned = |b: Bounds| if upright { (b.1, b.0, b.3, b.2) } else { b };
    let (from, low, to, high) = turned(mark.bounds());
    let (_, a, _, b) = turned(*l);
    let across = (a + b) / 2.0 - (low + high) / 2.0;
    if across.abs() > (high - low) / 2.0 {
        return None;
    }
    let Shape::Circle(c) = mark else { return Some((from, to)) };
    let (mid, half) = ((from + to) / 2.0, (c.r * c.r - across * across).sqrt());
    Some((mid - half, mid + half))
}

/// Whether an opaque bar or dot lies under the whole box `b`.
fn hides(mark: &Shape, b: Bounds) -> bool {
    match mark {
        Shape::Rect(r) => split_alpha(&r.fill).1.is_none() && r.x <= b.0 && r.y <= b.1 && b.2 <= r.x + r.w && b.3 <= r.y + r.h,
        Shape::Circle(c) => {
            let reach = (c.cx - b.0).abs().max((b.2 - c.cx).abs()).hypot((c.cy - b.1).abs().max((b.3 - c.cy).abs()));
            c.fill.as_deref().is_some_and(|f| split_alpha(f).1.is_none()) && reach <= c.r
        }
        _ => false,
    }
}

/// The scene: `plot` (laid out at any origin) under the header, with the margins around
/// everything. The canvas grows to hold whatever is widest, so nothing is clipped.
pub(crate) fn assemble(ctx: &Ctx, mut plot: Vec<Item>, header: &Header, margin: Option<f64>, background: Option<&str>, notes: Vec<String>) -> Scene {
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
    let surface = background.unwrap_or(&ctx.theme.canvas.background);
    let masks = grid_masks(&plot, surface);
    let grid_end = plot.iter().rposition(|i| i.role == Role::Grid).map_or(0, |i| i + 1);
    // Links and arrows name plot items by index; the header now comes first, and the masks
    // after the grid.
    let (base, inserted) = (items.len(), masks.len());
    let moved = |i: usize| base + i + if i >= grid_end { inserted } else { 0 };
    plot.splice(grid_end..grid_end, masks);
    for mut item in plot {
        item.shape.translate(dx, dy);
        match &mut item.shape {
            Shape::Link(l) => (l.from, l.to) = (moved(l.from), moved(l.to)),
            Shape::Arrow(a) => (a.from, a.to) = (a.from.map(moved), a.to.map(moved)),
            Shape::Frame(f) => f.members.iter_mut().for_each(|m| *m = moved(*m)),
            _ => {}
        }
        items.push(item);
    }
    Scene {
        width: (mx + width + mx).ceil(),
        height: (top + content_h + my).ceil(),
        background: surface.to_string(),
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

    fn chart(theme: &str, yaml: &str) -> Scene {
        crate::layout(&rdg_schema::chart::ChartPayload::from_yaml(yaml).unwrap(), &Theme::builtin(theme).unwrap()).unwrap()
    }

    /// The pads of a scene, by place.
    fn pads(s: &Scene) -> Vec<(usize, &Rect)> {
        s.items.iter().enumerate().filter_map(|(k, i)| match &i.shape {
            Shape::Rect(r) if i.role == Role::Grid && r.fill == s.background => Some((k, r)),
            _ => None,
        }).collect()
    }

    /// The labels a gridline runs through, in letters of the chart's own size.
    fn struck(s: &Scene) -> Vec<(usize, &Text)> {
        let lines: Vec<_> = s.items.iter().filter(|i| i.role == Role::Grid && matches!(i.shape, Shape::Line(_))).map(|i| i.shape.bounds()).collect();
        s.items.iter().enumerate().filter_map(|(k, i)| match &i.shape {
            Shape::Text(t) if i.role == Role::Label => {
                let (x0, y0, x1, y1) = (t.left(), t.baseline_y() - 0.7 * t.size, t.left() + t.width, t.baseline_y());
                lines.iter().any(|l| l.0 < x1 && x0 < l.2 && l.1 < y1 && y0 < l.3).then_some((k, t))
            }
            _ => None,
        }).collect()
    }

    #[test]
    fn no_gridline_runs_through_a_label_on_open_plot() {
        let charts = [
            // The labels of 34 to 36 stand on the 40 line.
            "diagram_type: bar\nlabels: on\ndata: {a: 34, b: 35, c: 36, d: 120}\n",
            "diagram_type: bar\nlabels: on\norientation: horizontal\ndata: {a: 48.7, b: 27.1, c: 38, d: 100}\n",
            // A point on a gridline's value, its name beside it.
            "diagram_type: scatter\nlabels: on\npoints: [{x: 1, y: 10, label: Hardware resale}, {x: 9, y: 20, label: Backup}, {x: 5, y: 30, label: Mid}]\n",
        ];
        for (name, _) in rdg_render_core::theme::BUILTIN {
            for yaml in charts {
                let s = chart(name, yaml);
                let (struck, pads) = (struck(&s), pads(&s));
                assert!(!struck.is_empty(), "{name}: the fixture puts a label on a gridline: {yaml}");
                let last_line = s.items.iter().rposition(|i| i.role == Role::Grid && matches!(i.shape, Shape::Line(_))).unwrap();
                let first_mark = s.items.iter().position(|i| i.role == Role::Mark).unwrap();
                for (_, t) in struck {
                    let (x0, y0, x1, y1) = (t.left(), t.baseline_y() - 0.75 * t.size, t.left() + t.width, t.baseline_y() + 0.22 * t.size);
                    let pad = pads.iter().find(|(_, r)| r.x <= x0 && r.y <= y0 && r.x + r.w >= x1 && r.y + r.h >= y1);
                    let &(at, _) = pad.unwrap_or_else(|| panic!("{name}: a gridline runs through {:?}", t.text));
                    assert!(last_line < at && at < first_mark, "{name}: {:?}: over the grid, under every mark", t.text);
                    // A line that misses the letters is not shaved by the pad.
                    let r = pad.unwrap().1;
                    for l in s.items.iter().filter(|i| i.role == Role::Grid && matches!(i.shape, Shape::Line(_))).map(|i| i.shape.bounds()) {
                        let part = |edge: f64, at: f64| (edge - at).abs() < 0.5 - 1e-6;
                        assert!(l.1 != l.3 || l.0 >= r.x + r.w || !(part(r.y, l.1) || part(r.y + r.h, l.1)), "{name}: {:?} shaves a line", t.text);
                    }
                    assert!(contrast(&t.color, &s.background) >= MIN_CONTRAST, "{name}: {:?}", t.text);
                }
            }
        }
    }

    #[test]
    fn a_label_inside_a_bar_or_off_the_gridlines_gets_no_pad() {
        // A stack's values stand on their bars, over the lines the bars already hide.
        let stacked = chart("light", "diagram_type: bar\nstack: stacked\nlabels: on\ncategories: [a, b]\nseries: [{name: x, values: [40, 60]}, {name: y, values: [50, 40]}]\n");
        assert!(!struck(&stacked).is_empty(), "a gridline passes behind a value");
        assert_eq!(pads(&stacked), []);
        let clear = chart("light", "diagram_type: bar\nlabels: on\ndata: {a: 50, b: 100}\n");
        assert!(struck(&clear).is_empty());
        assert_eq!(pads(&clear), []);
    }

    #[test]
    fn a_pad_carries_the_bands_under_it_and_arrows_keep_their_marks() {
        let line = |x: f64| Shape::Line(Line { x1: x, y1: 0.0, x2: x, y2: 100.0, stroke: Stroke { color: "#eee".into(), width: 1.0, dash: None } });
        let rect = |x: f64, w: f64, fill: &str| Shape::Rect(Rect { x, y: 0.0, w, h: 100.0, fill: fill.into(), corners: Corners::default(), hatch: None });
        let item = |role, shape| Item { role, series: None, name: None, datum: None, shape };
        let theme = Theme::builtin("light").unwrap();
        let ctx = Ctx::new(&theme);
        let arrow = Shape::Arrow(crate::scene::Arrow { points: vec![(0.0, 0.0), (9.0, 0.0)], stroke: Stroke { color: "#000".into(), width: 1.0, dash: None }, head: 0.0, from: Some(2), to: Some(3) });
        let plot = vec![
            item(Role::Grid, rect(0.0, 50.0, "#00000010")),
            item(Role::Grid, line(50.0)),
            item(Role::Mark, rect(0.0, 5.0, "#111111")),
            item(Role::Mark, rect(90.0, 5.0, "#222222")),
            item(Role::Mark, arrow),
            item(Role::Label, ctx.text(50.0, 50.0, "Apr 24", Anchor::Middle, Baseline::Middle, 11.0, false, "#000")),
        ];
        let s = assemble(&ctx, plot, &Header { title: None, description: None, legend: Vec::new() }, None, None, Vec::new());
        let (at, pad) = pads(&s)[0];
        let Shape::Rect(band) = &s.items[at + 1].shape else { panic!("the band goes on under the label") };
        let Shape::Line(l) = &s.items[1].shape else { panic!() };
        assert_eq!((band.fill.as_str(), band.x, band.x + band.w), ("#00000010", pad.x, l.x1), "up to where the band ends");
        let fill = |i: Option<usize>| if let Shape::Rect(r) = &s.items[i.unwrap()].shape { r.fill.clone() } else { panic!() };
        let Some(Shape::Arrow(a)) = s.items.iter().map(|i| &i.shape).find(|s| matches!(s, Shape::Arrow(_))) else { panic!() };
        assert_eq!((fill(a.from), fill(a.to)), ("#111111".into(), "#222222".into()));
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
    fn a_line_that_carries_meaning_reads_and_an_axis_line_stays_quiet() {
        // (chart, picks its telling lines): pie leaders, bubble legend rings and their
        // leaders, no-data outlines (cell and key), and the leaders of the kinds that share them.
        type Pick = fn(&Item) -> Option<&Stroke>;
        let leaders: Pick = |i| match &i.shape {
            Shape::Line(l) if i.role == Role::Label => Some(&l.stroke),
            Shape::Polyline(l) if i.role == Role::Label => Some(&l.stroke),
            _ => None,
        };
        let rings: Pick = |i| match &i.shape {
            Shape::Circle(c) if i.role == Role::Legend => c.stroke.as_ref(),
            Shape::Polyline(l) if i.role == Role::Legend => Some(&l.stroke),
            _ => None,
        };
        let outlines: Pick = |i| if let Shape::Path(p) = &i.shape { p.stroke.as_ref() } else { None };
        let crowd = |n: usize| (0..n).map(|k| format!("{{x: {}, y: 0.5, label: A long point name {k}}}", 0.5 + k as f64 * 0.012)).collect::<Vec<_>>().join(", ");
        let charts: [(String, Pick, usize); 6] = [
            ("diagram_type: pie\ndata: {a: 90, b: 3, c: 3, d: 4}\n".into(), leaders, 3),
            ("diagram_type: scatter\npoints: [{x: 1, y: 1, size: 100}, {x: 2, y: 2, size: 10}]\n".into(), rings, 6),
            ("diagram_type: heatmap\nrows: [a, b]\ncolumns: [x, y]\nvalues: [[1, null], [3, 4]]\n".into(), outlines, 2),
            (format!("diagram_type: scatter\nlabels: on\nx: {{min: 0, max: 1}}\npoints: [{}]\n", crowd(6)), leaders, 1),
            (format!("diagram_type: quadrant\npoints: [{}]\n", crowd(6)), leaders, 1),
            ("diagram_type: venn\nsets: [{id: a, label: Readers, size: 400}, {id: b, label: Writers, size: 300}]\noverlaps: [{sets: [a, b], size: 2, label: Both reviewers and authors}]\n".into(), leaders, 1),
        ];
        let mut misses = Vec::new();
        for (name, _) in rdg_render_core::theme::BUILTIN {
            // A canvas the author sets counts, not only the theme's.
            for canvas in ["", "canvas: {background: \"#334155\"}\n", "canvas: {background: \"#dbeafe\"}\n"] {
                for (yaml, pick, least) in &charts {
                    let s = chart(name, &format!("{yaml}{canvas}"));
                    // What the lines may cross: the canvas, each translucent fill on it, and all the circles at once.
                    let over = |under: &str, fill: &str| { let (c, a) = split_alpha(fill); crate::mindmap::tint(c, under, a.unwrap_or(1.0)) };
                    let fills: Vec<(&str, bool)> = s.items.iter().filter_map(|i| match &i.shape {
                        Shape::Rect(r) if i.role == Role::Grid => Some((r.fill.as_str(), false)),
                        Shape::Circle(c) if i.role == Role::Mark && yaml.contains("venn") => c.fill.as_deref().map(|f| (f, true)),
                        _ => None,
                    }).collect();
                    let mut under: Vec<String> = fills.iter().map(|(f, _)| over(&s.background, f)).collect();
                    under.push(fills.iter().filter(|f| f.1).fold(s.background.clone(), |u, (f, _)| over(&u, f)));
                    let lines: Vec<&Stroke> = s.items.iter().filter_map(pick).collect();
                    assert!(lines.len() >= *least, "{name}: {} lines in {yaml}", lines.len());
                    for l in lines {
                        // A hair under 3: a fill's alpha is rounded to 8 bits.
                        if let Some(u) = under.iter().find(|u| contrast(&l.color, u) < 2.99) {
                            misses.push(format!("{name}: {} is {:.2}:1 on {u} in {yaml}", l.color, contrast(&l.color, u)));
                        }
                    }
                }
            }
            let bars = chart(name, "diagram_type: bar\ndata: {a: 1, b: 2}\n");
            let axis = &Theme::builtin(name).unwrap().chart.axis.color;
            assert!(bars.items.iter().any(|i| i.role == Role::Axis && matches!(&i.shape, Shape::Line(l) if &l.stroke.color == axis)), "{name}: the axis line keeps its quiet colour");
        }
        misses.dedup();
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
