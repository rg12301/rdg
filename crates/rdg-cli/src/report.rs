//! Everything rdg tells its caller about a run, in one place: printed to stderr as it
//! happens (`--format text`), or collected and printed as a single JSON object on stdout
//! at the end (`--format json`) for agents and scripts to parse.

use std::fmt::Write as _;

use crate::guide;
use crate::validate::{Diagnostic, Level};

#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
}

#[derive(Default)]
struct Item {
    path: Option<String>,
    message: String,
    hint: Option<String>,
}

pub struct Report {
    format: Format,
    errors: Vec<Item>,
    warnings: Vec<Item>,
    anomalies: Vec<(String, String)>,
    /// Layout problems wider spacing cannot fix (a detour, a tangled route): told,
    /// never failed on, so they are not anomalies.
    advisories: Vec<(String, String)>,
    layout: Option<String>,
    output: Option<String>,
    /// The kind rdg read the YAML as (`flowchart`, `gantt`, …).
    kind: Option<String>,
    quality: Option<Quality>,
}

/// How the routed diagram measures against the ceilings a readable diagram keeps:
/// crossings at most half the edge count, bends at most two per edge, no route over
/// five bends, no two arrows a lane apart, no arrow through a foreign container, no
/// crossing at a port or bend, no detour round the drawing, no label that floats.
#[derive(Debug, Clone, Default)]
pub struct Quality {
    pub edges: usize,
    pub crossings: usize,
    pub bends: usize,
    pub max_bends: usize,
    pub close_parallels: usize,
    pub foreign_crossings: usize,
    pub crossings_near_bend: usize,
    pub detours: usize,
    pub floating_labels: usize,
    /// The canvas, px.
    pub width: f64,
    pub height: f64,
}

impl Quality {
    /// The ceilings this diagram exceeds, by name.
    pub fn exceeded(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.crossings * 2 > self.edges {
            out.push("crossings");
        }
        if self.bends > 2 * self.edges {
            out.push("bends");
        }
        if self.max_bends > 5 {
            out.push("max_bends");
        }
        if self.close_parallels > 0 {
            out.push("close_parallels");
        }
        if self.foreign_crossings > 0 {
            out.push("foreign_crossings");
        }
        if self.crossings_near_bend > 0 {
            out.push("crossings_near_bend");
        }
        if self.detours > 0 {
            out.push("detours");
        }
        if self.floating_labels > 0 {
            out.push("floating_labels");
        }
        if !(0.5..=2.5).contains(&self.aspect()) {
            out.push("aspect");
        }
        out
    }

    /// Width over height: a page reads between about 0.6 and 2, a strip or a ribbon
    /// outside 0.5 to 2.5 (the review folds or widens what it can; the rest is the
    /// diagram's own shape, for the author to split or turn).
    pub fn aspect(&self) -> f64 {
        self.width / self.height.max(1.0)
    }

    fn json(&self) -> String {
        let exceeded: Vec<String> = self.exceeded().iter().map(|e| esc(e)).collect();
        format!(
            "{{\"edges\":{},\"crossings\":{},\"crossing_ceiling\":{},\"bends\":{},\"bend_ceiling\":{},\"max_bends\":{},\"close_parallels\":{},\"foreign_crossings\":{},\"crossings_near_bend\":{},\"detours\":{},\"floating_labels\":{},\"width\":{:.0},\"height\":{:.0},\"aspect\":{:.2},\"exceeded\":[{}]}}",
            self.edges,
            self.crossings,
            self.edges / 2,
            self.bends,
            2 * self.edges,
            self.max_bends,
            self.close_parallels,
            self.foreign_crossings,
            self.crossings_near_bend,
            self.detours,
            self.floating_labels,
            self.width,
            self.height,
            self.aspect(),
            exceeded.join(",")
        )
    }
}

impl Report {
    pub fn new(format: Format) -> Self {
        Report { format, errors: Vec::new(), warnings: Vec::new(), anomalies: Vec::new(), advisories: Vec::new(), layout: None, output: None, kind: None, quality: None }
    }

