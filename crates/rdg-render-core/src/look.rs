//! Applies a [`Theme`] to a diagram: what shape, colours and icon each node gets, how
//! each group and edge is drawn, and what the legend lists. Both render backends read
//! these, so draw.io and SVG can't drift apart on what anything looks like.

use rdg_graph::{CompiledGraph, EdgeData, NodeData};
use rdg_layout::DesignTokens;
use rdg_schema::GroupDef;

use crate::theme::{ResolvedEdge, Theme, hex_rgb, split_alpha};

pub use rdg_layout::marker_shape;

/// Resolves, once and before layout, everything about each node that depends on the
/// theme and changes its geometry: its category, its shape (including whether it is
/// drawn as its logo — an *icon node*), and the icon inside it (its brand mark, else
/// its category glyph). Layout then sizes each box for exactly what will be drawn.
pub fn prepare_graph(theme: &Theme, compiled: &mut CompiledGraph) {
    let mono = theme.icon.style == crate::theme::IconStyleName::Mono;
    let is_sequence = compiled.diagram_type == "sequence";
    // Components become tiles in architecture diagrams only: a flowchart's steps, a
    // state machine's states, tables and classes are boxes with their text inside.
    let tiles = theme.node.style == crate::theme::NodeDrawStyle::Tile && matches!(compiled.diagram_type.as_str(), "architecture" | "graph");
    let idxs: Vec<_> = compiled.graph.node_indices().collect();
    for idx in idxs {
        let nd = &mut compiled.graph[idx];
        let ty = nd.node_type.to_ascii_lowercase();
        let category = theme.category_of(&ty, nd.category.as_deref()).to_string();
        let brand = nd
            .icon
            .clone()
            .filter(|k| !rdg_icons::is_glyph(k) && rdg_icons::icon_document(k, rdg_icons::IconStyle::Color).is_some());
        let display = nd.display.as_deref().map(str::to_ascii_lowercase);
        let shape = if is_sequence && theme.sequence.actor_types.iter().any(|t| t.eq_ignore_ascii_case(&ty)) {
            "actor".to_string()
        } else if let Some(m) = marker_shape(&ty) {
            m.to_string()
        } else {
            let auto_icon = display.is_none()
                && theme.icon.node_types.iter().any(|t| t.eq_ignore_ascii_case(&ty))
                && brand.as_deref().is_some_and(|k| mono || rdg_icons::has_color_logo(k));
            let themed = theme.shapes.get(&ty).cloned().unwrap_or_else(|| "card".to_string());
            if let Some(s) = nd.shape_override.clone() {
                s
            } else if display.as_deref() == Some("icon") || auto_icon {
                "icon".to_string()
            } else if !nd.fields.is_empty() {
                "card".to_string()
            } else if display.as_deref() == Some("tile") || (tiles && display.is_none() && themed != "diamond") {
                "tile".to_string()
            } else {
                themed
            }
        };
        // In a sequence diagram every participant is a card (or an actor figure).
        let shape = if is_sequence && shape != "actor" { "card".to_string() } else { shape };
        let is_box = matches!(shape.as_str(), "card" | "rounded" | "cylinder" | "ellipse" | "diamond");
        if nd.icon.is_none() && ((is_box && theme.icon.category_glyphs && nd.fields.is_empty()) || shape == "icon") {
            nd.icon = Some(theme.category(&category).glyph.clone());
        }
        // A tile's icon is its brand badge; the tile itself shows the category glyph.
        if shape == "tile" && nd.icon.as_deref().is_some_and(|k| rdg_icons::is_glyph(k) || !rdg_icons::has_color_logo(k)) {
            nd.icon = None;
        }
        nd.category = Some(category);
        nd.shape = Some(shape);
    }
}

