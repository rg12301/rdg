//! Node sizing & text wrapping.

use crate::DesignTokens;

/// Wrap label into lines, respecting existing newlines and breaking on word boundaries.
/// A line too long for `max_chars_per_line` is split into as few lines as it needs,
/// balanced in length (`"Port 4000 · Isolated" / "Traffic"` becomes `"Port 4000 ·" /
/// "Isolated Traffic"`), so a card doesn't grow wide for one line and leave an orphan.
/// Prevents orphan closing delimiters/brackets (like single `}`) from landing alone on a line.
pub fn wrap_label(label: &str, max_chars_per_line: usize) -> Vec<String> {
    let mut result = Vec::new();
    for raw_line in label.split('\n') {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.chars().count() <= max_chars_per_line {
            result.push(trimmed.to_string());
            continue;
        }
        let greedy = wrap_greedy(trimmed, max_chars_per_line);
        let n = greedy.len();
        // Narrowest limit that still needs no more lines than the greedy wrap.
        let total = trimmed.chars().count();
        let mut best = greedy;
        for limit in total.div_ceil(n)..max_chars_per_line {
            let lines = wrap_greedy(trimmed, limit);
            if lines.len() <= n {
                best = lines;
                break;
            }
        }
        result.extend(best);
    }
    if result.is_empty() {
        vec![label.to_string()]
    } else {
        result
    }
}

/// Greedy word wrap of one line at `max` chars (a single word longer than `max` keeps
/// its own line).
fn wrap_greedy(line: &str, max: usize) -> Vec<String> {
    let is_closing = |w: &str| w.chars().all(|c| matches!(c, '}' | ')' | ']' | '>' | ';' | ',' | '.' | ':'));
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in line.split_whitespace() {
        if current.is_empty() {
            current.push_str(word);
        } else if is_closing(word) || current.chars().count() + 1 + word.chars().count() <= max {
            current.push(' ');
            current.push_str(word);
        } else {
            out.push(std::mem::take(&mut current));
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        // Fold an orphan single bracket/punctuation back into the preceding line.
        match out.last_mut() {
            Some(last) if is_closing(current.trim()) => {
                last.push(' ');
                last.push_str(current.trim());
            }
            _ => out.push(current),
        }
    }
    out
}

/// `text` in lines that fill `width` as `measure` reads them. Its own line breaks stay, a
/// word longer than `width` keeps a line to itself, and the last line is not one stray word
/// when the line before it can spare another.
pub fn fill_lines(text: &str, width: f64, measure: impl Fn(&str) -> f64) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.lines() {
        if measure(raw) <= width {
            out.push(raw.to_string());
            continue;
        }
        let mut lines: Vec<Vec<&str>> = Vec::new();
        for word in raw.split_whitespace() {
            match lines.last_mut() {
                Some(line) if measure(&format!("{} {word}", line.join(" "))) <= width => line.push(word),
                _ => lines.push(vec![word]),
            }
        }
        if let [.., before, last] = lines.as_mut_slice()
            && before.len() > 2
            && let [stray] = last[..]
            && measure(&format!("{} {stray}", before[before.len() - 1])) <= width
        {
            last.splice(..0, before.pop());
        }
        out.extend(lines.iter().map(|l| l.join(" ")));
    }
    out
}

/// One rendered line of a node label: its text and whether it's a muted detail line.
#[derive(Debug, Clone, PartialEq)]
pub struct LabelLine {
    pub text: String,
    pub is_subtitle: bool,
}

/// Detail lines render at 10px against the title's 12px bold, so they fit this much
/// more text per line.
pub const SUBTITLE_WRAP_FACTOR: f64 = 1.25;

/// Tokens that join a name split across lines (`petgraph::` / `StableDiGraph`,
/// `payments-bank` / `-connector-service`).
const NAME_JOINERS: [&str; 5] = ["::", ".", "/", "-", "_"];

/// Whether `line` continues a name from the line before it: it starts with a joiner
/// (but isn't a `- ` bullet or an `...` ellipsis).
fn continues_name(line: &str) -> bool {
    NAME_JOINERS.iter().any(|t| line.starts_with(t)) && !line.starts_with("- ") && !line.starts_with("..")
}

/// A node's text as drawn, wrapped and classified: its explicit title / subtitle /
/// description when it has them (see [`explicit_lines`]), else its `label` through
/// [`classify_label`]. The one place sizing and both renderers get node text from.
pub fn node_lines(nd: &rdg_graph::NodeData, max_chars: usize) -> Vec<LabelLine> {
    match &nd.text {
        Some(t) => explicit_lines(t, max_chars),
        None => classify_label(&nd.label, max_chars),
    }
}

