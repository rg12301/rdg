//! The scene: a chart laid out as plain primitives in canvas pixels.
//!
//! Layout decides every position, size and colour; the writers (SVG, draw.io) only
//! encode what is here, so the two outputs cannot disagree on the picture.

/// Where a text box's top sits relative to its alphabetic baseline: the fraction of the
/// line height above the baseline, as the graph kinds' titles use.
pub const BASELINE: f64 = 0.78;

/// A laid-out chart.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub width: f64,
    pub height: f64,
    pub background: String,
    /// CSS font stack for every text.
    pub font_family: String,
    /// Drawn in order: later items over earlier ones.
    pub items: Vec<Item>,
    /// Decisions a reader may want to know about (a chart turned horizontal, …).
    pub notes: Vec<String>,
    /// Each named mark carries its name as a draw.io tooltip too (the SVG titles every
    /// named mark); a kind turns it on where a cell's text cannot name it (a treemap).
    pub tooltips: bool,
    /// What pointing at a mark lights in an interactive SVG (docs section 305).
    pub lights: Lights,
    /// What the vertical guide of an interactive line or area chart reads (docs section 308).
    pub guide: Option<Guide>,
}

/// The data of a line or area chart by x, for a guide that snaps from one x to the next.
#[derive(Debug, Clone, PartialEq)]
pub struct Guide {
    /// The plot area: left, top, width, height.
    pub plot: (f64, f64, f64, f64),
    /// Each x some series has a value at, ascending: its px and its label.
    pub stops: Vec<(f64, String)>,
    pub series: Vec<GuideSeries>,
    /// A stacked chart's total at each stop.
    pub totals: Option<Vec<String>>,
}

impl Guide {
    pub(crate) fn translate(&mut self, dx: f64, dy: f64) {
        (self.plot.0, self.plot.1) = (self.plot.0 + dx, self.plot.1 + dy);
        self.stops.iter_mut().for_each(|(x, _)| *x += dx);
        self.series.iter_mut().flat_map(|s| &mut s.values).flatten().for_each(|(y, _)| *y += dy);
    }
}

/// One series of a [`Guide`].
#[derive(Debug, Clone, PartialEq)]
pub struct GuideSeries {
    pub name: String,
    pub color: String,
    /// At each stop, the y px of its line (or band top) and its value as written; `None`
    /// where it has none.
    pub values: Vec<Option<(f64, String)>>,
}

/// What pointing at a mark of an interactive chart lights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lights {
    /// Every item of the mark's series, and its legend row.
    Series,
    /// As [`Lights::Series`], where some data belong to several series: each such datum
    /// with its series (a Venn region and the sets it lies in).
    Sets(Vec<(usize, Vec<usize>)>),
    /// Everything that leads to the mark and everything it leads to along these links, and
    /// the links (docs section 306).
    Flow(Vec<Join>),
    /// Of a matrix, the mark's row and column with their labels (docs section 307). The
    /// data are the cells, row by row, then the row labels, then the column labels.
    Cross { rows: usize, columns: usize },
    /// The items that share the mark's datum, and the legend rows that describe them.
    Datum,
}

/// A link of a chart that lights its flow, by the data it joins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Join {
    /// The link's own datum.
    pub link: usize,
    pub from: usize,
    pub to: usize,
    /// No step of the flow, as a cherry-pick is no history: it lights with either end and
    /// leads no further.
    pub aside: bool,
}

/// One drawn primitive with what it is for.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub role: Role,
    /// The series a mark, label or legend entry belongs to.
    pub series: Option<usize>,
    /// Human-readable name (a mark's "2025 · Q3", a label's text owner).
    pub name: Option<Name>,
    /// Which datum of the chart the item draws, for the interactive SVG: a mark and all
    /// that belongs to it (value label, leader, halo, a card's parts) share one number.
    /// `None` for the frame around the data (titles, axes, grid, legend).
    pub datum: Option<usize>,
    pub shape: Shape,
}

/// An item's name as one text (`Europe · Q1: 3.1`), which remembers where what it names
/// ends and its value starts.
#[derive(Debug, Clone, PartialEq)]
pub struct Name {
    text: String,
    who_end: usize,
    value_start: usize,
}

impl Name {
    pub fn new(who: &str, separator: &str, value: &str) -> Self {
        Name { text: format!("{who}{separator}{value}"), who_end: who.len(), value_start: who.len() + separator.len() }
    }