/// A node's resolved look.
#[derive(Debug, Clone)]
pub struct NodeLook {
    /// `card`, `cylinder`, `ellipse`, `diamond`, `icon`, `tile`, `start`, `end`, `choice`.
    pub shape: String,
    /// The category's glyph key (what a tile shows).
    pub glyph: String,
    /// Font family override for this node's text.
    pub font: Option<String>,
    /// Title font size; detail lines scale with it.
    pub title_size: f64,
    pub detail_size: f64,
    pub fill: String,
    /// 0–1.
    pub fill_opacity: f64,
    pub stroke: String,
    pub stroke_width: f64,
    pub corner_radius: f64,
    pub shadow: bool,
    pub title_color: String,
    pub detail_color: String,
    pub category: String,
}

pub fn node_look(theme: &Theme, nd: &NodeData) -> NodeLook {
    let category = nd.category.clone().unwrap_or_else(|| theme.category_of(&nd.node_type, None).to_string());
    let cat = theme.category(&category);
    let (mut fill, fill_opacity) = split_alpha(&cat.fill);
    // An explicit colour recolours the whole node: its stroke, and its tint at the
    // category's tint strength (so a blue-stroked node isn't filled green).
    let custom = nd.color.clone().filter(|_| theme.custom_colors);
    let stroke = custom.clone().unwrap_or_else(|| cat.stroke.clone());
    if custom.is_some() && fill_opacity < 1.0 {
        fill = split_alpha(&stroke).0;
    }
    let shape = nd.shape.clone().unwrap_or_else(|| "card".into());
    let ink = theme.text.primary.clone();
    let (mut fill, mut fill_opacity, stroke) = match shape.as_str() {
        "start" | "end" => (ink.clone(), 1.0, ink.clone()),
        _ => (fill, fill_opacity, stroke),
    };
    // Per-node appearance overrides (honoured unless the theme is monochrome).
    if let Some(f) = nd.fill.as_ref().filter(|_| theme.custom_colors) {
        let (c, a) = split_alpha(&theme.color_ref(f));
        fill = c;
        fill_opacity = a;
    }
    let title_color = nd.text_color.clone().filter(|_| theme.custom_colors).map(|c| theme.color_ref(&c)).or_else(|| cat.text.clone()).unwrap_or(ink);
    let detail_color = nd.text_color.clone().filter(|_| theme.custom_colors).map(|c| theme.color_ref(&c)).unwrap_or_else(|| theme.node.detail_color.clone());
    let title_size = nd.font_size.unwrap_or(theme.font.node_title_size);
    let detail_size = title_size * theme.font.node_detail_size / theme.font.node_title_size;
    NodeLook {
        shape,
        glyph: cat.glyph.clone(),
        font: nd.font.clone(),
        title_size,
        detail_size,
        fill,
        fill_opacity,
        stroke,
        stroke_width: nd.stroke_width.unwrap_or(theme.node.stroke_width),
        corner_radius: theme.node.corner_radius,
        shadow: theme.node.shadow,
        title_color,
        detail_color,
        category,
    }
}

/// A group container's resolved look.
#[derive(Debug, Clone)]
pub struct GroupLook {
    pub stroke: String,
    pub fill: String,
    pub fill_opacity: f64,
    pub stroke_width: f64,
    pub dash: Option<String>,
    pub corner_radius: f64,
    pub title_color: String,
    pub title_bold: bool,
    pub title: String,
    /// Title font overrides.
    pub font: Option<String>,
    pub title_size: f64,
}

pub fn group_look(theme: &Theme, g: &GroupDef) -> GroupLook {
    let cat = theme.category(g.category.as_deref().unwrap_or(&theme.group.default_category));
    let custom = theme.custom_colors;
    let stroke = g.color.clone().filter(|_| custom).map(|c| theme.color_ref(&c)).unwrap_or_else(|| cat.stroke.clone());
    let title = if theme.group.title_uppercase { g.label.to_uppercase() } else { g.label.clone() };
    let (fill, fill_opacity) = match g.fill.as_ref().filter(|_| custom) {
        Some(f) => split_alpha(&theme.color_ref(f)),
        None => (split_alpha(&stroke).0, theme.group.fill_opacity),
    };
    let dash = match g.line_style.as_deref().map(str::to_ascii_lowercase).as_deref() {
        Some("solid") => None,
        Some("dashed") => Some("6 4".to_string()),
        Some("dotted") => Some("2 3".to_string()),
        _ => theme.group.dash.clone(),
    };
    GroupLook {
        fill,
        title_color: g.text_color.clone().filter(|_| custom).map(|c| theme.color_ref(&c)).or_else(|| cat.text.clone()).unwrap_or_else(|| stroke.clone()),
        stroke,
        fill_opacity,
        stroke_width: g.stroke_width.unwrap_or(theme.group.stroke_width),
        dash,
        corner_radius: theme.group.corner_radius,
        title_bold: theme.group.title_bold,
        title,
        font: g.font.clone(),
        title_size: g.font_size.unwrap_or(theme.font.group_title_size),
    }
}

