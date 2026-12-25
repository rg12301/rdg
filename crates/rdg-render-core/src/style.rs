//! Style resolution shared by every render backend.
//!
//! This is the single source of truth for "what color/shape does node type X get,
//! in theme Y" and "what stroke/dash pattern does edge style Z get" — each backend
//! (draw.io, SVG) encodes these into its own output format, but the underlying
//! color/shape table lives here so the two backends can't drift apart.

/// Every node `type` the renderers style specially (aliases included). Anything else
/// renders as the neutral default card — valid, but usually a typo worth flagging.
pub const NODE_TYPES: &[&str] = &[
    "proxy", "gateway", "api", "server", "service", "backend", "database", "db", "storage", "table",
    "entity", "record", "queue", "broker", "bus", "function", "lambda", "faas", "decision",
    "condition", "client", "user", "browser", "start", "start_state", "initial", "initial_state",
    "end", "end_state", "final", "final_state", "choice", "branch", "fork", "join", "sync",
    "synchronization", "bar", "junction", "history", "shallow_history", "history_shallow", "h",
    "deep_history", "history_deep", "h*", "terminate", "cache", "redis", "memcache",
    "class", "interface", "abstract_class", "struct", "enum", "enumeration", "participant", "actor",
    "state", "default",
];

/// Every `edge_style` the renderers understand (aliases included).
pub const EDGE_STYLES: &[&str] = &[
    "flow", "async", "error", "fallback", "data", "stream", "bidirectional", "bi", "sync", "call",
    "reply", "return", "one_to_many", "many_to_many", "one_to_one", "zero_to_many",
    "one_to_zero_or_one", "inheritance", "realization", "composition", "aggregation", "dependency",
    "association", "assoc", "directed_association", "navigable",
];


/// The drawn outline of a node, as far as where an arrow touches it is concerned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outline {
    Rect,
    Ellipse,
    Diamond,
    /// A cylinder whose top and bottom are elliptical caps `cap` px deep.
    Cylinder { cap: f64 },
    /// A `mark` px shape centred at the top of the box with the node's caption under it:
    /// a logo node (its invisible halo) or a flowchart marker. Arrows start and end on
    /// the mark; only the bottom face is the box's own (under the caption).
    Captioned { mark: f64, shape: MarkShape },
    /// A state's pill: a box whose corners are quarter circles of [`pill_radius`].
    Pill,
    /// A fork or join's bar: a thin box with fully rounded ends, met along its long
    /// faces (docs sections 114 and 115), `thick` px across; a `label` (its size) grows
    /// the box past the bar's end ([`rdg_layout::bar_parts`], docs section 116).
    Bar { thick: f64, label: Option<(f64, f64)> },
}

/// Corner radius of a state's box, px: one for every height, so a taller state is the
/// same shape (docs section 427).
pub const PILL_RADIUS: f64 = 20.0;

/// [`PILL_RADIUS`] as drawn on a box: a smaller box caps it, as SVG and draw.io do.
pub fn pill_radius(nl: &rdg_layout::NodeLayout) -> f64 {
    PILL_RADIUS.min(nl.height / 2.0).min(nl.width / 2.0)
}

/// How far apart the ports on a [`Outline::Captioned`] mark's face sit: three across
/// the mark, one at its middle and one a pitch to either side.
pub fn mark_pitch(mark: f64) -> f64 {
    mark / 3.5
}

/// A tile's brand badge as both renderers draw it (docs section 124): the centre and
/// radius of the disc on the tile's lower-right corner, `0.35 b` in from it with radius
/// `b / 2 + 1.5`. `None` for any other node, and with badges off.
pub fn tile_badge(nd: &rdg_graph::NodeData, nl: &rdg_layout::NodeLayout, tokens: &rdg_layout::DesignTokens) -> Option<(f64, f64, f64)> {
    let b = tokens.tile_badge_size;
    let tile = nd.shape.as_deref().or_else(|| rdg_layout::marker_shape(&nd.node_type)) == Some("tile");
    (tile && b > 0.0 && nd.icon.is_some()).then(|| {
        let size = tokens.tile_size;
        (nl.x + (nl.width + size) / 2.0 - 0.35 * b, nl.y + size - 0.35 * b, b / 2.0 + 1.5)
    })
}

