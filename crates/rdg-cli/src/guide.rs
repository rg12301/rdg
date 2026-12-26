//! Help text: the `--help` map an agent reads first, the `--guide <topic>` pages it
//! pulls for one kind or feature, and the `--example <kind>` YAML each page shows.
//! The words live in `guide/pages/*.txt` and `guide/examples/*.yaml`; a page shows an
//! example with a line `@example <name>`. The tests below keep them honest: every
//! example validates and renders, every kind has a page with an example, and every
//! schema key is named on a page.

use rdg_schema::closest_match;

/// One `--guide` page.
pub struct Page {
    pub name: &'static str,
    /// Other words that open it (`column` for `bar`).
    aliases: &'static [&'static str],
    /// One line for the index.
    about: &'static str,
    text: &'static str,
}

macro_rules! page {
    ($name:literal, [$($alias:literal),*], $about:literal) => {
        Page { name: $name, aliases: &[$($alias),*], about: $about, text: include_str!(concat!("guide/pages/", $name, ".txt")) }
    };
}

/// Every page, in the order `--guide all` prints them: kinds, then features.
pub const PAGES: &[Page] = &[
    page!("architecture", ["arch", "hld", "system", "deployment", "pipeline"], "components and what calls what"),
    page!("flowchart", ["flow", "process"], "steps, decisions, start and end"),
    page!("sequence", ["seq"], "participants and ordered messages"),
    page!("class", ["uml", "lld"], "UML classes, members, relations"),
    page!("erd", ["er"], "tables, columns, crow's-foot relations"),
    page!("state", ["fsm", "state_machine"], "states and transitions"),
    page!("charts", ["chart"], "the chart kinds and the keys they share"),
    page!("bar", ["column"], "bars, grouped or stacked"),
    page!("line", ["area"], "line and area charts"),
    page!("pie", ["donut"], "parts of one whole"),
    page!("scatter", ["bubble"], "points on two numeric axes"),
    page!("histogram", [], "raw numbers counted into bins"),
    page!("waterfall", [], "how a total moves"),
    page!("funnel", [], "how many reach each stage"),
    page!("radar", [], "profiles over 3-8 measures"),
    page!("heatmap", [], "a matrix of values as coloured cells"),
    page!("treemap", [], "nested rectangles sized by value"),
    page!("sankey", [], "flows between stages"),
    page!("quadrant", [], "labelled points on a 2 x 2"),
    page!("venn", [], "2 or 3 overlapping sets"),
    page!("gantt", [], "tasks on a calendar"),
    page!("timeline", [], "dated events and periods"),
    page!("gitgraph", [], "commits on branch lanes"),
    page!("kanban", [], "cards in columns"),
    page!("journey", [], "scored steps of a user journey"),
    page!("mindmap", [], "a central topic with branches"),
    page!("tree", ["orgchart"], "a top-down hierarchy of cards"),
    page!("schema", ["keys", "fields", "legend"], "every key of a diagram"),
    page!("nodes", ["types", "icons"], "node types, text, logos, custom icons"),
    page!("edges", ["arrows", "fans", "numbered", "steps"], "arrow styles, fans, step badges"),
    page!("groups", ["containers", "nesting"], "boxes round nodes, nested"),
    page!("styles", ["presets", "appearance"], "presets and the look of one node or edge"),
    page!("theming", ["theme", "themes"], "themes and overriding them"),
    page!("typography", ["markup"], "bold, code and other inline marks"),
    page!("layout", ["hints", "fold", "direction"], "direction, fold, same_rank, rank, constraint"),
    page!("interactive", ["hover", "tooltips"], "hover, tooltips, step playback in the SVG"),
    page!("output", ["json", "report", "exit"], "files, the JSON report, exit codes"),
    page!("rules", [], "what makes a diagram read well"),
    page!("debug", ["env"], "engine switches for tuning the layout"),
];

macro_rules! examples {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_str!(concat!("guide/examples/", $name, ".yaml")))),*]
    };
}

/// Every example YAML a page shows, by name.
pub const EXAMPLES: &[(&str, &str)] = examples![
    "minimal", "architecture", "flowchart", "sequence", "class", "erd", "state", "bar", "line", "area", "donut", "scatter", "histogram", "waterfall", "funnel", "radar", "heatmap",
    "treemap", "sankey", "quadrant", "venn", "gantt", "timeline", "gitgraph", "kanban", "journey", "mindmap", "tree", "tree-flat", "groups", "styles", "theme", "hints", "interactive",
    "icons",
];

