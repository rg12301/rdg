//! Semantic checks on a parsed payload, run before anything is laid out.
//!
//! Parsing already rejects unknown *keys*; this catches wrong *values* — an edge to a
//! node id that doesn't exist, a group listing a missing node, a node `type`, edge style
//! or icon name the renderers don't know. It reports every problem at once, each with a
//! YAML path and (where one is close) a "did you mean", so an agent can fix them all in
//! a single edit instead of discovering them one failed run at a time.

use std::collections::{HashMap, HashSet};
use std::fmt;

use rdg_schema::{DiagramPayload, closest_match};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Blocks rendering.
    Error,
    /// Renders, but probably not as intended.
    Warning,
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub level: Level,
    /// YAML location, e.g. `edges[3].to`.
    pub path: String,
    pub message: String,
    pub hint: Option<String>,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let level = match self.level {
            Level::Error => "error",
            Level::Warning => "warning",
        };
        write!(f, "{level}: {}: {}", self.path, self.message)?;
        if let Some(h) = &self.hint {
            write!(f, " — {h}")?;
        }
        Ok(())
    }
}

fn did_you_mean<'a>(word: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<String> {
    closest_match(word, candidates).filter(|c| !c.eq_ignore_ascii_case(word)).map(|c| format!("did you mean `{c}`?"))
}