/// The square a captioned node draws above its caption (top-left corner and size): a
/// logo inside its halo, a tile without its badge's overhang, a marker whole. `None` for
/// a node whose text sits inside its shape.
pub fn drawn_mark(nd: &rdg_graph::NodeData, nl: &rdg_layout::NodeLayout, tokens: &rdg_layout::DesignTokens) -> Option<(f64, f64, f64)> {
    let mark = rdg_layout::caption_mark(nd, tokens)?;
    let (size, top) = match nd.shape.as_deref().or_else(|| rdg_layout::marker_shape(&nd.node_type)) {
        Some("icon") => (tokens.icon_node_size, (mark - tokens.icon_node_size) / 2.0),
        Some("tile") => (tokens.tile_size, 0.0),
        _ => (mark, 0.0),
    };
    Some((nl.x + (nl.width - size) / 2.0, nl.y + top, size))
}

/// Corner radius of a bare logo drawn on a solid square: a tile's, at the logo's size
/// (docs section 435).
pub fn logo_corner(theme: &crate::theme::Theme, tokens: &rdg_layout::DesignTokens) -> f64 {
    let size = tokens.icon_node_size;
    (theme.icon.tile.radius * size / tokens.tile_size).min(size / 2.0)
}

/// Shape of a [`Outline::Captioned`] mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkShape {
    Circle,
    Square,
    Diamond,
}

/// Outline of a node as it is drawn: from its theme-resolved `shape` (see
/// `crate::look::prepare_graph`), else from its type.
pub fn outline_of(nd: &rdg_graph::NodeData, tokens: &rdg_layout::DesignTokens) -> Outline {
    if let Some(mark) = rdg_layout::caption_mark(nd, tokens) {
        let shape = match nd.shape.as_deref().or_else(|| rdg_layout::marker_shape(&nd.node_type)) {
            Some("choice") => MarkShape::Diamond,
            Some("icon") if !tokens.icon_halo_circle => MarkShape::Square,
            Some("tile") => MarkShape::Square,
            _ => MarkShape::Circle,
        };
        return Outline::Captioned { mark, shape };
    }
    if rdg_layout::marker_shape(&nd.node_type) == Some("bar") {
        return Outline::Bar { thick: tokens.bar_thickness(), label: rdg_layout::bar_label_size(nd, tokens) };
    }
    match nd.shape.as_deref() {
        Some("cylinder") => Outline::Cylinder { cap: tokens.cylinder_cap },
        Some("ellipse") => Outline::Ellipse,
        Some("diamond") => Outline::Diamond,
        Some("rounded") => Outline::Pill,
        Some(_) => Outline::Rect,
        None => outline_for(&nd.node_type, tokens.cylinder_cap),
    }
}

/// Outline for a node type (mirrors the shapes both backends draw); `cylinder_cap` is
/// the theme's cap depth (`DesignTokens::cylinder_cap`).
pub fn outline_for(node_type: &str, cylinder_cap: f64) -> Outline {
    match node_type.to_ascii_lowercase().as_str() {
        "database" | "db" | "storage" | "table" | "entity" | "record" => Outline::Cylinder { cap: cylinder_cap },
        "queue" | "broker" | "bus" => Outline::Ellipse,
        "decision" | "condition" => Outline::Diamond,
        _ => Outline::Rect,
    }
}

/// A card icon's plate and the logo on it, both square and centred on the icon's own
/// `size` box: `(plate, logo, plate's corner radius)`. The plate has the shape of a logo
/// node's halo, and is as high as the title line beside it, so nothing moves for it.
pub fn card_plate(size: f64, circle: bool) -> (f64, f64, f64) {
    let (plate, logo) = (size + 4.0, size * 0.8);
    (plate, logo, if circle { plate / 2.0 } else { (plate - logo) / 2.0 })
}

/// Top-left of a logo node's logo, relative to the node's own top-left: centred in its
/// halo at the top of the box. (Cards carry their icon inline before the title.)
/// Markers use the same placement with `size == halo`.
pub fn logo_offset(width: f64, size: f64, halo: f64) -> (f64, f64) {
    ((width - size) / 2.0, (halo - size) / 2.0)
}