/// An edge's final look: its style from the theme, then its own overrides.
pub fn edge_look(theme: &Theme, ed: &EdgeData) -> ResolvedEdge {
    let mut e = theme.edge_look(ed.edge_style.as_deref());
    if let Some(c) = ed.color.as_ref().filter(|_| theme.custom_colors) {
        e.color = theme.color_ref(c);
    }
    if let Some(w) = ed.width {
        e.width = w;
    }
    match ed.line_style.as_deref().map(str::to_ascii_lowercase).as_deref() {
        Some("dashed") => e.dash = Some("6 4".into()),
        Some("dotted") => e.dash = Some("2 3".into()),
        Some("solid") => e.dash = None,
        _ => {}
    }
    if let Some(h) = &ed.head {
        e.head = h.clone();
    }
    if let Some(t) = &ed.tail {
        e.tail = Some(t.clone());
    }
    if let Some(c) = ed.label_color.as_ref().filter(|_| theme.custom_colors) {
        e.label_color = Some(theme.color_ref(c));
    }
    e.font = ed.font.clone();
    if let Some(s) = ed.font_size {
        e.label_size = s;
    }
    e
}

/// The colour of a sequence message's label (docs section 93). A message drawn in one of
/// the theme's plain greys (the edge colour, or the reply style's quieter one) is
/// labelled in `edge_label.color`: the label is what the diagram says, and the thin
/// line's grey is too faint for 10 px text. A message with a colour of its own (a
/// style's or a category's) keeps its hue on its label when `use_edge_color` is on,
/// darkened or lightened just enough to read against the label background (section 94).
pub fn message_label_color(theme: &Theme, look: &ResolvedEdge) -> String {
    let plain = look.color == theme.edge.color || look.color == theme.edge_look(Some("reply")).color;
    if theme.edge_label.use_edge_color && !plain {
        readable_on(&look.color, &theme.edge_label.background)
    } else {
        theme.edge_label.color.clone()
    }
}

/// The colour of a non-sequence edge's label text (docs section 99). An explicit
/// `label_color` is the author's own and is returned as written; otherwise the edge
/// colour (when `use_edge_color`) or `edge_label.color`, darkened or lightened just
/// enough to read against the label background. The line and its leader keep the
/// unadjusted colour.
pub fn edge_label_color(theme: &Theme, look: &ResolvedEdge) -> String {
    if let Some(c) = &look.label_color {
        return c.clone();
    }
    let base = if theme.edge_label.use_edge_color { &look.color } else { &theme.edge_label.color };
    readable_on(base, &theme.edge_label.background)
}

/// WCAG AA contrast for normal-size text.
const MIN_CONTRAST: f64 = 4.5;