    /// What it names, and its value (empty when it has none).
    pub fn parts(&self) -> (&str, &str) {
        (&self.text[..self.who_end], &self.text[self.value_start..])
    }
}

/// A name without a value.
impl From<String> for Name {
    fn from(text: String) -> Self {
        Name { who_end: text.len(), value_start: text.len(), text }
    }
}

impl From<&str> for Name {
    fn from(text: &str) -> Self {
        text.to_string().into()
    }
}

impl std::ops::Deref for Name {
    type Target = str;

    fn deref(&self) -> &str {
        &self.text
    }
}

impl Item {
    /// The item as a part of datum `i`.
    pub(crate) fn of(self, i: usize) -> Self {
        Item { datum: Some(i), ..self }
    }
}

/// What an item is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Title,
    Description,
    /// The rule under the header.
    Rule,
    /// Axis baseline, tick labels, axis titles, category labels.
    Axis,
    Grid,
    /// A data mark (a bar, a slice).
    Mark,
    /// A value label.
    Label,
    Legend,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Rect(Rect),
    Line(Line),
    Polyline(Polyline),
    Path(Path),
    Hatched(Hatched),
    Circle(Circle),
    Wedge(Wedge),
    Text(Text),
    Card(Card),
    Link(Link),
    Diamond(Diamond),
    Marker(Marker),
    Arrow(Arrow),
    Gradient(Gradient),
    Frame(Frame),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub color: String,
    pub width: f64,
    /// Dash pattern (`"6 4"`), or `None` for solid.
    pub dash: Option<String>,
}

/// Corner radii, clockwise from the top-left.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Corners {
    pub tl: f64,
    pub tr: f64,
    pub br: f64,
    pub bl: f64,
}

impl Corners {
    pub fn uniform(r: f64) -> Self {
        Corners { tl: r, tr: r, br: r, bl: r }
    }

    /// Rounded on the side the data ends at, square at the baseline.
    pub fn data_end(r: f64, end: Side) -> Self {
        match end {
            Side::Top => Corners { tl: r, tr: r, ..Corners::default() },
            Side::Bottom => Corners { br: r, bl: r, ..Corners::default() },
            Side::Left => Corners { tl: r, bl: r, ..Corners::default() },
            Side::Right => Corners { tr: r, br: r, ..Corners::default() },
        }
    }

    /// The largest radius (draw.io rounds every corner alike).
    pub fn max(&self) -> f64 {
        self.tl.max(self.tr).max(self.br).max(self.bl)
    }