/// The canonical keys of each part of a diagram, by the head of its YAML path: what an
/// unknown-key error offers, and what tells it a key belongs somewhere else.
pub const KEYS: &[(&str, &str, &[&str])] = &[
    (
        "",
        "the top level",
        &[
            "title", "description", "diagram_type", "direction", "fold", "theme", "legend", "numbered", "interactive", "nodes", "edges", "groups", "sequence", "same_rank", "node_styles",
            "edge_styles", "icons", "canvas", "spacing", "rank_spacing", "node_spacing",
        ],
    ),
    (
        "nodes",
        "a node",
        &[
            "id", "label", "title", "subtitle", "description", "type", "category", "display", "technology", "language", "db_type", "icon", "provider", "fields", "metadata", "link",
            "class", "rank", "width", "height", "color", "fill", "text_color", "font", "font_size", "stroke_width", "shape", "style_extra",
        ],
    ),
    (
        "edges",
        "an edge",
        &[
            "from", "to", "label", "from_label", "to_label", "edge_style", "bidirectional", "step", "constraint", "source_port", "target_port", "class", "color", "width", "line_style",
            "head", "tail", "label_color", "font", "font_size", "style_extra",
        ],
    ),
    ("groups", "a group", &["id", "label", "nodes", "parent", "category", "language", "icon", "rank", "color", "fill", "text_color", "font", "font_size", "stroke_width", "line_style"]),
    (
        "sequence",
        "a sequence step",
        &[
            "from", "to", "label", "edge_style", "color", "activate", "deactivate", "create", "destroy", "note", "over", "left_of", "right_of", "kind", "alt", "opt", "loop", "par",
            "critical", "break", "region", "steps", "else", "and", "divider",
        ],
    ),
];

/// `rdg --help`: the map of kinds, keys and topics.
pub fn help() -> String {
    expand(include_str!("guide/pages/help.txt"))
}

/// The page a topic word opens: its name or an alias, any case, `-` for `_`.
pub fn page(topic: &str) -> Option<&'static Page> {
    let t = topic.trim().to_ascii_lowercase().replace('-', "_");
    PAGES.iter().find(|p| p.name == t || p.aliases.contains(&t.as_str()))
}

/// Checks a `--guide` value when the command line is read, so a wrong one is a usage
/// error that names the nearest topic.
pub fn parse_topic(topic: &str) -> Result<String, String> {
    if topic.is_empty() || topic == "all" || page(topic).is_some() {
        return Ok(topic.to_owned());
    }
    let names = PAGES.iter().flat_map(|p| std::iter::once(p.name).chain(p.aliases.iter().copied()));
    let near = closest_match(topic, names).map_or(String::new(), |n| format!("did you mean `{n}`? "));
    Err(format!("{near}`rdg --guide` lists the topics"))
}

/// `--guide <topic>`: one page, every page (`all`), or the index (no topic).
pub fn text(topic: &str) -> String {
    match topic {
        "" => {
            let mut out = String::from("GUIDE TOPICS   rdg --guide <topic>\n\n");
            for p in PAGES {
                let aliases = if p.aliases.is_empty() { String::new() } else { format!("   (also: {})", p.aliases.join(", ")) };
                out.push_str(&format!("  {:<13} {}{aliases}\n", p.name, p.about));
            }
            out.push_str("  all           every page above\n");
            out
        }
        "all" => PAGES.iter().map(|p| expand(p.text)).collect::<Vec<_>>().join("\n"),
        _ => expand(page(topic).expect("clap checked the topic with parse_topic").text),
    }
}

/// `--example <name>`: the YAML of that name, or the first one the named page shows.
pub fn example(name: &str) -> Result<&'static str, String> {
    let n = name.trim().to_ascii_lowercase();
    let by_name = |n: &str| EXAMPLES.iter().find(|(e, _)| *e == n).map(|&(_, yaml)| yaml);
    let on_page = || page(&n)?.text.lines().find_map(|l| l.strip_prefix("@example ")).and_then(|e| by_name(e.trim()));
    by_name(&n).or_else(on_page).ok_or_else(|| {
        let names: Vec<&str> = EXAMPLES.iter().map(|&(e, _)| e).collect();
        let near = closest_match(&n, names.iter().copied()).map_or(String::new(), |c| format!("did you mean `{c}`? "));
        format!("no example named `{name}` — {near}examples: {}", names.join(", "))
    })
}

