//! Treemaps: nested rectangles, each as big as its value.
//!
//! The plot is the theme's plot size. Each level's items are sorted largest first and
//! laid out by d3-hierarchy's squarified treemap (Bruls, Huizing & van Wijk 2000, with
//! d3's golden-ratio target): rows run along the shorter side of the space left, and a
//! row takes the next item while that does not make its worst aspect ratio worse.
//! Cells are parted by the theme's surface gap, never stroked. A parent shows its name
//! on a header strip over its children; a block too short for a strip gives its whole
//! area to its children. Top-level items take palette slots in order (at most 8) and
//! every cell under one inherits its colour: headers in it (deeper headers a little
//! lighter), leaves in a tint of it. A leaf is labelled at its top-left, in the fill's
//! more legible ink, with as much as fits inside the cell's padding: its name and its
//! value under it, else less (see [`leaf_text`]); text is never clipped. A tile where
//! the label shows more turned a quarter reads bottom to top from its bottom-left (see
//! [`leaf_label`]). A legend appears only when a top-level item's name cannot be shown
//! on its block.

use rdg_layout::wrap_label;
use rdg_schema::chart::{ChartPayload, MindmapNode, NumberFormat};

use crate::Issue;
use crate::chrome::{Ctx, Header, LegendEntry, assemble};
use crate::format::Format;
use crate::mindmap::{rgb, tint};
use crate::scene::{Anchor, BASELINE, Baseline, Card, Item, Name, Rect, Role, Scene, Shape, Text};

/// Most levels a treemap draws.
const MAX_DEPTH: usize = 3;

/// The row aspect d3's `treemapSquarify` aims at: the golden ratio.
const PHI: f64 = 1.618_033_988_749_895;

/// The least air past a label's far ends, px. The corner a label sits in keeps the
/// theme's whole padding; a line that just fits may run closer to the edge it ends at.
const FAR_PAD: f64 = 3.0;

/// An axis-aligned box, corner to corner.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Bounds {
    fn w(&self) -> f64 {
        self.x1 - self.x0
    }

    fn h(&self) -> f64 {
        self.y1 - self.y0
    }

    /// Grown by `d` on every side (shrunk when `d < 0`).
    fn grow(&self, d: f64) -> Bounds {
        Bounds { x0: self.x0 - d, y0: self.y0 - d, x1: self.x1 + d, y1: self.y1 + d }
    }

    /// Every edge on a whole pixel.
    fn round(&self) -> Bounds {
        Bounds { x0: self.x0.round(), y0: self.y0.round(), x1: self.x1.round(), y1: self.y1.round() }
    }
}

/// d3-hierarchy's `squarifyRatio` with ratio φ: `values` (positive, largest first) laid
/// out in `b`, one box each, in order. Each row is "diced" across the top of the space
/// left when it is taller than wide, else "sliced" down its left side; the last row
/// and the last box of each row end exactly at the space's edge, so boxes that share an
/// edge share its coordinate bit for bit.
fn squarify(values: &[f64], b: Bounds) -> Vec<Bounds> {
    let mut out = Vec::with_capacity(values.len());
    let Bounds { mut x0, mut y0, x1, y1 } = b;
    let mut left: f64 = values.iter().sum();
    let mut i0 = 0;
    while i0 < values.len() {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let alpha = (dy / dx).max(dx / dy) / (left * PHI);
        let worst = |sum: f64, min: f64, max: f64| {
            let beta = sum * sum * alpha;
            (max / beta).max(beta / min)
        };
        let (mut sum, mut min, mut max) = (values[i0], values[i0], values[i0]);
        let mut ratio = worst(sum, min, max);
        let mut i1 = i0 + 1;
        while let Some(&v) = values.get(i1) {
            let next = worst(sum + v, min.min(v), max.max(v));
            if next > ratio {
                break;
            }
            (sum, min, max, ratio) = (sum + v, min.min(v), max.max(v), next);
            i1 += 1;
        }
        let row = &values[i0..i1];
        let last = i1 == values.len();
        if dx < dy {
            let y = if last { y1 } else { y0 + dy * sum / left };
            run(row, sum, x0, x1, &mut out, |a, b| Bounds { x0: a, y0, x1: b, y1: y });
            y0 = y;
        } else {
            let x = if last { x1 } else { x0 + dx * sum / left };
            run(row, sum, y0, y1, &mut out, |a, b| Bounds { x0, y0: a, x1: x, y1: b });
            x0 = x;
        }
        left -= sum;
        i0 = i1;
    }
    out
}

/// Splits `from..to` among `row` in proportion (the last piece ends at `to`) and pushes
/// the box `cell` makes of each piece.
fn run(row: &[f64], sum: f64, from: f64, to: f64, out: &mut Vec<Bounds>, cell: impl Fn(f64, f64) -> Bounds) {
    let mut a = from;
    for (k, v) in row.iter().enumerate() {
        let b = if k + 1 == row.len() { to } else { a + (to - from) * v / sum };
        out.push(cell(a, b));
        a = b;
    }
}

/// The value of an item: its own when it is a leaf, else its children's sum (validation
/// checks that a stated parent value matches).
fn total(n: &MindmapNode) -> f64 {
    if n.children.is_empty() { n.value.unwrap_or(0.0) } else { n.children.iter().map(total).sum() }
}

/// Calls `f` on every item with its YAML path and depth (1 for top-level items).
fn walk(n: &MindmapNode, path: &str, depth: usize, f: &mut impl FnMut(&MindmapNode, &str, usize)) {
    f(n, path, depth);
    for (i, c) in n.children.iter().enumerate() {
        walk(c, &format!("{path}.children[{i}]"), depth + 1, f);
    }
}

/// A mindmap topic carries no value.
pub(crate) fn values_on_mindmap(p: &ChartPayload) -> Vec<Issue> {
    let mut issues = Vec::new();
    if let Some(root) = &p.root {
        walk(root, "root", 0, &mut |n, path, _| {
            if n.value.is_some() {
                issues.push(Issue::error(&format!("{path}.value"), "`value` is a treemap field; a mindmap topic has none"));
            }
        });
    }
    issues
}