    /// The routed diagram's measure (see [`Quality`]); in text mode one line names what
    /// it exceeds, so an agent knows what to simplify.
    pub fn quality(&mut self, q: Quality) {
        let over = q.exceeded();
        if self.format == Format::Text && !over.is_empty() {
            eprintln!(
                "ℹ  quality: over the ceiling on {} (crossings {}/{}, bends {}/{}, max bends {}, close {}, foreign {}, at ports {}, detours {}, floating labels {}, canvas {:.0}x{:.0})",
                over.join(", "),
                q.crossings,
                q.edges / 2,
                q.bends,
                2 * q.edges,
                q.max_bends,
                q.close_parallels,
                q.foreign_crossings,
                q.crossings_near_bend,
                q.detours,
                q.floating_labels,
                q.width,
                q.height
            );
        }
        self.quality = Some(q);
    }

    pub fn is_json(&self) -> bool {
        self.format == Format::Json
    }

    /// Progress / informational line (text mode only).
    pub fn note(&self, line: &str) {
        if self.format == Format::Text {
            eprintln!("{line}");
        }
    }

    pub fn diagnostic(&mut self, d: &Diagnostic) {
        if self.format == Format::Text {
            eprintln!("{d}");
        }
        let item = Item { path: Some(d.path.clone()), message: d.message.clone(), hint: d.hint.clone() };
        match d.level {
            Level::Error => self.errors.push(item),
            Level::Warning => self.warnings.push(item),
        }
    }

    pub fn warning(&mut self, message: &str, hint: &str) {
        if self.format == Format::Text {
            eprintln!("⚠  {message} — {hint}");
        }
        self.warnings.push(Item { path: None, message: message.into(), hint: Some(hint.into()) });
    }

    /// The YAML did not parse: one error saying where, what, and which key or value to
    /// write instead (see [`explain`]).
    pub fn parse_error(&mut self, error: &anyhow::Error, graph: bool) {
        let item = explain(&error.root_cause().to_string(), graph);
        if self.format == Format::Text {
            let place = item.path.as_deref().map_or(String::new(), |p| format!("{p}: "));
            let hint = item.hint.as_deref().map_or(String::new(), |h| format!(" — {h}"));
            eprintln!("error: {place}{}{hint}", item.message);
        }
        self.errors.push(item);
    }

    pub fn warnings(&self) -> usize {
        self.warnings.len()
    }

    /// Every error, warning, anomaly and advisory reported so far, one line each.
    #[cfg(test)]
    pub fn problems(&self) -> Vec<String> {
        let items = self.errors.iter().chain(&self.warnings).map(|i| format!("{}: {}", i.path.as_deref().unwrap_or("-"), i.message));
        items.chain(self.anomalies.iter().chain(&self.advisories).map(|(kind, message)| format!("{kind}: {message}"))).collect()
    }

    pub fn kind(&mut self, kind: &str) {
        self.kind = Some(kind.into());
    }

    pub fn anomaly(&mut self, kind: &str, message: &str) {
        self.anomalies.push((kind.into(), message.into()));
    }

    /// A layout advisory: one `ℹ` line in text mode, an entry in `advisories` in JSON.
    pub fn advisory(&mut self, kind: &str, message: &str) {
        self.note(&format!("ℹ  layout advisory [{kind}]: {message}"));
        self.advisories.push((kind.into(), message.into()));
    }

    pub fn layout(&mut self, name: &str) {
        self.layout = Some(name.into());
    }

    pub fn written(&mut self, path: &str) {
        self.note(&format!("✓ Diagram written to {path}"));
        self.output = Some(path.into());
    }