    pub fn is_uniform(&self) -> bool {
        self.tl == self.tr && self.tr == self.br && self.br == self.bl
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

/// Line pattern laid over a fill so series stay apart without colour.
#[derive(Debug, Clone, PartialEq)]
pub struct Hatch {
    pub kind: HatchKind,
    pub color: String,
    pub spacing: f64,
    pub width: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HatchKind {
    /// 45°.
    Forward,
    /// 135°.
    Back,
    /// Both.
    Cross,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub fill: String,
    pub corners: Corners,
    pub hatch: Option<Hatch>,
}

/// A rectangle filled left to right from one colour to another (a piece of a colour
/// legend).
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Colour at the left edge.
    pub from: String,
    /// Colour at the right edge.
    pub to: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub stroke: Stroke,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Polyline {
    pub points: Vec<(f64, f64)>,
    pub stroke: Stroke,
}

/// One step of a path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    Move(f64, f64),
    Line(f64, f64),
    /// Two control points, then the end point.
    Cubic(f64, f64, f64, f64, f64, f64),
    /// SVG elliptical arc to `(x, y)`.
    Arc { rx: f64, ry: f64, rotation: f64, large: bool, sweep: bool, x: f64, y: f64 },
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    pub segs: Vec<Seg>,
    pub fill: Option<String>,
    pub stroke: Option<Stroke>,
}

/// A filled path with a hatch laid over its fill and its stroke over both (a sankey band
/// in a theme that hatches).
#[derive(Debug, Clone, PartialEq)]
pub struct Hatched {
    pub path: Path,
    pub hatch: Hatch,
}

impl Path {
    /// Box around every point the path names (control points included).
    pub fn bounds(&self) -> Option<(f64, f64, f64, f64)> {
        let pts = self.segs.iter().flat_map(|s| match *s {
            Seg::Move(x, y) | Seg::Line(x, y) | Seg::Arc { x, y, .. } => vec![(x, y)],
            Seg::Cubic(a, b, c, d, x, y) => vec![(a, b), (c, d), (x, y)],
            Seg::Close => vec![],
        });
        pts.fold(None, |acc, (x, y)| {
            let (x0, y0, x1, y1) = acc.unwrap_or((x, y, x, y));
            Some((x0.min(x), y0.min(y), x1.max(x), y1.max(y)))
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Circle {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
    pub fill: Option<String>,
    pub stroke: Option<Stroke>,
}

/// A pie or donut slice: the part of a disc (or ring, when `inner > 0`) between two
/// angles, in turns clockwise from 12 o'clock (`0 <= start < end <= start + 1`), as
/// draw.io's `mxgraph.basic.pie` and `partConcEllipse` shapes measure them.
#[derive(Debug, Clone, PartialEq)]
pub struct Wedge {
    pub cx: f64,
    pub cy: f64,
    /// Outer radius.
    pub r: f64,
    /// Inner radius; 0 for a pie slice.
    pub inner: f64,
    pub start: f64,
    pub end: f64,
    pub fill: String,
    /// The outline (a separator: the surface colour).
    pub stroke: Option<Stroke>,
    pub hatch: Option<Hatch>,
}

impl Wedge {
    /// The point at radius `r` and angle `turn`.
    pub fn point(&self, r: f64, turn: f64) -> (f64, f64) {
        let a = turn * std::f64::consts::TAU;
        (self.cx + r * a.sin(), self.cy - r * a.cos())
    }

    /// True when the slice is the whole disc or ring.
    pub fn is_full(&self) -> bool {
        self.end - self.start >= 1.0 - 1e-9
    }

    /// The outline as exact arcs (a full turn as two half arcs, an arc's end may not be
    /// its start).
    pub fn segs(&self) -> Vec<Seg> {
        let (r, ri) = (self.r, self.inner);
        let arc = |rad: f64, large: bool, sweep: bool, (x, y): (f64, f64)| Seg::Arc { rx: rad, ry: rad, rotation: 0.0, large, sweep, x, y };
        if self.is_full() {
            let (top, bottom) = (self.point(r, 0.0), self.point(r, 0.5));
            let mut segs = vec![Seg::Move(top.0, top.1), arc(r, true, true, bottom), arc(r, true, true, top), Seg::Close];
            if ri > 0.0 {
                // The hole runs the other way, so it stays empty under either fill rule.
                let (top, bottom) = (self.point(ri, 0.0), self.point(ri, 0.5));
                segs.extend([Seg::Move(top.0, top.1), arc(ri, true, false, bottom), arc(ri, true, false, top), Seg::Close]);
            }
            return segs;
        }
        let large = self.end - self.start > 0.5;
        let (s, e) = (self.point(r, self.start), self.point(r, self.end));
        let mut segs = if ri > 0.0 {
            let is = self.point(ri, self.start);
            vec![Seg::Move(is.0, is.1), Seg::Line(s.0, s.1)]
        } else {
            vec![Seg::Move(self.cx, self.cy), Seg::Line(s.0, s.1)]
        };
        segs.push(arc(r, large, true, e));
        if ri > 0.0 {
            let ie = self.point(ri, self.end);
            segs.push(Seg::Line(ie.0, ie.1));
            segs.push(arc(ri, large, false, self.point(ri, self.start)));
        }
        segs.push(Seg::Close);
        segs
    }
}

/// A box with its text inside, drawn as one shape so the text moves with its box (one
/// draw.io cell). The box is filled, or open with a rule along its bottom edge.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub fill: Option<String>,
    /// Uniform corner radius of a filled box.
    pub radius: f64,
    /// A rule along the bottom edge (text standing on a line).
    pub underline: Option<Stroke>,
    /// The text, one item per line, placed in canvas pixels.
    pub lines: Vec<Text>,
}

/// A box that holds other items (a kanban column, a card with its tags): its own box
/// and text as a [`Card`], and `members`, indices into [`Scene::items`] (after the
/// frame's own, kept by [`Shape::translate`] and shifted when the scene is assembled)
/// of the items drawn inside it. draw.io makes it a container cell, a swimlane when
/// `header` is above 0 (the band at its top holding its text), and its members its
/// children, so they move with it.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub card: Card,
    pub header: f64,
    pub members: Vec<usize>,
}

/// A smooth curve joining two items (indices into [`Scene::items`], kept by
/// [`Shape::translate`] and shifted when the scene is assembled). It runs from the
/// first point to the last as draw.io draws `curved=1` through waypoints: a quadratic
/// piece per inner point, each ending halfway to the next.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub from: usize,
    pub to: usize,
    pub points: Vec<(f64, f64)>,
    pub stroke: Stroke,
}

impl Link {
    /// The curve as path segments (quadratics raised to cubics).
    pub fn segs(&self) -> Vec<Seg> {
        let p = &self.points;
        let Some(&(x0, y0)) = p.first() else { return Vec::new() };
        let mut segs = vec![Seg::Move(x0, y0)];
        let mut from = (x0, y0);
        let mut quad = |segs: &mut Vec<Seg>, (cx, cy): (f64, f64), (ex, ey): (f64, f64)| {
            let c1 = (from.0 + 2.0 / 3.0 * (cx - from.0), from.1 + 2.0 / 3.0 * (cy - from.1));
            let c2 = (ex + 2.0 / 3.0 * (cx - ex), ey + 2.0 / 3.0 * (cy - ey));
            segs.push(Seg::Cubic(c1.0, c1.1, c2.0, c2.1, ex, ey));
            from = (ex, ey);
        };
        match p.len() {
            1 => {}
            2 => segs.push(Seg::Line(p[1].0, p[1].1)),
            n => {
                for i in 1..n - 2 {
                    quad(&mut segs, p[i], ((p[i].0 + p[i + 1].0) / 2.0, (p[i].1 + p[i + 1].1) / 2.0));
                }
                quad(&mut segs, p[n - 2], p[n - 1]);
            }
        }
        segs
    }
}

/// A rhombus (a milestone) centred on `(cx, cy)`, `w` wide and `h` tall.
#[derive(Debug, Clone, PartialEq)]
pub struct Diamond {
    pub cx: f64,
    pub cy: f64,
    pub w: f64,
    pub h: f64,
    pub fill: String,
    pub stroke: Option<Stroke>,
}

impl Diamond {
    /// The corners clockwise from the top.
    pub fn corners(&self) -> [(f64, f64); 4] {
        let (hw, hh) = (self.w / 2.0, self.h / 2.0);
        [(self.cx, self.cy - hh), (self.cx + hw, self.cy), (self.cx, self.cy + hh), (self.cx - hw, self.cy)]
    }
}

/// The outline of a point marker that is not a dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Square,
    /// Pointing up.
    Triangle,
    Diamond,
}

/// A point marker filling the box at `(x, y)`, `w` wide and `h` tall: a square, a
/// triangle with its apex at the top's middle, or a diamond with its corners at the
/// sides' middles (draw.io's `rounded=0`, `triangle;direction=north` and `rhombus`).
#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub glyph: Glyph,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// `#rrggbbaa` for transparency.
    pub fill: String,
    pub stroke: Option<Stroke>,
}

impl Marker {
    /// The corners clockwise from the top-left (the square), the apex (the triangle) or
    /// the top (the diamond).
    pub fn corners(&self) -> Vec<(f64, f64)> {
        let (x0, y0, x1, y1, xm, ym) = (self.x, self.y, self.x + self.w, self.y + self.h, self.x + self.w / 2.0, self.y + self.h / 2.0);
        match self.glyph {
            Glyph::Square => vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
            Glyph::Triangle => vec![(xm, y0), (x1, y1), (x0, y1)],
            Glyph::Diamond => vec![(xm, y0), (x1, ym), (xm, y1), (x0, ym)],
        }
    }
}

/// A connector through `points` with a filled head `head` px long at the last point
/// (none when `head` is 0: a plain connector). `from` and `to` are the indices (in
/// [`Scene::items`]) of the marks it joins, so draw.io keeps it attached when a mark
/// moves.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrow {
    pub points: Vec<(f64, f64)>,
    pub stroke: Stroke,
    pub head: f64,
    pub from: Option<usize>,
    pub to: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

/// What a text's `y` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Baseline {
    /// The alphabetic baseline.
    Alphabetic,
    /// The middle of the line box.
    Middle,
    /// The top of the line box.
    Hanging,
}

