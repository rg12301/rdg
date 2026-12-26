//! Built-in flat vector icons for programming languages, cloud providers, database
//! engines, infra tooling, web frameworks, and actors.
//!
//! Most icons are vendored from the [Simple Icons](https://simpleicons.org) dataset
//! (CC0 / public domain — see `assets/THIRD_PARTY_LICENSES.md`) as single-path SVG
//! fragments under `assets/`, embedded at compile time via `include_str!` so the tool
//! stays fully offline/deterministic at both build and run time. A handful of icons for
//! brands that Simple Icons does not carry (Java, C#, AWS, DynamoDB — see the license
//! file for why) remain hand-drawn flat approximations, as do the fully generic
//! (non-brand) database/table/user glyphs.
//!
//! Icons can be rendered directly into SVG diagrams or base64-encoded for
//! draw.io embedded HTML images.

use base64::Engine as _;
use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

mod ink;
pub use ink::{icon_outline, logo_document, square_inset};

/// Definition of a single flat vector icon.
#[derive(Debug, Clone)]
pub struct IconDef {
    /// Canonical icon identifier (e.g. `rust`, `postgres`, `user`).
    pub name: &'static str,
    /// Default brand / theme color for the icon.
    pub default_color: &'static str,
    /// SVG inner markup for 24x24 coordinate system.
    pub svg_body: &'static str,
}

// ---------------------------------------------------------------------------
// Icon Registry
// ---------------------------------------------------------------------------