/// A page's text with each `@example <name>` line replaced by that YAML, indented.
fn expand(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for line in text.lines() {
        match line.strip_prefix("@example ") {
            Some(name) => {
                let yaml = EXAMPLES.iter().find(|(e, _)| *e == name.trim()).map_or_else(|| panic!("no example `{name}`"), |&(_, yaml)| yaml);
                for l in yaml.lines() {
                    out.push_str("  ");
                    out.push_str(l);
                    out.push('\n');
                }
            }
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use clap::Parser;
    use rdg_schema::chart::CHART_KINDS;

    use super::*;
    use crate::report::{Format, Report};

    const GRAPH_SCHEMA: &str = include_str!("../../rdg-schema/src/lib.rs");
    const CHART_SCHEMA: &str = include_str!("../../rdg-schema/src/chart.rs");

    /// Runs `rdg <args>` in this process, returning its exit code and every error,
    /// warning and anomaly it reported.
    fn rdg(args: &[&str]) -> (i32, Vec<String>) {
        let cli = crate::Cli::parse_from(std::iter::once("rdg").chain(args.iter().copied()));
        let mut report = Report::new(Format::Json);
        let code = match crate::run(&cli, &mut report) {
            Ok(code) => code,
            Err(e) => return (1, vec![format!("{e:#}")].into_iter().chain(report.problems()).collect()),
        };
        (code, report.problems())
    }

    /// The YAML keys of every struct in `source` that refuses unknown fields (the ones
    /// read from YAML), by struct name: a field's name, or its `rename`.
    fn schema_keys(source: &str) -> Vec<(String, Vec<String>)> {
        let lines: Vec<&str> = source.lines().collect();
        let mut out = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let Some(name) = line.trim().trim_start_matches("pub ").strip_prefix("struct ").and_then(|l| l.strip_suffix(" {")) else { continue };
            if !lines[..i].iter().rev().take_while(|l| l.trim().starts_with("#[")).any(|l| l.contains("deny_unknown_fields")) {
                continue;
            }
            let close = format!("{}}}", &line[..line.len() - line.trim_start().len()]);
            let (mut keys, mut attrs) = (Vec::new(), String::new());
            for l in lines[i + 1..].iter().take_while(|l| **l != close) {
                let t = l.trim().trim_start_matches("pub ");
                let ident = t.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').next().unwrap_or("");
                if !ident.is_empty() && t[ident.len()..].starts_with(": ") {
                    let renamed = attrs.split_once("rename = \"").and_then(|(_, r)| r.split_once('"')).map(|(r, _)| r.to_string());
                    keys.push(renamed.unwrap_or_else(|| ident.to_string()));
                    attrs.clear();
                } else if !t.starts_with("//") {
                    attrs.push_str(t);
                }
            }
            out.push((name.to_string(), keys));
        }
        out
    }

    fn words(text: &str) -> BTreeSet<&str> {
        text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').collect()
    }

    fn pages(names: &[&str]) -> String {
        names.iter().map(|n| text(n)).collect()
    }

    #[test]
    fn every_example_validates_and_renders_clean() {
        let dir = std::env::temp_dir().join(format!("rdg-guide-examples-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, yaml) in EXAMPLES {
            let input = dir.join(format!("{name}.yaml"));
            std::fs::write(&input, yaml).unwrap();
            let input = input.to_str().unwrap();
            assert_eq!(rdg(&["--check", "-i", input]), (0, vec![]), "{name}: --check");
            for ext in ["svg", "drawio"] {
                let output = dir.join(format!("{name}.{ext}"));
                assert_eq!(rdg(&["-i", input, "-o", output.to_str().unwrap(), "--svg-engine", "native", "--strict"]), (0, vec![]), "{name}: render to .{ext}");
                assert!(std::fs::metadata(&output).unwrap().len() > 500, "{name}.{ext} is empty");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn every_example_is_shown_and_every_reference_resolves() {
        // `expand` panics on a reference to an example that does not exist.
        let shown = format!("{}{}", help(), text("all"));
        for (name, yaml) in EXAMPLES {
            let first = yaml.lines().next().unwrap();
            assert!(shown.contains(&format!("  {first}\n")), "example `{name}` is on no page");
        }
        assert!(!shown.contains("@example"), "an `@example` line must stand alone at the start of a line");
    }

    #[test]
    fn every_diagram_type_has_a_page_with_an_example_of_it() {
        let graph = rdg_schema::GRAPH_KINDS.iter().map(|&(kind, _)| if kind == "er" { "erd" } else { kind });
        for kind in graph.chain(CHART_KINDS.iter().copied()) {
            let page = page(kind).unwrap_or_else(|| panic!("no --guide page for diagram_type `{kind}`"));
            let yaml = example(kind).unwrap_or_else(|e| panic!("{e}"));
            assert!(expand(page.text).contains(yaml.lines().next().unwrap()), "the `{}` page does not show the `{kind}` example", page.name);
            assert!(words(&expand(page.text)).contains(kind), "the `{}` page never names `{kind}`", page.name);
            assert!(words(&help()).contains(kind), "--help does not list `{kind}`");
            // The example draws that kind (or, on a shared page, the kind it says it is).
            let stated = yaml.lines().find_map(|l| l.strip_prefix("diagram_type: ")).map(|l| l.split_whitespace().next().unwrap());
            if let Some(stated) = stated.filter(|_| CHART_KINDS.contains(&kind)) {
                let kind_of = |name: &str| rdg_schema::chart::ChartPayload::from_yaml(&format!("diagram_type: {name}\n")).unwrap().kind().unwrap();
                assert!(kind_of(stated) == kind_of(kind) || self::page(stated).map(|p| p.name) == Some(page.name), "`--example {kind}` is a {stated}");
            }
        }
    }

    #[test]
    fn the_key_table_is_the_schema() {
        let schema = schema_keys(GRAPH_SCHEMA);
        for (part, name) in [("", "DiagramPayload"), ("nodes", "NodeDef"), ("edges", "EdgeDef"), ("groups", "GroupDef"), ("sequence", "SeqStep")] {
            let table: BTreeSet<&str> = KEYS.iter().find(|&&(p, _, _)| p == part).unwrap().2.iter().copied().collect();
            let fields = &schema.iter().find(|(s, _)| s == name).unwrap_or_else(|| panic!("no struct {name}")).1;
            assert_eq!(table, fields.iter().map(String::as_str).collect(), "guide::KEYS[{part:?}] against {name}");
        }
    }

    #[test]
    fn every_schema_key_is_named_in_the_guide() {
        let graph = pages(&["schema", "styles", "interactive", "sequence"]);
        let charts: Vec<&str> = PAGES.iter().map(|p| p.name).skip_while(|n| *n != "charts").take_while(|n| *n != "schema").collect();
        let charts = pages(&charts);
        for (source, guide, where_) in [(GRAPH_SCHEMA, &graph, "the schema page"), (CHART_SCHEMA, &charts, "the chart pages")] {
            let named = words(guide);
            let structs = schema_keys(source);
            assert!(structs.len() >= 10, "the schema source is no longer read: {} structs", structs.len());
            for (name, keys) in structs {
                assert!(!keys.is_empty(), "no keys read from {name}");
                for key in keys {
                    assert!(named.contains(key.as_str()), "`{key}` ({name}) is on none of {where_}");
                }
            }
        }
    }

    #[test]
    fn help_stays_a_map() {
        assert!(help().len() < 6000, "--help grew to {} bytes: move detail to a --guide page", help().len());
        for p in PAGES {
            assert!(expand(p.text).len() < 6000, "the `{}` page grew to {} bytes", p.name, expand(p.text).len());
            assert!(p.aliases.iter().all(|a| PAGES.iter().filter(|q| q.name == *a || q.aliases.contains(a)).count() == 1), "an alias of `{}` opens two pages", p.name);
        }
        assert!(text("").lines().count() > PAGES.len());
        assert!(parse_topic("gant").unwrap_err().contains("`gantt`"));
        assert_eq!(example("column").unwrap(), example("bar").unwrap());
        assert!(example("nope").unwrap_err().contains("examples: minimal"));
    }
}