/// Lines for text whose roles the author stated: every title line bold (wrapped only at
/// spaces, so a name is never split), then the subtitle and description as muted
/// lines wrapped at [`SUBTITLE_WRAP_FACTOR`] × `max_chars`. `\n` breaks a line anywhere.
pub fn explicit_lines(text: &rdg_schema::NodeText, max_chars: usize) -> Vec<LabelLine> {
    let sub_chars = ((max_chars as f64) * SUBTITLE_WRAP_FACTOR).round() as usize;
    let mut out = Vec::new();
    let mut push = |s: &str, is_subtitle: bool, chars: usize| {
        for raw in s.split('\n').map(str::trim).filter(|l| !l.is_empty()) {
            out.extend(wrap_label(raw, chars).into_iter().map(|text| LabelLine { text, is_subtitle }));
        }
    };
    push(&text.title, false, max_chars);
    for detail in [&text.subtitle, &text.description].into_iter().flatten() {
        push(detail, true, sub_chars);
    }
    out
}

/// Splits a node label into wrapped, classified lines.
///
/// The first explicit line is the title (bold); every later explicit line is a muted
/// detail line — `"auth-api-ext\nPublic Auth API\nPort 4000"` reads as a name and two
/// facts about it, the hierarchy a person gives such a card by hand. A name split
/// across lines stays in the title: a line ending in `::`, `.`, `/`, `-` or `_`
/// (`petgraph::\nStableDiGraph`), or the next line starting with one
/// (`payments-bank\n-connector-service`). Parenthesised, bracketed or braced lines
/// (`(subtitle)`, `[detail]`, `{fields}`) are always detail lines, even first. Title
/// lines wrap at `max_chars`, detail lines at [`SUBTITLE_WRAP_FACTOR`] times that.
/// Authors who want exact roles use `title` / `subtitle` / `description` instead
/// (see [`explicit_lines`]).
pub fn classify_label(label: &str, max_chars: usize) -> Vec<LabelLine> {
    let mut out = Vec::new();
    let mut in_block = false;
    // Still inside the title: the first line, or a line its predecessor ran into.
    let mut title_open = true;
    let mut after_title = false; // the previous line was a title line
    let sub_chars = ((max_chars as f64) * SUBTITLE_WRAP_FACTOR).round() as usize;
    for raw in label.split('\n') {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let clean = strip_markdown_tokens(trimmed);
        let c = clean.trim();
        let bracketed = if in_block {
            if c.ends_with('}') || c.ends_with(')') || c.ends_with(']') {
                in_block = false;
            }
            true
        } else if (c.starts_with('(') && c.ends_with(')'))
            || (c.starts_with('[') && c.ends_with(']'))
            || (c.starts_with('{') && c.ends_with('}'))
        {
            true
        } else if c.starts_with('{') || c.starts_with('(') || c.starts_with('[') {
            in_block = true;
            true
        } else {
            false
        };
        let is_sub = bracketed || !(title_open || (after_title && continues_name(c)));
        title_open = !is_sub && NAME_JOINERS.iter().any(|t| c.ends_with(t));
        after_title = !is_sub;
        for line in wrap_label(trimmed, if is_sub { sub_chars } else { max_chars }) {
            out.push(LabelLine { text: line, is_subtitle: is_sub });
        }
    }
    if out.is_empty() {
        out.push(LabelLine { text: label.to_string(), is_subtitle: false });
    }
    out
}

/// Strips inline markdown tokens (` ``, `**`, `*`, `__`, `~~`, `~`, `^`, `$`, `\(` etc.)
/// and maps common LaTeX symbols to short glyph equivalents so that text width measurement
/// accurately reflects visible rendered glyphs.
/// How one entry of a table's or class's `fields` is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldRow<'a> {
    /// `name: Type` — the name in the left column, the type right-aligned (an entry
    /// without a colon is a name alone, such as an enumeration's literal).
    Attribute { name: &'a str, ty: &'a str },
    /// An operation (a parameter list before any colon) — drawn whole, left-aligned, so
    /// a signature such as `+ process(txn: Transaction): Result` is never split at its
    /// first colon.
    Operation(&'a str),
}