pub fn validate(payload: &DiagramPayload) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let mut push = |level, path: String, message: String, hint: Option<String>| {
        out.push(Diagnostic { level, path, message, hint });
    };

    // --- ids ------------------------------------------------------------------
    let mut seen: HashMap<&str, String> = HashMap::new();
    for (i, n) in payload.nodes.iter().enumerate() {
        let path = format!("nodes[{i}].id");
        if let Some(first) = seen.get(n.id.as_str()) {
            push(Level::Error, path, format!("duplicate id `{}` (first used at {first})", n.id), None);
        } else {
            seen.insert(&n.id, path);
        }
    }
    for (i, g) in payload.groups.iter().enumerate() {
        let path = format!("groups[{i}].id");
        if let Some(first) = seen.get(g.id.as_str()) {
            push(Level::Error, path, format!("duplicate id `{}` (first used at {first})", g.id), None);
        } else {
            seen.insert(&g.id, path);
        }
    }
    let node_ids: Vec<&str> = payload.nodes.iter().map(|n| n.id.as_str()).collect();
    let node_set: HashSet<&str> = node_ids.iter().copied().collect();
    if payload.nodes.is_empty() {
        push(Level::Warning, "nodes".into(), "no nodes: there is nothing to draw".into(), Some("add `nodes:` (a diagram) or a chart's `diagram_type:`; `rdg --example` shows both".into()));
    }
    // Any other word is drawn top to bottom, so a typo must not pass in silence.
    const DIRECTIONS: [&str; 10] = ["tb", "td", "top_to_bottom", "vertical", "v", "lr", "left_to_right", "horizontal", "h", ""];
    if let Some(d) = payload.direction.as_deref().filter(|d| !DIRECTIONS.contains(&d.trim().to_ascii_lowercase().as_str())) {
        push(Level::Warning, "direction".into(), format!("unknown direction `{d}` is drawn top to bottom"), Some("use `tb` or `lr`".into()));
    }

    // --- scale ---------------------------------------------------------------
    // Above about 25 nodes or 1.5 edges per node the arrows get long and tangled
    // whatever the layout does; the things to cut or split are the hubs (nodes with
    // many arrows) and the collectors (one node every group reports to).
    if payload.resolved_diagram_type() != "sequence" && !payload.nodes.is_empty() {
        let n = payload.nodes.len();
        let e = payload.edges.len();
        let density = e as f64 / n as f64;
        let mut degree: HashMap<&str, usize> = HashMap::new();
        for ed in &payload.edges {
            for id in ed.from.iter().chain(ed.to.iter()) {
                *degree.entry(id).or_default() += 1;
            }
        }
        let mut hubs: Vec<(usize, &str)> = degree.iter().filter(|&(_, &d)| d >= 5).map(|(&id, &d)| (d, id)).collect();
        hubs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        let group_of: HashMap<&str, &str> = payload.groups.iter().flat_map(|g| g.nodes.iter().map(move |n| (n.as_str(), g.id.as_str()))).collect();
        let mut feeders: HashMap<&str, HashSet<&str>> = HashMap::new();
        for ed in &payload.edges {
            for (f, t) in ed.from.iter().flat_map(|f| ed.to.iter().map(move |t| (f, t))) {
                let Some(g) = group_of.get(f) else { continue };
                feeders.entry(t).or_default().insert(g);
            }
        }
        let mut collectors: Vec<&str> = feeders.iter().filter(|(_, gs)| gs.len() >= 3).map(|(&id, _)| id).collect();
        collectors.sort_unstable();
        let mut who = Vec::new();
        if !hubs.is_empty() {
            who.push(format!("hubs: {}", hubs.iter().take(4).map(|(d, id)| format!("{id} ({d} arrows)")).collect::<Vec<_>>().join(", ")));
        }
        if !collectors.is_empty() {
            who.push(format!("collectors (fed from ≥ 3 groups): {}", collectors.iter().take(4).copied().collect::<Vec<_>>().join(", ")));
        }
        let who = if who.is_empty() { None } else { Some(who.join("; ")) };
        if n > 40 || density > 2.0 {
            push(
                Level::Warning,
                "nodes".into(),
                format!("{n} nodes and {e} edges ({density:.1} per node): a diagram this size does not read as a design"),
                Some(match &who {
                    Some(w) => format!("split it into an overview (groups as nodes) and one diagram per group; {w}"),
                    None => "split it into an overview (groups as nodes) and one diagram per group".into(),
                }),
            );
        } else if n > 25 || density > 1.5 {
            push(
                Level::Warning,
                "nodes".into(),
                format!("{n} nodes and {e} edges ({density:.1} per node): above the 25-node, 1.5-per-node budget, expect long arrows"),
                Some(match &who {
                    Some(w) => format!("cut the arrows that do not tell the story, or split the diagram; {w}"),
                    None => "cut the arrows that do not tell the story, or split the diagram".into(),
                }),
            );
        }
    }

    // --- edge endpoints ---------------------------------------------------------
    for (i, e) in payload.edges.iter().enumerate() {
        for (field, end) in [("from", &e.from), ("to", &e.to)] {
            for id in end.iter() {
                if !node_set.contains(id) {
                    push(
                        Level::Error,
                        format!("edges[{i}].{field}"),
                        format!("unknown node id `{id}`"),
                        did_you_mean(id, node_ids.iter().copied()),
                    );
                }
            }
        }
        if e.from.len() > 1 && e.to.len() > 1 {
            push(
                Level::Error,
                format!("edges[{i}]"),
                "both ends list several nodes".into(),
                Some("only one end of an arrow may be a list: write one arrow per node on the other side".into()),
            );
        }
        for (field, end) in [("from", &e.from), ("to", &e.to)] {
            let mut seen = std::collections::HashSet::new();
            if let Some(dup) = end.iter().find(|id| !seen.insert(*id)) {
                push(Level::Warning, format!("edges[{i}].{field}"), format!("node id `{dup}` is listed twice"), None);
            }
        }
    }

    // --- groups: members (nodes or nested groups), nesting --------------------------
    let group_ids: Vec<&str> = payload.groups.iter().map(|g| g.id.as_str()).collect();
    // A node reaches another when a chain of arrows leads from it to the other. Only
    // an arrow that pushes its target down counts: a `constraint: false` arrow is
    // drawn but places nothing, so the layout levels a list it joins.
    let pushes: Vec<bool> = payload.edges.iter().map(|e| payload.effective_edge(e).constraint != Some(false)).collect();
    let reaches = |from: &str, to: &str| -> bool {
        let mut seen = std::collections::HashSet::new();
        let mut stack = vec![from];
        while let Some(u) = stack.pop() {
            if u == to {
                return true;
            }
            if seen.insert(u) {
                for (e, _) in payload.edges.iter().zip(&pushes).filter(|(_, p)| **p) {
                    if e.from.iter().any(|f| f == u) {
                        stack.extend(e.to.iter());
                    }
                }
            }
        }
        false
    };
    for (i, set) in payload.same_rank.iter().enumerate() {
        if let Some((a, b)) = set.iter().flat_map(|a| set.iter().map(move |b| (a, b))).find(|(a, b)| a != b && reaches(a, b)) {
            push(
                Level::Warning,
                format!("same_rank[{i}]"),
                format!("`{a}` leads to `{b}` by a chain of arrows, so they cannot share a rank; the list is ignored"),
                Some("level only nodes no chain of arrows joins. To stand two joined nodes side by side, set `constraint: false` on the arrow between them: it is still drawn, pushes nothing down, and the list then holds".into()),
            );
        }
        for (j, id) in set.iter().enumerate() {
            if !node_set.contains(id.as_str()) && !group_ids.contains(&id.as_str()) {
                push(
                    Level::Error,
                    format!("same_rank[{i}][{j}]"),
                    format!("unknown node or group id `{id}`"),
                    did_you_mean(id, node_ids.iter().chain(&group_ids).copied()),
                );
            }
        }
    }
    for (i, g) in payload.groups.iter().enumerate() {
        for (j, id) in g.nodes.iter().enumerate() {
            if !node_set.contains(id.as_str()) && !group_ids.contains(&id.as_str()) {
                push(
                    Level::Error,
                    format!("groups[{i}].nodes[{j}]"),
                    format!("unknown node or group id `{id}`"),
                    did_you_mean(id, node_ids.iter().chain(&group_ids).copied()),
                );
            }
        }
        if let Some(p) = g.parent.as_deref().filter(|p| !group_ids.contains(p)) {
            push(Level::Error, format!("groups[{i}].parent"), format!("unknown group id `{p}`"), did_you_mean(p, group_ids.iter().copied()));
        }
    }
    for issue in payload.group_tree().issues {
        // (An unknown `parent` is reported above, with a suggestion.)
        if !issue.message.starts_with("unknown group id") {
            push(if issue.error { Level::Error } else { Level::Warning }, issue.path, issue.message, None);
        }
    }

    // --- node values ----------------------------------------------------------------
    let icon_keys = rdg_icons::icon_keys();
    let preset_names: Vec<&str> = payload.node_styles.keys().map(String::as_str).collect();
    for (i, raw) in payload.nodes.iter().enumerate() {
        if let Some(class) = raw.class.as_deref() {
            if !payload.node_styles.contains_key(class) {
                push(
                    Level::Error,
                    format!("nodes[{i}].class"),
                    format!("no `node_styles` preset named `{class}`"),
                    did_you_mean(class, preset_names.iter().copied()),
                );
            }
        }
        if !raw.label.trim().is_empty() && raw.title.as_deref().is_some_and(|t| !t.trim().is_empty()) {
            push(
                Level::Warning,
                format!("nodes[{i}].label"),
                "`label` is ignored when `title` is set".into(),
                Some("keep `title` (and `subtitle` / `description`), drop `label`".into()),
            );
        }
        let n = payload.effective_node(raw);
        let ty = n.node_type.to_ascii_lowercase();
        if let Some(lang) = n.language.as_deref().filter(|l| !l.trim().is_empty()) {
            if rdg_icons::detect_language(Some(lang), None).is_none() {
                push(
                    Level::Warning,
                    format!("nodes[{i}].language"),
                    format!("no icon for language `{lang}`; none is drawn"),
                    did_you_mean(lang, icon_keys.iter().copied()),
                );
            }
        }
        if let Some(db) = n.db_type.as_deref().filter(|d| !d.trim().is_empty()) {
            if rdg_icons::detect_database(Some(db), None, "", &ty).is_none() {
                push(
                    Level::Warning,
                    format!("nodes[{i}].db_type"),
                    format!("no icon for database `{db}`; it will be omitted"),
                    did_you_mean(db, icon_keys.iter().copied()),
                );
            }
        }
        if let Some(icon) = n.icon.as_deref().filter(|d| !d.trim().is_empty()) {
            if !rdg_icons::has_icon(icon) {
                push(
                    Level::Warning,
                    format!("nodes[{i}].icon"),
                    format!("unknown icon `{icon}`; it will be omitted"),
                    did_you_mean(icon, icon_keys.iter().copied()),
                );
            }
        }
        if let Some(p) = n.provider.as_deref().filter(|d| !d.trim().is_empty()) {
            if rdg_icons::detect_provider(p).is_none() {
                push(
                    Level::Warning,
                    format!("nodes[{i}].provider"),
                    format!("no icon for provider `{p}` (known: aws, gcp); it will be omitted"),
                    None,
                );
            }
        }
    }

    // --- sequence script ------------------------------------------------------------
    if !payload.sequence.is_empty() && !payload.edges.is_empty() {
        push(Level::Error, "edges".into(), "a sequence diagram takes its messages from `sequence:` or `edges:`, not both".into(), Some("move the edges into `sequence:`".into()));
    }
    let ids: Vec<&str> = payload.nodes.iter().map(|n| n.id.as_str()).collect();
    fn check_steps(steps: &[rdg_schema::SeqStep], path: &str, ids: &[&str], push: &mut dyn FnMut(Level, String, String, Option<String>)) {
        for (i, s) in steps.iter().enumerate() {
            let p = format!("{path}[{i}]");
            if let Err(e) = s.kind() {
                push(Level::Error, p.clone(), e.to_string(), None);
                continue;
            }
            let refs = [("from", s.from.as_deref()), ("to", s.to.as_deref()), ("left_of", s.left_of.as_deref()), ("right_of", s.right_of.as_deref())];
            for (field, id) in refs.into_iter().filter_map(|(f, v)| v.map(|v| (f, v))).chain(s.over.iter().map(|o| ("over", o.as_str()))) {
                if !ids.contains(&id) {
                    push(Level::Error, format!("{p}.{field}"), format!("unknown participant `{id}`"), did_you_mean(id, ids.iter().copied()));
                }
            }
            if s.note.is_some() && s.over.is_empty() && s.left_of.is_none() && s.right_of.is_none() {
                push(Level::Error, p.clone(), "a note needs `over`, `left_of` or `right_of`".into(), None);
            }
            check_steps(&s.steps, &format!("{p}.steps"), ids, push);
            for (j, b) in s.else_.iter().enumerate() {
                check_steps(&b.steps, &format!("{p}.else[{j}].steps"), ids, push);
            }
            for (j, b) in s.and.iter().enumerate() {
                check_steps(&b.steps, &format!("{p}.and[{j}].steps"), ids, push);
            }
        }
    }
    check_steps(&payload.sequence, "sequence", &ids, &mut push);
    for g in lifeline_gaps(&payload.sequence) {
        let (what, verb, item) = match g.path.rsplit('.').next() {
            Some("from") => ("this arrow", "starts", "message"),
            Some("to") => ("this arrow", "ends", "message"),
            _ => ("this note", "stands", "note"),
        };
        let (when, after) = if g.in_operand { (", earlier in this operand", " or after the operand") } else { ("", "") };
        push(
            Level::Warning,
            g.path,
            format!("`{}` was destroyed at {}{when}, so {what} {verb} on no lifeline", g.id, g.at),
            Some(format!("move the {item} before the destroy{after}, or drop `destroy`")),
        );
    }

    // --- edge values ----------------------------------------------------------------
    let edge_presets: Vec<&str> = payload.edge_styles.keys().map(String::as_str).collect();
    for (i, raw) in payload.edges.iter().enumerate() {
        if let Some(class) = raw.class.as_deref() {
            if !payload.edge_styles.contains_key(class) {
                push(
                    Level::Error,
                    format!("edges[{i}].class"),
                    format!("no `edge_styles` preset named `{class}`"),
                    did_you_mean(class, edge_presets.iter().copied()),
                );
            }
        }
        if let Some(problem) = raw.step.as_deref().and_then(rdg_schema::step_label_problem) {
            push(Level::Error, format!("edges[{i}].step"), problem.into(), None);
        }
    }

    if matches!(payload.resolved_diagram_type(), "flowchart" | "state") {
        check_flow(payload, &mut push);
    }
    for d in check_marks(payload) {
        push(d.level, d.path, d.message, d.hint);
    }

    out
}