/// `fg` as written when it reaches [`MIN_CONTRAST`] against `bg`; otherwise `fg` mixed
/// toward black (on a light `bg`) or white (on a dark one) by the least amount that
/// does. A colour that is not `#rrggbb` is returned as written.
fn readable_on(fg: &str, bg: &str) -> String {
    let (Some(f), Some(b)) = (hex_rgb(fg), hex_rgb(bg)) else { return fg.to_string() };
    let lb = luminance(b);
    let contrast = |c: [f64; 3]| {
        let lc = luminance(c);
        (lc.max(lb) + 0.05) / (lc.min(lb) + 0.05)
    };
    if contrast(f) >= MIN_CONTRAST {
        return fg.to_string();
    }
    // Black and white tie at luminance 0.179; the far end always reaches 4.58:1.
    let end = if lb > 0.179 { 0.0 } else { 255.0 };
    let mix = |t: f64| f.map(|v| (v + (end - v) * t).round());
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if contrast(mix(mid)) >= MIN_CONTRAST { hi = mid } else { lo = mid }
    }
    let [r, g, bl] = mix(hi).map(|v| v as u8);
    format!("#{r:02x}{g:02x}{bl:02x}")
}

/// WCAG 2 relative luminance of 0–255 sRGB channels.
pub(crate) fn luminance(c: [f64; 3]) -> f64 {
    let lin = |v: f64| {
        let s = v / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// One legend entry.
#[derive(Debug, Clone)]
pub enum LegendItem {
    Category {
        /// The category name the row stands for (see [`legend_category`]).
        key: String,
        label: String,
        fill: String,
        fill_opacity: f64,
        stroke: String,
        glyph: String,
        /// The swatch is a solid tile in the category colour (the diagram draws tiles),
        /// not a tinted box with a coloured border.
        solid: bool,
    },
    /// An arrow style's row; arrows whose style has this legend label share it (see
    /// [`legend_style`]).
    Edge { label: String, look: ResolvedEdge },
}

/// Whether to draw a legend: the diagram's `legend:` wins over the theme's default.
pub fn legend_enabled(theme: &Theme, compiled: &CompiledGraph) -> bool {
    // Explicit `legend:` wins; otherwise the theme's default, when there are at least two
    // meanings to explain (a single colour needs no key).
    compiled.legend.unwrap_or_else(|| theme.legend.enabled && legend_items(theme, compiled).len() >= 2)
}

/// Legend entries: every category used by a node, then every labelled edge style used,
/// in order of first appearance.
pub fn legend_items(theme: &Theme, compiled: &CompiledGraph) -> Vec<LegendItem> {
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for idx in compiled.graph.node_indices() {
        let nd = &compiled.graph[idx];
        let Some(c) = legend_category(theme, nd) else { continue };
        if seen.contains(&c) {
            continue;
        }
        seen.push(c.clone());
        let cat = theme.category(&c);
        let (fill, fill_opacity) = split_alpha(&cat.fill);
        out.push(LegendItem::Category {
            key: c,
            label: cat.label.clone(),
            fill,
            fill_opacity,
            stroke: cat.stroke.clone(),
            glyph: cat.glyph.clone(),
            solid: nd.shape.as_deref() == Some("tile"),
        });
    }
    let mut seen_edges: Vec<String> = Vec::new();
    for &e in &compiled.edge_order {
        let Some(ed) = compiled.graph.edge_weight(e) else { continue };
        let Some(label) = legend_style(theme, ed) else { continue };
        if seen_edges.contains(&label) {
            continue;
        }
        seen_edges.push(label.clone());
        let style = ed.edge_style.as_deref().map(str::to_ascii_lowercase);
        out.push(LegendItem::Edge { label, look: theme.edge_look(style.as_deref()) });
    }
    out
}

/// The legend row a node counts under: its category, when the node is one of the
/// colours on the page (a box, not a logo or a marker, not wearing a custom `color:`).
pub fn legend_category(theme: &Theme, nd: &NodeData) -> Option<String> {
    let coloured = matches!(nd.shape.as_deref(), Some("card" | "rounded" | "cylinder" | "ellipse" | "diamond" | "actor" | "tile") | None);
    if marker_shape(&nd.node_type).is_some() || !coloured || (theme.custom_colors && (nd.color.is_some() || nd.fill.is_some())) {
        return None;
    }
    Some(nd.category.clone().unwrap_or_else(|| theme.category_of(&nd.node_type, None).to_string()))
}

/// The legend row an arrow counts under: its style's legend label, when it has one.
pub fn legend_style(theme: &Theme, ed: &EdgeData) -> Option<String> {
    let style = ed.edge_style.as_deref()?.to_ascii_lowercase();
    theme.edge_styles.get(&style).and_then(|l| l.label.clone())
}

/// Legend block size `(width, height)` for `items`, laid out as one row that wraps at
/// `max_width`.
pub fn legend_size(items: &[LegendItem], theme: &Theme, tokens: &DesignTokens, max_width: f64) -> (f64, f64) {
    let rows = legend_rows(items, theme, tokens, max_width);
    let row_h = theme.font.edge_label_size * 1.35 + 10.0;
    let w = rows.iter().map(|r| legend_row_width(r, tokens)).fold(legend_heading_width(theme), f64::max);
    let heading = theme.font.group_title_size * 1.35 + 6.0;
    (w, heading + rows.len() as f64 * row_h)
}

/// Space after each legend item, before the next one on its row, in design units.
const LEGEND_ITEM_GAP: f64 = 2.5;

/// Drawn width of a legend row (its items, without the gap after the last one).
pub fn legend_row_width(row: &[(&LegendItem, f64)], tokens: &DesignTokens) -> f64 {
    (row.iter().map(|(_, w)| *w).sum::<f64>() - tokens.px(LEGEND_ITEM_GAP)).max(0.0)
}

/// Drawn width of the legend's "Legend" heading.
pub fn legend_heading_width(theme: &Theme) -> f64 {
    "Legend".len() as f64 * theme.font.group_title_size * theme.font.char_width_ratio
}

/// Legend items grouped into rows, each with its drawn width.
pub fn legend_rows<'a>(items: &'a [LegendItem], theme: &Theme, tokens: &DesignTokens, max_width: f64) -> Vec<Vec<(&'a LegendItem, f64)>> {
    let cw = theme.font.edge_label_size * theme.font.char_width_ratio;
    let mut rows: Vec<Vec<(&LegendItem, f64)>> = vec![Vec::new()];
    let mut x = 0.0;
    for it in items {
        let label = match it {
            LegendItem::Category { label, .. } | LegendItem::Edge { label, .. } => label,
        };
        let w = 30.0 + label.chars().count() as f64 * cw + tokens.px(LEGEND_ITEM_GAP);
        if x + w > max_width && !rows.last().unwrap().is_empty() {
            rows.push(Vec::new());
            x = 0.0;
        }
        rows.last_mut().unwrap().push((it, w));
        x += w;
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_colour_too_faint_for_its_background_is_darkened_to_aa() {
        let bg = hex_rgb("#f7f8fa").unwrap();
        let out = readable_on("#ea580c", "#f7f8fa");
        let c = hex_rgb(&out).unwrap();
        let (lc, lb) = (luminance(c), luminance(bg));
        assert!((lb + 0.05) / (lc + 0.05) >= MIN_CONTRAST, "{out}");
        assert!(c[0] > c[1] && c[1] > c[2], "{out} is no longer orange");
        assert_eq!(readable_on("#fb923c", "#020617"), "#fb923c", "a passing colour is unchanged");
        assert_eq!(readable_on("red", "#f7f8fa"), "red");
    }

    #[test]
    fn an_edge_label_reaches_aa_unless_the_author_chose_its_colour() {
        let light = Theme::builtin("light").unwrap();
        let plain = light.edge_look(None);
        let out = edge_label_color(&light, &plain);
        let (lc, lb) = (luminance(hex_rgb(&out).unwrap()), luminance(hex_rgb(&light.edge_label.background).unwrap()));
        assert!((lb + 0.05) / (lc + 0.05) >= MIN_CONTRAST, "{} became {out}", plain.color);
        let own = ResolvedEdge { label_color: Some("#9aa3b2".into()), ..plain.clone() };
        assert_eq!(edge_label_color(&light, &own), "#9aa3b2", "an explicit label_color is the author's");
        let dark_text = ResolvedEdge { color: "#1e293b".into(), ..plain };
        assert_eq!(edge_label_color(&light, &dark_text), "#1e293b", "a colour that passes is unchanged");
    }
}