/// Classifies a `fields` entry (markdown tokens already stripped or not — only the
/// punctuation matters) into the row the renderers draw. UML writes an operation as
/// `name(params): Return` and an attribute as `name: Type = default`, so an entry is an
/// operation when a `(` comes before its first `:` — `cb: Fn(i32)` stays an attribute.
pub fn field_row(field: &str) -> FieldRow<'_> {
    let text = field.trim();
    let colon = text.find(':');
    if text.find('(').is_some_and(|paren| colon.is_none_or(|c| paren < c)) {
        FieldRow::Operation(text)
    } else if let Some((name, ty)) = text.split_once(':') {
        FieldRow::Attribute { name: name.trim(), ty: ty.trim() }
    } else {
        FieldRow::Attribute { name: text, ty: "" }
    }
}

/// Index of the first operation row when a class lists attributes before operations
/// (UML's two compartments, divided by a line); `None` when there is nothing to divide.
pub fn field_compartment_split(rows: &[FieldRow<'_>]) -> Option<usize> {
    let first_op = rows.iter().position(|r| matches!(r, FieldRow::Operation(_)))?;
    (first_op > 0).then_some(first_op)
}

/// Whether a field card of `node_type` is a UML classifier, whose attributes and
/// operations sit in two compartments (a table's rows are one list).
pub fn is_classifier(node_type: &str) -> bool {
    matches!(node_type.to_ascii_lowercase().as_str(), "class" | "interface" | "abstract_class" | "struct" | "enum" | "enumeration")
}

/// The UML «stereotype» a field card of `node_type` names above its title, if any.
pub fn field_stereotype(node_type: &str) -> Option<&'static str> {
    match node_type.to_ascii_lowercase().as_str() {
        "interface" => Some("interface"),
        "abstract_class" => Some("abstract"),
        "enum" | "enumeration" => Some("enumeration"),
        _ => None,
    }
}

/// Each field row's middle on a field card ([`crate::is_field_card`]), measured down
/// from the card's top, as both renderers draw the card: a «stereotype» line, the title
/// header, then the rows, a divider before a classifier's operations (the `field_*` tokens),
/// each compartment's rows with the same padding above and under them.
pub fn field_row_middles(nd: &rdg_graph::NodeData, tokens: &DesignTokens) -> Vec<f64> {
    let cleaned: Vec<String> = nd.fields.iter().map(|f| strip_markdown_tokens(f)).collect();
    let rows: Vec<FieldRow> = cleaned.iter().map(|c| field_row(c)).collect();
    let split = if is_classifier(&nd.node_type) { field_compartment_split(&rows) } else { None };
    let stereotype = field_stereotype(&nd.node_type).is_some();
    let pad = tokens.field_compartment_pad(split.is_some());
    let mut y = tokens.field_header_height() + if stereotype { tokens.field_stereotype_height() } else { 0.0 } + pad;
    (0..rows.len())
        .map(|i| {
            if split == Some(i) {
                y += 2.0 * pad;
            }
            let middle = y + tokens.field_row_height() / 2.0;
            y += tokens.field_row_height();
            middle
        })
        .collect()
}

/// Drawn width of one label line: its `` `code` `` spans in the code font, the rest in
/// the theme's family.
pub fn line_width(text: &str, font_size: f64, bold: bool, tokens: &DesignTokens) -> f64 {
    let mut parts = text.split('`');
    let mut prose = strip_markdown_tokens(parts.next().unwrap_or_default());
    let mut code_chars = 0;
    // Backticks pair up from the left; one left over is plain text.
    while let Some(part) = parts.next() {
        let plain = match parts.next() {
            Some(after) => {
                code_chars += strip_markdown_tokens(part).chars().count();
                after
            }
            None => part,
        };
        prose.push_str(&strip_markdown_tokens(plain));
    }
    tokens.mixed_width(&prose, code_chars, font_size, bold)
}