    /// Final JSON object (json mode), for a run that ended in `error` or succeeded.
    pub fn finish(mut self, error: Option<&anyhow::Error>) {
        if self.format != Format::Json {
            return;
        }
        // Validation errors are already listed; otherwise the error that ended the run
        // (a parse error, an unreadable file, …) is the one to report.
        if let (Some(e), true) = (error, self.errors.is_empty()) {
            self.errors.push(explain(&e.root_cause().to_string(), false));
        }
        let ok = error.is_none();
        let mut s = String::from("{");
        let _ = write!(s, "\"ok\":{ok},\"diagram_type\":{},\"output\":{}", opt(&self.kind), opt(&self.output));
        let _ = write!(s, ",\"layout\":{}", opt(&self.layout));
        for (name, items) in [("errors", &self.errors), ("warnings", &self.warnings)] {
            let _ = write!(s, ",\"{name}\":[");
            for (k, i) in items.iter().enumerate() {
                if k > 0 {
                    s.push(',');
                }
                let _ = write!(s, "{{\"path\":{},\"message\":{},\"hint\":{}}}", opt(&i.path), esc(&i.message), opt(&i.hint));
            }
            s.push(']');
        }
        for (name, items) in [("anomalies", &self.anomalies), ("advisories", &self.advisories)] {
            let _ = write!(s, ",\"{name}\":[");
            for (k, (kind, m)) in items.iter().enumerate() {
                if k > 0 {
                    s.push(',');
                }
                let _ = write!(s, "{{\"kind\":{},\"message\":{}}}", esc(kind), esc(m));
            }
            s.push(']');
        }
        if let Some(q) = &self.quality {
            let _ = write!(s, ",\"quality\":{}", q.json());
        }
        s.push('}');
        println!("{s}");
    }
}

/// An error message as `path`, `message` and `hint`. serde says "nodes[0]: unknown field
/// `x`, expected one of … at line 3 column 5"; an agent needs the place, what is wrong,
/// and the key or value to write. With `graph`, an unknown key is answered from
/// [`guide::KEYS`]: where that key does belong, else the keys of the part it is in
/// (serde's own list mixes in every alias).
fn explain(msg: &str, graph: bool) -> Item {
    let is_path = |p: &str| p.starts_with(|c: char| c.is_ascii_alphabetic()) && p.chars().all(|c| c.is_ascii_alphanumeric() || "_[].".contains(c));
    let (path, rest) = match msg.split_once(": ") {
        Some((p, m)) if is_path(p) => (Some(p.to_string()), m),
        _ => (None, msg),
    };
    let (rest, hint) = match rest.split_once(" — ") {
        Some((m, h)) => (m, Some(h.to_string())),
        None => (rest, None),
    };
    // serde closes with "… at line 3 column 5"; the schema's own hints say "(at line 3 column 5)".
    let (rest, at) = match (rest.strip_suffix(')').and_then(|r| r.rsplit_once(" (at line ")), rest.rfind(" at line ")) {
        (Some((r, at)), _) => (r, format!(" (line {at})")),
        (None, Some(i)) => (&rest[..i], format!(" ({})", &rest[i + 4..])),
        (None, None) => (rest, String::new()),
    };
    let (what, expected) = match rest.split_once(", expected ") {
        Some((w, e)) if hint.is_none() => (w, Some(format!("expected {e}"))),
        _ => (rest, None),
    };
    let mut item = Item { path, message: format!("{what}{at}"), hint: hint.or(expected) };
    let last = item.path.as_deref().and_then(|p| p.rsplit('.').next()).unwrap_or("");
    if let Some(field) = what.strip_prefix("unknown field `").and_then(|f| f.strip_suffix('`')) {
        let here = part(item.path.as_deref()).filter(|_| graph);
        let homes: Vec<&str> = guide::KEYS.iter().filter(|(_, _, keys)| keys.contains(&field)).map(|&(_, name, _)| name).collect();
        if !field.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            item.hint = Some(format!("`{field}` is no key: it is part of a value. Inside `{{…}}` quote a value that holds a comma or `: `"));
        } else if let Some((_, name, keys)) = here.map(|h| guide::KEYS[h]) {
            if !homes.is_empty() {
                item.hint = Some(format!("`{field}` is a key of {}, not of {name}", homes.join(" or of ")));
            } else if !item.hint.as_deref().is_some_and(|h| h.starts_with("did you mean")) {
                item.hint = Some(format!("keys of {name}: {}", keys.join(", ")));
            }
        }
    } else if what.starts_with("invalid type") && ["alt", "opt", "loop", "par", "critical", "break", "region"].contains(&last) {
        item.hint = Some(format!("`{last}:` takes the fragment's label as text; its messages go in `steps:` beside it, further branches in `else:` (alt) or `and:` (par)"));
    } else if what.contains("untagged enum Raw") && item.path.as_deref().is_some_and(|p| p.starts_with("edges[")) {
        item.message = format!("`from` and `to` each take a node id or a list of ids{at}");
        item.hint = Some("write ids as text: quote an id that is a number".into());
    } else if what.contains("unknown escape character") {
        item.hint = Some("inside \"…\" a backslash starts an escape: write the text in single quotes ('…'), or double the backslash".into());
    } else if item.hint.is_none() && ["while parsing", "did not find expected", "mapping values are not allowed"].iter().any(|m| what.contains(m)) {
        item.hint = Some("YAML syntax: check the brackets, quotes and indentation there; quote a value that holds `: `, or a comma inside `{…}`".into());
    }
    item
}

