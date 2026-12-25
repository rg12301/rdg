//! What lies under a line or a label: the canvas and the theme's own tints, which the
//! theme's colours are chosen for, or a group's `fill:` of the author's own, which they
//! are not. Both render backends ask here, so they colour alike (docs sections 417, 423).

use std::collections::HashMap;

use petgraph::stable_graph::EdgeIndex;
use rdg_graph::{CompiledGraph, EdgeData};
use rdg_layout::groups::Rect;
use rdg_layout::{DesignTokens, LayoutResult, SequenceLayoutInfo, SequenceMessageLayout};

use crate::look::{contrast, edge_look, group_surfaces, message_label_color, readable_on, rgb};
use crate::routing::EdgeRoutingPlan;
use crate::theme::{ResolvedEdge, Theme};

type Pt = (f64, f64);

/// WCAG contrast for a line or a mark, where the theme itself reaches it on its canvas.
const MIN_LINE_CONTRAST: f64 = 3.0;

/// The group boxes of a diagram, outer first, each with the solid colour it shows and
/// whether an author's `fill:` is in it; `None` where that is the canvas colour.
pub struct Fills(Vec<(Rect, Option<(String, bool)>)>);

impl Fills {
    pub fn new(theme: &Theme, compiled: &CompiledGraph, rects: &[Option<Rect>]) -> Self {
        let canvas = rgb(&theme.canvas.background);
        let shown: Vec<_> = group_surfaces(theme, compiled).into_iter().map(|s| s.filter(|(c, authored)| *authored || rgb(c) != canvas)).collect();
        Self(compiled.group_tree.outer_first().into_iter().filter_map(|g| rects[g].map(|r| (r, shown[g].clone()))).collect())
    }

    /// [`Fills::new`] for a sequence diagram's participant groups.
    pub fn for_sequence(theme: &Theme, compiled: &CompiledGraph, seq: &SequenceLayoutInfo) -> Self {
        let mut rects = vec![None; compiled.groups.len()];
        for g in &seq.groups {
            rects[g.group] = Some((g.x, g.y, g.w, g.h));
        }
        Self::new(theme, compiled, &rects)
    }

    /// The colour of the innermost group at a point, and whether an author's fill is in it.
    fn surface(&self, (x, y): Pt) -> Option<&(String, bool)> {
        let inner = self.0.iter().rev().find(|((gx, gy, gw, gh), _)| x >= *gx && x <= gx + gw && y >= *gy && y <= gy + gh);
        inner.and_then(|(_, shown)| shown.as_ref())
    }

    /// The author's fill at a point, as it shows there; `None` on the canvas or a tint.
    pub fn at(&self, p: Pt) -> Option<&str> {
        self.surface(p).filter(|(_, authored)| *authored).map(|(c, _)| c.as_str())
    }

    /// The plate of a label centred at a point: the colour its group shows there, a tint
    /// or an author's fill, else the theme's.
    pub fn plate<'a>(&'a self, theme: &'a Theme, centre: Pt) -> &'a str {
        self.surface(centre).map_or(&theme.edge_label.background, |(c, _)| c)
    }