/// The first inline mark in `text` as written: `**bold**`, `~~strike~~`, `` `code` `` or
/// `*italic*`. A mark hugs its text, so `2 ** 3 ** 4` and `*.yaml, *.svg` are none;
/// underline, sub- and superscript and math are left out, since `__init__`, `~5 ms`
/// and `$5` are ordinary text far more often.
fn inline_mark(text: &str) -> Option<&str> {
    let first = |d: &str| {
        let mut from = 0;
        while let Some(open) = text[from..].find(d).map(|i| i + from) {
            let body = open + d.len();
            let len = text[body..].find(d)?;
            let inner = &text[body..body + len];
            let hugs = |c: Option<char>| c.is_some_and(|c| if d == "*" { c.is_alphanumeric() } else { !c.is_whitespace() });
            if hugs(inner.chars().next()) && hugs(inner.chars().last()) && !inner.contains('\n') {
                return Some((open, &text[open..body + len + d.len()]));
            }
            from = body;
        }
        None
    };
    ["**", "~~", "`", "*"].into_iter().filter_map(first).min_by_key(|&(open, _)| open).map(|(_, mark)| mark)
}

/// A warning for an inline mark in text that is drawn as plain characters.
fn printed_mark(path: String, text: &str, place: &str) -> Option<Diagnostic> {
    let mark = inline_mark(text)?;
    let quoted = if mark.contains('`') { format!("\"{mark}\"") } else { format!("`{mark}`") };
    Some(Diagnostic {
        level: Level::Warning,
        path,
        message: format!("{quoted} is printed as written: inline marks are not drawn in {place}"),
        hint: Some("write plain text here; marks are drawn only in a node's `title`, `subtitle`, `description` and `label`".into()),
    })
}

/// Inline marks where they do nothing (`**bold**` in a node's name, which is bold
/// already) or are printed as written (every text but a node's own).
fn check_marks(payload: &DiagramPayload) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let mut printed = |path: String, text: Option<&str>, place: &str| out.extend(text.and_then(|t| printed_mark(path, t, place)));
    printed("title".into(), payload.title.as_deref(), "the diagram's title");
    printed("description".into(), payload.description.as_deref(), "the diagram's description");
    for (i, g) in payload.groups.iter().enumerate() {
        printed(format!("groups[{i}].label"), Some(&g.label), "a group's label");
    }
    for (i, e) in payload.edges.iter().enumerate() {
        for (key, text) in [("label", &e.label), ("from_label", &e.from_label), ("to_label", &e.to_label)] {
            printed(format!("edges[{i}].{key}"), text.as_deref(), "an edge's text");
        }
    }
    fn walk(steps: &[rdg_schema::SeqStep], at: &str, printed: &mut dyn FnMut(String, Option<&str>, &str)) {
        for (i, s) in steps.iter().enumerate() {
            let at = format!("{at}[{i}]");
            let texts = [("label", &s.label), ("note", &s.note), ("alt", &s.alt), ("opt", &s.opt), ("loop", &s.loop_), ("par", &s.par), ("critical", &s.critical), ("break", &s.break_), ("region", &s.region), ("divider", &s.divider)];
            for (key, text) in texts {
                printed(format!("{at}.{key}"), text.as_deref(), "a sequence's messages, notes and fragments");
            }
            walk(&s.steps, &format!("{at}.steps"), printed);
            for (key, branches) in [("else", &s.else_), ("and", &s.and)] {
                for (j, b) in branches.iter().enumerate() {
                    printed(format!("{at}.{key}[{j}].label"), b.label.as_deref(), "a sequence's messages, notes and fragments");
                    walk(&b.steps, &format!("{at}.{key}[{j}].steps"), printed);
                }
            }
        }
    }
    walk(&payload.sequence, "sequence", &mut printed);
    for (i, n) in payload.nodes.iter().enumerate() {
        printed(format!("nodes[{i}].technology"), n.technology.as_deref(), "a node's technology line");
    }
    for (i, n) in payload.nodes.iter().enumerate() {
        // The name: `title`, else the first line of `label`.
        let (key, name) = match &n.title {
            Some(title) => ("title", title.as_str()),
            None => ("label", n.label.lines().next().unwrap_or("")),
        };
        if let Some(mark) = inline_mark(name).filter(|m| m.starts_with("**")) {
            out.push(Diagnostic {
                level: Level::Warning,
                path: format!("nodes[{i}].{key}"),
                message: format!("`{mark}` changes nothing: a node's name is bold already"),
                hint: Some("drop the `**`, or put the emphasis in `subtitle:` or `description:` (`code` and *italic* do show in a name)".into()),
            });
        }
    }
    out
}

/// A chart's `direction` written the older way: under the key `orientation`, or as
/// `vertical` / `horizontal`. It reads the same; the warning gives the one spelling
/// every kind shares with a diagram.
pub fn chart_direction_spelling(yaml: &str) -> Option<Diagnostic> {
    let serde_yaml::Value::Mapping(m) = serde_yaml::from_str(yaml).ok()? else { return None };
    let (key, word) = ["direction", "orientation"].into_iter().find_map(|k| Some((k, m.get(k)?.as_str()?)))?;
    let canonical = rdg_schema::chart::Orientation::from_word(word)?.word();
    (key != "direction" || !word.trim().eq_ignore_ascii_case(canonical)).then(|| Diagnostic {
        level: Level::Warning,
        path: key.into(),
        message: format!("`{key}: {word}` is an older spelling"),
        hint: Some(format!("write `direction: {canonical}`")),
    })
}