pub fn strip_markdown_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut i = 0;

    while i < n {
        let c = chars[i];
        match c {
            '`' | '*' | '~' | '^' | '$' => {
                i += 1;
            }
            '_' => {
                // If double underscore `__`, skip both (markdown underline tag)
                if i + 1 < n && chars[i + 1] == '_' {
                    i += 2;
                    continue;
                }
                // Intraword underscore: preserve if preceded and followed by alphanumeric
                let prev_is_alnum = i > 0 && chars[i - 1].is_alphanumeric();
                let next_is_alnum = i + 1 < n && chars[i + 1].is_alphanumeric();
                if prev_is_alnum && next_is_alnum {
                    out.push('_');
                }
                i += 1;
            }
            '\\' => {
                // Check if \( or \)
                if i + 1 < n && (chars[i + 1] == '(' || chars[i + 1] == ')') {
                    i += 2;
                    continue;
                }
                // Check LaTeX command e.g. \times, \alpha
                let mut cmd = String::new();
                let mut j = i + 1;
                while j < n && chars[j].is_alphabetic() {
                    cmd.push(chars[j]);
                    j += 1;
                }
                if !cmd.is_empty() {
                    match cmd.as_str() {
                        "times" | "cdot" | "approx" | "le" | "ge" | "ne" | "neq" | "pm" | "to"
                        | "in" => out.push('x'),
                        "alpha" | "beta" | "gamma" | "delta" | "theta" | "lambda" | "pi"
                        | "sigma" | "phi" | "omega" => out.push('w'),
                        "infty" | "sum" | "prod" | "int" => out.push('M'),
                        _ => out.push_str(&cmd),
                    }
                    i = j;
                } else {
                    out.push('\\');
                    i += 1;
                }
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// Wrap width for a node's title lines: narrower in a diamond, whose text must fit the
/// rhombus's inscribed rectangle.
pub fn wrap_chars_for(nd: &rdg_graph::NodeData, tokens: &DesignTokens) -> usize {
    let diamond = match nd.shape.as_deref() {
        Some(shape) => shape == "diamond",
        None => is_diamond_type(&nd.node_type.to_ascii_lowercase()),
    };
    if diamond { tokens.wrap_chars_diamond } else { tokens.wrap_chars_normal }
}

fn is_diamond_type(lower_type: &str) -> bool {
    matches!(lower_type, "decision" | "condition" | "cache" | "redis" | "memcache")
}

pub use rdg_graph::marker_shape;

/// Box size for node `nd` as drawn: its text from [`node_lines`] (so explicit titles are
/// measured the way they are drawn), its shape, fields, technology line and inline icon.
/// Explicit `width` / `height` win per axis. Markers and logo nodes, whose caption sits
/// under their mark, are sized by the layout (`layout_node_size`), not here.
pub fn estimate_node_box(nd: &rdg_graph::NodeData, has_icon: bool, min_width: f64, min_height: f64, tokens: &DesignTokens) -> (f64, f64) {
    let lines = node_lines(nd, wrap_chars_for(nd, tokens));
    let tech = nd.technology.as_deref().filter(|t| !nd.label.contains(t));
    // Geometry follows the shape the theme resolved: a `cache` drawn as a card is sized
    // as a card, not as the diamond its type would otherwise suggest.
    let geometry = match nd.shape.as_deref() {
        Some("diamond") => "decision",
        Some("cylinder") if nd.fields.is_empty() => "database",
        Some("ellipse") => "queue",
        Some("card") if nd.fields.is_empty() => "default",
        _ => nd.node_type.as_str(),
    };
    // Fields a node does not draw (a logo node's, a marker's) take no room.
    let fields: &[String] = if crate::is_field_card(nd, tokens) { &nd.fields } else { &[] };
    let est = || estimate_from_lines(&lines, &nd.label, geometry, fields, tech, has_icon, min_width, min_height, tokens);
    explicit_or(nd.width, nd.height, est)
}

/// `explicit_width`/`explicit_height` where given (floored at 10px), else `estimate`'s.
fn explicit_or(explicit_width: Option<f64>, explicit_height: Option<f64>, estimate: impl FnOnce() -> (f64, f64)) -> (f64, f64) {
    if let (Some(w), Some(h)) = (explicit_width, explicit_height) {
        return (w.max(10.0), h.max(10.0));
    }
    let (w, h) = estimate();
    (explicit_width.map_or(w, |w| w.max(10.0)), explicit_height.map_or(h, |h| h.max(10.0)))
}

/// Dynamically estimate the width and height of a node based on its label and shape.
pub fn estimate_node_size(
    label: &str,
    node_type: &str,
    min_width: f64,
    min_height: f64,
    tokens: &DesignTokens,
) -> (f64, f64) {
    estimate_node_size_with_details(label, node_type, &[], None, false, min_width, min_height, None, None, tokens)
}

/// Dynamically estimate the width and height of a node based on its label, shape, and fields.
///
/// `explicit_width`/`explicit_height` (from the node's YAML `width`/`height` fields) skip
/// estimation for whichever axis is set — a node can pin just its width and still let its
/// height auto-size to its field count, or pin both.
#[allow(clippy::too_many_arguments)]
pub fn estimate_node_size_with_fields(
    label: &str,
    node_type: &str,
    fields: &[String],
    min_width: f64,
    min_height: f64,
    explicit_width: Option<f64>,
    explicit_height: Option<f64>,
    tokens: &DesignTokens,
) -> (f64, f64) {
    estimate_node_size_with_details(label, node_type, fields, None, false, min_width, min_height, explicit_width, explicit_height, tokens)
}

/// Dynamically estimate the width and height of a node based on its label, shape, fields,
/// technology subtitle, and brand icon badge.
#[allow(clippy::too_many_arguments)]
pub fn estimate_node_size_with_details(
    label: &str,
    node_type: &str,
    fields: &[String],
    technology: Option<&str>,
    has_icon: bool,
    min_width: f64,
    min_height: f64,
    explicit_width: Option<f64>,
    explicit_height: Option<f64>,
    tokens: &DesignTokens,
) -> (f64, f64) {
    explicit_or(explicit_width, explicit_height, || {
        let chars = if is_diamond_type(&node_type.to_ascii_lowercase()) { tokens.wrap_chars_diamond } else { tokens.wrap_chars_normal };
        let tech = technology.filter(|t| !label.contains(t));
        estimate_from_lines(&classify_label(label, chars), label, node_type, fields, tech, has_icon, min_width, min_height, tokens)
    })
}

/// Size for already-classified `lines` (the title of a table/class card is `label`).
#[allow(clippy::too_many_arguments)]
fn estimate_from_lines(
    lines: &[LabelLine],
    label: &str,
    node_type: &str,
    fields: &[String],
    technology: Option<&str>,
    has_icon: bool,
    min_width: f64,
    min_height: f64,
    tokens: &DesignTokens,
) -> (f64, f64) {
    let lower_type = node_type.to_ascii_lowercase();
    match marker_shape(&lower_type) {
        Some("start") => return (tokens.start_marker_size(), tokens.start_marker_size()),
        Some("end") => return (tokens.end_marker_size(), tokens.end_marker_size()),
        Some("choice") => return (tokens.choice_marker_size(), tokens.choice_marker_size()),
        Some("junction") => return (tokens.junction_marker_size(), tokens.junction_marker_size()),
        Some("history" | "deep_history") => return (tokens.history_marker_size(), tokens.history_marker_size()),
        Some("terminate") => return (tokens.terminate_marker_size(), tokens.terminate_marker_size()),
        Some(_) => return (tokens.min_port_pitch() * 4.0 / 0.7, tokens.bar_thickness()),
        None => {}
    }

    // Any type with fields is drawn as a field card, so it is sized as one.
    if !fields.is_empty() {
        let rows: Vec<FieldRow> = fields.iter().map(|f| field_row(f)).collect();
        // Width: the title at the body font, or the widest row — an attribute's name and
        // type columns plus the gap between them, an operation as one line.
        let cw = tokens.code_char_width(tokens.detail_font_size);
        let row_w = rows
            .iter()
            .map(|r| match r {
                FieldRow::Attribute { name, ty } if !ty.is_empty() => (name.chars().count() + ty.chars().count()) as f64 * cw + tokens.px(3.0),
                FieldRow::Attribute { name, .. } => name.chars().count() as f64 * cw,
                FieldRow::Operation(text) => text.chars().count() as f64 * cw,
            })
            .fold(0.0, f64::max);
        let title_w = tokens.text_width(&strip_markdown_tokens(label), tokens.font_size, true);
        let width = (row_w.max(title_w) + 2.0 * tokens.field_side_pad()).max(min_width.max(tokens.px(20.0))).min(tokens.px(45.0));
        // Height: exactly what the renderers draw (see the `field_*` tokens).
        let stereotype = field_stereotype(&lower_type).is_some();
        let compartments = is_classifier(&lower_type) && field_compartment_split(&rows).is_some();
        let height = tokens.field_header_height()
            + if stereotype { tokens.field_stereotype_height() } else { 0.0 }
            + rows.len() as f64 * tokens.field_row_height()
            + if compartments { tokens.field_divider_height() } else { 0.0 }
            + tokens.field_bottom_pad();
        return (snap(width, tokens), height.round());
    }

    // What the themes draw as a diamond. A cache type sized by its type (drawn as a tile
    // or an icon, so this estimate only feeds the average spacing) keeps its old factor.
    let is_diamond = matches!(lower_type.as_str(), "decision" | "condition");
    let cache_diamond = !is_diamond && is_diamond_type(&lower_type);
    let is_db = matches!(lower_type.as_str(), "database" | "db" | "storage");
    let is_ellipse = matches!(lower_type.as_str(), "queue" | "broker" | "bus" | "topic");

    // Title lines at the body font, detail lines at the smaller subtitle font.
    let sub_font = tokens.detail_font_size;
    let line_w = |text: &str, sub: bool| {
        line_width(text, if sub { sub_font } else { tokens.font_size }, !sub, tokens)
    };
    // An icon sits inline before the first line (the title), widening only that line.
    let reserve = if has_icon { tokens.icon_reserve } else { 0.0 };
    let first_w = |i: usize| if i == 0 { reserve } else { 0.0 };
    let mut text_w = lines.iter().enumerate().map(|(i, l)| line_w(&l.text, l.is_subtitle) + first_w(i)).fold(0.0, f64::max);
    // Title lines are wrapped at spaces only, so one wider than the cap is an unbreakable
    // name: the card grows to fit it rather than letting it run past the border.
    let title_w = lines.iter().enumerate().filter(|(_, l)| !l.is_subtitle).map(|(i, l)| line_w(&l.text, false) + first_w(i)).fold(0.0, f64::max);

    let mut line_count = lines.len();
    if let Some(tech) = technology {
        line_count += 1;
        text_w = text_w.max(line_w(&format!("[{tech}]"), true));
    }

    // Side padding: text never touches the border, and a fallback font a little wider
    // than the measured one still fits.
    let pad = tokens.px(3.5);
    let mut width = (text_w + pad).max(min_width).min(tokens.px(37.5) + reserve).max(title_w + pad);

    // First line at full line height, subsequent lines (subtitles) a touch smaller,
    // plus vertical padding.
    let subtitle_line_height = tokens.line_height(tokens.detail_font_size);
    let title_h = tokens.title_line_height(has_icon);
    let total_h = if line_count <= 1 {
        title_h + tokens.px(2.5)
    } else {
        title_h + (line_count - 1) as f64 * subtitle_line_height + tokens.px(3.0)
    };
    let mut height = total_h.max(min_height);

    if is_diamond {
        // A rhombus with half-diagonals a, b holds a centred w x h box when
        // w/(2a) + h/(2b) <= 1. The least area on that line is a = w, b = h; a diamond
        // flatter than 2:1 takes the line's point with a = 2b instead. The minimum card
        // size, which would be doubled with the text, does not apply (docs section 121).
        let (w, h) = (text_w + pad, total_h);
        let (a, b) = if w > 2.0 * h { (w / 2.0 + h, w / 4.0 + h / 2.0) } else { (w, h) };
        width = 2.0 * a;
        height = 2.0 * b;
    } else if cache_diamond {
        width = (width * 2.3).max(tokens.px(22.5));
        height = (height * 2.2).max(tokens.px(12.5));
    } else if is_ellipse {
        // Elliptical shapes (queues) have curved boundaries:
        // (w_text / W)^2 + (h_text / H)^2 <= 1.0 — likewise intrinsic to the ellipse.
        width = (width * 1.35).max(tokens.px(16.25));
        height = (height * 1.30).max(tokens.px(8.125));
    } else if is_db {
        // Database cylinders have a top elliptical disc; add headroom so text is
        // centered safely within the cylindrical body below the rim.
        height = (height + tokens.px(2.0)).max(tokens.px(8.125));
        width = width.max(tokens.px(16.25));
    }

    (snap(width, tokens), snap(height, tokens))
}

/// Snaps a dimension up to the nearest `unit / 0.8` pixel grid (10px at the default
/// 8px unit) — keeps node dimensions landing on tidy round numbers instead of odd
/// fractional pixel counts, purely cosmetic but cheap to keep.
fn snap(value: f64, tokens: &DesignTokens) -> f64 {
    let grid = tokens.unit / 0.8;
    (value / grid).ceil() * grid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_field_rows_split_attributes_but_never_operations() {
        assert_eq!(field_row("id: UUID [PK]"), FieldRow::Attribute { name: "id", ty: "UUID [PK]" });
        assert_eq!(field_row("EMAIL"), FieldRow::Attribute { name: "EMAIL", ty: "" });
        assert_eq!(field_row("+ process(txn: Transaction): Result"), FieldRow::Operation("+ process(txn: Transaction): Result"));
        let rows = vec![field_row("- id: UUID"), field_row("+ render(): String")];
        assert_eq!(field_compartment_split(&rows), Some(1));
        assert_eq!(field_compartment_split(&rows[1..]), None, "operations alone need no divider");
    }

    #[test]
    fn test_an_operation_has_its_parameter_list_before_any_colon() {
        assert_eq!(field_row("cb: Fn(i32)"), FieldRow::Attribute { name: "cb", ty: "Fn(i32)" });
        assert_eq!(field_row("+ origin: Point = (0, 0)"), FieldRow::Attribute { name: "+ origin", ty: "Point = (0, 0)" });
        assert_eq!(field_row("+ process(txn: Transaction): Result"), FieldRow::Operation("+ process(txn: Transaction): Result"));
        assert_eq!(field_row("- reset()"), FieldRow::Operation("- reset()"));
        assert_eq!(field_row("name"), FieldRow::Attribute { name: "name", ty: "" });
    }

    #[test]
    fn test_field_card_height_is_exactly_its_rows() {
        let t = DesignTokens::default();
        let fields: Vec<String> = ["- id: UUID", "- amount: Money", "+ render(): String"].iter().map(|s| s.to_string()).collect();
        let (_, h) = estimate_node_size_with_fields("Txn", "class", &fields, 100.0, 40.0, None, None, &t);
        let expected = t.field_header_height() + 3.0 * t.field_row_height() + t.field_divider_height() + t.field_bottom_pad();
        assert!((h - expected.round()).abs() < 0.5, "{h} vs {expected}");
        let (_, h) = estimate_node_size_with_fields("users", "table", &fields[..2], 100.0, 40.0, None, None, &t);
        let expected = t.field_header_height() + 2.0 * t.field_row_height() + t.field_bottom_pad();
        assert!((h - expected.round()).abs() < 0.5, "{h} vs {expected}");
    }

    #[test]
    fn test_field_row_middles_follow_the_drawn_rows() {
        let t = DesignTokens::default();
        let mut nd = node_data("Txn");
        nd.node_type = "class".into();
        nd.fields = ["- id: UUID", "- amount: Money", "+ render(): String"].iter().map(|s| s.to_string()).collect();
        let (head, row, pad) = (t.field_header_height(), t.field_row_height(), t.field_compartment_pad(true));
        assert_eq!(field_row_middles(&nd, &t), [head + pad + row / 2.0, head + pad + 1.5 * row, head + 3.0 * pad + 2.5 * row]);
    }

    #[test]
    fn a_cards_rows_have_the_same_air_above_and_under_them() {
        let t = DesignTokens::default();
        for (node_type, fields, split) in [
            ("table", vec!["id: UUID [PK]", "title: TEXT", "isbn: TEXT"], None),
            ("abstract_class", vec!["- id: UUID", "- amount: Money", "+ render(): String", "+ print()"], Some(2)),
        ] {
            let mut nd = node_data("Books");
            nd.node_type = node_type.into();
            nd.fields = fields.iter().map(|s| s.to_string()).collect();
            let (_, height) = estimate_node_size_with_fields("Books", node_type, &nd.fields, 100.0, 40.0, None, None, &t);
            let header = t.field_header_height() + if field_stereotype(node_type).is_some() { t.field_stereotype_height() } else { 0.0 };
            let middles = field_row_middles(&nd, &t);
            // Each compartment: its top line, its bottom line and its rows.
            let half = t.field_row_height() / 2.0;
            let rule = split.map(|s: usize| (middles[s - 1] + middles[s]) / 2.0);
            let parts = match (split, rule) {
                (Some(s), Some(y)) => vec![(header, y, &middles[..s]), (y, height, &middles[s..])],
                _ => vec![(header, height, &middles[..])],
            };
            let above: Vec<f64> = parts.iter().map(|(top, _, rows)| rows[0] - half - top).collect();
            for ((_, bottom, rows), air) in parts.iter().zip(&above) {
                let under = bottom - (rows[rows.len() - 1] + half);
                assert!(*air > 0.0 && (air - under).abs() <= 1.0, "{node_type}: {air} above the rows, {under} under them");
                assert!((air - above[0]).abs() < 0.1, "{node_type}: compartments start at {above:?}");
            }
        }
    }

    #[test]
    fn a_stereotype_and_its_name_are_centred_as_a_pair() {
        let t = DesignTokens::default();
        let (stereotype, name) = t.field_stereotype_baselines();
        let above = stereotype - 0.7 * t.detail_font_size;
        let under = t.field_header_height() + t.field_stereotype_height() - name;
        assert!((above - under).abs() <= 1.0, "{above} over the stereotype, {under} under the name");
        assert!(name - stereotype < t.field_row_height(), "the pair is looser than the rows: {}", name - stereotype);
    }

    fn roles(lines: &[LabelLine]) -> Vec<bool> {
        lines.iter().map(|l| l.is_subtitle).collect()
    }

    #[test]
    fn first_line_is_title_later_lines_are_details() {
        assert_eq!(roles(&classify_label("auth-api-ext\nPublic Auth API\nPort 4000", 40)), [false, true, true]);
        assert_eq!(roles(&classify_label("Title\n(subtitle)", 40)), [false, true]);
    }

    #[test]
    fn a_name_split_across_lines_stays_in_the_title() {
        // Trailing joiner…
        assert_eq!(roles(&classify_label("petgraph::\nStableDiGraph\nthe graph store", 40)), [false, false, true]);
        // …or leading one: the second half of `payments-bank-connector-service` is not
        // a detail line.
        assert_eq!(roles(&classify_label("payments-bank\n-connector-service\n[Go]", 40)), [false, false, true]);
        // A `- ` bullet is a detail, not a continuation.
        assert_eq!(roles(&classify_label("Queue\n- retries", 40)), [false, true]);
    }

    #[test]
    fn explicit_title_is_never_split_or_demoted() {
        let text = rdg_schema::NodeText {
            title: "payments-bank-connector-service".into(),
            subtitle: Some("Go".into()),
            description: Some("Talks to every partner bank over their own APIs".into()),
        };
        let lines = explicit_lines(&text, 22);
        assert_eq!(lines[0], LabelLine { text: "payments-bank-connector-service".into(), is_subtitle: false });
        assert!(lines[1..].iter().all(|l| l.is_subtitle), "{lines:?}");
        assert!(lines.len() >= 4, "the description wraps: {lines:?}");
        // A multi-word title wraps at spaces and every line stays bold.
        let lines = explicit_lines(&rdg_schema::NodeText { title: "Choose identity verification method".into(), ..Default::default() }, 14);
        assert!(lines.len() > 1 && lines.iter().all(|l| !l.is_subtitle), "{lines:?}");
    }

    #[test]
    fn card_grows_to_fit_an_unbreakable_title() {
        let tokens = DesignTokens::default();
        let long = "x".repeat(60);
        let nd = rdg_graph::NodeData {
            text: Some(rdg_schema::NodeText { title: long.clone(), ..Default::default() }),
            ..node_data(&long)
        };
        let (w, _) = estimate_node_box(&nd, false, 120.0, 44.0, &tokens);
        assert!(w >= 60.0 * tokens.char_width(tokens.font_size), "width {w}");
    }

    #[test]
    fn size_follows_the_resolved_shape_not_the_type() {
        let tokens = DesignTokens::default();
        let mut nd = node_data("Session cache");
        nd.node_type = "cache".into();
        let as_diamond = estimate_node_box(&nd, false, 120.0, 44.0, &tokens);
        nd.shape = Some("card".into());
        let as_card = estimate_node_box(&nd, false, 120.0, 44.0, &tokens);
        assert!(as_card.0 < as_diamond.0, "a cache drawn as a card is sized as one: {as_card:?} vs {as_diamond:?}");
    }

    fn node_data(label: &str) -> rdg_graph::NodeData {
        let payload = rdg_schema::DiagramPayload::from_yaml(&format!("nodes: [{{id: n, label: {label:?}}}]")).unwrap();
        let g = rdg_graph::build_graph(&payload).unwrap();
        g.graph[g.node_map["n"]].clone()
    }

    #[test]
    fn a_filled_paragraph_leaves_no_stray_word_and_breaks_no_long_one() {
        let chars = |s: &str| s.chars().count() as f64;
        assert_eq!(fill_lines("one line", 8.0, chars), ["one line"]);
        assert_eq!(fill_lines("hover a legend row or a group title", 30.0, chars), ["hover a legend row or a", "group title"]);
        assert_eq!(fill_lines("see https://example.org/orders now\nand then", 12.0, chars), ["see", "https://example.org/orders", "now", "and then"]);
    }
}