/// Every problem with a treemap payload; `palette` is the theme's top-level limit.
pub(crate) fn issues(p: &ChartPayload, palette: usize) -> Vec<Issue> {
    let mut issues = Vec::new();
    let other_fields = [
        ("categories", !p.categories.is_empty()),
        ("series", !p.series.is_empty()),
        ("data", p.data.is_some()),
        ("slices", !p.slices.is_empty()),
        ("root", p.root.is_some()),
        ("values", !p.values.is_empty()),
        ("links", !p.links.is_empty()),
        ("x", p.x.is_some()),
        ("y", p.y.is_some()),
    ];
    for (field, set) in other_fields {
        if set {
            issues.push(Issue::error(field, &format!("`{field}` is not a treemap field; a treemap is drawn from `items`")));
        }
    }
    if p.items.is_empty() {
        issues.push(Issue::error("items", "a treemap needs `items`: each a `label` with a `value`, or with `children`"));
        return issues;
    }
    if p.items.len() > palette {
        issues.push(Issue {
            error: true,
            path: "items".into(),
            message: format!("{} top-level items, but the theme's palette has {palette} colours", p.items.len()),
            hint: Some(format!("keep the {} largest and fold the rest into one \"Other\" item with them as its children", palette - 1)),
        });
    }
    if let Some(d) = p.depth.filter(|d| !(1..=MAX_DEPTH).contains(d)) {
        issues.push(Issue::error("depth", &format!("depth {d}: a treemap draws 1 to {MAX_DEPTH} levels")));
    }
    let mut deepest = 0;
    for (i, item) in p.items.iter().enumerate() {
        walk(item, &format!("items[{i}]"), 1, &mut |n, path, depth| {
            deepest = deepest.max(depth);
            if n.label.trim().is_empty() {
                issues.push(Issue::error(&format!("{path}.label"), "an item needs a label"));
            }
            match n.value {
                Some(v) if !v.is_finite() || v < 0.0 => issues.push(Issue::error(&format!("{path}.value"), "expected a number, 0 or more")),
                None if n.children.is_empty() => issues.push(Issue::error(&format!("{path}.value"), "a leaf needs a `value` (a parent's is the sum of its children's)")),
                Some(v) if !n.children.is_empty() => {
                    let sum = total(n);
                    if (v - sum).abs() > 1e-9 * sum.abs().max(1.0) {
                        let msg = format!("`{}` states {v}, but its children sum to {sum}", n.label);
                        issues.push(Issue { error: true, path: format!("{path}.value"), message: msg, hint: Some("drop the parent's `value` (it is the sum) or fix a child's".into()) });
                    }
                }
                Some(0.0) => issues.push(Issue::warning(&format!("{path}.value"), "a value of 0 has no area: the item is not drawn")),
                _ => {}
            }
            match &n.color {
                Some(c) if depth > 1 => issues.push(Issue::warning(&format!("{path}.color"), &format!("only top-level items take a colour; `{c}` is ignored"))),
                Some(c) if rgb(c).is_none() => issues.push(Issue::error(&format!("{path}.color"), "expected a hex colour such as `#257de0`")),
                _ => {}
            }
        });
    }
    if deepest > MAX_DEPTH && p.depth.is_none() {
        issues.push(Issue::warning("items", &format!("items nest {deepest} levels deep; only {MAX_DEPTH} are drawn, a cell at the last level standing for its whole subtree")));
    }
    if p.items.iter().map(total).sum::<f64>() <= 0.0 && !issues.iter().any(|i| i.error) {
        issues.push(Issue::error("items", "every value is 0: there is nothing to draw"));
    }
    issues
}

/// An item to draw: its value, its label, its top-level slot, its drawn children
/// (largest first, none past the drawn depth or of no value).
struct Cell<'a> {
    label: &'a str,
    /// Top-level label down to this one (`Compute › EC2`).
    path: String,
    value: f64,
    slot: usize,
    children: Vec<Cell<'a>>,
}

fn cell<'a>(n: &'a MindmapNode, parent: Option<&str>, slot: usize, levels_left: usize) -> Option<Cell<'a>> {
    let value = total(n);
    if value <= 0.0 {
        return None;
    }
    let path = parent.map_or_else(|| n.label.clone(), |p| format!("{p} › {}", n.label));
    let mut children: Vec<Cell> = if levels_left > 1 { n.children.iter().filter_map(|c| cell(c, Some(&path), slot, levels_left - 1)).collect() } else { Vec::new() };
    // Stable: equal values keep author order.
    children.sort_by(|a, b| b.value.total_cmp(&a.value));
    Some(Cell { label: &n.label, path, value, slot, children })
}

/// `name` broken to lines of at most `max` characters, greedily, at spaces, after a `-`
/// or `_` (which stays at the line's end), and before a capital that follows a small
/// letter (`Cloud` / `Front`). A piece longer than `max` keeps a line of its own.
fn break_name(name: &str, max: usize) -> Vec<String> {
    // Each piece with whether a space stood before it.
    let mut pieces: Vec<(String, bool)> = Vec::new();
    let (mut piece, mut spaced, mut prev) = (String::new(), false, None::<char>);
    for ch in name.chars() {
        if ch.is_whitespace() {
            if !piece.is_empty() {
                pieces.push((std::mem::take(&mut piece), spaced));
            }
            (spaced, prev) = (true, None);
            continue;
        }
        if ch.is_uppercase() && prev.is_some_and(char::is_lowercase) {
            pieces.push((std::mem::take(&mut piece), spaced));
            spaced = false;
        }
        piece.push(ch);
        prev = Some(ch);
        if matches!(ch, '-' | '_') {
            pieces.push((std::mem::take(&mut piece), spaced));
            spaced = false;
        }
    }
    if !piece.is_empty() {
        pieces.push((piece, spaced));
    }
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for (p, spaced) in pieces {
        let joined = line.chars().count() + usize::from(spaced) + p.chars().count();
        if line.is_empty() {
            line = p;
        } else if joined <= max {
            if spaced {
                line.push(' ');
            }
            line.push_str(&p);
        } else {
            lines.push(std::mem::replace(&mut line, p));
        }
    }
    lines.push(line);
    lines
}

