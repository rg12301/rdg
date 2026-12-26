//! Applies a [`Theme`] to a diagram: what shape, colours and icon each node gets, how
//! each group and edge is drawn, and what the legend lists. Both render backends read
//! these, so draw.io and SVG can't drift apart on what anything looks like.

use rdg_graph::{CompiledGraph, EdgeData, NodeData};
use rdg_layout::DesignTokens;
use rdg_schema::GroupDef;

use crate::theme::{ResolvedEdge, Theme, hex_rgb, split_alpha, tint_over};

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
        // A box whose glyph says nothing (the default category's) shows no glyph before its text.
        let glyph_tells = !says_nothing(theme, node_glyph(theme, &ty, &category));
        if nd.icon.is_none() && ((is_box && theme.icon.category_glyphs && nd.fields.is_empty() && glyph_tells) || shape == "icon") {
            nd.icon = Some(node_glyph(theme, &ty, &category).to_string());
        }
        // A tile's icon is its brand badge; the tile itself shows the node's glyph.
        if shape == "tile" && nd.icon.as_deref().is_some_and(|k| rdg_icons::is_glyph(k) || !rdg_icons::has_color_logo(k)) {
            nd.icon = None;
        }
        nd.category = Some(category);
        nd.shape = Some(shape);
    }
    // How far each end's marker reaches along the line (the SVG draws a diamond two
    // heads long and a crow's foot with a ring up to 2.8).
    let reach = |kind: Option<&str>| match kind.map(str::to_ascii_lowercase).as_deref() {
        None | Some("none" | "") => 0.0,
        Some(k) if k.starts_with("diamond") => 2.0 * theme.edge.head_size,
        Some(k) if k.starts_with("er") => 2.8 * theme.edge.head_size,
        Some(_) => theme.edge.head_size,
    };
    let edges: Vec<_> = compiled.graph.edge_indices().collect();
    for e in edges {
        let look = edge_look(theme, &compiled.graph[e]);
        compiled.graph[e].end_marks = [reach(look.tail.as_deref()), reach(Some(&look.head))];
    }
}

/// The glyph a node of type `ty` in `category` shows: its category's, except for the
/// types a reader must tell apart inside one category — a person from a web app, a load
/// balancer from a CDN — which carry their own.
fn node_glyph<'a>(theme: &'a Theme, ty: &str, category: &str) -> &'a str {
    match ty.to_ascii_lowercase().as_str() {
        "user" | "person" | "actor" => "glyph-user",
        "load_balancer" | "lb" => "glyph-lb",
        "cdn" => "glyph-cdn",
        "dns" => "glyph-dns",
        "nat" => "glyph-nat",
        _ => &theme.category(category).glyph,
    }
}

/// Whether glyph `g` says nothing about what a node is: the default category's glyph,
/// which every node without a category of its own would show.
fn says_nothing(theme: &Theme, g: &str) -> bool {
    g == theme.category(&theme.default_category).glyph
}