/// One line of text. `width` and `height` are the estimated line box (characters ×
/// size × the theme's width ratio; size × line height), the same estimate the graph
/// kinds size boxes with.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub x: f64,
    pub y: f64,
    pub text: String,
    pub anchor: Anchor,
    pub baseline: Baseline,
    pub size: f64,
    pub bold: bool,
    pub color: String,
    /// Clockwise, degrees, about `(x, y)`.
    pub rotate: f64,
    pub width: f64,
    pub height: f64,
}

impl Text {
    /// Top of the line box.
    pub fn top(&self) -> f64 {
        match self.baseline {
            Baseline::Alphabetic => self.y - BASELINE * self.height,
            Baseline::Middle => self.y - self.height / 2.0,
            Baseline::Hanging => self.y,
        }
    }

    /// Left of the line box.
    pub fn left(&self) -> f64 {
        match self.anchor {
            Anchor::Start => self.x,
            Anchor::Middle => self.x - self.width / 2.0,
            Anchor::End => self.x - self.width,
        }
    }

    /// The alphabetic baseline's y.
    pub fn baseline_y(&self) -> f64 {
        self.top() + BASELINE * self.height
    }
}

impl Shape {
    /// Box `(x0, y0, x1, y1)` the shape covers (text: its estimated line box, turned
    /// about `(x, y)` when it is).
    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        match self {
            Shape::Rect(r) => (r.x, r.y, r.x + r.w, r.y + r.h),
            Shape::Line(l) => (l.x1.min(l.x2), l.y1.min(l.y2), l.x1.max(l.x2), l.y1.max(l.y2)),
            Shape::Polyline(Polyline { points, .. }) | Shape::Arrow(Arrow { points, .. }) => points.iter().fold((f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), |(a, b, c, d), &(x, y)| (a.min(x), b.min(y), c.max(x), d.max(y))),
            Shape::Path(p) | Shape::Hatched(Hatched { path: p, .. }) => p.bounds().unwrap_or_default(),
            Shape::Circle(c) => (c.cx - c.r, c.cy - c.r, c.cx + c.r, c.cy + c.r),
            // The whole disc: a slice's draw.io cell is the circle's box.
            Shape::Wedge(w) => (w.cx - w.r, w.cy - w.r, w.cx + w.r, w.cy + w.r),
            Shape::Text(t) if t.rotate == 0.0 => (t.left(), t.top(), t.left() + t.width, t.top() + t.height),
            Shape::Text(t) => {
                let (sin, cos) = t.rotate.to_radians().sin_cos();
                let (l, tp) = (t.left() - t.x, t.top() - t.y);
                let turn = |(dx, dy): (f64, f64)| (t.x + dx * cos - dy * sin, t.y + dx * sin + dy * cos);
                let corners = [(l, tp), (l + t.width, tp), (l, tp + t.height), (l + t.width, tp + t.height)].map(turn);
                corners.iter().fold((f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), |(a, b, c, d), &(x, y)| (a.min(x), b.min(y), c.max(x), d.max(y)))
            }
            Shape::Card(c) | Shape::Frame(Frame { card: c, .. }) => (c.x, c.y, c.x + c.w, c.y + c.h),
            Shape::Gradient(g) => (g.x, g.y, g.x + g.w, g.y + g.h),
            Shape::Link(l) => Shape::Polyline(Polyline { points: l.points.clone(), stroke: l.stroke.clone() }).bounds(),
            Shape::Diamond(d) => (d.cx - d.w / 2.0, d.cy - d.h / 2.0, d.cx + d.w / 2.0, d.cy + d.h / 2.0),
            Shape::Marker(m) => (m.x, m.y, m.x + m.w, m.y + m.h),
        }
    }

    /// Moves the shape by `(dx, dy)`.
    pub fn translate(&mut self, dx: f64, dy: f64) {
        match self {
            Shape::Rect(r) => (r.x, r.y) = (r.x + dx, r.y + dy),
            Shape::Line(l) => (l.x1, l.y1, l.x2, l.y2) = (l.x1 + dx, l.y1 + dy, l.x2 + dx, l.y2 + dy),
            Shape::Polyline(Polyline { points, .. }) | Shape::Arrow(Arrow { points, .. }) => points.iter_mut().for_each(|(x, y)| (*x, *y) = (*x + dx, *y + dy)),
            Shape::Path(p) | Shape::Hatched(Hatched { path: p, .. }) => {
                for s in &mut p.segs {
                    match s {
                        Seg::Move(x, y) | Seg::Line(x, y) | Seg::Arc { x, y, .. } => (*x, *y) = (*x + dx, *y + dy),
                        Seg::Cubic(a, b, c, d, x, y) => {
                            (*a, *b, *c, *d, *x, *y) = (*a + dx, *b + dy, *c + dx, *d + dy, *x + dx, *y + dy);
                        }
                        Seg::Close => {}
                    }
                }
            }
            Shape::Circle(c) => (c.cx, c.cy) = (c.cx + dx, c.cy + dy),
            Shape::Wedge(w) => (w.cx, w.cy) = (w.cx + dx, w.cy + dy),
            Shape::Text(t) => (t.x, t.y) = (t.x + dx, t.y + dy),
            Shape::Card(c) | Shape::Frame(Frame { card: c, .. }) => {
                (c.x, c.y) = (c.x + dx, c.y + dy);
                c.lines.iter_mut().for_each(|t| (t.x, t.y) = (t.x + dx, t.y + dy));
            }
            Shape::Link(l) => l.points.iter_mut().for_each(|(x, y)| (*x, *y) = (*x + dx, *y + dy)),
            Shape::Diamond(d) => (d.cx, d.cy) = (d.cx + dx, d.cy + dy),
            Shape::Marker(m) => (m.x, m.y) = (m.x + dx, m.y + dy),
            Shape::Gradient(g) => (g.x, g.y) = (g.x + dx, g.y + dy),
        }
    }
}