/// `name` cut short with an ellipsis, longest first, only where the cut still names the
/// cell: every word but the last kept whole; of the last word at least half its letters
/// and 3 kept, or, when it is the whole name and so names the cell alone, 4 letters
/// (60 % of a shorter word); and no other label in the chart starting with what is kept.
fn abbreviations(name: &str, labels: &[String]) -> Vec<String> {
    let (head, last) = name.trim().rsplit_once(' ').map_or((String::new(), name.trim()), |(h, l)| (format!("{h} "), l));
    let letters: Vec<char> = last.chars().collect();
    let n = letters.len();
    let least = if head.is_empty() { 4.min((3 * n).div_ceil(5)) } else { n.div_ceil(2) }.max(3);
    (least..n)
        .rev()
        .map(|k| format!("{head}{}", letters[..k].iter().collect::<String>()))
        .filter(|kept| {
            let kept = kept.to_lowercase();
            labels.iter().all(|l| l == name || !l.to_lowercase().starts_with(&kept))
        })
        .map(|kept| format!("{kept}…"))
        .collect()
}

/// How much of its label a leaf shows, least first: so a full name beats a cut one, a
/// name with its value one without, any name the value alone, the value nothing, and of
/// two cut names the one keeping more letters (the number).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Shows {
    #[default]
    Nothing,
    Value,
    Cut(usize),
    CutValue(usize),
    Name,
    NameValue,
}

/// How far under a cell's top edge a label's first line box starts, so that its capitals
/// (0.7 em tall, as everywhere text is placed by its baseline) are `padding` from it.
fn text_top(ctx: &Ctx, padding: f64, size: f64) -> f64 {
    padding - (BASELINE * ctx.line_height(size) - 0.7 * size)
}

/// The lines a leaf of `w` × `h` px shows, level, and how much they show: the most label
/// that fits inside its padding, never clipped or shrunk. In order: its name (wrapped at
/// spaces, else also at `-`, `_` and capitals) over its value; the name alone; the name
/// cut short (see [`abbreviations`]) over the value, then alone; the value alone; else
/// nothing, the cell's tooltip naming it.
fn leaf_text(ctx: &Ctx, label: &str, value: &str, labels: &[String], w: f64, h: f64) -> (Vec<String>, Shows) {
    let tm = &ctx.theme.chart.treemap;
    let (room, lh) = (w - tm.padding - FAR_PAD, ctx.line_height(tm.label_size));
    let chars = (room / ctx.tokens.char_width(tm.label_size)).floor().max(1.0) as usize;
    let wide = |lines: &[String]| lines.iter().any(|l| ctx.text_width(l, tm.label_size) > room);
    let fits = |lines: &[String]| !wide(lines) && text_top(ctx, tm.padding, tm.label_size) + lines.len() as f64 * lh + FAR_PAD <= h;
    let spaced = wrap_label(label, chars);
    let name = if wide(&spaced) { break_name(label, chars) } else { spaced };
    let value = wrap_label(value, chars);
    let both = |name: &[String]| [name, value.as_slice()].concat();
    // Each cut with the letters it keeps (the ellipsis not counted).
    let short: Vec<(Vec<String>, usize)> = abbreviations(label, labels).iter().map(|a| (wrap_label(a, chars), a.chars().count() - 1)).collect();
    [(both(&name), Shows::NameValue), (name, Shows::Name)]
        .into_iter()
        .chain(short.iter().map(|(a, k)| (both(a), Shows::CutValue(*k))))
        .chain(short.iter().map(|(a, k)| (a.clone(), Shows::Cut(*k))))
        .chain([(value.clone(), Shows::Value)])
        .find(|(lines, _)| fits(lines))
        .unwrap_or_default()
}

/// The lines a leaf of `w` × `h` px shows, and whether they are turned to read bottom to
/// top: the label is fitted both ways (turned, the room's sides swap) and turns only when
/// that shows more (see [`Shows`]), so a tie, and every wide or square tile, stays level.
fn leaf_label(ctx: &Ctx, label: &str, value: &str, labels: &[String], w: f64, h: f64) -> (Vec<String>, bool) {
    let (level, turned) = (leaf_text(ctx, label, value, labels, w, h), leaf_text(ctx, label, value, labels, h, w));
    if turned.1 > level.1 { (turned.0, true) } else { (level.0, false) }
}

/// What drawing collects on its way down.
struct Draw<'c, 'a> {
    ctx: &'c Ctx<'a>,
    /// Block colour per top-level slot.
    colors: Vec<String>,
    background: String,
    value_text: Box<dyn Fn(f64) -> String + 'c>,
    /// Every item's label, so a name cut short is checked against the others.
    labels: Vec<String>,
    items: Vec<Item>,
    leaves: usize,
    unlabelled: usize,
    /// Top-level slots whose name is not on their block.
    unnamed: Vec<usize>,
}

impl Draw<'_, '_> {
    /// One line of text whose box starts at `(x, top)`.
    fn line(&self, x: f64, top: f64, s: &str, size: f64, bold: bool, color: &str) -> Text {
        match self.ctx.text(x, top, s, Anchor::Start, Baseline::Hanging, size, bold, color) {
            Shape::Text(t) => t,
            _ => unreachable!("Ctx::text makes a text"),
        }
    }

    /// `cells` laid out in `region`: squarified in `region` grown by half a gap, then
    /// each box rounded to whole pixels and shrunk by half a gap, so neighbours are a gap
    /// apart and the outer ones meet `region`'s edges.
    fn cells(&mut self, cells: &[Cell], region: Bounds, depth: usize) {
        let tm = &self.ctx.theme.chart.treemap;
        let half = tm.gap / 2.0;
        let values: Vec<f64> = cells.iter().map(|c| c.value).collect();
        for (c, a) in cells.iter().zip(squarify(&values, region.grow(half))) {
            let b = a.round().grow(-half);
            if b.w() <= 0.0 || b.h() <= 0.0 {
                // Under a gap wide: nothing to draw.
                self.leaves += 1;
                self.unlabelled += 1;
                if depth == 1 {
                    self.unnamed.push(c.slot);
                }
                continue;
            }
            if c.children.is_empty() {
                self.leaf(c, b, depth);
            } else {
                self.parent(c, b, depth);
            }
        }
    }