/// A node's resolved look.
#[derive(Debug, Clone)]
pub struct NodeLook {
    /// `card`, `cylinder`, `ellipse`, `diamond`, `icon`, `tile`, `start`, `end`, `choice`.
    pub shape: String,
    /// The node's glyph key (what a tile shows): its category's, or its type's own (a
    /// person, a load balancer).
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
    /// What the node's own box shows as: its fill over the canvas, or over the author's
    /// fill it stands on.
    pub surface: String,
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
        "start" | "end" | "bar" | "junction" | "history" | "deep_history" | "terminate" => (ink.clone(), 1.0, ink.clone()),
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
        glyph: node_glyph(theme, &nd.node_type, &category).to_string(),
        font: nd.font.clone(),
        title_size,
        detail_size,
        surface: tint_over(&fill, fill_opacity, &theme.canvas.background),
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
        title_color: g.text_color.clone().filter(|_| custom).map(|c| theme.color_ref(&c)).or_else(|| cat.text.clone()).unwrap_or_else(|| theme.group.title_color.clone()),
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

/// WCAG AA contrast for small text.
const MIN_CONTRAST: f64 = 4.5;

/// WCAG contrast for a picture beside text.
const MIN_MARK_CONTRAST: f64 = 3.0;

/// How strongly a table's or class's inner rules show its outline's colour.
pub const FIELD_RULE_OPACITY: f64 = 0.4;

/// What lies under text drawn straight on each group (its title, and the captions of
/// nodes drawn without a card of their own): the group's paint over its parents' over
/// the canvas. `Some` only where an author's `fill:` is in that stack; on the theme's
/// own tints `group.title_color` and the theme's inks already read (docs section 125).
pub fn fill_backdrops(theme: &Theme, compiled: &CompiledGraph) -> Vec<Option<String>> {
    group_surfaces(theme, compiled).into_iter().map(|s| s.filter(|&(_, authored)| authored).map(|(c, _)| c)).collect()
}

/// The solid colour each group shows as, and whether an author's `fill:` is part of it.
pub(crate) fn group_surfaces(theme: &Theme, compiled: &CompiledGraph) -> Vec<Option<(String, bool)>> {
    let mut under: Vec<Option<([f64; 3], bool)>> = vec![None; compiled.groups.len()];
    for gi in compiled.group_tree.outer_first() {
        let g = &compiled.groups[gi];
        let below = match compiled.group_tree.parent[gi] {
            Some(p) => under[p],
            None => rgb(&theme.canvas.background).map(|c| (c, false)),
        };
        let look = group_look(theme, g);
        let authored = g.fill.is_some() && theme.custom_colors;
        under[gi] = below.zip(rgb(&look.fill)).map(|((b, any), f)| (std::array::from_fn(|i| b[i] + (f[i] - b[i]) * look.fill_opacity), any || authored));
    }
    under.into_iter().map(|u| u.map(|(c, authored)| (format!("#{:02x}{:02x}{:02x}", c[0].round() as u8, c[1].round() as u8, c[2].round() as u8), authored))).collect()
}

impl GroupLook {
    /// The title on an author's `fill:` (`backdrop`, from [`fill_backdrops`]) in an ink
    /// that reads on it (docs section 127); an author's `text_color` stays as written.
    pub fn on_fill(mut self, theme: &Theme, g: &GroupDef, backdrop: Option<&str>) -> Self {
        if let Some(bg) = backdrop.filter(|_| g.text_color.is_none() || !theme.custom_colors) {
            self.title_color = ink_on(theme, &self.title_color, bg);
        }
        self
    }
}

impl NodeLook {
    /// A node drawn without a card of its own (a tile, a logo, a flowchart marker, a
    /// bar) sets its caption on the canvas, which inside a group is the group's paint:
    /// on an author's `fill:` (`backdrop`) its caption and detail lines take an ink that
    /// reads there (docs section 127), and so does a mark drawn in ink. A card's text
    /// stands on the card: on its own `fill:`, or its tint over the group's (section 417).
    /// An author's `text_color` stays as written.
    pub fn on_fill(mut self, theme: &Theme, nd: &NodeData, tokens: &DesignTokens, backdrop: Option<&str>) -> Self {
        let on_canvas = rdg_layout::caption_mark(nd, tokens).is_some() || matches!(self.shape.as_str(), "bar" | "actor");
        let own_fill = nd.fill.is_some() && theme.custom_colors;
        if let Some(bg) = backdrop {
            self.surface = tint_over(&self.fill, self.fill_opacity, bg);
        }
        let under = if on_canvas {
            backdrop.map(str::to_string)
        } else if own_fill || backdrop.is_some() {
            Some(self.surface.clone())
        } else {
            None
        };
        if let Some(bg) = under.filter(|_| nd.text_color.is_none() || !theme.custom_colors) {
            self.title_color = ink_on(theme, &self.title_color, &bg);
            self.detail_color = ink_on(theme, &self.detail_color, &bg);
        }
        // A history mark keeps its ink: it stands on a disc of the canvas colour.
        if let Some(bg) = backdrop.filter(|_| matches!(self.shape.as_str(), "start" | "end" | "bar" | "junction" | "terminate")) {
            self.stroke = ink_on(theme, &self.stroke, bg);
            if !own_fill {
                self.fill = ink_on(theme, &self.fill, bg);
            }
        }
        // The outline of a table or a class box is what says where the box is (docs section
        // 434). An author's `color:` stays as written.
        let field_card = self.shape == "card" && (!nd.fields.is_empty() || rdg_layout::is_classifier(&nd.node_type));
        if field_card && (nd.color.is_none() || !theme.custom_colors) {
            let around = backdrop.unwrap_or(&theme.canvas.background);
            let under: Vec<_> = [around, self.surface.as_str()].into_iter().filter_map(rgb).collect();
            self.stroke = clear_of(&self.stroke, &under, MIN_MARK_CONTRAST);
        }
        self
    }

    /// A key field's name: the outline's hue, in the nearest step that reads on the card.
    pub fn key_color(&self) -> String {
        readable_on(&self.stroke, &self.surface)
    }

    /// The solid colour a table's or class's inner rules show on the card.
    pub fn field_rule_color(&self) -> String {
        tint_over(&self.stroke, FIELD_RULE_OPACITY, &self.surface)
    }

    /// How the icon beside a card's title is drawn, and the plate under it if it needs one
    /// (docs section 420). A one-colour mark takes the title's ink where the theme's logos
    /// need a plate, or where its own colour fails on the card, and never has a plate. A
    /// logo keeps its colours, on the theme's plate when one of them fails on the card.
    pub fn card_icon<'a>(&'a self, theme: &'a Theme, key: &str) -> (rdg_icons::IconStyle<'a>, Option<&'a str>) {
        use rdg_icons::IconStyle;
        let plate = theme.icon.backdrop.as_deref();
        let reads = |c: &str| rgb(c).zip(rgb(&self.surface)).is_some_and(|(a, b)| contrast(a, b) >= MIN_MARK_CONTRAST);
        match theme.icon_style() {
            IconStyle::Mono(ink) => (IconStyle::Mono(ink), None),
            IconStyle::Color => match rdg_icons::one_colour(key) {
                Some(own) if plate.is_none() && reads(own) => (IconStyle::Color, None),
                Some(_) => (IconStyle::Mono(&self.title_color), None),
                None => (IconStyle::Color, plate.filter(|_| !rdg_icons::icon_colours(key).iter().all(|c| reads(c)))),
            },
        }
    }
}