/// Which part of a diagram ([`guide::KEYS`]) a parse error's path is in: the top level,
/// or one node, edge, group or sequence step. `None` for anything nested deeper.
fn part(path: Option<&str>) -> Option<usize> {
    let Some(path) = path else { return Some(0) };
    let (head, index) = path.strip_suffix(']')?.rsplit_once('[')?;
    if !index.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let head = match head {
        "participants" => "nodes",
        h if h.ends_with(".steps") => "sequence",
        h => h,
    };
    guide::KEYS.iter().position(|&(h, _, _)| h == head)
}

fn opt(v: &Option<String>) -> String {
    v.as_deref().map_or("null".into(), esc)
}

/// A JSON string literal.
pub fn esc(v: &str) -> String {
    let mut out = String::with_capacity(v.len() + 2);
    out.push('"');
    for c in v.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::explain;

    /// A parse error as an agent reads it: `path | message | hint`.
    fn told(msg: &str) -> String {
        let item = explain(msg, true);
        format!("{} | {} | {}", item.path.as_deref().unwrap_or("-"), item.message, item.hint.as_deref().unwrap_or("-"))
    }

    #[test]
    fn a_parse_error_names_the_place_and_the_key_to_write() {
        // A key of another part of the diagram: where it belongs.
        assert_eq!(told("unknown field `rank`, expected one of `title`, `name`"), "- | unknown field `rank` | `rank` is a key of a node or of a group, not of the top level");
        assert_eq!(
            told("sequence[0].steps[1]: unknown field `rank`, expected one of `from` at line 2 column 46"),
            "sequence[0].steps[1] | unknown field `rank` (line 2 column 46) | `rank` is a key of a node or of a group, not of a sequence step"
        );
        // A misspelling keeps the schema's own suggestion; anything else gets the keys, without the aliases.
        assert_eq!(told("nodes[0]: unknown field `lable` (at line 1 column 17) — did you mean `label`?"), "nodes[0] | unknown field `lable` (line 1 column 17) | did you mean `label`?");
        let keys = told("edges[3]: unknown field `colour_scheme`, expected one of `from`, `source`, `to`, `target` at line 9 column 5");
        assert!(keys.starts_with("edges[3] | unknown field `colour_scheme` (line 9 column 5) | keys of an edge: from, to, label, "), "{keys}");
        assert!(!keys.contains(" source,") && !keys.contains("target,"), "{keys}");
        // An unquoted comma inside `{…}` makes a "key" of the rest of the value.
        assert!(told("nodes[0]: unknown field `audit logs`, expected one of `id` at line 1 column 29").ends_with("quote a value that holds a comma or `: `"));
        // A fragment's messages given as its label.
        assert!(told("sequence[2].par: invalid type: map, expected a string at line 4 column 7").contains("| `par:` takes the fragment's label as text; its messages go in `steps:`"));
        assert_eq!(
            told("edges[0]: data did not match any variant of untagged enum Raw at line 2 column 9"),
            "edges[0] | `from` and `to` each take a node id or a list of ids (line 2 column 9) | write ids as text: quote an id that is a number"
        );
        assert_eq!(told("stack: unknown variant `yes`, expected one of `grouped`, `stacked` at line 4 column 8"), "stack | unknown variant `yes` (line 4 column 8) | expected one of `grouped`, `stacked`");
        assert!(told("did not find expected ',' or '}' at line 2 column 1, while parsing a flow mapping at line 1 column 9").contains("| YAML syntax: "));
        assert!(told("found unknown escape character at line 3 column 21, while parsing a quoted scalar at line 3 column 20").contains("| inside \"…\" a backslash starts an escape"));
        // A chart's keys are not a diagram's: no key table applies.
        assert_eq!(explain("unknown field `rank`, expected one of `title`", false).hint.as_deref(), Some("expected one of `title`"));
    }
}