    fn parent(&mut self, c: &Cell, b: Bounds, depth: usize) {
        let tm = &self.ctx.theme.chart.treemap;
        if b.h() < 2.0 * tm.header + tm.gap {
            // Too short for a header strip and children under it: the children take it all.
            if depth == 1 {
                self.unnamed.push(c.slot);
            }
            return self.cells(&c.children, b, depth + 1);
        }
        let color = &self.colors[c.slot];
        let fill = if depth == 1 { color.clone() } else { tint(color, &self.background, tm.inner_tint) };
        let ink = self.ctx.ink_on(&fill).to_string();
        let lh = self.ctx.line_height(tm.header_size);
        let fits = self.ctx.bold_width(c.label, tm.header_size) + tm.padding + FAR_PAD <= b.w() && lh <= tm.header;
        let lines = if fits { vec![self.line(b.x0 + tm.padding, b.y0 + (tm.header - lh) / 2.0, c.label, tm.header_size, true, &ink)] } else { Vec::new() };
        if !fits && depth == 1 {
            self.unnamed.push(c.slot);
        }
        let card = Card { x: b.x0, y: b.y0, w: b.w(), h: tm.header, fill: Some(fill), radius: 0.0, underline: None, lines };
        let name = Name::new(&c.path, ": ", &(self.value_text)(c.value));
        self.items.push(Item { role: Role::Mark, series: Some(c.slot), name: Some(name), datum: Some(self.items.len()), shape: Shape::Card(card) });
        let below = Bounds { y0: b.y0 + tm.header + tm.gap, ..b };
        self.cells(&c.children, below, depth + 1);
    }

    fn leaf(&mut self, c: &Cell, b: Bounds, depth: usize) {
        let ctx = self.ctx;
        let tm = &ctx.theme.chart.treemap;
        self.leaves += 1;
        let fill = tint(&self.colors[c.slot], &self.background, tm.leaf_tint);
        let hatch = ctx.hatch(c.slot, &fill);
        let ink = ctx.ink_on(&fill).to_string();
        let value = (self.value_text)(c.value);
        let lh = ctx.line_height(tm.label_size);
        let (text, turned) = leaf_label(ctx, c.label, &value, &self.labels, b.w(), b.h());
        let top = text_top(ctx, tm.padding, tm.label_size);
        // Level, the lines run down from the top-left; turned a quarter to read bottom to
        // top, from the bottom-left rightwards, each line turned about its own start.
        let lines: Vec<Text> = text
            .iter()
            .enumerate()
            .map(|(k, l)| {
                let step = top + k as f64 * lh;
                if turned { Text { rotate: -90.0, ..self.line(b.x0 + step, b.y1 - tm.padding, l, tm.label_size, false, &ink) } } else { self.line(b.x0 + tm.padding, b.y0 + step, l, tm.label_size, false, &ink) }
            })
            .collect();
        if lines.is_empty() {
            self.unlabelled += 1;
            if depth == 1 {
                self.unnamed.push(c.slot);
            }
        }
        let name = Some(Name::new(&c.path, ": ", &value));
        // The item's place names the cell: a chip takes the number of the rectangle under it.
        let datum = Some(self.items.len());
        let item = |role, shape| Item { role, series: Some(c.slot), name: name.clone(), datum, shape };
        if hatch.is_none() {
            // One shape, so draw.io edits the text in place and moves it with its box.
            let card = Card { x: b.x0, y: b.y0, w: b.w(), h: b.h(), fill: Some(fill), radius: 0.0, underline: None, lines };
            self.items.push(item(Role::Mark, Shape::Card(card)));
            return;
        }
        // Hatched (mono themes): the text sits on a chip of the plain fill, so the hatch
        // never runs through it; a turned label's chip is turned with it, at the bottom-left.
        self.items.push(item(Role::Mark, Shape::Rect(Rect { x: b.x0, y: b.y0, w: b.w(), h: b.h(), fill: fill.clone(), corners: Default::default(), hatch })));
        if !lines.is_empty() {
            let along = (lines.iter().map(|t| t.width).fold(0.0, f64::max) + 2.0 * tm.padding).min(if turned { b.h() } else { b.w() });
            let across = top + lines.len() as f64 * lh + FAR_PAD;
            let (y, w, h) = if turned { (b.y1 - along, across, along) } else { (b.y0, along, across) };
            let chip = Card { x: b.x0, y, w, h, fill: Some(fill), radius: 0.0, underline: None, lines };
            self.items.push(item(Role::Label, Shape::Card(chip)));
        }
    }
}

pub(crate) fn layout(p: &ChartPayload, ctx: &Ctx) -> Scene {
    let c = &ctx.theme.chart;
    let canvas = p.canvas.as_ref();
    let background = canvas.and_then(|c| c.background.clone()).unwrap_or_else(|| ctx.theme.canvas.background.clone());
    let levels = p.depth.unwrap_or(MAX_DEPTH);
    let mut tops: Vec<Cell> = p.items.iter().enumerate().filter_map(|(i, n)| cell(n, None, i, levels)).collect();
    tops.sort_by(|a, b| b.value.total_cmp(&a.value));
    let colors: Vec<String> = p.items.iter().enumerate().map(|(i, n)| n.color.clone().filter(|_| ctx.theme.custom_colors).unwrap_or_else(|| c.palette[i].clone())).collect();

    // Each value stands alone, so each takes the format of its own size (889, 2,643,
    // 12.3K), not one shared prefix.
    let mode = p.format.unwrap_or(NumberFormat::Auto);
    let units = p.units.as_deref().map(|u| format!(" {u}")).unwrap_or_default();
    let value_text = Box::new(move |v: f64| format!("{}{units}", Format::for_ticks(v, v, mode, false).for_values(&[v]).format(v)));

    let mut labels = Vec::new();
    for item in &p.items {
        walk(item, "", 1, &mut |n, _, _| labels.push(n.label.clone()));
    }
    let mut draw = Draw { ctx, colors, background, value_text, labels, items: Vec::new(), leaves: 0, unlabelled: 0, unnamed: Vec::new() };
    let plot = Bounds { x0: 0.0, y0: 0.0, x1: c.plot.width, y1: c.plot.height };
    draw.cells(&tops, plot, 1);

    let mut notes = Vec::new();
    if draw.unlabelled > 0 {
        notes.push(format!("{} of {} cells are too small for a label and are drawn without one", draw.unlabelled, draw.leaves));
    }
    let legend = if p.legend.unwrap_or(!draw.unnamed.is_empty()) {
        if !draw.unnamed.is_empty() {
            notes.push("some top-level blocks are too small for their names, so a legend names them".into());
        }
        let tm = &c.treemap;
        p.items
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let fill = tint(&draw.colors[i], &draw.background, tm.leaf_tint);
                LegendEntry { series: i, name: n.label.clone(), hatch: ctx.hatch(i, &fill), fill, marker: None }
            })
            .collect()
    } else {
        Vec::new()
    };
    let header = Header { title: p.title.as_deref(), description: p.description.as_deref(), legend };
    // A small cell has no room for its text: every cell names itself on hover.
    Scene { tooltips: true, ..assemble(ctx, draw.items, &header, canvas.and_then(|c| c.margin), canvas.and_then(|c| c.background.as_deref()), notes) }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    const CLOUD: &str = "diagram_type: treemap