/// `default` when it reads at least 4.5:1 on `backdrop` (or either is no `#rrggbb`);
/// else whichever of the theme's two inks, its text colour and its canvas colour (the
/// ink a tile's glyph takes on its colour), reads better there; and should neither
/// reach 4.5:1 (a mid-tone fill), pure black or white, one of which always does.
fn ink_on(theme: &Theme, default: &str, backdrop: &str) -> String {
    let ratio = |c: &str| rgb(c).zip(rgb(backdrop)).map(|(a, b)| contrast(a, b));
    if ratio(default).is_none_or(|r| r >= MIN_CONTRAST) {
        return default.to_string();
    }
    let best = [&theme.text.primary, &theme.canvas.background]
        .into_iter()
        .filter_map(|c| ratio(c).map(|r| (c, r)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .filter(|&(_, r)| r >= MIN_CONTRAST);
    match best {
        Some((c, _)) => c.clone(),
        None if ratio("#000000") >= ratio("#ffffff") => "#000000".into(),
        None => "#ffffff".into(),
    }
}

/// `#rrggbb` or `#rgb` as 0–255 channels.
pub(crate) fn rgb(c: &str) -> Option<[f64; 3]> {
    let h = c.trim().strip_prefix('#')?;
    let ch = |s: &str| u8::from_str_radix(s, 16).ok().map(f64::from);
    match h.len() {
        6 => Some([ch(&h[0..2])?, ch(&h[2..4])?, ch(&h[4..6])?]),
        3 => Some([ch(&h[0..1])? * 17.0, ch(&h[1..2])? * 17.0, ch(&h[2..3])? * 17.0]),
        _ => None,
    }
}

/// WCAG 2 contrast ratio of two 0–255 sRGB colours.
pub(crate) fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
    let lum = |c: [f64; 3]| {
        let lin = |v: f64| {
            let s = v / 255.0;
            if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
    };
    let (la, lb) = (lum(a), lum(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `color` as written when it stands `floor` off every colour in `under`; otherwise mixed
/// toward black or white, so it keeps its hue, by the least that does; where nothing does,
/// the mix whose worst surface is best.
pub(crate) fn clear_of(color: &str, under: &[[f64; 3]], floor: f64) -> String {
    let Some(own) = rgb(color) else { return color.to_string() };
    let worst = |c: [f64; 3]| under.iter().map(|&s| contrast(c, s)).fold(f64::INFINITY, f64::min);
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
/// darkened or lightened just enough to read against the label's `plate` (section 94).
pub fn message_label_color(theme: &Theme, look: &ResolvedEdge, plate: &str) -> String {
    let plain = look.color == theme.edge.color || look.color == theme.edge_look(Some("reply")).color;
    if theme.edge_label.use_edge_color && !plain {
        readable_on(&look.color, plate)
    } else if plate == theme.edge_label.background {
        theme.edge_label.color.clone()
    } else {
        readable_on(&theme.edge_label.color, plate)
    }
}

/// The colour of a non-sequence edge's label text (docs section 99). An explicit
/// `label_color` is the author's own and is returned as written; otherwise the edge
/// colour (when `use_edge_color`) or `edge_label.color`, darkened or lightened just
/// enough to read against the label's `plate`. The line and its leader keep the
/// unadjusted colour.
pub fn edge_label_color(theme: &Theme, look: &ResolvedEdge, plate: &str) -> String {
    if let Some(c) = &look.label_color {
        return c.clone();
    }
    let base = if theme.edge_label.use_edge_color { &look.color } else { &theme.edge_label.color };
    readable_on(base, plate)
}

/// `fg` as written when it reaches [`MIN_CONTRAST`] against `bg`; otherwise `fg` mixed
/// toward black (on a light `bg`) or white (on a dark one) by the least amount that
/// does. A colour that is not `#rrggbb` is returned as written.
pub(crate) fn readable_on(fg: &str, bg: &str) -> String {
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
        /// The glyph drawn on the swatch, when the colours alone would leave two
        /// categories' swatches alike (black-and-white themes): the category's glyph,
        /// or, when none of its nodes draws that, the first node's own (a person);
        /// `None` when its nodes draw no glyph (the default category's boxes).
        glyph: Option<String>,
        /// The swatch is a small diamond, not a box: swatches carry glyphs, this
        /// category's nodes draw none, and every one of them is a decision.
        diamond: bool,
        /// The swatch is a solid tile in the category colour (the diagram draws tiles),
        /// not a tinted box with a coloured border.
        solid: bool,
    },
    /// An arrow style's row; arrows whose style has this legend label share it (see
    /// [`legend_style`]).
    Edge { label: String, look: ResolvedEdge },
}

/// Space between a legend mark's ink and its word, px.
pub const LEGEND_WORD_GAP: f64 = 8.0;

impl LegendItem {
    /// Where the ink of the entry's mark starts, from the left of the shape both writers
    /// draw, and how wide it is: a stroke reaches past its shape, a glyph's drawing and a
    /// dashed line stop short of theirs. Rows are set from ink to ink.
    pub fn mark_ink(&self) -> (f64, f64) {
        match self {
            LegendItem::Category { glyph: Some(_), solid: true, .. } => (0.0, 18.0),
            LegendItem::Category { glyph: Some(key), .. } => {
                let xs = || rdg_icons::icon_outline(key, rdg_icons::IconStyle::Mono("#000000")).into_iter().flat_map(|(a, b)| [a.0, b.0]);
                let (x0, x1) = (xs().fold(1.0, f64::min).max(0.0), xs().fold(0.0, f64::max).min(1.0));
                if x0 < x1 { (16.0 * x0, 16.0 * (x1 - x0)) } else { (0.0, 16.0) }
            }
            // An 18 x 16 rhombus: its stroke's sharp corners reach furthest.
            LegendItem::Category { diamond: true, solid: false, .. } => {
                let out = 0.625 * 9.0_f64.hypot(8.0) / 8.0;
                (-out, 18.0 + 2.0 * out)
            }
            LegendItem::Category { solid: true, .. } => (0.0, 14.0),
            LegendItem::Category { .. } => (-0.625, 14.0),
            LegendItem::Edge { look, .. } => (0.0, dash_ink(look.dash.as_deref(), 22.0)),
        }
    }
}

/// Where the last dash of a line `len` long ends.
fn dash_ink(dash: Option<&str>, len: f64) -> f64 {
    let marks: Vec<f64> = dash.unwrap_or_default().split_whitespace().filter_map(|v| v.parse().ok()).collect();
    if marks.iter().sum::<f64>() <= 0.0 {
        return len;
    }
    let (mut x, mut ink) = (0.0, 0.0);
    for (i, m) in marks.iter().cycle().enumerate() {
        x += m;
        if i % 2 == 0 {
            ink = x;
        }
        if x >= len {
            break;
        }
    }
    ink.min(len)
}

/// What an arrow drawn in the theme's plain line means in an architecture diagram: the
/// legend's name for it.
const PLAIN_ARROW: &str = "Call / request";

/// Whether to draw a legend: the diagram's `legend:` wins over the theme's default.
pub fn legend_enabled(theme: &Theme, compiled: &CompiledGraph) -> bool {
    // Explicit `legend:` wins; otherwise the theme's default, when there are at least two
    // meanings to explain (a single colour needs no key). Only categories and labelled
    // styles count: the plain arrow, styles keyed by their bare name ("Flow", "Reply") and
    // the looks named by their drawing ("Dotted line") do not call for a key.
    compiled.legend.unwrap_or_else(|| {
        let meaning = |it: &LegendItem| match it {
            LegendItem::Category { .. } => true,
            LegendItem::Edge { label, .. } => theme.edge_styles.values().any(|s| s.label.as_deref() == Some(label.as_str())),
        };
        theme.legend.enabled && legend_items(theme, compiled).iter().filter(|it| meaning(it)).count() >= 2
    })
}

/// Legend entries: every category drawn (one drawn only as logos when the swatches
/// carry glyphs, since a colour swatch has nothing of it to stand for), then the arrows
/// — the plain arrow first when one is drawn ("Call / request" in an architecture
/// diagram, elsewhere the name of a style drawing it, "Flow"), then every edge style used
/// that draws a line of its own, then lines arrows draw their own way — in order of
/// first appearance. A sequence diagram keys only its labelled styles.
pub fn legend_items(theme: &Theme, compiled: &CompiledGraph) -> Vec<LegendItem> {
    // Every category drawn: boxes, tiles and logos alike (not markers), but not a node
    // wearing a custom `color:`, whose colour is not its category's.
    let keyed: Vec<(&NodeData, String)> = compiled.graph.node_weights().filter_map(|nd| node_category(theme, nd).map(|c| (nd, c))).collect();
    let logo = |nd: &NodeData| nd.shape.as_deref() == Some("icon");
    let tiles = keyed.iter().any(|(nd, _)| nd.shape.as_deref() == Some("tile"));
    // Categories in order of their first node that shows the category's colour, a category
    // drawn only as logos at its first logo.
    let mut cats: Vec<(usize, &str)> = Vec::new();
    for (i, (nd, c)) in keyed.iter().enumerate() {
        match cats.iter().position(|(_, o)| o == c) {
            None => cats.push((i, c)),
            Some(k) if !logo(nd) && logo(keyed[cats[k].0].0) => cats[k].0 = i,
            Some(_) => {}
        }
    }
    cats.sort_by_key(|(i, _)| *i);
    let mut out = Vec::new();
    let mut logos_only = Vec::new();
    for (_, c) in cats {
        let cat = theme.category(c);
        let (fill, fill_opacity) = split_alpha(&cat.fill);
        let nodes: Vec<&NodeData> = keyed.iter().filter(|(_, o)| o == c).map(|(nd, _)| *nd).collect();
        // The glyph each node shows: a tile's or a logo's glyph, a box's unless it says nothing.
        let shown = |nd: &NodeData| {
            let g = node_glyph(theme, &nd.node_type, c);
            (matches!(nd.shape.as_deref(), Some("tile" | "icon")) || !says_nothing(theme, g)).then(|| g.to_string())
        };
        // The category's own glyph when one of its nodes shows it, else the first one shown.
        let glyph = if nodes.iter().any(|nd| shown(nd).as_deref() == Some(cat.glyph.as_str())) { Some(cat.glyph.clone()) } else { nodes.iter().find_map(|nd| shown(nd)) };
        // A category drawn only as logos is solid when the diagram's other parts are tiles.
        let solid = nodes.iter().find(|nd| !logo(nd)).map_or(tiles, |nd| nd.shape.as_deref() == Some("tile"));
        let diamond = glyph.is_none() && nodes.iter().all(|nd| nd.shape.as_deref() == Some("diamond"));
        logos_only.push(nodes.iter().all(|nd| logo(nd)));
        out.push(LegendItem::Category { key: c.to_string(), label: cat.label.clone(), fill, fill_opacity, stroke: cat.stroke.clone(), glyph, diamond, solid });
    }
    // Swatches only need a glyph when two of them would look the same. A pure grey names
    // no kind whatever its shade, so all greys count as one.
    let ink = |c: &str| if is_grey(c) { String::new() } else { c.to_string() };
    let looks = |it: &LegendItem| match it {
        LegendItem::Category { stroke, solid: true, .. } => Some((true, String::new(), 0, ink(stroke))),
        LegendItem::Category { fill, fill_opacity, stroke, .. } => Some((false, ink(fill), fill_opacity.to_bits(), ink(stroke))),
        LegendItem::Edge { .. } => None,
    };
    let alike = out.iter().enumerate().any(|(i, a)| out[..i].iter().any(|b| looks(a) == looks(b)));
    if !alike {
        // Colour swatches: a logo carries no category colour, so a category drawn only
        // as logos has nothing on the page for its swatch to stand for.
        let mut keep = logos_only.iter().map(|l| !l);
        out.retain(|_| keep.next().unwrap_or(true));
        for it in &mut out {
            if let LegendItem::Category { glyph, diamond, .. } = it {
                *glyph = None;
                *diamond = false;
            }
        }
    }
    // The plain arrow: any arrow drawn like the theme's unstyled line. An architecture
    // diagram calls it "Call / request"; elsewhere it is keyed only when an arrow names a
    // style that draws it (`flow`), under that style's name. Sequence diagrams key only
    // their labelled styles.
    let draws = |l: &ResolvedEdge| (l.color.clone(), l.width.to_bits(), l.dash.clone(), l.head.clone(), l.head_fill, l.tail.clone());
    let line = |l: &ResolvedEdge| (l.color.clone(), l.width.to_bits(), l.dash.clone());
    let label_of = |style: &str| theme.edge_styles.get(style).and_then(|l| l.label.clone());
    let base = theme.edge_look(None);
    let arrows = || compiled.edge_order.iter().filter_map(|&e| compiled.graph.edge_weight(e));
    let sequence = compiled.diagram_type == "sequence";
    let plain = if compiled.diagram_type == "architecture" {
        arrows().any(|ed| draws(&edge_look(theme, ed)) == draws(&base)).then(|| PLAIN_ARROW.to_string())
    } else if sequence {
        None
    } else {
        arrows().filter(|ed| draws(&edge_look(theme, ed)) == draws(&base)).find_map(|ed| ed.edge_style.as_deref().map(str::to_ascii_lowercase).filter(|s| label_of(s).is_none()).map(|s| style_name(&s)))
    };
    if let Some(label) = plain {
        out.push(LegendItem::Edge { label, look: base.clone() });
    }
    let mut keyed: Vec<_> = out.iter().filter_map(|it| if let LegendItem::Edge { look, .. } = it { Some(line(look)) } else { None }).collect();
    let mut seen_edges: Vec<String> = Vec::new();
    for &e in &compiled.edge_order {
        let Some(ed) = compiled.graph.edge_weight(e) else { continue };
        let Some(style) = ed.edge_style.as_deref().map(str::to_ascii_lowercase) else { continue };
        let look = theme.edge_look(Some(&style));
        let label = match label_of(&style) {
            Some(label) => label,
            // A style the theme gives no label is keyed by its name when it draws a line
            // the key does not hold yet. One that draws the plain line with ends of its
            // own (crow's feet, UML ends, a two-way arrow) is left to its ends: the key's
            // samples draw none.
            None if sequence || line(&look) == line(&base) || keyed.contains(&line(&look)) => continue,
            None => style_name(&style),
        };
        if seen_edges.contains(&label) {
            continue;
        }
        seen_edges.push(label.clone());
        keyed.push(line(&look));
        out.push(LegendItem::Edge { label, look });
    }
    // Any other line an arrow draws (its own `line_style:`, colour or width) gets an entry
    // named for how it differs from the plain line: its label is already on the drawing,
    // and a dash the key does not list reads as a keyed one. Lines only: the key's samples
    // draw no ends, and an arrow's ends explain themselves.
    for ed in arrows().filter(|_| !sequence) {
        let look = edge_look(theme, ed);
        if keyed.contains(&line(&look)) {
            continue;
        }
        keyed.push(line(&look));
        if let Some(label) = line_name(&look, &base).filter(|l| !seen_edges.contains(l)) {
            seen_edges.push(label.clone());
            out.push(LegendItem::Edge { label, look });
        }
    }
    out
}

/// The key's name for a style the theme gives no label: its own name in words ("flow" →
/// "Flow", "directed_association" → "Directed association").
fn style_name(style: &str) -> String {
    let words = style.replace('_', " ");
    let mut c = words.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// A generic name for an arrow's line from what sets it apart from the plain line `base`
/// ("Dotted line", "Thick dashed line", "Red line"); `None` when it draws the plain line.
fn line_name(look: &ResolvedEdge, base: &ResolvedEdge) -> Option<String> {
    let hue = |c: &str| colour_name(c).unwrap_or("Coloured");
    let mut words: Vec<&str> = Vec::new();
    if look.color != base.color && hue(&look.color) != hue(&base.color) {
        words.push(hue(&look.color));
    }
    if look.width > base.width {
        words.push("thick");
    } else if look.width < base.width {
        words.push("thin");
    }
    match look.dash.as_deref() {
        Some("2 3") => words.push("dotted"),
        Some(_) => words.push("dashed"),
        None => {}
    }
    let name = format!("{} line", words.join(" "));
    let mut c = name.chars();
    c.next().filter(|_| !words.is_empty()).map(|f| f.to_uppercase().chain(c).collect())
}

/// Whether `#rrggbb` is a pure grey: its channels within 5 % of each other.
fn is_grey(hex: &str) -> bool {
    let ch = |i: usize| hex.strip_prefix('#').and_then(|h| h.get(i..i + 2)).and_then(|v| u8::from_str_radix(v, 16).ok());
    let (Some(r), Some(g), Some(b)) = (ch(0), ch(2), ch(4)) else { return false };
    f64::from(r.max(g).max(b) - r.min(g).min(b)) < 0.05 * 255.0
}

/// The everyday name of a `#rrggbb` colour's hue ("Red", "Blue", "Grey").
fn colour_name(hex: &str) -> Option<&'static str> {
    let h = hex.strip_prefix('#').filter(|h| h.len() >= 6)?;
    let ch = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok().map(|v| f64::from(v) / 255.0);
    let (r, g, b) = (ch(0)?, ch(2)?, ch(4)?);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    if max - min < 0.15 {
        return Some("Grey");
    }
    let d = max - min;
    let hue = 60.0 * if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    Some(match hue {
        h if h < 15.0 => "Red",
        h if h < 45.0 => "Orange",
        h if h < 70.0 => "Yellow",
        h if h < 165.0 => "Green",
        h if h < 195.0 => "Teal",
        h if h < 255.0 => "Blue",
        h if h < 290.0 => "Purple",
        h if h < 335.0 => "Pink",
        _ => "Red",
    })
}

/// The category a node counts under in the key: boxes, tiles and logos alike, but not a
/// marker or a node wearing a custom `color:`, whose colour is not its category's.
fn node_category(theme: &Theme, nd: &NodeData) -> Option<String> {
    let keyed = matches!(nd.shape.as_deref(), Some("card" | "rounded" | "cylinder" | "ellipse" | "diamond" | "actor" | "tile" | "icon") | None);
    if marker_shape(&nd.node_type).is_some() || !keyed || (theme.custom_colors && (nd.color.is_some() || nd.fill.is_some())) {
        return None;
    }
    Some(nd.category.clone().unwrap_or_else(|| theme.category_of(&nd.node_type, None).to_string()))
}

/// The legend row of `items` a node counts under (its category's), when the key has one.
pub fn legend_category(theme: &Theme, nd: &NodeData, items: &[LegendItem]) -> Option<String> {
    let c = node_category(theme, nd)?;
    items.iter().any(|it| matches!(it, LegendItem::Category { key, .. } if *key == c)).then_some(c)
}

/// The legend row of `items` an arrow counts under: its style's legend label, else the
/// first arrow row that draws its line (the plain arrow, an unlabelled style keyed by its
/// name, a line keyed by how it differs), when the key has one.
pub fn legend_style(theme: &Theme, ed: &EdgeData, items: &[LegendItem]) -> Option<String> {
    let rows = || items.iter().filter_map(|it| if let LegendItem::Edge { label, look } = it { Some((label, look)) } else { None });
    let style = ed.edge_style.as_deref().map(str::to_ascii_lowercase);
    if let Some(label) = style.and_then(|s| theme.edge_styles.get(&s).and_then(|l| l.label.clone())) {
        return rows().any(|(l, _)| *l == label).then_some(label);
    }
    let look = edge_look(theme, ed);
    let line = |l: &ResolvedEdge| (l.color.clone(), l.width.to_bits(), l.dash.clone());
    rows().find(|(_, l)| line(l) == line(&look)).map(|(label, _)| label.clone())
}

/// Legend block size `(width, height)` for `items`, laid out as one row that wraps at
/// `max_width`.
pub fn legend_size(items: &[LegendItem], theme: &Theme, tokens: &DesignTokens, max_width: f64) -> (f64, f64) {
    let rows = legend_rows(items, theme, tokens, max_width);
    let row_h = theme.font.edge_label_size * 1.35 + 10.0;
    let w = rows.iter().map(|r| legend_row_width(r, tokens)).fold(legend_heading_width(theme, tokens), f64::max);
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
pub fn legend_heading_width(theme: &Theme, tokens: &DesignTokens) -> f64 {
    tokens.text_width("Legend", theme.font.group_title_size, true)
}

/// Legend items grouped into rows, each with its drawn width.
pub fn legend_rows<'a>(items: &'a [LegendItem], theme: &Theme, tokens: &DesignTokens, max_width: f64) -> Vec<Vec<(&'a LegendItem, f64)>> {
    let mut rows: Vec<Vec<(&LegendItem, f64)>> = vec![Vec::new()];
    let mut x = 0.0;
    for it in items {
        let label = match it {
            LegendItem::Category { label, .. } | LegendItem::Edge { label, .. } => label,
        };
        let w = it.mark_ink().1 + LEGEND_WORD_GAP + tokens.text_width(label, theme.font.edge_label_size, false) + tokens.px(LEGEND_ITEM_GAP);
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
        let out = edge_label_color(&light, &plain, &light.edge_label.background);
        let (lc, lb) = (luminance(hex_rgb(&out).unwrap()), luminance(hex_rgb(&light.edge_label.background).unwrap()));
        assert!((lb + 0.05) / (lc + 0.05) >= MIN_CONTRAST, "{} became {out}", plain.color);
        let own = ResolvedEdge { label_color: Some("#9aa3b2".into()), ..plain.clone() };
        assert_eq!(edge_label_color(&light, &own, &light.edge_label.background), "#9aa3b2", "an explicit label_color is the author's");
        let dark_text = ResolvedEdge { color: "#1e293b".into(), ..plain };
        assert_eq!(edge_label_color(&light, &dark_text, &light.edge_label.background), "#1e293b", "a colour that passes is unchanged");
    }

    #[test]
    fn a_person_a_web_app_and_each_network_piece_show_their_own_glyph() {
        let types = ["user", "browser", "load_balancer", "cdn", "dns", "nat"];
        let nodes: Vec<String> = types.iter().map(|t| format!("{{id: {t}, title: {t}, type: {t}}}")).collect();
        let payload = rdg_schema::DiagramPayload::from_yaml(&format!("nodes: [{}]\n", nodes.join(", "))).unwrap();
        let mut compiled = rdg_graph::build_graph(&payload).unwrap();
        for name in ["light", "mono-light"] {
            let theme = Theme::builtin(name).unwrap();
            prepare_graph(&theme, &mut compiled);
            let glyphs: Vec<String> = compiled.graph.node_weights().map(|nd| node_look(&theme, nd).glyph).collect();
            for (i, g) in glyphs.iter().enumerate() {
                assert!(rdg_icons::is_glyph(g) && rdg_icons::has_icon(g), "{name}: {} draws `{g}`", types[i]);
                assert!(glyphs[..i].iter().all(|o| o != g), "{name}: {} draws the same glyph as another type: {glyphs:?}", types[i]);
            }
        }
    }

    /// Docs section 420.
    #[test]
    fn a_one_colour_icon_takes_an_ink_that_reads_on_its_card_and_only_a_failing_logo_a_plate() {
        use rdg_icons::IconStyle;
        let look = |theme: &Theme, extra: &str| {
            let compiled = prepared(&format!("diagram_type: flowchart\nnodes: [{{id: a, type: user{extra}}}]\n"), theme);
            let nd = compiled.graph.node_weights().next().unwrap().clone();
            node_look(theme, &nd).on_fill(theme, &nd, &DesignTokens::default(), None)
        };
        let ratio = |ink: &str, look: &NodeLook| contrast(rgb(ink).unwrap(), rgb(&look.surface).unwrap());
        let [light, dark, mono] = ["light", "dark", "mono-dark"].map(|n| Theme::builtin(n).unwrap());
        for (theme, extra) in [(&dark, ""), (&dark, ", fill: '#fef9c3'"), (&light, ", fill: '#475569'"), (&mono, "")] {
            let l = look(theme, extra);
            let (IconStyle::Mono(ink), None) = l.card_icon(theme, "user") else { panic!("{extra}: {:?}", l.card_icon(theme, "user")) };
            assert!(ratio(ink, &l) >= 4.5, "{extra}: {ink} on {}", l.surface);
        }
        // In light the glyph's own grey reads on the card, and stays.
        assert_eq!(look(&light, "").card_icon(&light, "user"), (IconStyle::Color, None));
        let on_dark = look(&dark, "");
        assert_eq!(on_dark.card_icon(&dark, "kafka"), (IconStyle::Color, dark.icon.backdrop.as_deref()), "near-black ink");
        assert_eq!(on_dark.card_icon(&dark, "typescript"), (IconStyle::Color, None), "its blue and white read on the card");
        let pale = look(&dark, ", fill: '#fef9c3'");
        assert_eq!(pale.card_icon(&dark, "kafka"), (IconStyle::Color, None), "near-black ink on a pale card");
    }

    /// Docs section 434.
    #[test]
    fn a_tables_and_a_classs_outline_rules_and_names_stand_off_their_card_in_every_theme() {
        let faint = Theme::from_yaml("extends: light\nname: faint\ncategories: {database: {fill: '#fff7ed', stroke: '#fdba74'}, neutral: {fill: '#ffffff', stroke: '#e2e8f0'}}\n").unwrap();
        let themes = crate::theme::BUILTIN.iter().map(|(name, _)| Theme::builtin(name).unwrap()).chain([faint]);
        let mut misses = Vec::new();
        for theme in themes {
            let compiled = prepared("diagram_type: class\nnodes: [{id: t, type: table, fields: ['id: UUID [PK]']}, {id: c, type: class, fields: ['- id: UUID']}, {id: i, type: interface}]\n", &theme);
            for nd in compiled.graph.node_weights() {
                let l = node_look(&theme, nd).on_fill(&theme, nd, &DesignTokens::default(), None);
                let ratio = |a: &str, b: &str| contrast(rgb(a).unwrap(), rgb(b).unwrap());
                let outline = ratio(&l.stroke, &l.surface);
                let rule = ratio(&l.field_rule_color(), &l.surface);
                for (what, got, floor) in [
                    ("key name", ratio(&l.key_color(), &l.surface), 4.5),
                    ("name", ratio(&l.title_color, &l.surface), 4.5),
                    ("type", ratio(&l.detail_color, &l.surface), 4.5),
                    ("outline on its card", outline, 3.0),
                    ("outline on the canvas", ratio(&l.stroke, &theme.canvas.background), 3.0),
                    ("rule", rule, 1.4),
                    ("outline over rule", outline / rule, 1.4),
                ] {
                    if got < floor {
                        misses.push(format!("{} {}: {what} {got:.2}", theme.name, nd.id));
                    }
                }
            }
        }
        assert!(misses.is_empty(), "{misses:#?}");
        // The accent's hue stays, and so does an author's own colour.
        let classic = Theme::builtin("classic").unwrap();
        let look = |yaml: &str| {
            let compiled = prepared(yaml, &classic);
            let nd = compiled.graph.node_weights().next().unwrap();
            node_look(&classic, nd).on_fill(&classic, nd, &DesignTokens::default(), None)
        };
        let key = rgb(&look("nodes: [{id: t, type: table, fields: ['id: UUID [PK]']}]\n").key_color()).unwrap();
        assert!(key[2] > key[0] && key[0] > key[1], "{key:?} is no longer violet");
        assert_eq!(look("nodes: [{id: t, type: table, color: '#fdba74', fields: ['id: UUID [PK]']}]\n").stroke, "#fdba74");
        assert_eq!(look("nodes: [{id: s, type: service}]\n").stroke, "#34d399", "a plain card keeps its category's colour");
    }

    /// Docs section 404: a class's or table's rows are drawn in the code font, whatever
    /// the theme's own family, and end inside the box.
    #[test]
    fn a_class_or_table_row_ends_inside_its_box_in_every_theme() {
        let yaml = r#"nodes:
  - {id: pricing, label: PricingService, type: interface, fields: ["+ quote(h: Hotel, p: StayPeriod, rt: RoomType): Money"]}
  - {id: hotel, label: Hotel, type: class, fields: ["- policies: List<CancellationPolicy>", "+ availability(p: StayPeriod): List<Room>"]}
  - {id: admissions, label: admissions, type: table, fields: ["id: UUID [PK]", "expected_discharge_date: TIMESTAMP WITH TIME ZONE"]}
"#;
        for name in ["classic", "light"] {
            let theme = Theme::builtin(name).unwrap();
            let mut tokens = DesignTokens::default();
            theme.apply_to_tokens(&mut tokens);
            let compiled = prepared(yaml, &theme);
            let layout = rdg_layout::compute_layout(&compiled, &rdg_layout::LayoutConfig { tokens, ..Default::default() }).unwrap();
            let advance = 0.6 * theme.font.node_detail_size;
            for (n, nl) in &layout.positions {
                let inner = nl.width - 2.0 * tokens.field_side_pad();
                for field in &compiled.graph[*n].fields {
                    // The name from the left edge, the type to the right edge, a gap between.
                    let (chars, gap) = match rdg_layout::field_row(field) {
                        rdg_layout::FieldRow::Operation(sig) => (sig.chars().count(), 0.0),
                        rdg_layout::FieldRow::Attribute { name, ty } => (name.chars().count() + ty.chars().count(), tokens.px(3.0)),
                    };
                    let row = chars as f64 * advance + gap;
                    assert!(row <= inner + 1e-6, "{name}: `{field}` is {row:.1} wide in {inner:.1}");
                }
            }
            assert_eq!(layout.positions[&compiled.node_map["pricing"]].width, 350.0, "{name}: the box fits its one row");
        }
    }

    /// Docs section 404: a label's `code` is measured in the code font, its prose in the
    /// theme's family.
    #[test]
    fn code_in_a_label_is_measured_in_the_code_font() {
        let mut tokens = DesignTokens::default();
        Theme::builtin("classic").unwrap().apply_to_tokens(&mut tokens);
        let em = |text: &str| rdg_layout::line_width(text, 100.0, false, &tokens);
        for (text, want) in [("abcd", 216.8), ("`abcd`", 240.0), ("(`abcd`)", 306.6), ("a `b", 139.0), ("`ab` c `d`", 285.6)] {
            assert!((em(text) - want).abs() < 1e-6, "`{text}` is {} wide, not {want}", em(text));
        }
    }

    fn prepared(yaml: &str, theme: &Theme) -> CompiledGraph {
        let mut compiled = rdg_graph::build_graph(&rdg_schema::DiagramPayload::from_yaml(yaml).unwrap()).unwrap();
        prepare_graph(theme, &mut compiled);
        compiled
    }

    #[test]
    fn a_node_whose_glyph_says_nothing_has_no_glyph_before_its_text() {
        let states = "diagram_type: state\nnodes: [{id: a, title: Draft, type: state}, {id: b, title: Closed, type: state}]\nedges: [{from: a, to: b}]\n";
        let flow = "diagram_type: flowchart\nnodes: [{id: k, title: Run KYC, type: service}, {id: d, title: Identity verified?, type: decision}, {id: s, title: Plain step}]\nedges: [{from: k, to: d}, {from: d, to: s}]\n";
        for name in ["mono-light", "mono-dark"] {
            let theme = Theme::builtin(name).unwrap();
            for yaml in [states, flow] {
                for nd in prepared(yaml, &theme).graph.node_weights() {
                    let want = (nd.node_type == "service").then_some("glyph-service");
                    assert_eq!(nd.icon.as_deref(), want, "{name}: `{}` ({}) shows {:?}", nd.label, nd.node_type, nd.icon);
                }
            }
        }
    }

    #[test]
    fn every_category_drawn_has_a_legend_entry_in_one_ink() {
        let yaml = "diagram_type: architecture\nnodes: [{id: api, title: orders-api, type: service}, {id: db, title: orders, type: database, db_type: postgres}]\nedges: [{from: api, to: db}]\n";
        let labels = |name: &str| {
            let theme = Theme::builtin(name).unwrap();
            let compiled = prepared(yaml, &theme);
            assert!(compiled.graph.node_weights().any(|nd| nd.shape.as_deref() == Some("icon")), "{name}: the store is drawn as its logo");
            legend_items(&theme, &compiled).into_iter().filter_map(|it| if let LegendItem::Category { label, glyph, .. } = it { Some((label, glyph.is_some())) } else { None }).collect::<Vec<_>>()
        };
        for name in ["mono-light", "mono-dark"] {
            assert_eq!(labels(name), [("Backend".to_string(), true), ("Data".to_string(), true)], "{name}");
        }
        // A colour swatch keys a colour, and a logo carries none of its category's.
        assert_eq!(labels("light"), [("Backend".to_string(), false)]);
    }
}