/// Inline marks anywhere in a chart's YAML: a chart draws every text as plain characters.
pub fn chart_marks(yaml: &str) -> Vec<Diagnostic> {
    fn walk(v: &serde_yaml::Value, path: &str, out: &mut Vec<Diagnostic>) {
        match v {
            serde_yaml::Value::String(text) => out.extend(printed_mark(path.to_string(), text, "a chart")),
            serde_yaml::Value::Sequence(items) => items.iter().enumerate().for_each(|(i, item)| walk(item, &format!("{path}[{i}]"), out)),
            serde_yaml::Value::Mapping(m) => {
                for (k, item) in m {
                    let key = k.as_str().map_or_else(|| "?".to_string(), str::to_string);
                    out.extend(printed_mark(format!("{path}{}{key}", if path.is_empty() { "" } else { "." }), &key, "a chart"));
                    walk(item, &format!("{path}{}{key}", if path.is_empty() { "" } else { "." }), out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    if let Ok(v) = serde_yaml::from_str::<serde_yaml::Value>(yaml) {
        walk(&v, "", &mut out);
    }
    out
}

/// A message end or note on a participant at a point where it is destroyed, so it meets
/// no lifeline (layout-rules section 95).
#[derive(Debug)]
struct Gap {
    /// YAML path of the field naming the participant, e.g. `sequence[3].steps[1].to`.
    path: String,
    id: String,
    /// The step whose `destroy: true` removed it.
    at: String,
    /// Destroyed in a conditional operand that has not ended yet: it comes back after it.
    in_operand: bool,
}

/// Every [`Gap`] in a sequence script, by the rule the layout draws lifelines with
/// (layout-rules section 91, `walk` in rdg-layout's sequence.rs): a destroy ends the
/// receiver's lifeline for good, or, inside an operand of an `alt`, `opt`, `loop` or
/// `break` (the innermost; `par`, `critical` and `region` are looked through), only until
/// that operand ends, unless the receiver was created in that operand.
fn lifeline_gaps(steps: &[rdg_schema::SeqStep]) -> Vec<Gap> {
    #[derive(Default)]
    struct Lives<'a> {
        /// Destroyed participants: the destroying step's path, and the conditional
        /// operand whose end brings them back (`None`: for good).
        gone: HashMap<&'a str, (String, Option<usize>)>,
        /// Messages walked when each participant was last created.
        born: HashMap<&'a str, usize>,
        /// Conditional operands being walked (innermost last): number, messages walked at their start.
        open: Vec<(usize, usize)>,
        operands: usize,
        msgs: usize,
        gaps: Vec<Gap>,
    }
    fn walk<'a>(steps: &'a [rdg_schema::SeqStep], path: &str, l: &mut Lives<'a>) {
        use rdg_schema::SeqStepKind;
        for (i, s) in steps.iter().enumerate() {
            let p = format!("{path}[{i}]");
            let gap = |l: &mut Lives<'a>, field: &str, id: &str| {
                if let Some((at, until)) = l.gone.get(id) {
                    let g = Gap { path: format!("{p}.{field}"), id: id.into(), at: at.clone(), in_operand: until.is_some() };
                    l.gaps.push(g);
                }
            };
            match s.kind() {
                Ok(SeqStepKind::Message { from, to }) => {
                    l.msgs += 1;
                    // A self-message neither creates nor destroys (the layout skips both).
                    let create = from != to && s.create == Some(true);
                    let destroy = from != to && s.destroy == Some(true);
                    gap(l, "from", from);
                    // A created receiver gets the arrow on its new box.
                    if from != to && !create {
                        gap(l, "to", to);
                    }
                    if create {
                        l.gone.remove(to);
                        l.born.insert(to, l.msgs);
                    }
                    if destroy && !l.gone.contains_key(to) {
                        let until = l.open.last().filter(|&&(_, start)| l.born.get(to).is_none_or(|&b| b <= start)).map(|&(n, _)| n);
                        l.gone.insert(to, (p.clone(), until));
                    }
                }
                Ok(SeqStepKind::Note) => {
                    let sides = [("left_of", &s.left_of), ("right_of", &s.right_of)].into_iter().filter_map(|(f, v)| v.as_deref().map(|v| (f, v)));
                    for (field, id) in sides.chain(s.over.iter().map(|o| ("over", o.as_str()))) {
                        gap(l, field, id);
                    }
                }
                Ok(SeqStepKind::Fragment { kind, .. }) => {
                    let conditional = matches!(kind, "alt" | "opt" | "loop" | "break");
                    let bodies = std::iter::once((&s.steps, format!("{p}.steps")))
                        .chain(s.else_.iter().enumerate().map(|(j, b)| (&b.steps, format!("{p}.else[{j}].steps"))))
                        .chain(s.and.iter().enumerate().map(|(j, b)| (&b.steps, format!("{p}.and[{j}].steps"))));
                    for (body, bp) in bodies {
                        if conditional {
                            l.operands += 1;
                            l.open.push((l.operands, l.msgs));
                        }
                        walk(body, &bp, l);
                        if conditional {
                            let (n, _) = l.open.pop().expect("pushed for this operand");
                            l.gone.retain(|_, (_, until)| *until != Some(n));
                        }
                    }
                }
                // Reported by `check_steps`; a divider names no one.
                Ok(SeqStepKind::Divider(_)) | Err(_) => {}
            }
        }
    }
    let mut l = Lives::default();
    walk(steps, "sequence", &mut l);
    l.gaps
}

/// A flow's structure, as BPMN validators and UML's well-formedness rules read it (docs
/// section 119): what an end, a start, a decision and a fork or join must have, and nodes
/// no start reaches or nothing leaves. Arrows count per drawn pair (a self-loop both in
/// and out); groups are ignored.
fn check_flow(payload: &DiagramPayload, push: &mut dyn FnMut(Level, String, String, Option<String>)) {
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Start,
        End,
        Decision,
        Fork,
        Join,
        Bar,
        History,
        Step,
    }
    let kind_of = |ty: &str| {
        let ty = ty.to_ascii_lowercase();
        match rdg_graph::marker_shape(&ty) {
            Some("start") => Kind::Start,
            Some("end" | "terminate") => Kind::End,
            Some("choice") => Kind::Decision,
            Some("history" | "deep_history") => Kind::History,
            Some("bar") if ty == "fork" => Kind::Fork,
            Some("bar") if ty == "join" => Kind::Join,
            Some("bar") => Kind::Bar,
            _ if ty == "decision" || ty == "condition" => Kind::Decision,
            _ => Kind::Step,
        }
    };
    let nodes = &payload.nodes;
    let kinds: Vec<Kind> = nodes.iter().map(|n| kind_of(&n.node_type)).collect();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        index.entry(n.id.as_str()).or_insert(i);
    }
    // Per node: the arrows leaving it (target, label) and the number arriving.
    let mut outs: Vec<Vec<(usize, Option<&str>)>> = vec![Vec::new(); nodes.len()];
    let mut ins = vec![0_usize; nodes.len()];
    for (k, e) in payload.edges.iter().enumerate() {
        let ends = |end: &rdg_schema::EdgeEnd| end.iter().filter_map(|id| index.get(id).copied()).collect::<Vec<_>>();
        let (from, to) = (ends(&e.from), ends(&e.to));
        for &a in &from {
            for &b in &to {
                outs[a].push((b, e.label.as_deref().map(str::trim).filter(|l| !l.is_empty())));
                ins[b] += 1;
            }
        }
        if !to.is_empty() {
            for &a in from.iter().filter(|&&a| kinds[a] == Kind::End) {
                push(
                    Level::Warning,
                    format!("edges[{k}].from"),
                    format!("an end has no way out, but `{}` ({}) leads to `{}`", nodes[a].id, nodes[a].node_type, e.to),
                    Some(format!("make `{}` a step if the flow goes on", nodes[a].id)),
                );
            }
        }
        if !from.is_empty() {
            for &b in to.iter().filter(|&&b| kinds[b] == Kind::Start) {
                push(
                    Level::Warning,
                    format!("edges[{k}].to"),
                    format!("nothing leads into a start, but `{}` leads to `{}` ({})", e.from, nodes[b].id, nodes[b].node_type),
                    Some("point it at the first step after the start".into()),
                );
            }
        }
    }

    let starts: Vec<usize> = (0..nodes.len()).filter(|&i| kinds[i] == Kind::Start).collect();
    let mut reached = vec![false; nodes.len()];
    let mut stack = starts.clone();
    while let Some(u) = stack.pop() {
        if !std::mem::replace(&mut reached[u], true) {
            stack.extend(outs[u].iter().map(|&(v, _)| v));
        }
    }
    let has_end = kinds.contains(&Kind::End);

    for (i, n) in nodes.iter().enumerate() {
        let (id, out, inn) = (&n.id, outs[i].len(), ins[i]);
        let path = format!("nodes[{i}]");
        let bar_hint = || Some("one arrow needs no bar: drop it, or draw the parallel branches".to_string());
        let shape_problem = match kinds[i] {
            Kind::Decision if out < 2 => Some((
                format!("a decision needs two ways out; `{id}` has {out}"),
                Some("add an arrow per answer, labelled (\"yes\" / \"no\"); a step that asks nothing is not a decision".to_string()),
            )),
            Kind::Fork if out < 2 => Some((format!("a fork splits into two or more; `{id}` has {out} outgoing"), bar_hint())),
            Kind::Join if inn < 2 => Some((format!("a join merges two or more; `{id}` has {inn} incoming"), bar_hint())),
            Kind::Bar if out < 2 && inn < 2 => {
                Some((format!("a bar splits into two or more or merges two or more; `{id}` has {inn} in and {out} out"), bar_hint()))
            }
            _ => None,
        };
        if let Some((message, hint)) = shape_problem {
            push(Level::Warning, path.clone(), message, hint);
        } else if has_end && out == 0 && inn > 0 && !matches!(kinds[i], Kind::End | Kind::History) {
            // (A history state resumes the group's last state; it needs no arrow out.)
            push(Level::Warning, path.clone(), format!("`{id}` is a dead end: nothing leaves it"), Some("add its next step, or make it an `end`".into()));
        }
        if kinds[i] == Kind::Decision {
            let labels: Vec<&str> = outs[i].iter().filter_map(|&(_, l)| l).collect();
            let twice = labels.iter().enumerate().find(|&(j, a)| labels[j + 1..].iter().any(|b| b.eq_ignore_ascii_case(a)));
            if let Some((_, label)) = twice {
                push(Level::Warning, path.clone(), format!("two branches of `{id}` both say '{label}'"), Some("label each exit with its own answer".into()));
            }
        }
        if !starts.is_empty() && !reached[i] {
            push(Level::Warning, path, format!("nothing reaches `{id}` from the start"), Some("add the arrow that leads to it, or drop it".into()));
        }
    }
}