units: $K
items:
  - label: Compute
    children: [{label: EC2, value: 40}, {label: Lambda, value: 8}, {label: Fargate, value: 6}]
  - {label: Storage, children: [{label: S3, value: 14}, {label: EBS, value: 7}]}
  - {label: Network, value: 9}
";

    /// The worst aspect (long side over short) of `boxes`.
    fn worst(boxes: &[Bounds]) -> f64 {
        boxes.iter().map(|b| b.w().max(b.h()) / b.w().min(b.h())).fold(0.0, f64::max)
    }

    fn overlap(a: &Bounds, b: &Bounds) -> bool {
        a.x0.max(b.x0) < a.x1.min(b.x1) - 1e-9 && a.y0.max(b.y0) < a.y1.min(b.y1) - 1e-9
    }

    #[test]
    fn squarified_boxes_are_proportional_and_tile_their_box() {
        let values = [40.0, 14.0, 9.0, 8.0, 7.0, 6.0, 6.0, 3.0, 1.0, 0.5];
        let b = Bounds { x0: 3.0, y0: 7.0, x1: 643.0, y1: 367.0 };
        let boxes = squarify(&values, b);
        let (total, area) = (values.iter().sum::<f64>(), b.w() * b.h());
        for (v, r) in values.iter().zip(&boxes) {
            assert!((r.w() * r.h() - area * v / total).abs() < 1e-6 * area, "{v}: {r:?}");
            assert!(r.x0 >= b.x0 && r.y0 >= b.y0 && r.x1 <= b.x1 && r.y1 <= b.y1, "{r:?} leaves the box");
        }
        for (i, a) in boxes.iter().enumerate() {
            for c in &boxes[i + 1..] {
                assert!(!overlap(a, c), "{a:?} overlaps {c:?}");
            }
        }
        // The boxes cover the box: their areas add up to it.
        assert!((boxes.iter().map(|r| r.w() * r.h()).sum::<f64>() - area).abs() < 1e-6 * area);
    }

    #[test]
    fn squarify_is_no_worse_than_slice_and_dice() {
        let values = [6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0];
        let b = Bounds { x0: 0.0, y0: 0.0, x1: 600.0, y1: 400.0 };
        let total: f64 = values.iter().sum();
        let mut sliced = Vec::new();
        run(&values, total, b.x0, b.x1, &mut sliced, |a, c| Bounds { x0: a, y0: b.y0, x1: c, y1: b.y1 });
        let (sq, sl) = (worst(&squarify(&values, b)), worst(&sliced));
        assert!(sq <= sl, "squarify {sq} vs slice-and-dice {sl}");
        // Bruls et al.'s own example (6, 6, 4, 3, 2, 2, 1 in 6 × 4): every aspect under
        // 3, where the thinnest slice is 16 times as tall as wide.
        assert!(sq < 3.0 && (sl - 16.0).abs() < 1e-9, "{sq} {sl}");
    }

    #[test]
    fn cells_tile_their_parent_with_no_overlap() {
        let theme = Theme::builtin("light").unwrap();
        let s = scene(CLOUD);
        let boxes: Vec<(String, Bounds)> = s
            .items
            .iter()
            .filter(|i| i.role == Role::Mark)
            .map(|i| {
                let (x0, y0, x1, y1) = i.shape.bounds();
                (i.name.as_ref().unwrap().to_string(), Bounds { x0, y0, x1, y1 })
            })
            .collect();
        assert_eq!(boxes.len(), 2 + 6, "two headers, six leaves");
        for (i, (na, a)) in boxes.iter().enumerate() {
            for (nb, b) in &boxes[i + 1..] {
                assert!(!overlap(a, b), "{na} overlaps {nb}");
            }
        }
        // Children sit under their parent's header, inside its block.
        let (_, compute) = boxes.iter().find(|(n, _)| n.starts_with("Compute:")).unwrap();
        let (_, ec2) = boxes.iter().find(|(n, _)| n.starts_with("Compute › EC2")).unwrap();
        assert_eq!(ec2.y0 - compute.y1, theme.chart.treemap.gap, "a gap under the header");
        assert!(ec2.x0 >= compute.x0 && ec2.x1 <= compute.x1);
        // The blocks fill the plot: its width and height minus nothing but gaps.
        let x1 = boxes.iter().map(|(_, b)| b.x1).fold(f64::NEG_INFINITY, f64::max);
        let x0 = boxes.iter().map(|(_, b)| b.x0).fold(f64::INFINITY, f64::min);
        assert_eq!(x1 - x0, theme.chart.plot.width);
    }

    const CLOUD_COSTS: &str = include_str!("../../../examples/treemap_cloud_costs/treemap_cloud_costs.yaml");
    const REPO_SIZE: &str = include_str!("../../../examples/treemap_repo_size/treemap_repo_size.yaml");

    #[test]
    fn labels_never_exceed_their_cell() {
        let leaves: Vec<String> = (1..=30).map(|i| format!("{{label: \"service number {i}\", value: {}}}", 31 - i)).collect();
        let yaml = format!("diagram_type: treemap\nitems:\n  - {{label: All services, children: [{}]}}\n  - {{label: Rest, value: 3}}\n", leaves.join(", "));
        // Names that break at hyphens, underscores and capitals, and cut short, in thin cells.
        let joints: Vec<String> = ["render-drawio", "snake_case_name", "CloudFront", "NAT gateways", "Load balancers", "annotate"].iter().enumerate().map(|(i, n)| format!("{{label: {n}, value: {}}}", 6 + i)).collect();
        let joints = format!("diagram_type: treemap\nitems:\n  - {{label: Big, value: 300}}\n  - {{label: Thin, children: [{}]}}\n", joints.join(", "));
        // Tall thin tiles whose names fit only turned, the turned boxes checked too.
        let tall: Vec<String> = ["sugiyama", "annotate", "NAT gateways", "render-drawio", "timeline"].iter().enumerate().map(|(i, n)| format!("{{label: {n}, value: {}}}", 10 + i)).collect();
        let tall = format!("diagram_type: treemap\nitems:\n  - {{label: Big, value: 120}}\n  - {{label: Thin, children: [{}]}}\n", tall.join(", "));
        let mut turned = 0;
        for theme in ["light", "dark", "mono-light", "mono-dark"] {
            for yaml in [CLOUD, yaml.as_str(), joints.as_str(), tall.as_str(), CLOUD_COSTS, REPO_SIZE] {
                let s = scene_in(yaml, theme);
                let mut cells: Vec<(f64, f64, f64, f64)> = Vec::new();
                for i in &s.items {
                    if i.role == Role::Mark {
                        cells.push(i.shape.bounds());
                    }
                    let Shape::Card(c) = &i.shape else { continue };
                    let cell = *cells.last().unwrap();
                    let inside = |(x0, y0, x1, y1): (f64, f64, f64, f64)| x0 >= cell.0 - 1e-9 && y0 >= cell.1 - 1e-9 && x1 <= cell.2 + 1e-9 && y1 <= cell.3 + 1e-9;
                    // A mono chip lies in its cell, and its text in the chip.
                    assert!(inside(i.shape.bounds()), "{theme}: a chip leaves {cell:?}");
                    turned += usize::from(c.lines.iter().any(|t| t.rotate != 0.0));
                    for t in &c.lines {
                        let text = Shape::Text(t.clone()).bounds();
                        assert!(inside(text), "{theme}: {:?} leaves {cell:?}", t.text);
                        let (x0, y0, x1, y1) = text;
                        assert!(x0 >= c.x - 1e-9 && y0 >= c.y - 1e-9 && x1 <= c.x + c.w + 1e-9 && y1 <= c.y + c.h + 1e-9, "{theme}: {:?} leaves its card", t.text);
                    }
                }
            }
        }
        assert!(turned > 0, "some label is turned, so the turned boxes are checked");
        let s = scene(&yaml);
        assert!(s.notes.iter().any(|n| n.contains("too small for a label")), "{:?}", s.notes);
    }

    #[test]
    fn a_leaf_names_itself_and_its_value_at_its_top_left() {
        let theme = Theme::builtin("light").unwrap();
        let tm = &theme.chart.treemap;
        let s = scene(CLOUD);
        let ec2 = s.items.iter().find(|i| i.name.as_deref() == Some("Compute › EC2: 40 $K")).unwrap();
        let Shape::Card(c) = &ec2.shape else { panic!("a leaf is one card") };
        let texts: Vec<&str> = c.lines.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["EC2", "40 $K"]);
        assert_eq!((c.lines[0].left(), c.lines[0].top()), (c.x + tm.padding, c.y + text_top(&Ctx::new(&theme), tm.padding, tm.label_size)));
        assert_eq!(c.lines[0].color, theme.chart.value_label.on_light, "near-black on a light tint");
    }

    #[test]
    fn a_labels_capitals_are_as_far_from_the_tiles_edge_as_its_first_letter() {
        for theme in ["light", "dark", "mono-light", "mono-dark", "classic"] {
            let (mut level, mut turned) = (0, 0);
            for yaml in [CLOUD_COSTS, REPO_SIZE] {
                // The cell a label sits in: its own card, or the hatched tile its chip lies on.
                let mut cell = (0.0, 0.0, 0.0, 0.0);
                for i in &scene_in(yaml, theme).items {
                    if i.role == Role::Mark {
                        cell = i.shape.bounds();
                    }
                    let Shape::Card(Card { lines, .. }) = &i.shape else { continue };
                    let Some(t) = lines.first() else { continue };
                    // A capital is 0.7 em tall; turned, it points at the tile's left edge.
                    let caps = t.baseline_y() - 0.7 * t.size;
                    let (start, over) = if t.rotate == 0.0 { (t.x - cell.0, caps - cell.1) } else { (cell.3 - t.y, t.x + caps - t.y - cell.0) };
                    assert!((start - over).abs() <= 0.5, "{theme}: {:?} is {start} from its start edge, {over} under its top edge", t.text);
                    *if t.rotate == 0.0 { &mut level } else { &mut turned } += 1;
                }
            }
            assert!(level > 0 && turned > 0, "{theme}: both ways are checked");
        }
    }

    #[test]
    fn every_cell_names_its_path_and_value_on_hover() {
        // Two tiny leaves too small for any text, beside a big one.
        let yaml = "diagram_type: treemap\nunits: $K\nitems:\n  - {label: Network, children: [{label: NAT gateway, value: 6}, {label: CloudFront, value: 1}]}\n  - {label: Compute, value: 900}\n";
        let s = scene(yaml);
        assert!(s.tooltips, "draw.io shows the names too");
        let names: Vec<&str> = s.items.iter().filter(|i| i.role == Role::Mark).filter_map(|i| i.name.as_deref()).collect();
        let cells = s.items.iter().filter(|i| i.role == Role::Mark && matches!(i.shape, Shape::Card(_) | Shape::Rect(_))).count();
        assert_eq!(names.len(), cells, "every drawn cell is named: {names:?}");
        assert!(names.contains(&"Network › NAT gateway: 6 $K") && names.contains(&"Network › CloudFront: 1 $K"), "{names:?}");
        let bare = s.items.iter().filter(|i| matches!(&i.shape, Shape::Card(c) if c.lines.is_empty())).count();
        assert!(bare >= 1, "a cell too small for text is still named");
    }

    #[test]
    fn a_long_name_wraps_at_spaces_in_a_narrow_cell() {
        let s = scene("diagram_type: treemap\nitems: [{label: Big, value: 90}, {label: Data transfer out, value: 10}]\n");
        let cell = s.items.iter().find(|i| i.name.as_deref().is_some_and(|n| n.starts_with("Data"))).unwrap();
        let Shape::Card(c) = &cell.shape else { panic!() };
        let texts: Vec<&str> = c.lines.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.len() > 2, "{texts:?}");
        assert_eq!((texts[..texts.len() - 1].join(" "), texts[texts.len() - 1]), ("Data transfer out".to_string(), "10"));
    }

    #[test]
    fn a_tall_narrow_leaf_shows_some_label_never_nothing() {
        let theme = Theme::builtin("light").unwrap();
        let ctx = Ctx::new(&theme);
        let labels = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        // 55 × 92 px with a 12-character name: too narrow for "gateways" whole, so the
        // name is cut short where its first word stays and over half the last, then the value.
        let nat = leaf_text(&ctx, "NAT gateways", "16", &labels(&["NAT gateways"]), 55.0, 92.0).0;
        assert_eq!(nat, ["NAT", "gatewa…", "16"]);
        // A one-word name too wide for its tile is cut short where 4 letters stay.
        assert_eq!(leaf_text(&ctx, "annotate", "1,357", &labels(&["annotate"]), 52.0, 108.0).0, ["annot…", "1,357"]);
        // A capital after a small letter is a break: both halves, then the value.
        assert_eq!(leaf_text(&ctx, "CloudFront", "12", &labels(&["CloudFront"]), 41.0, 92.0).0, ["Cloud", "Front", "12"]);
        // One line of room: the name cut short alone beats the value alone.
        assert_eq!(leaf_text(&ctx, "Load balancers", "8", &labels(&["Load balancers"]), 98.0, 25.0).0, ["Load balance…"]);
        // Too small even for the value: nothing (the tooltip names it).
        assert!(leaf_text(&ctx, "Backups", "9", &labels(&["Backups"]), 12.0, 12.0).0.is_empty());
        // Every leaf of both examples now shows something; the old fallback left 4 of 15
        // and 13 of 43 bare.
        for yaml in [CLOUD_COSTS, REPO_SIZE] {
            let s = scene(yaml);
            let bare: Vec<&str> = s.items.iter().filter(|i| matches!(&i.shape, Shape::Card(c) if c.lines.is_empty())).filter_map(|i| i.name.as_deref()).collect();
            assert!(bare.is_empty(), "{bare:?}");
            assert!(!s.notes.iter().any(|n| n.contains("too small for a label")), "{:?}", s.notes);
        }
    }

    #[test]
    fn a_name_breaks_at_hyphens_underscores_and_capitals() {
        assert_eq!(break_name("render-drawio", 7), ["render-", "drawio"]);
        assert_eq!(break_name("snake_case_name", 11), ["snake_case_", "name"]);
        assert_eq!(break_name("CloudFront edge", 5), ["Cloud", "Front", "edge"]);
        assert_eq!(break_name("EKS nodes", 20), ["EKS nodes"], "capitals in a row are one piece");
        assert_eq!(break_name("annotate", 6), ["annotate"], "a plain word is never split");
    }

    #[test]
    fn a_name_is_cut_short_only_where_it_still_names_its_cell() {
        let labels: Vec<String> = ["Load balancers", "Load balancing", "Backups"].iter().map(|s| s.to_string()).collect();
        // "Load balanc…" would fit "Load balancing" too, and under half of "balancers" is too little.
        assert_eq!(abbreviations("Load balancers", &labels), ["Load balancer…", "Load balance…"]);
        assert_eq!(abbreviations("Backups", &labels), ["Backup…", "Backu…", "Back…"], "one word keeps 4 letters");
        assert_eq!(abbreviations("scene", &labels), ["scen…", "sce…"], "or 60 % of a shorter word");
    }

    #[test]
    fn a_one_word_name_too_wide_for_its_tile_is_cut_short_not_dropped() {
        let theme = Theme::builtin("light").unwrap();
        let ctx = Ctx::new(&theme);
        let labels = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        // 44 × 88 px holds 5 characters a line: "sugiyama" (8) does not fit, its stem does.
        let all = labels(&["sugiyama", "sequence", "timeline", "time"]);
        assert_eq!(leaf_text(&ctx, "sugiyama", "977", &all, 44.0, 88.0).0, ["sugi…", "977"]);
        // One line of room: the cut name alone beats the value alone.
        assert_eq!(leaf_text(&ctx, "sugiyama", "977", &all, 44.0, 25.0).0, ["sugi…"]);
        // "time…" would name the leaf "time" too: refused, so the value alone.
        assert_eq!(leaf_text(&ctx, "timeline", "629", &all, 44.0, 43.0).0, ["629"]);
        // 4 characters a line leave "seq…", under 4 letters of an 8-letter word: the value.
        assert_eq!(leaf_text(&ctx, "sequence", "819", &all, 37.0, 88.0).0, ["819"]);
    }

    #[test]
    fn a_tall_narrow_tile_turns_its_label_when_that_shows_more() {
        let theme = Theme::builtin("light").unwrap();
        let (ctx, tm) = (Ctx::new(&theme), &theme.chart.treemap);
        let all: Vec<String> = ["sugiyama", "sequence", "timeline", "time"].iter().map(|s| s.to_string()).collect();
        // 44 × 120 px: level it shows "sugi…" over its value; turned, the whole name.
        assert_eq!(leaf_label(&ctx, "sugiyama", "977", &all, 44.0, 120.0), (vec!["sugiyama".to_string(), "977".to_string()], true));
        // The same tile lying down already shows it all level: it stays level.
        assert_eq!(leaf_label(&ctx, "sugiyama", "977", &all, 120.0, 44.0), (vec!["sugiyama".to_string(), "977".to_string()], false));
        // A square tile shows as much either way: a tie stays level.
        assert_eq!(leaf_label(&ctx, "sugiyama", "977", &all, 44.0, 44.0), (vec!["sugi…".to_string(), "977".to_string()], false));
        // A tile that showed only its value level (one line of room turned) gets its name.
        assert_eq!(leaf_label(&ctx, "sequence", "819", &all, 33.0, 88.0), (vec!["sequence".to_string()], true));

        // In a chart: the turned lines read bottom to top from the tile's bottom-left,
        // the name nearest the left edge and the value to its right.
        let s = scene("diagram_type: treemap\nitems:\n  - {label: Big, value: 230}\n  - {label: Thin, children: [{label: sugiyama, value: 9}, {label: sequence, value: 8}]}\n");
        let tile = s.items.iter().find(|i| i.name.as_deref() == Some("Thin › sugiyama: 9")).unwrap();
        let Shape::Card(c) = &tile.shape else { panic!("a leaf is one card") };
        assert!(c.h > c.w, "a tall tile: {} × {}", c.w, c.h);
        let texts: Vec<(&str, f64, f64, f64)> = c.lines.iter().map(|t| (t.text.as_str(), t.x, t.y, t.rotate)).collect();
        let lh = ctx.line_height(tm.label_size);
        let left = c.x + text_top(&ctx, tm.padding, tm.label_size);
        assert_eq!(texts, [("sugiyama", left, c.y + c.h - tm.padding, -90.0), ("9", left + lh, c.y + c.h - tm.padding, -90.0)]);
    }

    #[test]
    fn deeper_cells_inherit_their_top_level_colour() {
        let theme = Theme::builtin("light").unwrap();
        let (tm, bg) = (&theme.chart.treemap, &theme.canvas.background);
        let s = scene(CLOUD);
        let fill = |name: &str| {
            let i = s.items.iter().find(|i| i.name.as_deref().is_some_and(|n| n.starts_with(name))).unwrap();
            let Shape::Card(c) = &i.shape else { panic!() };
            (c.fill.clone().unwrap(), i.series)
        };
        // Author order picks the slot; the largest block is drawn first whatever it is.
        assert_eq!(fill("Compute:"), (theme.chart.palette[0].clone(), Some(0)));
        assert_eq!(fill("Compute › Lambda"), (tint(&theme.chart.palette[0], bg, tm.leaf_tint), Some(0)));
        assert_eq!(fill("Storage › S3"), (tint(&theme.chart.palette[1], bg, tm.leaf_tint), Some(1)));
        assert_eq!(fill("Network"), (tint(&theme.chart.palette[2], bg, tm.leaf_tint), Some(2)));
        let deep = scene("diagram_type: treemap\nitems:\n  - {label: A, children: [{label: B, children: [{label: c, value: 3}, {label: d, value: 2}]}, {label: e, value: 4}]}\n");
        let header = deep.items.iter().find(|i| i.name.as_deref().is_some_and(|n| n.starts_with("A › B:"))).unwrap();
        let Shape::Card(h) = &header.shape else { panic!() };
        assert_eq!(h.fill.as_deref(), Some(tint(&theme.chart.palette[0], bg, tm.inner_tint).as_str()), "a deeper header is a lighter shade");
        assert_eq!(h.lines[0].text, "B");
        assert!(h.lines[0].bold);
    }

    #[test]
    fn depth_draws_a_parent_as_one_cell_for_its_subtree() {
        let s = scene(&format!("{CLOUD}depth: 1\n"));
        let names: Vec<&str> = s.items.iter().filter(|i| i.role == Role::Mark).filter_map(|i| i.name.as_deref()).collect();
        assert_eq!(names, ["Compute: 54 $K", "Storage: 21 $K", "Network: 9 $K"]);
    }

    #[test]
    fn a_parent_child_sum_mismatch_names_both_numbers_and_its_path() {
        let theme = Theme::builtin("light").unwrap();
        let p = payload("diagram_type: treemap\nitems:\n  - {label: A, value: 5}\n  - {label: B, value: 50, children: [{label: c, value: 40}, {label: d, value: 14}]}\n");
        let issues = crate::validate(&p, &theme);
        let i = issues.iter().find(|i| i.error && i.path == "items[1].value").unwrap_or_else(|| panic!("{issues:?}"));
        assert!(i.message.contains("50") && i.message.contains("54"), "{}", i.message);
        assert!(crate::layout(&p, &theme).is_err());
        // A matching stated value is fine; a leaf needs one.
        let ok = payload("diagram_type: treemap\nitems: [{label: B, value: 54, children: [{label: c, value: 40}, {label: d, value: 14}]}]\n");
        assert!(crate::validate(&ok, &theme).iter().all(|i| !i.error));
        let bare = payload("diagram_type: treemap\nitems: [{label: B, children: [c]}]\n");
        assert!(crate::validate(&bare, &theme).iter().any(|i| i.error && i.path == "items[0].children[0].value"));
    }

    #[test]
    fn more_top_level_items_than_colours_is_an_error_asking_for_other() {
        let theme = Theme::builtin("light").unwrap();
        let items: Vec<String> = (0..9).map(|i| format!("{{label: x{i}, value: 1}}")).collect();
        let p = payload(&format!("diagram_type: treemap\nitems: [{}]\n", items.join(", ")));
        let issues = crate::validate(&p, &theme);
        assert!(issues.iter().any(|i| i.error && i.path == "items" && i.hint.as_deref().is_some_and(|h| h.contains("Other"))), "{issues:?}");
        let p = payload("diagram_type: treemap\ndepth: 4\nitems: [{label: a, value: 1}]\n");
        assert!(crate::validate(&p, &theme).iter().any(|i| i.error && i.path == "depth"));
    }

    #[test]
    fn a_block_too_small_for_its_name_brings_a_legend() {
        assert!(scene(CLOUD).items.iter().all(|i| i.role != Role::Legend), "every block is named");
        let s = scene("diagram_type: treemap\nitems:\n  - {label: Big, value: 1000}\n  - {label: Tiny with a long name, children: [{label: a, value: 1}, {label: b, value: 1}]}\n");
        let legend: Vec<&str> = s.items.iter().filter(|i| i.role == Role::Legend).filter_map(|i| if let Shape::Text(t) = &i.shape { Some(t.text.as_str()) } else { None }).collect();
        assert_eq!(legend, ["Big", "Tiny with a long name"]);
    }

    #[test]
    fn a_hatched_leaf_keeps_its_text_off_the_hatch() {
        let s = scene_in(CLOUD, "mono-light");
        let storage = s.items.iter().find(|i| i.name.as_deref() == Some("Storage › S3: 14 $K") && i.role == Role::Mark).unwrap();
        let Shape::Rect(r) = &storage.shape else { panic!("a hatched leaf is a rect") };
        assert!(r.hatch.is_some(), "slot 1 is hatched in mono");
        let chip = s.items.iter().find(|i| i.name.as_deref() == Some("Storage › S3: 14 $K") && i.role == Role::Label).unwrap();
        let Shape::Card(c) = &chip.shape else { panic!() };
        assert_eq!((c.x, c.y, c.fill.as_deref()), (r.x, r.y, Some(r.fill.as_str())));
    }

    #[test]
    fn a_value_on_a_mindmap_topic_is_an_error() {
        let theme = Theme::builtin("light").unwrap();
        let p = payload("diagram_type: mindmap\nroot: {label: R, children: [{label: a, value: 3}]}\n");
        assert!(crate::validate(&p, &theme).iter().any(|i| i.error && i.path == "root.children[0].value"));
    }
}