/// `color` (`#rgb` or `#rrggbb`) with an opacity, written `#rrggbbaa`; any other
/// colour comes back as it is (opaque).
pub fn with_alpha(color: &str, alpha: f64) -> String {
    let Some(h) = color.strip_prefix('#').filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit())) else { return color.into() };
    let rgb: String = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect(),
        6 => h.into(),
        _ => return color.into(),
    };
    format!("#{rgb}{:02x}", (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// A colour and its opacity: `#rrggbbaa` is `#rrggbb` at `aa / 255`; anything else is
/// itself, opaque (`None`).
pub fn split_alpha(color: &str) -> (&str, Option<f64>) {
    match color.get(..7) {
        Some(rgb) if color.len() == 9 && color.starts_with('#') => (rgb, u8::from_str_radix(&color[7..], 16).ok().map(|a| f64::from(a) / 255.0)),
        _ => (color, None),
    }
}

/// A number for output: at most two decimals, trailing zeros trimmed, never `-0`.
pub fn num(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    let s = format!("{:.2}", r + 0.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_with_at_most_two_decimals() {
        assert_eq!(num(12.0), "12");
        assert_eq!(num(12.345), "12.35");
        assert_eq!(num(-0.001), "0");
        assert_eq!(num(0.5), "0.5");
        assert_eq!(num(-3.10), "-3.1");
    }

    #[test]
    fn an_alpha_rides_on_the_colour() {
        assert_eq!(with_alpha("#257de0", 0.1), "#257de01a");
        assert_eq!(with_alpha("#abc", 1.0), "#aabbccff");
        assert_eq!(with_alpha("steelblue", 0.1), "steelblue");
        assert_eq!(split_alpha("#257de01a"), ("#257de0", Some(26.0 / 255.0)));
        assert_eq!(split_alpha("#257de0"), ("#257de0", None));
    }

    #[test]
    fn a_wedge_runs_clockwise_from_twelve_o_clock() {
        let w = Wedge { cx: 100.0, cy: 100.0, r: 50.0, inner: 0.0, start: 0.0, end: 0.25, fill: "#000".into(), stroke: None, hatch: None };
        let ((x0, y0), (x1, y1)) = (w.point(50.0, 0.0), w.point(50.0, 0.25));
        assert!((x0 - 100.0).abs() < 1e-9 && (y0 - 50.0).abs() < 1e-9, "a turn of 0 is straight up");
        assert!((x1 - 150.0).abs() < 1e-9 && (y1 - 100.0).abs() < 1e-9, "a quarter turn is 3 o'clock");
        assert!(matches!(w.segs()[2], Seg::Arc { large: false, sweep: true, .. }));
        let ring = Wedge { inner: 30.0, start: 0.0, end: 1.0, ..w };
        assert_eq!(ring.segs().iter().filter(|s| matches!(s, Seg::Arc { .. })).count(), 4, "a full ring is two circles of two half arcs");
    }

    #[test]
    fn a_text_box_follows_its_anchor_and_baseline() {
        let t = Text { x: 100.0, y: 50.0, text: "ab".into(), anchor: Anchor::End, baseline: Baseline::Middle, size: 10.0, bold: false, color: "#000".into(), rotate: 0.0, width: 12.0, height: 13.5 };
        assert_eq!(Shape::Text(t.clone()).bounds(), (88.0, 43.25, 100.0, 56.75));
        assert!((t.baseline_y() - (43.25 + BASELINE * 13.5)).abs() < 1e-9);
    }
}