static ICONS: LazyLock<HashMap<&'static str, IconDef>> = LazyLock::new(|| {
    let mut m = HashMap::new();

    macro_rules! vendored {
        ($key:literal, $color:literal, $file:literal) => {
            m.insert(
                $key,
                IconDef {
                    name: $key,
                    default_color: $color,
                    svg_body: include_str!(concat!("../assets/", $file)),
                },
            );
        };
    }

    // --- Programming Languages & Runtimes (Simple Icons, CC0) ---------------
    vendored!("rust", "#000000", "rust.svg");
    vendored!("python", "#3776ab", "python.svg");
    vendored!("go", "#00add8", "go.svg");
    vendored!("typescript", "#3178c6", "typescript.svg");
    vendored!("javascript", "#f7df1e", "javascript.svg");
    vendored!("kotlin", "#7f52ff", "kotlin.svg");
    vendored!("cpp", "#00599c", "cpp.svg");
    vendored!("ruby", "#cc342d", "ruby.svg");
    vendored!("swift", "#f05138", "swift.svg");
    vendored!("node", "#5fa04e", "node.svg");
    vendored!("php", "#777bb4", "php.svg");
    vendored!("scala", "#dc322f", "scala.svg");
    vendored!("elixir", "#4b275f", "elixir.svg");
    vendored!("dart", "#0175c2", "dart.svg");
    vendored!("r", "#276dc3", "r.svg");
    vendored!("perl", "#0073a1", "perl.svg");
    vendored!("lua", "#000080", "lua.svg");

    // Java and C#/.NET have no CC0-licensed mark available (Simple Icons carries neither
    // the Oracle "Java coffee cup" nor a C# glyph), so these stay hand-drawn.
    m.insert(
        "java",
        IconDef {
            name: "java",
            default_color: "#ea2d2e",
            svg_body: r##"<path fill="#5382a1" d="M5.5 17.5c2 1 7 1 9 0 .5-.3.8-.7.8-1.2H4.7c0 .5.3.9.8 1.2zM4 19c2.5 1.2 8.5 1.2 11 0l-.5-1c-2.3 1-7.7 1-10 0L4 19zm13-8.5h-1.5v4.5H17c1.4 0 2.5-1 2.5-2.2s-1.1-2.3-2.5-2.3zm0 3.3h-.5V12h.5c.7 0 1.2.4 1.2 1s-.5 1-1.2 1zM7 10.5h7.5v5H7z"/><path fill="#ea2d2e" d="M9.5 3c-.8 1.5-.2 2.5.8 3.5 1 1 .5 2-.5 3 .8-.8 1.2-1.8.8-2.7-.4-.9-1.2-1.5-.8-2.8.2-.5 0-.8-.3-1zm3 1c-.6 1.2-.2 2 .6 2.8.8.8.4 1.6-.4 2.4.6-.6 1-1.4.6-2.1-.3-.7-1-1.2-.6-2.2.1-.4 0-.7-.2-.9z"/>"##,
        },
    );
    m.insert(
        "csharp",
        IconDef {
            name: "csharp",
            default_color: "#512bd4",
            svg_body: r##"<path fill="#512bd4" d="M12 2 3 7v10l9 5 9-5V7l-9-5zm-2 13.5a4 4 0 1 1 0-8 4 4 0 0 1 2.8 1.2l-1.2 1.3a2.3 2.3 0 1 0 0 3l1.2 1.3A4 4 0 0 1 10 15.5zm4-2h.8l.2-1h-.8l.2-1h-1l-.2 1h-.8l.2-1h-1l-.2 1h-.8l-.2 1h.8l-.2 1h-.8l-.2 1h.8l-.2 1h1l.2-1h.8l-.2 1h1l.2-1h.8l.2-1h-.8l.2-1zm-1.8 0h.8l-.2 1h-.8l.2-1z"/>"##,
        },
    );

    // --- Cloud & Deployment Platforms ----------------------------------------
    vendored!("googlecloud", "#4285f4", "googlecloud.svg");
    vendored!("cloudflare", "#f38020", "cloudflare.svg");
    vendored!("vercel", "#000000", "vercel.svg");
    vendored!("netlify", "#00c7b7", "netlify.svg");
    vendored!("digitalocean", "#0080ff", "digitalocean.svg");

    // AWS: Simple Icons carries no Amazon-family marks (removed at Amazon's request), so
    // this stays hand-drawn — a generic tile-and-smile approximation, not a copy of the
    // registered trademark. The tile is an outline: a one-ink theme paints every colour
    // in its ink, and a filled tile swallowed the smile into a solid square.
    m.insert(
        "aws",
        IconDef {
            name: "aws",
            default_color: "#ff9900",
            svg_body: r##"<path fill="none" stroke="#232f3e" stroke-width="2" d="M3 4h18v16H3z"/><path fill="#ff9900" d="M6 15.5c3.2 2 8.8 2 12 0l-.8-1.2c-2.8 1.8-7.6 1.8-10.4 0L6 15.5zm11.2-.2l1.6 1.2.2-2-1.8.8z"/>"##,
        },
    );

    // --- Database & Data Store Engines ---------------------------------------
    vendored!("postgres", "#4169e1", "postgres.svg");
    vendored!("mysql", "#4479a1", "mysql.svg");
    vendored!("redis", "#ff4438", "redis.svg");
    vendored!("mongodb", "#47a248", "mongodb.svg");
    vendored!("cassandra", "#1287b1", "cassandra.svg");
    vendored!("sqlite", "#003b57", "sqlite.svg");
    vendored!("elasticsearch", "#005571", "elasticsearch.svg");
    vendored!("kafka", "#231f20", "kafka.svg");
    vendored!("rabbitmq", "#ff6600", "rabbitmq.svg");
    vendored!("mariadb", "#003545", "mariadb.svg");
    vendored!("neo4j", "#4581c3", "neo4j.svg");
    vendored!("influxdb", "#22adf6", "influxdb.svg");
    vendored!("cockroachdb", "#6933ff", "cockroachdb.svg");

    // DynamoDB: same Amazon-family removal as AWS above, stays hand-drawn.
    m.insert(
        "dynamodb",
        IconDef {
            name: "dynamodb",
            default_color: "#4053d6",
            svg_body: r##"<path fill="#4053d6" d="M12 2C6.5 2 2 4.2 2 7v10c0 2.8 4.5 5 10 5s10-2.2 10-5V7c0-2.8-4.5-5-10-5zm0 2.5c4.7 0 8 1.6 8 2.5s-3.3 2.5-8 2.5-8-1.6-8-2.5 3.3-2.5 8-2.5zM4 10.2c1.8 1.1 4.7 1.8 8 1.8s6.2-.7 8-1.8V12c0 .9-3.3 2.5-8 2.5S4 12.9 4 12v-1.8zm0 5c1.8 1.1 4.7 1.8 8 1.8s6.2-.7 8-1.8V17c0 .9-3.3 2.5-8 2.5S4 17.9 4 17v-1.8z"/>"##,
        },
    );

    // --- Infra, CI/CD & Observability Tooling --------------------------------
    vendored!("docker", "#2496ed", "docker.svg");
    vendored!("kubernetes", "#326ce5", "kubernetes.svg");
    vendored!("nginx", "#009639", "nginx.svg");
    vendored!("terraform", "#844fba", "terraform.svg");
    vendored!("ansible", "#ee0000", "ansible.svg");
    vendored!("grafana", "#f46800", "grafana.svg");
    vendored!("prometheus", "#e6522c", "prometheus.svg");
    vendored!("jenkins", "#d24939", "jenkins.svg");
    vendored!("githubactions", "#2088ff", "githubactions.svg");
    vendored!("gitlab", "#fc6d26", "gitlab.svg");
    vendored!("github", "#181717", "github.svg");

    // --- Web / Backend Frameworks ---------------------------------------------
    vendored!("react", "#61dafb", "react.svg");
    vendored!("vuejs", "#4fc08d", "vuejs.svg");
    vendored!("angular", "#0f0f11", "angular.svg");
    vendored!("django", "#092e20", "django.svg");
    vendored!("flask", "#3babc3", "flask.svg");
    vendored!("fastapi", "#009688", "fastapi.svg");
    vendored!("spring", "#000000", "spring.svg");
    vendored!("express", "#0a0a0a", "express.svg");
    vendored!("nextjs", "#000000", "nextjs.svg");
    vendored!("dotnet", "#512bd4", "dotnet.svg");
    vendored!("laravel", "#ff2d20", "laravel.svg");
    vendored!("rails", "#d30001", "rails.svg");

    // --- API & Auth ------------------------------------------------------------
    vendored!("graphql", "#e10098", "graphql.svg");
    vendored!("apollographql", "#311c87", "apollographql.svg");
    vendored!("stripe", "#635bff", "stripe.svg");
    vendored!("auth0", "#eb5424", "auth0.svg");
    vendored!("okta", "#007dc1", "okta.svg");

    // --- Generic (non-brand) shapes -------------------------------------------

    // Generic DB / Table Cylinder: 3D data storage cylinder
    m.insert(
        "database",
        IconDef {
            name: "database",
            default_color: "#0284c7",
            svg_body: r##"<ellipse cx="12" cy="5.5" rx="8" ry="3" fill="#0284c7"/><path fill="#0284c7" d="M4 5.5v13c0 1.7 3.6 3 8 3s8-1.3 8-3v-13H4zm8 14.5c-3.5 0-6.5-.9-7.5-2V9.8c1.8 1.1 4.5 1.7 7.5 1.7s5.7-.6 7.5-1.7V17c-1 1.1-4 2-7.5 2z"/>"##,
        },
    );

    m.insert("table", m.get("database").unwrap().clone());

    // User / Client / Person: Clean flat avatar
    m.insert(
        "user",
        IconDef {
            name: "user",
            default_color: "#64748b",
            svg_body: r##"<circle cx="12" cy="7" r="4" fill="#64748b"/><path fill="#64748b" d="M4 21v-2a6 6 0 0 1 6-6h4a6 6 0 0 1 6 6v2H4z"/>"##,
        },
    );

    // --- Category glyphs (rdg's own line icons) --------------------------------
    // Minimal 24×24 stroke icons marking what a node *is* rather than whose product it
    // is — drawn in the theme's ink so they carry meaning in black-and-white themes
    // too. `currentColor` is replaced by the requested colour when rendered.
    for (key, body) in GLYPHS {
        m.insert(*key, IconDef { name: key, default_color: "#64748b", svg_body: body });
    }

    m
});