    /// The surfaces `line` runs over, each once.
    fn under<'a>(&'a self, line: &[Pt], out: &mut Vec<Option<&'a str>>) {
        for w in line.windows(2) {
            let ((ax, ay), (bx, by)) = (w[0], w[1]);
            let mut cuts = vec![0.0, 1.0];
            for ((x, y, gw, gh), _) in &self.0 {
                cuts.extend([(x - ax) / (bx - ax), (x + gw - ax) / (bx - ax), (y - ay) / (by - ay), (y + gh - ay) / (by - ay)].into_iter().filter(|t| *t > 0.0 && *t < 1.0));
            }
            cuts.sort_by(f64::total_cmp);
            for c in cuts.windows(2).filter(|c| c[1] > c[0]) {
                let t = (c[0] + c[1]) / 2.0;
                let s = self.at((ax + (bx - ax) * t, ay + (by - ay) * t));
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
    }

    /// The theme's colour for a line drawn along `lines`, in one colour that reads on every
    /// surface it runs over: as well as it does on the canvas, or 3:1 where that is less.
    /// It is mixed toward black or white, so it keeps its hue, by the least that does; where
    /// nothing does, to the colour whose worst surface is best. A line that meets no
    /// author's fill is returned as it is.
    pub fn line_color(&self, theme: &Theme, color: &str, lines: &[&[Pt]]) -> String {
        let mut under = Vec::new();
        lines.iter().for_each(|l| self.under(l, &mut under));
        let (Some(own), Some(canvas)) = (rgb(color), rgb(&theme.canvas.background)) else { return color.to_string() };
        if under.iter().all(Option::is_none) {
            return color.to_string();
        }
        let under: Vec<[f64; 3]> = under.into_iter().map(|s| s.and_then(rgb).unwrap_or(canvas)).collect();
        let worst = |c: [f64; 3]| under.iter().map(|&s| contrast(c, s)).fold(f64::INFINITY, f64::min);
        let floor = contrast(own, canvas).min(MIN_LINE_CONTRAST);
        if worst(own) >= floor {
            return color.to_string();
        }
        let mut best = (worst(own), own);
        for step in 1..=100 {
            for end in [0.0, 255.0] {
                let c = own.map(|v| (v + (end - v) * f64::from(step) / 100.0).round());
                if worst(c) > best.0 {
                    best = (worst(c), c);
                }
            }
            if best.0 >= floor {
                break;
            }
        }
        let [r, g, b] = best.1.map(|v| v as u8);
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// Every edge's look, its line recoloured for the fills it runs over. The arrows of a
    /// bundle share a stretch, so they are coloured as one line. An edge `color:` of the
    /// author's own stays as written.
    pub fn edge_looks(&self, theme: &Theme, compiled: &CompiledGraph, layout: &LayoutResult, plans: &HashMap<EdgeIndex, EdgeRoutingPlan>, tokens: &DesignTokens) -> HashMap<EdgeIndex, ResolvedEdge> {
        let mut looks: HashMap<EdgeIndex, ResolvedEdge> = compiled.graph.edge_indices().map(|e| (e, edge_look(theme, &compiled.graph[e]))).collect();
        if !self.0.iter().any(|(_, shown)| shown.as_ref().is_some_and(|(_, authored)| *authored)) {
            return looks;
        }
        let lines: Vec<(EdgeIndex, Vec<Pt>)> =
            compiled.graph.edge_indices().filter_map(|e| crate::annotate::edge_polyline(compiled, layout, e, plans.get(&e), tokens).map(|l| (e, l))).collect();
        let mut bundle: Vec<usize> = (0..lines.len()).collect();
        for (i, (e, _)) in lines.iter().enumerate() {
            for q in plans.get(e).into_iter().flat_map(|p| [p.start, p.junction]).flatten() {
                for (k, (_, other)) in lines.iter().enumerate().filter(|(k, _)| *k != i) {
                    let ends_there = [other.first(), other.last()].into_iter().flatten().any(|p| (p.0 - q.0).abs() < 0.5 && (p.1 - q.1).abs() < 0.5);
                    if ends_there || crate::trunk::arc_on_path(other, q).is_some() {
                        let (from, to) = (bundle[k], bundle[i]);
                        bundle.iter_mut().filter(|b| **b == from).for_each(|b| *b = to);
                    }
                }
            }
        }
        for (i, (e, _)) in lines.iter().enumerate() {
            if compiled.graph[*e].color.is_some() && theme.custom_colors {
                continue;
            }
            let shared: Vec<&[Pt]> = lines.iter().zip(&bundle).filter(|(_, b)| **b == bundle[i]).map(|((_, l), _)| l.as_slice()).collect();
            if let Some(look) = looks.get_mut(e) {
                look.color = self.line_color(theme, &look.color, &shared);
            }
        }
        looks
    }

    /// A sequence message's look, and its label's plate and ink.
    pub fn message(&self, theme: &Theme, ed: &EdgeData, msg: &SequenceMessageLayout, tokens: &DesignTokens) -> (ResolvedEdge, String, String) {
        let mut look = edge_look(theme, ed);
        let right = msg.from_x.max(msg.to_x) + msg.loop_w;
        let (line, label) = if msg.is_self_call {
            let low = msg.y + msg.loop_h;
            (vec![(msg.from_x, msg.y), (right, msg.y), (right, low), (msg.to_x, low)], (right + tokens.px(0.75), msg.y + msg.loop_h / 2.0))
        } else {
            (vec![(msg.from_x, msg.y), (msg.to_x, msg.y)], (msg.label_x, msg.y - tokens.px(0.5) - tokens.line_height(theme.font.edge_label_size) / 2.0))
        };
        let plate = self.plate(theme, label).to_string();
        let ink = message_label_color(theme, &look, &plate);
        if ed.color.is_none() || !theme.custom_colors {
            look.color = self.line_color(theme, &look.color, &[&line]);
        }
        (look, plate, ink)
    }

    /// The plate and ink of a fragment guard centred at a point.
    pub fn guard(&self, theme: &Theme, centre: Pt) -> (String, String) {
        let ink = &theme.sequence.fragment.guard_color;
        match self.surface(centre) {
            Some((shown, _)) => (shown.clone(), readable_on(ink, shown)),
            None => (theme.edge_label.background.clone(), ink.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_over_an_authors_fill_reads_on_every_surface_it_crosses() {
        let ratio = |a: &str, b: &str| contrast(rgb(a).unwrap(), rgb(b).unwrap());
        let theme = Theme::builtin("dark").unwrap();
        let canvas = &theme.canvas.background;
        let fills = Fills(vec![((0.0, 0.0, 100.0, 100.0), Some(("#eef2ff".into(), true))), ((20.0, 20.0, 20.0, 20.0), Some(("#1e293b".into(), true)))]);
        let orange = "#fb923c";
        assert_eq!(fills.line_color(&theme, orange, &[&[(150.0, 0.0), (150.0, 90.0)]]), orange, "past the fill");
        let out = fills.line_color(&theme, orange, &[&[(50.0, 50.0), (150.0, 50.0)]]);
        assert!(ratio(&out, "#eef2ff") >= 3.0 && ratio(&out, canvas) >= 3.0, "{out}");
        let c = rgb(&out).unwrap();
        assert!(c[0] > c[1] && c[1] > c[2], "{out} is no longer orange");
        assert_eq!(fills.line_color(&theme, orange, &[&[(25.0, 30.0), (35.0, 30.0)]]), orange, "within the inner, dark fill it reads as it is");
        // A bundle's member past the fill takes the colour of the one over it.
        assert_eq!(fills.line_color(&theme, orange, &[&[(150.0, 0.0), (150.0, 90.0)], &[(50.0, 50.0), (150.0, 50.0)]]), out);
    }

    #[test]
    fn the_arrows_of_a_bundle_keep_one_colour_when_one_of_them_meets_a_fill() {
        let yaml = "nodes: [{id: hub, label: Hub, type: service}, {id: a, label: A, type: service}, {id: b, label: B, type: service}, {id: c, label: C, type: service}, {id: d, label: D, type: service}]\n\
                    edges: [{from: hub, to: a, edge_style: async}, {from: hub, to: b, edge_style: async}, {from: hub, to: c, edge_style: async}, {from: hub, to: d, edge_style: async}]\n\
                    groups: [{id: g, label: All, nodes: [a, b, c, d]}, {id: p, label: P, parent: g, nodes: [a], fill: '#eef2ff'}]\n";
        let theme = Theme::builtin("dark").unwrap();
        let mut tokens = DesignTokens::default();
        theme.apply_to_tokens(&mut tokens);
        let mut compiled = rdg_graph::build_graph(&rdg_schema::DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        crate::look::prepare_graph(&theme, &mut compiled);
        let config = rdg_layout::LayoutConfig { tokens, ..Default::default() };
        let decision = rdg_dispatch::dispatch(&rdg_dispatch::analyze(&compiled, &tokens), &tokens);
        let r = crate::review::compute_reviewed_layout(&compiled, &config, tokens.max_review_passes, &decision).unwrap();
        assert!(r.edge_plans.values().any(|p| p.start.is_some()), "the arrows share a trunk");
        let fills = Fills::new(&theme, &compiled, &rdg_layout::groups::group_rects(&compiled, &r.layout, &tokens));
        let looks = fills.edge_looks(&theme, &compiled, &r.layout, &r.edge_plans, &tokens);
        let colours: std::collections::HashSet<&str> = looks.values().map(|l| l.color.as_str()).collect();
        assert_eq!(colours.len(), 1, "{colours:?}");
        assert!(!colours.contains(theme.edge_look(Some("async")).color.as_str()), "{colours:?}");
    }
}