/// Checks that need the resolved theme: every `category` it names, and `display` values.
pub fn validate_against_theme(payload: &DiagramPayload, theme: &rdg_render_core::theme::Theme) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let cats: Vec<&str> = theme.categories.keys().map(String::as_str).collect();
    let mut check = |path: String, cat: Option<&str>| {
        if let Some(c) = cat.filter(|c| !theme.categories.contains_key(*c)) {
            out.push(Diagnostic {
                level: Level::Warning,
                path,
                message: format!("unknown category `{c}`; the type's category is used"),
                hint: did_you_mean(c, cats.iter().copied()).or_else(|| Some(format!("known: {}", cats.join(", ")))),
            });
        }
    };
    for (i, n) in payload.nodes.iter().enumerate() {
        check(format!("nodes[{i}].category"), n.category.as_deref());
    }
    for (i, g) in payload.groups.iter().enumerate() {
        check(format!("groups[{i}].category"), g.category.as_deref());
    }
    // Long single lines: rdg wraps them, but an agent that splits them itself gets
    // better breaks and learns the house style.
    let edge_max = theme.edge_label.wrap_chars;
    // (Sequence messages run along wide horizontal arrows; one line is right there.)
    let is_sequence = payload.resolved_diagram_type() == "sequence";
    for (i, e) in payload.edges.iter().enumerate().filter(|_| !is_sequence) {
        if let Some(line) = e.label.as_deref().and_then(|l| l.lines().find(|l| l.chars().count() > edge_max)) {
            out.push(Diagnostic {
                level: Level::Warning,
                path: format!("edges[{i}].label"),
                message: format!("{} characters on one line (\"{line}\")", line.chars().count()),
                hint: Some(format!("split it with \\n into lines of ≤ {edge_max} characters")),
            });
        }
    }
    // A label on most of the arrows says nothing: the legend or the node should say it
    // once, and only the exceptions need a label.
    if !is_sequence {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let labelled = payload.edges.iter().filter_map(|e| e.label.as_deref().map(str::trim).filter(|l| !l.is_empty())).inspect(|l| *counts.entry(l).or_default() += 1).count();
        let mut repeated: Vec<(&str, usize)> = counts.into_iter().filter(|&(_, n)| n >= 5 && n * 2 >= labelled).collect();
        repeated.sort();
        for (text, n) in repeated {
            out.push(Diagnostic {
                level: Level::Warning,
                path: "edges".into(),
                message: format!("the label \"{text}\" is on {n} of {labelled} labelled edges"),
                hint: Some("say it once (in the legend, a node's technology, or the diagram description) and label only the arrows that differ".into()),
            });
        }
    }
    // Node types: the renderers' own, plus any the theme gives a category, shape or
    // actor figure.
    let mut known: Vec<&str> = rdg_render_core::style::NODE_TYPES.to_vec();
    known.extend(theme.type_categories.keys().map(String::as_str));
    known.extend(theme.shapes.keys().map(String::as_str));
    known.extend(theme.sequence.actor_types.iter().map(String::as_str));
    for (i, raw) in payload.nodes.iter().enumerate() {
        let n = payload.effective_node(raw);
        let ty = n.node_type.to_ascii_lowercase();
        if !known.contains(&ty.as_str()) {
            out.push(Diagnostic {
                level: Level::Warning,
                path: format!("nodes[{i}].type"),
                message: format!("unknown node type `{}` renders as a plain card", n.node_type),
                hint: if theme.categories.contains_key(&ty) {
                    Some(format!("`{ty}` is a category: write `category: {ty}`, and a `type` that says what the node is"))
                } else {
                    did_you_mean(&ty, known.iter().copied()).or_else(|| Some("types: client, service, database, queue, gateway, external, … (`rdg --guide nodes`); or set `category:` for the colour".into()))
                },
            });
        }
    }
    // Edge styles: the renderers' own, plus any the theme defines (`auth`).
    for (i, raw) in payload.edges.iter().enumerate() {
        let e = payload.effective_edge(raw);
        let Some(style) = e.edge_style.as_deref() else { continue };
        let s = style.to_ascii_lowercase();
        if rdg_render_core::style::EDGE_STYLES.contains(&s.as_str()) || theme.edge_styles.contains_key(&s) {
            continue;
        }
        let hint = if payload.edge_styles.contains_key(style) {
            format!("`{style}` is an `edge_styles` preset: write `class: {style}`")
        } else {
            did_you_mean(&s, rdg_render_core::style::EDGE_STYLES.iter().copied().chain(theme.edge_styles.keys().map(String::as_str)))
                .unwrap_or_else(|| "styles: flow, async, data, stream, auth, error, reply, bidirectional, … (`rdg --guide edges`); `line_style: dashed` only changes the line".into())
        };
        out.push(Diagnostic { level: Level::Warning, path: format!("edges[{i}].edge_style"), message: format!("unknown edge_style `{style}` renders as `flow`"), hint: Some(hint) });
    }
    // Colour means category: a hand-picked colour breaks that code (and the legend).
    if theme.custom_colors {
        let cats = cats.join(", ");
        for (i, raw) in payload.nodes.iter().enumerate() {
            if payload.effective_node(raw).color.is_some() {
                out.push(Diagnostic {
                    level: Level::Warning,
                    path: format!("nodes[{i}].color"),
                    message: "a custom colour replaces the category colour, so it no longer says what the node is".into(),
                    hint: Some(format!("drop it, or set `category:` ({cats}) to colour by meaning")),
                });
            }
        }
        for (i, g) in payload.groups.iter().enumerate() {
            if g.color.is_some() {
                out.push(Diagnostic {
                    level: Level::Warning,
                    path: format!("groups[{i}].color"),
                    message: "a coloured container competes with the colours of the nodes inside it".into(),
                    hint: Some("drop it (containers are neutral), or set `category:` when the whole group is one kind".into()),
                });
            }
        }
        for (i, raw) in payload.edges.iter().enumerate() {
            if payload.effective_edge(raw).color.is_some() {
                out.push(Diagnostic {
                    level: Level::Warning,
                    path: format!("edges[{i}].color"),
                    message: "a custom colour hides what the arrow means".into(),
                    hint: Some("use `edge_style:` (async, data, auth, error, …) — its colour carries the meaning".into()),
                });
            }
        }
    }
    const NODE_LINE_MAX: usize = 30;
    for (i, n) in payload.nodes.iter().enumerate() {
        if let Some(line) = n.label.lines().find(|l| l.chars().count() > NODE_LINE_MAX) {
            out.push(Diagnostic {
                level: Level::Warning,
                path: format!("nodes[{i}].label"),
                message: format!("{} characters on one line (\"{line}\")", line.chars().count()),
                hint: Some("give the name as `title:` and the rest as `subtitle:` / `description:` — each wraps on its own, and a name is never split".into()),
            });
        }
    }
    for (i, n) in payload.nodes.iter().enumerate() {
        const SHAPES: [&str; 7] = ["card", "rounded", "cylinder", "ellipse", "diamond", "tile", "icon"];
        if let Some(s) = n.shape.as_deref().filter(|s| !SHAPES.contains(&s.to_ascii_lowercase().as_str())) {
            out.push(Diagnostic {
                level: Level::Warning,
                path: format!("nodes[{i}].shape"),
                message: format!("unknown shape `{s}`; the theme's shape is used"),
                hint: did_you_mean(s, SHAPES.iter().copied()),
            });
        }
        if let Some(d) = n.display.as_deref().filter(|d| !["tile", "card", "icon"].contains(&d.to_ascii_lowercase().as_str())) {
            out.push(Diagnostic {
                level: Level::Warning,
                path: format!("nodes[{i}].display"),
                message: format!("unknown display `{d}`"),
                hint: Some("use `card` or `icon`".into()),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diags(yaml: &str) -> Vec<String> {
        let p = DiagramPayload::from_yaml(yaml).unwrap();
        let theme = rdg_render_core::theme::Theme::default();
        validate(&p).iter().chain(&validate_against_theme(&p, &theme)).map(ToString::to_string).collect()
    }

    #[test]
    fn checks_sequence_steps() {
        let d = diags(
            "participants:\n  - {id: web, label: Web}\n  - {id: api, label: API}\n\
             sequence:\n  - {from: web, to: apii, label: call}\n  - {note: hi}\n  - alt: ok\n    steps:\n      - {from: api, to: web, note: both}\n",
        );
        assert!(d.iter().any(|m| m.contains("sequence[0].to") && m.contains("did you mean `api`?")), "{d:#?}");
        assert!(d.iter().any(|m| m.contains("sequence[1]") && m.contains("needs `over`")), "{d:#?}");
        assert!(d.iter().any(|m| m.contains("sequence[2].steps[0]") && m.contains("exactly one")), "{d:#?}");
    }

    /// The lifeline warnings for a script over participants `a`, `b` (and `c`).
    fn lifeline_warnings(script: &str) -> Vec<String> {
        let yaml = format!("participants:\n  - {{id: a, label: A}}\n  - {{id: b, label: B}}\n  - {{id: c, label: C}}\nsequence:\n{script}");
        diags(&yaml).into_iter().filter(|m| m.contains("no lifeline")).collect()
    }

    #[test]
    fn warns_on_a_message_to_a_participant_destroyed_for_good() {
        let d = lifeline_warnings("  - {from: a, to: b, label: drop, destroy: true}\n  - {from: a, to: b, label: late}\n  - {from: b, to: a, label: ghost}\n  - {from: a, to: b, label: again, destroy: true}\n");
        assert_eq!(d.len(), 3, "{d:#?}");
        assert!(d[0].starts_with("warning: sequence[1].to: `b` was destroyed at sequence[0], so this arrow ends on no lifeline"), "{d:#?}");
        assert!(d[0].contains("move the message before the destroy, or drop `destroy`"), "{d:#?}");
        assert!(d[1].starts_with("warning: sequence[2].from:") && d[1].contains("starts on no lifeline"), "{d:#?}");
        assert!(d[2].starts_with("warning: sequence[3].to:"), "a second destroy is a message to a destroyed participant: {d:#?}");
    }

    #[test]
    fn warns_on_a_message_later_in_the_operand_that_destroyed_it() {
        let d = lifeline_warnings("  - alt: done\n    steps:\n      - {from: a, to: b, label: drop, destroy: true}\n      - {from: a, to: b, label: late}\n");
        assert_eq!(d.len(), 1, "{d:#?}");
        assert!(d[0].starts_with("warning: sequence[0].steps[1].to: `b` was destroyed at sequence[0].steps[0], earlier in this operand"), "{d:#?}");
        assert!(d[0].contains("or after the operand"), "{d:#?}");
    }

    #[test]
    fn a_participant_destroyed_in_an_operand_is_back_after_it_and_in_the_next_branch() {
        // After the fragment.
        assert!(lifeline_warnings("  - alt: done\n    steps:\n      - {from: a, to: b, label: drop, destroy: true}\n  - {from: a, to: b, label: after}\n").is_empty());
        // In the else branch, and inside a par looked through in the first one.
        let d = lifeline_warnings(
            "  - alt: done\n    steps:\n      - par: both\n        steps:\n          - {from: a, to: b, label: drop, destroy: true}\n    else:\n      label: more\n      steps:\n        - {from: a, to: b, label: work}\n",
        );
        assert!(d.is_empty(), "{d:#?}");
        // A nested opt brings it back at the opt's end, inside the loop.
        let d = lifeline_warnings("  - loop: each\n    steps:\n      - opt: maybe\n        steps:\n          - {from: a, to: b, label: drop, destroy: true}\n      - {from: a, to: b, label: next}\n");
        assert!(d.is_empty(), "{d:#?}");
    }

    #[test]
    fn a_participant_created_and_destroyed_in_one_operand_stays_gone() {
        let d = lifeline_warnings("  - opt: once\n    steps:\n      - {from: a, to: c, label: new, create: true}\n      - {from: a, to: c, label: drop, destroy: true}\n  - {from: a, to: c, label: after}\n");
        assert_eq!(d.len(), 1, "{d:#?}");
        assert!(d[0].starts_with("warning: sequence[1].to: `c` was destroyed at sequence[0].steps[1], so"), "{d:#?}");
    }

    #[test]
    fn a_destroy_inside_a_par_is_for_good() {
        let d = lifeline_warnings("  - par: both\n    steps:\n      - {from: a, to: b, label: drop, destroy: true}\n    and:\n      - {from: a, to: a, label: log}\n  - {from: a, to: b, label: after}\n");
        assert_eq!(d.len(), 1, "{d:#?}");
        assert!(d[0].starts_with("warning: sequence[1].to: `b` was destroyed at sequence[0].steps[0], so"), "{d:#?}");
    }

    #[test]
    fn warns_on_a_note_by_a_destroyed_participant() {
        let d = lifeline_warnings("  - {from: a, to: b, label: drop, destroy: true}\n  - {note: gone, over: [a, b]}\n");
        assert_eq!(d.len(), 1, "{d:#?}");
        assert!(d[0].starts_with("warning: sequence[1].over: `b` was destroyed at sequence[0], so this note stands on no lifeline"), "{d:#?}");
    }

    /// The check and the layout agree: a message end the check reports meets no drawn
    /// lifeline stretch, and every other end meets one (ends above a participant's first
    /// stretch, before it is created, are not judged; nor is a created receiver's).
    #[test]
    fn lifeline_warnings_agree_with_the_drawn_lifelines() {
        let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let mut scripts: Vec<(String, String)> = ["blue_green_rollout_sequence", "login_sequence", "checkout_sequence", "incident_response_sequence", "oauth_device_flow", "saga_payment_compensation", "webhook_retry_sequence"]
            .iter()
            .map(|name| (name.to_string(), std::fs::read_to_string(examples.join(name).join(format!("{name}.yaml"))).expect("bundled example")))
            .collect();
        let head = "participants:\n  - {id: a, label: A}\n  - {id: b, label: B}\n  - {id: c, label: C}\nsequence:\n";
        for script in [
            "  - {from: a, to: b, label: drop, destroy: true}\n  - {from: a, to: b, label: late}\n  - {from: b, to: a, label: ghost}\n",
            "  - alt: done\n    steps:\n      - {from: a, to: b, label: drop, destroy: true}\n      - {from: a, to: b, label: late}\n    else:\n      - {from: a, to: b, label: work}\n  - {from: b, to: a, label: after}\n",
            "  - opt: once\n    steps:\n      - {from: a, to: c, label: new, create: true}\n      - {from: a, to: c, label: drop, destroy: true}\n  - {from: a, to: c, label: after}\n",
            "  - loop: each\n    steps:\n      - par: both\n        steps:\n          - {from: a, to: b, label: drop, destroy: true}\n        and:\n          - {from: b, to: a, label: racing}\n      - {from: a, to: b, label: late}\n  - {from: a, to: b, label: after}\n",
        ] {
            scripts.push((script.into(), format!("{head}{script}")));
        }
        for (name, yaml) in scripts {
            let payload = DiagramPayload::from_yaml(&yaml).unwrap();
            let gaps = lifeline_gaps(&payload.sequence);
            // Each message's step path, in script order (the order of the laid-out messages).
            fn message_paths(steps: &[rdg_schema::SeqStep], path: &str, out: &mut Vec<String>) {
                for (i, s) in steps.iter().enumerate() {
                    let p = format!("{path}[{i}]");
                    if s.from.is_some() {
                        out.push(p.clone());
                    }
                    message_paths(&s.steps, &format!("{p}.steps"), out);
                    s.else_.iter().enumerate().for_each(|(j, b)| message_paths(&b.steps, &format!("{p}.else[{j}].steps"), out));
                    s.and.iter().enumerate().for_each(|(j, b)| message_paths(&b.steps, &format!("{p}.and[{j}].steps"), out));
                }
            }
            let mut paths = Vec::new();
            message_paths(&payload.sequence, "sequence", &mut paths);
            let compiled = rdg_graph::build_graph(&payload).unwrap();
            let layout = rdg_layout::compute_sequence_layout(&compiled, &rdg_layout::LayoutConfig::default()).unwrap();
            let s = layout.sequence_info.unwrap();
            assert_eq!(paths.len(), s.messages.len(), "{name}");
            fn creates(items: &[rdg_graph::SeqItem], out: &mut Vec<bool>) {
                for it in items {
                    match it {
                        rdg_graph::SeqItem::Message { create, .. } => out.push(*create),
                        rdg_graph::SeqItem::Fragment { sections, .. } => sections.iter().for_each(|(_, body)| creates(body, out)),
                        _ => {}
                    }
                }
            }
            let mut create = Vec::new();
            creates(&compiled.sequence, &mut create);
            for (k, m) in s.messages.iter().enumerate() {
                let created = create[k];
                for (field, node) in [("from", m.from_node), ("to", m.to_node)] {
                    if field == "to" && (created || m.is_self_call) {
                        continue;
                    }
                    let stretches: Vec<_> = s.lifelines.iter().filter(|l| l.node == node).collect();
                    if stretches.first().is_none_or(|l| m.y < l.y0) {
                        continue;
                    }
                    let drawn = stretches.iter().any(|l| l.y0 - 1e-6 <= m.y && m.y <= l.y1 + 1e-6);
                    let warned = gaps.iter().any(|g| g.path == format!("{}.{field}", paths[k]));
                    assert_eq!(drawn, !warned, "{name}: message {k} `{field}`: drawn on a lifeline {drawn}, warned {warned}; {gaps:#?}");
                }
            }
            if name == "blue_green_rollout_sequence" || name == "login_sequence" {
                assert!(gaps.is_empty(), "{name}: {gaps:#?}");
            }
        }
    }

    #[test]
    fn reports_every_bad_reference_with_suggestions() {
        let d = diags(
            "nodes:\n  - {id: auth_api, label: A}\n  - {id: redis, label: R}\n\
             groups:\n  - {id: g, label: G, nodes: [auth_api, rediss]}\n\
             edges:\n  - {from: auth_apii, to: redis}\n  - {from: auth_api, to: postgres}\n",
        );
        assert_eq!(d.len(), 3, "{d:#?}");
        assert!(d.iter().any(|m| m.contains("groups[0].nodes[1]") && m.contains("did you mean `redis`?")));
        assert!(d.iter().any(|m| m.contains("edges[0].from") && m.contains("did you mean `auth_api`?")));
        assert!(d.iter().any(|m| m.starts_with("error: edges[1].to: unknown node id `postgres`")));
    }

    #[test]
    fn warns_on_scale_and_names_the_hubs() {
        use rdg_schema::{EdgeDef, NodeDef};
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        for i in 0..30 {
            nodes.push(NodeDef { id: format!("n{i}"), label: format!("N{i}"), ..Default::default() });
            if i > 0 {
                edges.push(EdgeDef { from: "n0".into(), to: format!("n{i}").into(), ..Default::default() });
            }
        }
        let payload = DiagramPayload { nodes, edges, ..Default::default() };
        let d: Vec<String> = validate(&payload).iter().map(ToString::to_string).collect();
        let scale = d.iter().find(|m| m.contains("30 nodes")).expect("a scale warning");
        assert!(scale.contains("n0 (29 arrows)"), "{scale}");
        let small = DiagramPayload { nodes: vec![NodeDef { id: "a".into(), label: "A".into(), ..Default::default() }], ..Default::default() };
        assert!(validate(&small).iter().all(|d| !d.message.contains("nodes and")));
    }

    #[test]
    fn warns_on_unknown_types_styles_and_icons() {
        let d = diags(
            "nodes:\n  - {id: a, label: A, type: servce, language: typscript}\n  - {id: b, label: B, db_type: postgress}\n\
             edges:\n  - {from: a, to: b, edge_style: asynch}\n",
        );
        assert!(d.iter().any(|m| m.contains("nodes[0].type") && m.contains("did you mean `service`?")), "{d:#?}");
        assert!(d.iter().any(|m| m.contains("nodes[0].language") && m.contains("did you mean `typescript`?")), "{d:#?}");
        assert!(d.iter().any(|m| m.contains("nodes[1].db_type") && m.contains("did you mean `postgres")), "{d:#?}");
        assert!(d.iter().any(|m| m.contains("edges[0].edge_style") && m.contains("did you mean `async`?")), "{d:#?}");
    }

    #[test]
    fn uml_pseudo_states_are_known() {
        let d = diags(
            "diagram_type: state\nnodes:\n  - {id: f, type: fork}\n  - {id: j, label: Sync, type: join}\n  - {id: h, type: H*}\n  - {id: x, type: junction}\n  - {id: t, type: terminate}\n\
             edges:\n  - {from: f, to: h}\n  - {from: f, to: j}\n  - {from: h, to: j}\n  - {from: j, to: x}\n  - {from: x, to: t}\n",
        );
        assert!(d.is_empty(), "{d:#?}");
    }

    #[test]
    fn a_flow_that_makes_no_sense_is_flagged_once_per_rule() {
        let flow = |nodes: &str, edges: &str| format!("diagram_type: flowchart\nnodes:\n{nodes}edges:\n{edges}");
        let cases = [
            // 1. an end with a way out
            (
                flow("  - {id: s, type: start}\n  - {id: e, type: end}\n  - {id: r, label: Refund}\n", "  - {from: s, to: e}\n  - {from: e, to: r}\n  - {from: r, to: e}\n"),
                "warning: edges[1].from: an end has no way out",
            ),
            // 2. an arrow into a start (a self-loop counts)
            (flow("  - {id: s, type: start}\n  - {id: e, type: end}\n", "  - {from: s, to: e}\n  - {from: s, to: s}\n"), "warning: edges[1].to: nothing leads into a start"),
            // 3. a decision with one way out, and one whose two branches say the same
            (
                flow("  - {id: s, type: start}\n  - {id: d, type: decision}\n  - {id: e, type: end}\n", "  - {from: s, to: d}\n  - {from: d, to: e, label: yes}\n"),
                "warning: nodes[1]: a decision needs two ways out",
            ),
            (
                flow(
                    "  - {id: s, type: start}\n  - {id: d, type: choice}\n  - {id: a, label: A}\n  - {id: e, type: end}\n",
                    "  - {from: s, to: d}\n  - {from: d, to: a, label: yes}\n  - {from: d, to: e, label: Yes}\n  - {from: a, to: e}\n",
                ),
                "warning: nodes[1]: two branches of `d` both say 'yes'",
            ),
            // 4. a fork with one branch, a join with one arrival, a bar with one arrow each way
            (
                flow("  - {id: s, type: start}\n  - {id: f, type: fork}\n  - {id: e, type: end}\n", "  - {from: s, to: f}\n  - {from: f, to: e}\n"),
                "warning: nodes[1]: a fork splits into two or more",
            ),
            (
                flow("  - {id: s, type: start}\n  - {id: j, type: join}\n  - {id: e, type: end}\n", "  - {from: s, to: j}\n  - {from: j, to: e}\n"),
                "warning: nodes[1]: a join merges two or more",
            ),
            (
                flow("  - {id: s, type: start}\n  - {id: b, type: sync}\n  - {id: e, type: end}\n", "  - {from: s, to: b}\n  - {from: b, to: e}\n"),
                "warning: nodes[1]: a bar splits into two or more or merges two or more",
            ),
            // 5. a node no start reaches
            (
                flow("  - {id: s, type: start}\n  - {id: a, label: A}\n  - {id: e, type: end}\n", "  - {from: s, to: e}\n  - {from: a, to: e}\n"),
                "warning: nodes[1]: nothing reaches `a` from the start",
            ),
            // 6. a step nothing leaves, in a chart that has an end
            (
                flow("  - {id: s, type: start}\n  - {id: a, label: A}\n  - {id: e, type: end}\n", "  - {from: s, to: a}\n  - {from: s, to: e}\n"),
                "warning: nodes[1]: `a` is a dead end: nothing leaves it",
            ),
        ];
        for (yaml, expected) in &cases {
            let d = diags(yaml);
            assert!(d.len() == 1 && d[0].starts_with(expected), "expected only `{expected}` from\n{yaml}\ngot {d:#?}");
        }
        // Architecture charts get none of these.
        let arch = "diagram_type: architecture\nnodes:\n  - {id: s, type: start}\n  - {id: e, type: end}\n  - {id: r, label: Refund}\nedges:\n  - {from: s, to: e}\n  - {from: e, to: r}\n";
        assert!(diags(arch).is_empty(), "{:#?}", diags(arch));
    }

    #[test]
    fn a_well_formed_flowchart_and_state_machine_pass_clean() {
        let flowchart = "diagram_type: flowchart\nnodes:\n  - {id: s, type: start, label: Push}\n  - {id: b, label: Build}\n  - {id: d, type: decision, label: Green?}\n  - {id: r, label: Release}\n  - {id: e, type: end, label: Released}\n\
                         edges:\n  - {from: s, to: b}\n  - {from: b, to: d}\n  - {from: d, to: r, label: yes}\n  - {from: d, to: b, label: no}\n  - {from: r, to: e}\n";
        assert!(diags(flowchart).is_empty(), "{:#?}", diags(flowchart));
        let state = "diagram_type: state\nnodes:\n  - {id: s, type: initial}\n  - {id: idle, label: Idle, type: state}\n  - {id: f, type: fork}\n  - {id: pay, label: Paying, type: state}\n  - {id: pack, label: Packing, type: state}\n\
                     \x20 - {id: j, type: join}\n  - {id: c, type: choice}\n  - {id: done, type: final}\n  - {id: paused, label: Paused, type: state}\n  - {id: h, type: history}\n\
                     groups:\n  - {id: work, label: Working, nodes: [pay, pack, h]}\n\
                     edges:\n  - {from: s, to: idle}\n  - {from: idle, to: f, label: place}\n  - {from: f, to: pay}\n  - {from: f, to: pack}\n  - {from: pay, to: j}\n  - {from: pack, to: j}\n\
                     \x20 - {from: j, to: c}\n  - {from: c, to: done, label: \"[ok]\"}\n  - {from: c, to: idle, label: \"[retry]\"}\n  - {from: pay, to: paused, label: suspend}\n  - {from: paused, to: h, label: resume}\n";
        assert!(diags(state).is_empty(), "{:#?}", diags(state));
    }

    #[test]
    fn clean_payload_has_no_diagnostics() {
        assert!(diags("nodes:\n  - {id: a, label: A, type: service, language: rust}\n  - {id: b, label: B, type: database, db_type: postgres}\nedges:\n  - {from: a, to: b, edge_style: data}\n").is_empty());
    }

    #[test]
    fn nested_groups_and_branch_steps_are_valid() {
        let d = diags(
            "nodes:\n  - {id: a, title: A}\n  - {id: b, title: B}\n  - {id: c, title: C}\n\
             groups:\n  - {id: outer, label: Outer, nodes: [a, inner]}\n  - {id: inner, label: Inner, nodes: [b]}\n  - {id: deep, label: Deep, parent: inner, nodes: [c]}\n\
             edges:\n  - {from: a, to: b, step: 1}\n  - {from: a, to: c, step: 2a}\n  - {from: b, to: c, step: \"2b\"}\n",
        );
        assert!(d.is_empty(), "{d:#?}");
    }

    #[test]
    fn reports_group_and_step_mistakes() {
        let d = diags(
            "nodes:\n  - {id: a, label: A, title: Alpha}\n  - {id: b, label: B}\n  - {id: c, label: C}\n\
             groups:\n  - {id: x, label: X, nodes: [a, b, innr]}\n  - {id: y, label: Y, nodes: [b, c]}\n  - {id: inner, label: I, parent: nope, nodes: [c]}\n\
             edges:\n  - {from: a, to: b, step: b3}\n",
        );
        assert!(d.iter().any(|m| m.contains("groups[0].nodes[2]") && m.contains("did you mean `inner`?")), "{d:#?}");
        assert!(d.iter().any(|m| m.starts_with("warning: groups[1].nodes[0]") && m.contains("not nested")), "{d:#?}");
        assert!(d.iter().any(|m| m.starts_with("error: groups[2].parent")), "{d:#?}");
        assert!(d.iter().any(|m| m.starts_with("error: edges[0].step")), "{d:#?}");
        assert!(d.iter().any(|m| m.starts_with("warning: nodes[0].label") && m.contains("ignored")), "{d:#?}");
    }

    #[test]
    fn a_hint_names_the_key_or_value_to_write() {
        let d = diags(
            "direction: rl\nedge_styles: {event: {edge_style: async}}\nsame_rank: [[a, b]]\n\
             nodes:\n  - {id: a, title: A, type: security}\n  - {id: b, title: B, type: widget}\n\
             edges:\n  - {from: a, to: b, edge_style: event, constraint: false}\n  - {from: a, to: b, edge_style: auth}\n  - {from: a, to: b, edge_style: dashed}\n",
        );
        let has = |path: &str, hint: &str| d.iter().any(|m| m.starts_with(&format!("warning: {path}: ")) && m.contains(hint));
        assert!(has("direction", "use `tb` or `lr`"), "{d:#?}");
        assert!(has("nodes[0].type", "write `category: security`"), "{d:#?}");
        assert!(has("nodes[1].type", "`rdg --guide nodes`"), "{d:#?}");
        assert!(has("edges[0].edge_style", "write `class: event`"), "{d:#?}");
        assert!(has("edges[2].edge_style", "`line_style: dashed` only changes the line"), "{d:#?}");
        assert!(has("same_rank[0]", "set `constraint: false` on the arrow between them"), "{d:#?}");
        // An arrow that pushes nothing down joins no chain: the list holds, by a
        // direct arrow or a longer way round.
        for edges in ["[{from: a, to: b, constraint: false}]", "[{from: a, to: c}, {from: c, to: b, constraint: false}]"] {
            let d = diags(&format!("same_rank: [[a, b]]\nnodes: [{{id: a, title: A}}, {{id: b, title: B}}, {{id: c, title: C}}]\nedges: {edges}\n"));
            assert!(d.is_empty(), "{d:#?}");
        }
        // `auth` is the theme's own style.
        assert!(!d.iter().any(|m| m.contains("edges[1]")), "{d:#?}");
        assert_eq!(d.len(), 6, "{d:#?}");
        let d = diags("title: Empty\n");
        assert!(d.len() == 1 && d[0].starts_with("warning: nodes: no nodes"), "{d:#?}");
    }

    #[test]
    fn a_mark_that_is_not_drawn_is_reported() {
        assert_eq!(inline_mark("see **this** and `that`"), Some("**this**"));
        assert_eq!(inline_mark("run `cargo test` twice"), Some("`cargo test`"));
        assert_eq!(inline_mark("~~old~~ new"), Some("~~old~~"));
        assert_eq!(inline_mark("an *aside* here"), Some("*aside*"));
        // Ordinary text: arithmetic, globs, a lone backtick, a dunder name, a price.
        for plain in ["2 ** 3 ** 4", "*.yaml, *.svg", "SELECT * FROM a, b WHERE *", "it`s", "__init__", "~5 ms to ~9 ms", "$5 to $9"] {
            assert_eq!(inline_mark(plain), None, "{plain}");
        }
        let d = diags(
            "title: The **new** flow\ngroups:\n  - {id: g, label: \"Core `v2`\", nodes: [a, b]}\n\
             nodes:\n  - {id: a, title: \"**Order** API\", subtitle: \"**fast** path\", technology: \"`axum`\"}\n  - {id: b, label: \"**Ledger**\\nthe **source** of truth\"}\n  - {id: c, title: \"`orders` table\"}\n\
             edges:\n  - {from: a, to: b, label: \"POST **/pay**\", to_label: \"*one*\"}\n  - {from: b, to: c, label: plain}\n",
        );
        let has = |path: &str, text: &str| d.iter().any(|m| m.starts_with(&format!("warning: {path}: ")) && m.contains(text));
        assert!(has("title", "`**new**` is printed as written: inline marks are not drawn in the diagram's title"), "{d:#?}");
        assert!(has("groups[0].label", "\"`v2`\" is printed as written: inline marks are not drawn in a group's label"), "{d:#?}");
        assert!(has("nodes[0].technology", "a node's technology line"), "{d:#?}");
        assert!(has("edges[0].label", "marks are drawn only in a node's `title`, `subtitle`, `description` and `label`"), "{d:#?}");
        assert!(has("edges[0].to_label", "`*one*`"), "{d:#?}");
        // A name is bold already; its other lines, and other marks in it, are drawn.
        assert!(has("nodes[0].title", "`**Order**` changes nothing: a node's name is bold already"), "{d:#?}");
        assert!(has("nodes[1].label", "`**Ledger**` changes nothing"), "{d:#?}");
        assert_eq!(d.len(), 7, "{d:#?}");
        let d = diags("participants: [{id: a}, {id: b}]\nsequence:\n  - {from: a, to: b, label: \"call `pay()`\"}\n  - alt: \"**ok**\"\n    steps:\n      - {note: \"a **note**\", over: [a]}\n    else:\n      - {label: \"~~no~~\", steps: [{from: b, to: a, label: fine}]}\n");
        let paths: Vec<&str> = d.iter().map(|m| m.split(": ").nth(1).unwrap()).collect();
        assert_eq!(paths, ["sequence[0].label", "sequence[1].alt", "sequence[1].steps[0].note", "sequence[1].else[0].label"], "{d:#?}");
        let d: Vec<String> = chart_marks("diagram_type: bar\ntitle: \"**Cost**\"\nx: {title: Month}\nseries:\n  - {name: \"`api`\", values: [1, 2]}\ndata: {\"*a*\": 1}\n").iter().map(ToString::to_string).collect();
        assert_eq!(d.len(), 3, "{d:#?}");
        assert!(d[0].starts_with("warning: title: `**Cost**` is printed as written: inline marks are not drawn in a chart") && d[1].starts_with("warning: series[0].name: ") && d[2].starts_with("warning: data.*a*: "), "{d:#?}");
    }
}