/// Category glyph keys and their stroke bodies (see the loop above).
const GLYPHS: &[(&str, &str)] = &[
    ("glyph-service", r#"<path d="M9 7l-5 5 5 5M15 7l5 5-5 5"/>"#),
    ("glyph-gateway", r#"<path d="M4 8h13l-3-3M20 16H7l3 3"/>"#),
    ("glyph-database", r#"<ellipse cx="12" cy="6" rx="7" ry="3"/><path d="M5 6v12c0 1.7 3.1 3 7 3s7-1.3 7-3V6M5 12c0 1.7 3.1 3 7 3s7-1.3 7-3"/>"#),
    ("glyph-cache", r#"<path d="M13 3 5 14h6l-1 7 8-11h-6l1-7z"/>"#),
    ("glyph-queue", r#"<path d="M4 7h16M4 12h16M4 17h16"/>"#),
    ("glyph-cloud", r#"<path d="M7 18a4 4 0 0 1-.5-7.97A6 6 0 0 1 18 9.5a4.25 4.25 0 0 1 .25 8.5H7z"/>"#),
    ("glyph-security", r#"<path d="M12 3 5 6v5c0 4.5 3 8.5 7 10 4-1.5 7-5.5 7-10V6l-7-3z"/>"#),
    ("glyph-external", r#"<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c2.5 2.6 3.8 5.6 3.8 9s-1.3 6.4-3.8 9c-2.5-2.6-3.8-5.6-3.8-9S9.5 5.6 12 3z"/>"#),
    ("glyph-frontend", r#"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18M7 6.5h.01M10 6.5h.01"/>"#),
    ("glyph-user", r#"<circle cx="12" cy="8" r="4"/><path d="M4 21c0-4 3.6-7 8-7s8 3 8 7"/>"#),
    ("glyph-function", r#"<path d="M6 20 12 9M9 4h2l7 16"/>"#),
    ("glyph-storage", r#"<path d="M4 8h16l-1.5 12h-13L4 8zM3 4h18v4H3z"/>"#),
    ("glyph-decision", r#"<path d="M12 3l9 9-9 9-9-9z"/>"#),
    ("glyph-generic", r#"<rect x="4" y="4" width="16" height="16" rx="3"/>"#),
    // Network pieces that share the edge & cloud colour, told apart by their mark: a
    // load balancer splits one arrow into three, a CDN is an origin ringed by edge nodes,
    // DNS is a signpost, NAT is two arrows crossing a boundary.
    ("glyph-lb", r#"<path d="M2 12h6M8 12c3.5 0 3.5-7 7-7h5M8 12h12M8 12c3.5 0 3.5 7 7 7h5M18 3l2 2-2 2M18 10l2 2-2 2M18 17l2 2-2 2"/>"#),
    (
        "glyph-cdn",
        r#"<circle cx="12" cy="12" r="2"/><circle cx="12" cy="3.5" r="2"/><circle cx="19.36" cy="16.25" r="2"/><circle cx="4.64" cy="16.25" r="2"/><path d="M15.18 4.12A8.5 8.5 0 0 1 20.42 13.18M17.23 18.7A8.5 8.5 0 0 1 6.77 18.7M3.58 13.18A8.5 8.5 0 0 1 8.82 4.12"/>"#,
    ),
    ("glyph-dns", r#"<path d="M12 3v18M12 5h7l2 2.5-2 2.5h-7M12 12H5l-2 2.5 2 2.5h7"/>"#),
    ("glyph-nat", r#"<path d="M12 3v3M12 10.5v3M12 18v3M3 8.5h15l-3-3M21 15.5H6l3 3"/>"#),
];

include!(concat!(env!("OUT_DIR"), "/color_icons.rs"));

/// How an icon is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconStyle<'a> {
    /// The full-colour logo where one is vendored, else the glyph in its brand colour.
    Color,
    /// The single-colour glyph in this ink (e.g. `"#111827"`), for black-and-white themes.
    Mono(&'a str),
}

/// Icons registered at run time (`icons:` in the YAML, or a node's `icon: file.svg`):
/// key → standalone SVG document. They behave like full-colour logos.
static CUSTOM: LazyLock<RwLock<HashMap<String, String>>> = LazyLock::new(|| RwLock::new(HashMap::new()));

/// Registers (or replaces) a custom icon under `key` (case-insensitive). `svg` must be a
/// standalone `<svg>` document; it is drawn as a full-colour logo wherever `key` is used.
///
/// # Errors
/// When `svg` holds no `<svg` element.
pub fn register_icon(key: &str, svg: &str) -> anyhow::Result<()> {
    let doc = strip_prolog(svg.trim());
    if !doc.starts_with("<svg") || !doc.contains("</svg>") {
        anyhow::bail!("icon `{key}`: not an SVG document (expected `<svg …>…</svg>`)");
    }
    let mut doc = doc.to_string();
    // A document without a viewBox scales by width/height; give it one so the renderers
    // can fit it into any box.
    if !doc[..doc.find('>').unwrap_or(doc.len())].contains("viewBox") {
        let dim = |name: &str| doc[..doc.find('>').unwrap_or(doc.len())].split(&format!("{name}=\"")).nth(1).and_then(|r| r.split('"').next()).and_then(|v| v.trim_end_matches("px").parse::<f64>().ok());
        let (w, h) = (dim("width").unwrap_or(24.0), dim("height").unwrap_or(24.0));
        doc = doc.replacen("<svg", &format!("<svg viewBox=\"0 0 {w} {h}\""), 1);
    }
    CUSTOM.write().map_err(|e| anyhow::anyhow!("{e}"))?.insert(key.trim().to_ascii_lowercase(), doc);
    Ok(())
}

fn custom_icon(key: &str) -> Option<String> {
    CUSTOM.read().ok()?.get(&key.trim().to_ascii_lowercase()).cloned()
}

fn color_logo(key: &str) -> Option<&'static str> {
    let k = key.trim().to_ascii_lowercase();
    COLOR_ICONS.binary_search_by(|(c, _)| c.cmp(&k.as_str())).ok().map(|i| COLOR_ICONS[i].1)
}

/// Whether `key` names any icon rdg can draw: a glyph, a hand-drawn mark, a
/// full-colour logo (the set `--list-icons` prints) or a registered custom icon.
pub fn has_icon(key: &str) -> bool {
    get_icon(key).is_some() || has_color_logo(key)
}

/// Whether `key` has a full-colour logo (a real product mark or a custom icon, as
/// opposed to a glyph).
pub fn has_color_logo(key: &str) -> bool {
    color_logo(key).is_some() || custom_icon(key).is_some()
}

/// Whether `key` is a category glyph (`glyph-*`) rather than a product mark.
pub fn is_glyph(key: &str) -> bool {
    key.starts_with("glyph-")
}

/// The colour of a mark rdg draws in one ink and may recolour (a glyph, a hand-drawn
/// shape); `None` for a logo with colours of its own, a custom icon or an unknown key.
pub fn one_colour(key: &str) -> Option<&'static str> {
    get_icon(key).filter(|_| !has_color_logo(key)).map(|i| i.default_color)
}

/// Where a document writes a paint: the value of each `fill`, `stroke` and `stop-color`,
/// as an attribute or a style property.
fn paint_values(doc: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    for prop in ["fill", "stroke", "stop-color"] {
        for (i, _) in doc.match_indices(prop).filter(|(i, _)| !doc[..*i].ends_with(|c: char| c.is_alphanumeric() || c == '-')) {
            let at = i + prop.len();
            if let Some(v) = doc[at..].strip_prefix("=\"").or_else(|| doc[at..].strip_prefix(':')) {
                let start = doc.len() - v.len();
                out.push(start..start + v.find(['"', ';', '}']).unwrap_or(v.len()));
            }
        }
    }
    out
}

/// The tags of the shapes that set no fill, nor any group round them: SVG fills them black.
fn unfilled_shapes(doc: &str) -> Vec<&str> {
    let mut out = Vec::new();
    // Whether each open element settles the fill of the shapes in it (a clip path paints nothing).
    let mut settled = vec![false];
    for tag in doc.split('<').skip(1).filter_map(|t| t.split('>').next()) {
        let name = tag.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
        if tag.starts_with('/') {
            settled.pop();
        } else if !tag.starts_with(['?', '!']) {
            let own = tag.contains(" fill=") || tag.contains("fill:") || tag.contains(" class=") || matches!(name, "defs" | "clipPath" | "mask");
            let here = own || settled.last() == Some(&true);
            if !here && matches!(name, "path" | "circle" | "ellipse" | "rect" | "polygon" | "polyline") {
                out.push(tag);
            }
            if !tag.ends_with('/') {
                settled.push(here);
            }
        }
    }
    out
}

/// Every colour the full-colour icon paints with, as written: its fills, strokes and
/// gradient stops, and black for a shape that sets no fill (SVG's default).
pub fn icon_colours(key: &str) -> Vec<String> {
    let doc = icon_document(key, IconStyle::Color).unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    let mut add = |c: &str| {
        let c = c.trim().to_ascii_lowercase();
        if !c.is_empty() && c != "none" && !c.starts_with("url(") && !out.contains(&c) {
            out.push(c);
        }
    };
    for value in paint_values(&doc) {
        add(&doc[value]);
    }
    if !unfilled_shapes(&doc).is_empty() {
        add("#000000");
    }
    out
}

/// Replaces every fill/stroke colour (and `currentColor`) in a glyph body with `ink`.
fn recolor(body: &str, ink: &str) -> String {
    let mut out = body.replace("currentColor", ink);
    for attr in ["fill=\"#", "stroke=\"#"] {
        let mut res = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(i) = rest.find(attr) {
            res.push_str(&rest[..i + attr.len() - 1]);
            let after = &rest[i + attr.len() - 1..];
            let end = after[1..].find('"').map_or(after.len(), |e| e + 1);
            res.push_str(ink);
            rest = &after[end..];
        }
        res.push_str(rest);
        out = res;
    }
    out
}

/// A custom icon in one ink. Its darkest colour takes the ink, near-white the paper, and
/// the others even steps between by lightness, so a shape on a shape of another colour
/// still shows (docs section 436).
fn custom_in_ink(doc: &str, ink: &str) -> String {
    // One spelling per colour; `None` for a value that is no colour of the icon's own.
    let spelled = |c: &str| match c.trim().to_ascii_lowercase().as_str() {
        "" | "none" | "transparent" | "inherit" => None,
        c if c.starts_with("url(") => None,
        "black" | "currentcolor" => Some(Paint::Rgb([0; 3])),
        "white" => Some(Paint::Rgb([255; 3])),
        c => Some(rgb(c).map_or_else(|| Paint::Other(c.to_string()), Paint::Rgb)),
    };
    let mut colours: Vec<Paint> = Vec::new();
    // A line that sets only its stroke has no fill to see, though SVG gives it a black one.
    let black = unfilled_shapes(doc).iter().any(|t| !t.contains("stroke")).then_some("black");
    for c in paint_values(doc).into_iter().map(|v| &doc[v]).chain(black).filter_map(spelled) {
        if !colours.contains(&c) {
            colours.push(c);
        }
    }
    colours.sort_by(|a, b| a.luma().total_cmp(&b.luma()));
    // The lightest step short of the paper still shows on it.
    let steps = colours.iter().skip(1).filter(|c| c.luma() <= 0.9).count().max(1) as f64;
    let (from, paper) = (rgb(ink).unwrap_or([0; 3]), if is_light(ink) { 0.0 } else { 255.0 });
    let tone = |c: &Paint| match colours.iter().position(|o| o == c) {
        None | Some(0) => ink.to_string(),
        Some(i) => {
            let t = if c.luma() > 0.9 { 1.0 } else { 0.6 * i as f64 / steps };
            let [r, g, b] = from.map(|v| (f64::from(v) + (paper - f64::from(v)) * t).round() as u8);
            format!("#{r:02x}{g:02x}{b:02x}")
        }
    };
    let mut out = doc.to_string();
    let mut values = paint_values(doc);
    values.sort_by_key(|v| std::cmp::Reverse(v.start));
    for v in values {
        if let Some(c) = spelled(&doc[v.clone()]) {
            // A see-through shade (`#rrggbbaa`) stays see-through.
            let alpha = doc[v.clone()].trim().strip_prefix('#').and_then(|h| h.get(6..8)).unwrap_or("");
            out.replace_range(v, &format!("{}{alpha}", tone(&c)));
        }
    }
    // A shape that sets no fill is black, the darkest there is.
    let open = out.find('>').map_or(0, |i| i + 1);
    if let Some(close) = out.rfind("</svg>").filter(|_| !out[..open].contains(" fill=")) {
        out.insert_str(close, "</g>");
        out.insert_str(open, &format!("<g fill=\"{ink}\">"));
    }
    out
}

/// A colour as an icon writes it: read as RGB, or kept by name.
#[derive(PartialEq)]
enum Paint {
    Rgb([u8; 3]),
    Other(String),
}

impl Paint {
    /// Rec. 709 luma, 0 to 1; the middle for a colour rdg cannot read.
    fn luma(&self) -> f64 {
        match self {
            Paint::Rgb(c) => luma(*c),
            Paint::Other(_) => 0.5,
        }
    }
}

/// The icon as a standalone SVG document.
pub fn icon_document(key: &str, style: IconStyle) -> Option<String> {
    let glyph_doc = |icon: &IconDef, ink: Option<&str>| {
        let stroke_glyph = is_glyph(icon.name);
        let body = match ink {
            Some(c) => recolor(icon.svg_body, c),
            None if stroke_glyph => recolor(icon.svg_body, icon.default_color),
            None => icon.svg_body.to_string(),
        };
        let wrap = if stroke_glyph {
            r#" fill="none" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor""#
        } else {
            ""
        };
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><g{wrap}>{body}</g></svg>"#)
            .replace("stroke=\"currentColor\"", &format!("stroke=\"{}\"", ink.unwrap_or(icon.default_color)))
    };
    if let Some(doc) = custom_icon(key) {
        return Some(match style {
            IconStyle::Color => doc,
            IconStyle::Mono(ink) => custom_in_ink(&doc, ink),
        });
    }
    match style {
        IconStyle::Color => match color_logo(key) {
            Some(doc) => Some(strip_prolog(doc).to_string()),
            None => get_icon(key).map(|i| glyph_doc(i, None)),
        },
        IconStyle::Mono(ink) => match get_icon(key) {
            Some(i) => Some(glyph_doc(i, Some(ink))),
            // Only a colour logo exists: draw it desaturated, and as its negative when the
            // ink is light (a dark canvas), so its marks stand on the ink's side.
            None => color_logo(key).map(|doc| {
                let (vb, inner) = split_svg(strip_prolog(doc));
                let filter = if is_light(ink) {
                    r#"<filter id="mono" color-interpolation-filters="sRGB"><feColorMatrix type="matrix" values="-0.2126 -0.7152 -0.0722 0 1 -0.2126 -0.7152 -0.0722 0 1 -0.2126 -0.7152 -0.0722 0 1 0 0 0 1 0"/></filter>"#
                } else {
                    r#"<filter id="mono"><feColorMatrix type="saturate" values="0"/></filter>"#
                };
                // A logo that links its own parts needs the prefix declared to parse alone.
                let xlink = if inner.contains("xlink:") { r#" xmlns:xlink="http://www.w3.org/1999/xlink""# } else { "" };
                format!(r#"<svg xmlns="http://www.w3.org/2000/svg"{xlink} viewBox="{vb}">{filter}<g filter="url(#mono)">{inner}</g></svg>"#)
            }),
        },
    }
}

/// A `#rgb` / `#rrggbb` colour (an alpha after it is dropped).
fn rgb(hex: &str) -> Option<[u8; 3]> {
    let h = hex.strip_prefix('#').filter(|h| h.is_ascii())?;
    let h: String = if h.len() < 6 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
    let ch = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([ch(0)?, ch(2)?, ch(4)?])
}

/// Rec. 709 luma, 0 to 1.
fn luma([r, g, b]: [u8; 3]) -> f64 {
    (0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)) / 255.0
}

/// Whether a `#rgb` / `#rrggbb` colour is light (luma over one half).
fn is_light(hex: &str) -> bool {
    rgb(hex).is_some_and(|c| luma(c) > 0.5)
}

fn strip_prolog(doc: &str) -> &str {
    doc.find("<svg").map_or(doc, |i| &doc[i..])
}

/// `(viewBox, inner markup)` of a standalone SVG document.
fn split_svg(doc: &str) -> (String, &str) {
    let open_end = doc.find('>').map_or(0, |i| i + 1);
    let open = &doc[..open_end];
    let vb = open
        .split("viewBox=\"")
        .nth(1)
        .and_then(|r| r.split('"').next())
        .unwrap_or("0 0 24 24")
        .to_string();
    let close = doc.rfind("</svg>").unwrap_or(doc.len());
    (vb, &doc[open_end..close])
}

/// Prefixes every `id` (and its `#id` references) so several copies of one icon can
/// share an SVG document without their gradients/clip paths colliding.
fn prefix_ids(markup: &str, prefix: &str) -> String {
    let mut out = markup.replace("id=\"", &format!("id=\"{prefix}"));
    out = out.replace("url(#", &format!("url(#{prefix}"));
    out = out.replace("href=\"#", &format!("href=\"#{prefix}"));
    out
}

/// The icon as a data URI (for draw.io image cells).
pub fn icon_as_data_uri(key: &str, style: IconStyle) -> Option<String> {
    Some(data_uri(&icon_document(key, style)?))
}

/// An SVG document as a data URI.
pub fn data_uri(doc: &str) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(doc.as_bytes());
    format!("data:image/svg+xml;base64,{b64}")
}

/// The icon as a nested `<svg>` element at `(x, y)`, `size` px square, for embedding in
/// an SVG document; `id_prefix` must be unique per embedded copy.
pub fn render_icon_svg(key: &str, style: IconStyle, x: f64, y: f64, size: f64, id_prefix: &str) -> Option<String> {
    Some(nested_svg(&icon_document(key, style)?, x, y, size, id_prefix))
}

/// [`render_icon_svg`] for a document already at hand.
pub fn nested_svg(doc: &str, x: f64, y: f64, size: f64, id_prefix: &str) -> String {
    let (vb, inner) = split_svg(doc);
    format!(
        r#"<svg class="node-tech-icon" x="{x:.1}" y="{y:.1}" width="{size:.1}" height="{size:.1}" viewBox="{vb}" preserveAspectRatio="xMidYMid meet">{}</svg>"#,
        prefix_ids(inner, id_prefix)
    )
}

// ---------------------------------------------------------------------------
// Detection & Lookup Helpers
// ---------------------------------------------------------------------------

/// Every icon key, sorted — what `icon:` accepts and what `rdg` can suggest from.
pub fn icon_keys() -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = ICONS.keys().copied().chain(COLOR_ICONS.iter().map(|(k, _)| *k)).collect();
    keys.sort_unstable();
    keys.dedup();
    keys
}

/// Retrieve an icon definition by key.
pub fn get_icon(key: &str) -> Option<&'static IconDef> {
    let lower = key.trim().to_ascii_lowercase();
    ICONS.get(lower.as_str())
}

/// Maps a cloud provider hint (`aws`, `gcp`, `azure`, ...) to an icon key, when one is
/// available. Azure has no entry — Simple Icons carries no Microsoft-family marks (see
/// `assets/THIRD_PARTY_LICENSES.md`) and no hand-drawn Azure approximation exists (yet).
pub fn detect_provider(provider: &str) -> Option<&'static str> {
    match provider.trim().to_ascii_lowercase().as_str() {
        "aws" | "amazon" | "amazon_web_services" => Some("aws"),
        "gcp" | "google" | "googlecloud" | "google_cloud" | "google cloud" => Some("googlecloud"),
        _ => None,
    }
}

/// Detect a programming language key from the fields an author states technology in:
/// `language`, else a language or framework named in `technology`. A name or a tooltip
/// is never read: "SWIFT" is a bank network, "External rails" are payment rails.
pub fn detect_language(explicit_lang: Option<&str>, tech: Option<&str>) -> Option<&'static str> {
    if let Some(l) = explicit_lang {
        let clean = l.trim().to_ascii_lowercase();
        let key = match clean.as_str() {
            "rs" | "rust" => "rust",
            "py" | "python" | "python3" => "python",
            "go" | "golang" => "go",
            "ts" | "typescript" => "typescript",
            "js" | "javascript" | "node" | "nodejs" => "javascript",
            "java" | "jvm" => "java",
            "kt" | "kotlin" => "kotlin",
            "cs" | "c#" | "csharp" | "dotnet" | ".net" => "csharp",
            "cpp" | "c++" => "cpp",
            "rb" | "ruby" => "ruby",
            "swift" => "swift",
            "php" => "php",
            "scala" => "scala",
            "ex" | "exs" | "elixir" => "elixir",
            "dart" => "dart",
            "r" => "r",
            "pl" | "perl" => "perl",
            "lua" => "lua",
            _ => "",
        };
        if !key.is_empty() {
            return Some(key);
        }
    }

    // Inspect the technology text for bracketed or prominent tags
    fn has_word(text: &str, word: &str) -> bool {
        text.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
            .any(|w| w.eq_ignore_ascii_case(word))
    }

    let lower = tech.unwrap_or("").to_ascii_lowercase();
    if has_word(&lower, "rust")
        || lower.contains("[rust]")
        || has_word(&lower, "tokio")
        || has_word(&lower, "axum")
    {
        return Some("rust");
    }
    if has_word(&lower, "python")
        || lower.contains("[python]")
        || has_word(&lower, "fastapi")
        || has_word(&lower, "django")
        || has_word(&lower, "flask")
    {
        return Some("python");
    }
    if has_word(&lower, "golang")
        || lower.contains("[go]")
        || has_word(&lower, "gin")
        || has_word(&lower, "gorilla")
    {
        return Some("go");
    }
    if has_word(&lower, "typescript") || lower.contains("[ts]") || lower.contains("[typescript]")
    {
        return Some("typescript");
    }
    if has_word(&lower, "javascript")
        || lower.contains("[js]")
        || has_word(&lower, "nodejs")
        || lower.contains("node.js")
    {
        return Some("node");
    }
    if lower.contains("[java]") || has_word(&lower, "java") || has_word(&lower, "spring") {
        return Some("java");
    }
    if has_word(&lower, "kotlin") || lower.contains("[kotlin]") {
        return Some("kotlin");
    }
    let is_csharp_dotnet = lower.contains("c#")
        || lower.contains("[c#]")
        || has_word(&lower, "csharp")
        || has_word(&lower, "dotnet")
        || lower.contains("[.net]")
        || lower.split_whitespace().any(|w| {
            let trimmed =
                w.trim_matches(|c: char| !c.is_alphanumeric() && c != '.' && c != '#');
            trimmed == ".net"
                || trimmed == "asp.net"
                || trimmed.starts_with(".net-")
                || trimmed.starts_with(".net/")
        });
    if is_csharp_dotnet {
        return Some("csharp");
    }
    if lower.contains("c++") || has_word(&lower, "cpp") {
        return Some("cpp");
    }
    if has_word(&lower, "ruby") || has_word(&lower, "rails") {
        return Some("ruby");
    }
    if has_word(&lower, "swift") {
        return Some("swift");
    }
    if has_word(&lower, "php") || lower.contains("laravel") {
        return Some("php");
    }
    if has_word(&lower, "scala") || has_word(&lower, "akka") {
        return Some("scala");
    }
    if has_word(&lower, "elixir") || has_word(&lower, "phoenix") {
        return Some("elixir");
    }
    if has_word(&lower, "flutter") || has_word(&lower, "dart") {
        return Some("dart");
    }
    if has_word(&lower, "perl") {
        return Some("perl");
    }
    if has_word(&lower, "lua") {
        return Some("lua");
    }

    None
}

/// Detect a database engine key from `db_type`, `technology`, the node type, or the
/// label of a store (database, queue, cache, storage) — never of any other node.
pub fn detect_database(
    explicit_db: Option<&str>,
    tech: Option<&str>,
    label: &str,
    node_type: &str,
) -> Option<&'static str> {
    if let Some(db) = explicit_db {
        let clean = db.trim().to_ascii_lowercase();
        let key = match clean.as_str() {
            "postgres" | "postgresql" | "pg" | "psql" => "postgres",
            "mysql" => "mysql",
            "redis" => "redis",
            "mongodb" | "mongo" => "mongodb",
            "dynamodb" | "dynamo" => "dynamodb",
            "kafka" => "kafka",
            "cassandra" => "cassandra",
            "sqlite" => "sqlite",
            "elastic" | "elasticsearch" => "elasticsearch",
            "rabbitmq" | "rabbit" | "amqp" => "rabbitmq",
            "mariadb" => "mariadb",
            "neo4j" => "neo4j",
            "influxdb" | "influx" => "influxdb",
            "cockroachdb" | "cockroach" => "cockroachdb",
            "table" | "entity" => "table",
            "db" | "database" => "database",
            _ => "",
        };
        if !key.is_empty() {
            return Some(key);
        }
    }

    // A store's name may state its engine ("Orders Postgres"); any other node's name is
    // only a name ("Elastic load balancer", "Kafka consumer").
    let is_store = matches!(
        node_type.to_ascii_lowercase().as_str(),
        "database" | "db" | "storage" | "queue" | "broker" | "bus" | "cache" | "redis" | "memcache"
    );
    let haystacks = [tech.unwrap_or(""), if is_store { label } else { "" }, node_type];
    for hay in haystacks {
        let lower = hay.to_ascii_lowercase();
        if lower.contains("postgres") || lower.contains("psql") {
            return Some("postgres");
        }
        if lower.contains("mysql") {
            return Some("mysql");
        }
        if lower.contains("redis") {
            return Some("redis");
        }
        if lower.contains("mongodb") || lower.contains("mongo") {
            return Some("mongodb");
        }
        if lower.contains("dynamodb") || lower.contains("dynamo") {
            return Some("dynamodb");
        }
        if lower.contains("kafka") {
            return Some("kafka");
        }
        if lower.contains("cassandra") {
            return Some("cassandra");
        }
        if lower.contains("sqlite") {
            return Some("sqlite");
        }
        if lower.contains("elasticsearch") || lower.contains("elastic") {
            return Some("elasticsearch");
        }
        if lower.contains("rabbitmq") || lower.contains("rabbit") {
            return Some("rabbitmq");
        }
        if lower.contains("mariadb") {
            return Some("mariadb");
        }
        if lower.contains("neo4j") {
            return Some("neo4j");
        }
        if lower.contains("influxdb") || lower.contains("influx") {
            return Some("influxdb");
        }
        if lower.contains("cockroach") {
            return Some("cockroachdb");
        }
    }

    if matches!(
        node_type.to_ascii_lowercase().as_str(),
        "table" | "entity" | "record"
    ) {
        return Some("table");
    }
    if matches!(
        node_type.to_ascii_lowercase().as_str(),
        "database" | "db" | "storage"
    ) {
        return Some("database");
    }

    None
}

/// Generates a self-contained RFC 2397 Data URI (`data:image/svg+xml;base64,...`)
/// for embedding in draw.io `<img>` elements.
/// Renders the vector icon as an inline SVG `<g>` transformed to `(x, y)` with given size.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_logos_and_mono_glyphs() {
        assert!(has_color_logo("postgres") && has_color_logo("kafka"));
        let colour = icon_document("postgres", IconStyle::Color).unwrap();
        assert!(colour.contains("viewBox=\"0 0 128 128\""), "devicon logo expected");
        let mono = icon_document("postgres", IconStyle::Mono("#111111")).unwrap();
        assert!(mono.contains("#111111") && !mono.contains("#4169E1"));
        let glyph = icon_document("glyph-database", IconStyle::Mono("#222222")).unwrap();
        // A custom icon registered at run time is a colour logo under its key, in any
        // case, and gains a viewBox when it had none.
        register_icon("Acme", r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><circle cx="16" cy="16" r="14" fill="#f59e0b"/></svg>"##).unwrap();
        assert!(has_icon("acme") && has_color_logo("ACME") && !is_glyph("acme"));
        let doc = icon_document("acme", IconStyle::Color).unwrap();
        assert!(doc.contains("viewBox=\"0 0 32 32\"") && doc.contains("#f59e0b"));
        assert!(icon_document("acme", IconStyle::Mono("#000000")).unwrap().contains("fill=\"#000000\""));
        assert!(register_icon("bad", "not svg").is_err());
        assert!(glyph.contains("stroke=\"#222222\"") && !glyph.contains("currentColor"));
        // Logo-only keys still render in mono, desaturated.
        assert!(icon_document("zig", IconStyle::Mono("#000")).unwrap().contains("saturate"));
        // In a light ink (a dark canvas) as its negative, so a dark mark comes out light.
        assert!(icon_document("sentry", IconStyle::Mono("#fafafa")).unwrap().contains("values=\"-0.2126 "));
    }

    #[test]
    fn a_custom_icons_figure_still_shows_on_its_ground_in_one_ink() {
        // The figure white, of the ground's own lightness, named, and in a style.
        let figures = [r##"fill="#fff""##, r##"fill="#1f7a1f""##, r#"fill="yellow""#, r##"style="stroke:none;fill:#1f7a1f""##];
        for (n, figure) in figures.into_iter().enumerate() {
            let key = format!("figure-{n}");
            register_icon(&key, &format!(r##"<svg viewBox="0 0 32 32"><circle cx="16" cy="16" r="14" fill="#d62728"/><path d="M9 20l7-10 7 10z" {figure}/></svg>"##)).unwrap();
            for ink in ["#0a0a0a", "#fafafa"] {
                let doc = icon_document(&key, IconStyle::Mono(ink)).unwrap();
                let shapes = &doc[doc.find("<circle").unwrap()..];
                let tones: Vec<[u8; 3]> = paint_values(shapes).into_iter().filter_map(|v| rgb(&shapes[v])).collect();
                let [a, b] = tones[..] else { panic!("{figure} in {ink}: {doc}") };
                assert!((luma(a) - luma(b)).abs() > 0.5, "{figure} in {ink}: {a:?} on {b:?}");
                assert!(tones.iter().all(|[r, g, b]| r == g && g == b), "{figure} in {ink}: greys only, {doc}");
            }
        }
    }

    #[test]
    fn a_line_with_no_fill_of_its_own_does_not_grey_a_custom_icons_ground() {
        let doc = |mark: &str| {
            register_icon("lined", &format!(r##"<svg viewBox="0 0 48 48"><rect width="48" height="48" fill="#0f766e"/><path d="M12 18h24" {mark}/></svg>"##)).unwrap();
            icon_document("lined", IconStyle::Mono("#0a0a0a")).unwrap()
        };
        let lined = doc(r##"stroke="#fff""##);
        assert!(lined.contains(r##"height="48" fill="#0a0a0a""##) && lined.contains(r##"stroke="#ffffff""##), "{lined}");
        // A shape that does show its default black keeps off its ground.
        assert!(!doc("").contains(r##"height="48" fill="#0a0a0a""##));
    }

    #[test]
    fn a_one_ink_logo_that_links_its_parts_parses_alone() {
        for key in icon_keys() {
            let doc = icon_document(key, IconStyle::Mono("#0a0a0a")).unwrap();
            assert!(!doc.contains("xlink:href") || doc.contains("xmlns:xlink="), "{key}");
        }
    }

    #[test]
    fn a_logos_colours_are_read_from_its_drawing_and_a_glyph_has_one() {
        assert_eq!(icon_colours("typescript"), ["#fff", "#007acc"]);
        assert_eq!(icon_colours("kotlin"), ["#e44857", "#c711e1", "#7f52ff"], "a gradient's stops");
        assert_eq!(icon_colours("rust"), ["#000000"], "a shape with no fill is black");
        register_icon("styled", r##"<svg viewBox="0 0 9 9"><g fill="#ABCDEF"><path d="M0 0h9"/></g><path style="fill:none;stroke:#123456" d="M0 0h9"/></svg>"##).unwrap();
        assert_eq!(icon_colours("styled"), ["#abcdef", "#123456"]);
        assert_eq!(one_colour("user"), Some("#64748b"));
        assert!(one_colour("glyph-queue").is_some());
        assert!(["rust", "kafka", "styled", "nope"].iter().all(|k| one_colour(k).is_none()));
    }

    #[test]
    fn inline_icons_get_unique_ids() {
        let a = render_icon_svg("kubernetes", IconStyle::Color, 0.0, 0.0, 20.0, "n1-").unwrap();
        assert!(a.starts_with("<svg class=\"node-tech-icon\" x=\"0.0\""));
        if a.contains("id=\"") {
            assert!(a.contains("id=\"n1-"));
        }
    }

    #[test]
    fn language_cues_match_whole_words_only() {
        // Substrings of ordinary words used to pick an icon: "trails" → Ruby,
        // "scalable" → Scala, "trust" → Rust.
        for text in ["Audit log history, login trails", "highly scalable store", "zero trust gateway", "offspring"] {
            assert_eq!(detect_language(None, Some(text)), None, "{text}");
        }
        assert_eq!(detect_language(None, Some("Rails 7")), Some("ruby"));
        assert_eq!(detect_language(None, Some("Spring Boot service")), Some("java"));
    }

    #[test]
    fn test_icon_lookup_and_data_uri() {
        let rust_uri = icon_as_data_uri("rust", IconStyle::Color).expect("rust icon must exist");
        assert!(rust_uri.starts_with("data:image/svg+xml;base64,"));

        let pg_uri = icon_as_data_uri("postgres", IconStyle::Color).expect("postgres icon must exist");
        assert!(pg_uri.starts_with("data:image/svg+xml;base64,"));

        let user_uri = icon_as_data_uri("user", IconStyle::Color).expect("user icon must exist");
        assert!(user_uri.starts_with("data:image/svg+xml;base64,"));
    }

    #[test]
    fn test_detect_language_and_database() {
        assert_eq!(
            detect_language(Some("rust"), None),
            Some("rust")
        );
        assert_eq!(
            detect_language(None, Some("FastAPI / Python 3.12")),
            Some("python")
        );
        assert_eq!(
            detect_language(None, Some("Billing Svc [Go]")),
            Some("go")
        );

        assert_eq!(
            detect_database(Some("postgres"), None, "User Database", "database"),
            Some("postgres")
        );
        assert_eq!(
            detect_database(None, Some("Redis Cache"), "Sessions", "cache"),
            Some("redis")
        );
        assert_eq!(detect_database(None, None, "users", "table"), Some("table"));
    }

    #[test]
    fn test_render_icon_svg() {
        let svg_g = render_icon_svg("java", IconStyle::Color, 10.0, 20.0, 16.0, "t-").expect("svg rendering");
        assert!(svg_g.contains(r#"x="10.0" y="20.0" width="16.0""#));
        // Mono falls back to the hand-drawn glyph, recoloured.
        let mono = render_icon_svg("java", IconStyle::Mono("#123456"), 0.0, 0.0, 16.0, "t-").unwrap();
        assert!(mono.contains("#123456") && !mono.contains("#5382a1"));
    }

    #[test]
    fn test_detect_language_no_false_positive_domain_names() {
        // "diagrams.net" or any URL should not trigger C# detection
        let res = detect_language(None, Some("Uncompressed mxfile. Open in draw.io desktop or diagrams.net"));
        assert_eq!(res, None);

        // Standalone .net, [.net], or asp.net should trigger C#
        assert_eq!(
            detect_language(None, Some(".NET Core")),
            Some("csharp")
        );
        assert_eq!(
            detect_language(None, Some("Backend [.NET]")),
            Some("csharp")
        );
        assert_eq!(
            detect_language(None, Some("ASP.NET")),
            Some("csharp")
        );

        // "engine" should not trigger "gin" (Go)
        assert_eq!(
            detect_language(None, Some("Hierarchical Layout Engine")),
            None
        );
        // But standalone "gin" or "Gin Gonic" should
        assert_eq!(
            detect_language(None, Some("Gin Gonic")),
            Some("go")
        );
    }

    // -----------------------------------------------------------------------
    // Phase B: vendored Simple Icons coverage
    // -----------------------------------------------------------------------

    #[test]
    fn test_vendored_icons_present_and_well_formed() {
        let keys = [
            "rust",
            "python",
            "go",
            "typescript",
            "javascript",
            "kotlin",
            "cpp",
            "ruby",
            "swift",
            "node",
            "php",
            "scala",
            "elixir",
            "dart",
            "r",
            "perl",
            "lua",
            "googlecloud",
            "cloudflare",
            "vercel",
            "netlify",
            "digitalocean",
            "postgres",
            "mysql",
            "redis",
            "mongodb",
            "cassandra",
            "sqlite",
            "elasticsearch",
            "kafka",
            "rabbitmq",
            "mariadb",
            "neo4j",
            "influxdb",
            "cockroachdb",
            "docker",
            "kubernetes",
            "nginx",
            "terraform",
            "ansible",
            "grafana",
            "prometheus",
            "jenkins",
            "githubactions",
            "gitlab",
            "github",
            "react",
            "vuejs",
            "angular",
            "django",
            "flask",
            "fastapi",
            "spring",
            "express",
            "nextjs",
            "dotnet",
            "laravel",
            "rails",
            "graphql",
            "apollographql",
            "stripe",
            "auth0",
            "okta",
        ];
        for key in keys {
            let icon = get_icon(key).unwrap_or_else(|| panic!("icon '{key}' should be registered"));
            assert!(
                icon.svg_body.contains("<path"),
                "icon '{key}' should contain a <path>"
            );
            assert!(
                icon.svg_body.contains("fill="),
                "icon '{key}' should set a fill color"
            );
        }
    }

    #[test]
    fn test_hand_drawn_icons_kept_for_unavailable_brands() {
        // Brands Simple Icons doesn't carry (Amazon/Microsoft-family, Java, C#) must still work.
        for key in ["java", "csharp", "aws", "dynamodb"] {
            assert!(
                get_icon(key).is_some(),
                "hand-drawn icon '{key}' must still be registered"
            );
        }
    }

    #[test]
    fn test_detect_provider() {
        assert_eq!(detect_provider("aws"), Some("aws"));
        assert_eq!(detect_provider("AWS"), Some("aws"));
        assert_eq!(detect_provider("gcp"), Some("googlecloud"));
        assert_eq!(detect_provider("Google Cloud"), Some("googlecloud"));
        // Azure has no vendored or hand-drawn icon available.
        assert_eq!(detect_provider("azure"), None);
    }

    #[test]
    fn test_detect_language_new_languages() {
        assert_eq!(detect_language(Some("php"), None), Some("php"));
        assert_eq!(
            detect_language(Some("elixir"), None),
            Some("elixir")
        );
        assert_eq!(
            detect_language(None, Some("Payments [Scala]")),
            Some("scala")
        );
        assert_eq!(
            detect_language(None, Some("Flutter")),
            Some("dart")
        );
    }

    #[test]
    fn a_label_names_an_engine_only_on_a_store() {
        assert_eq!(detect_database(None, None, "Orders Postgres", "database"), Some("postgres"));
        assert_eq!(detect_database(None, None, "Kafka consumer", "service"), None);
        assert_eq!(detect_database(None, None, "Elastic load balancer", "proxy"), None);
        assert_eq!(detect_database(None, Some("Redis"), "Session store", "service"), Some("redis"));
    }

    #[test]
    fn test_detect_database_new_engines() {
        assert_eq!(
            detect_database(Some("mariadb"), None, "", "database"),
            Some("mariadb")
        );
        assert_eq!(
            detect_database(None, Some("Neo4j Graph"), "Recs", "database"),
            Some("neo4j")
        );
        assert_eq!(
            detect_database(None, None, "events.rabbitmq", "queue"),
            Some("rabbitmq")
        );
    }

    #[test]
    fn test_unknown_icon_key_returns_none() {
        assert!(get_icon("not-a-real-icon-key").is_none());
        assert!(icon_as_data_uri("not-a-real-icon-key", IconStyle::Color).is_none());
        assert!(render_icon_svg("not-a-real-icon-key", IconStyle::Color, 0.0, 0.0, 10.0, "t-").is_none());
    }
}
