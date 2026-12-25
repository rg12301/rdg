//! The value axis every chart kind with one shares: a d3-nice'd domain, its ticks, one
//! number format, and (for a vertical axis) the tick labels and title left of the plot.

use rdg_schema::chart::{AxisDef, NumberFormat};

use crate::chrome::Ctx;
use crate::format::Format;
use crate::scale::{Linear, nice, tick_step, ticks};
use crate::scene::{Anchor, BASELINE, Baseline, Item, Line, Role, Shape, Stroke};

pub(crate) struct ValueAxis {
    pub scale: Linear,
    pub ticks: Vec<f64>,
    pub format: Format,
}

impl ValueAxis {
    /// `extent` made round with about `count` ticks (an author's `min` and `max` replace
    /// the round ends, except on a percent axis), mapped onto `range` px.
    pub fn new(extent: (f64, f64), count: f64, def: &AxisDef, percent: bool, range: (f64, f64)) -> Self {
        let (lo, hi) = extent;
        let mut domain = if lo == hi { (0.0, 1.0) } else { nice((lo, hi), count) };
        if !percent {
            domain = (def.min.unwrap_or(domain.0), def.max.unwrap_or(domain.1));
        }
        let ticks = ticks(domain.0, domain.1, count);
        let step = tick_step(domain.0, domain.1, count).abs();
        let format = Format::for_ticks(step, domain.0.abs().max(domain.1.abs()), def.format.unwrap_or(NumberFormat::Auto), percent);
        ValueAxis { scale: Linear { domain, range }, ticks, format }
    }

    /// The line across a vertical plot `width` px wide at value `v`, reaching the tick
    /// length out toward the labels.
    pub fn rule(&self, ctx: &Ctx, v: f64, width: f64, stroke: &Stroke) -> Shape {
        let at = self.scale.map(v);
        Shape::Line(Line { x1: -ctx.theme.chart.axis.tick_length, y1: at, x2: width, y2: at, stroke: stroke.clone() })
    }

    /// Tick `t`'s label left of a vertical plot.
    pub fn left_label(&self, ctx: &Ctx, t: f64) -> Item {
        let ax = &ctx.theme.chart.axis;
        let shape = ctx.text(-ax.tick_length - ax.label_gap, self.scale.map(t), &self.format.format(t), Anchor::End, Baseline::Middle, ax.label_size, false, &ax.label_color);
        Item { role: Role::Axis, series: None, name: None, datum: None, shape }
    }

    /// A vertical axis's title: over the left edge of its label column, reaching right
    /// over the plot, so the gutter is the widest label plus its padding and no wider.
    pub fn left_title(&self, ctx: &Ctx, title: &str) -> Item {
        let ax = &ctx.theme.chart.axis;
        let (gap, lh, title_lh) = (ax.label_gap, ctx.line_height(ax.label_size), ctx.line_height(ax.title_size));
        let top_label = self.ticks.iter().map(|&t| self.scale.map(t) - lh / 2.0).fold(0.0, f64::min);
        let widest = self.ticks.iter().map(|&t| ctx.text_width(&self.format.format(t), ax.label_size)).fold(0.0, f64::max);
        let bottom = top_label - gap;
        let shape = ctx.text(-ax.tick_length - gap - widest, bottom - (1.0 - BASELINE) * title_lh, title, Anchor::Start, Baseline::Alphabetic, ax.title_size, false, &ax.title_color);
        Item { role: Role::Axis, series: None, name: None, datum: None, shape }
    }
}
