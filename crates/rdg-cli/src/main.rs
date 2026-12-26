//! `rdg` (Render Diagram) — binary entry point.
//!
//! Parses CLI arguments, reads the YAML payload, runs the pipeline, and writes
//! the output file. All heavy lifting is in the `rdg-schema`/`rdg-graph`/`rdg-layout`/
//! `rdg-render-drawio`/`rdg-render-svg` library crates.

mod guide;
mod report;
mod validate;

use rdg_layout::switches::{self, Topic};
use std::fs;
use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result};
use clap::{Parser, ValueEnum};

use rdg_graph::build_graph;
use rdg_layout::{DesignTokens, LayoutConfig};
use rdg_render_core::review::compute_reviewed_layout;
use rdg_render_drawio::render_drawio;
use rdg_render_svg::render_svg;
use rdg_schema::DiagramPayload;

use report::{Format, Report};


// ---------------------------------------------------------------------------
// CLI definition
// ---------------------------------------------------------------------------

/// rdg (Render Diagram) — compiles a YAML diagram description into draw.io XML or SVG.
#[derive(Parser, Debug)]
#[command(
    name = "rdg",
    bin_name = "rdg",
    version,
    about = "Compile a YAML description of a diagram or chart into a laid-out .svg or .drawio file.",
    long_about = guide::help(),
    after_help = "`rdg --help` lists the kinds, the keys and the workflow; `rdg --guide <kind>` is one kind's page.",
    after_long_help = "`rdg --guide` lists every topic."
)]
struct Cli {
    /// Input YAML file; stdin if omitted or `-`
    #[arg(short, long, value_name = "FILE")]
    input: Option<String>,

    /// Input YAML file (same as -i)
    #[arg(value_name = "INPUT", conflicts_with = "input")]
    input_pos: Option<String>,

    /// Output file; the extension picks the format: .svg or .drawio
    #[arg(short, long, default_value = "output.drawio", value_name = "FILE")]
    output: String,

    /// Validate only: report every error and warning, write nothing
    #[arg(long)]
    check: bool,

    /// Report as text on stderr, or as one JSON object on stdout
    #[arg(long, value_enum, default_value_t = Format::Text)]
    format: Format,

    /// Print a guide page: a kind (flowchart, gantt, …), a feature (schema, nodes, edges,
    /// layout, …) or `all`; no topic lists them
    #[arg(long, value_name = "TOPIC", num_args = 0..=1, default_missing_value = "", value_parser = guide::parse_topic)]
    guide: Option<String>,

    /// Print every icon key (for `icon:`, `language:`, `db_type:`)
    #[arg(long)]
    list_icons: bool,

    /// Print a minimal valid YAML for a kind or feature (`--example gantt`); no name: a
    /// long commented architecture template
    #[arg(long, value_name = "KIND", num_args = 0..=1, default_missing_value = "")]
    example: Option<String>,

    /// Print the JSON Schema of the YAML format (45 KB; `--guide schema` is the short form)
    #[arg(long)]
    schema: bool,

    /// Layout engine: auto picks layered (sugiyama) for flows and hierarchies, force for
    /// dense webs; fcose is a spring embedder for disconnected pieces
    #[arg(short, long, value_enum, default_value_t = LayoutEngine::Auto)]
    layout: LayoutEngine,

    /// A built-in theme (light, dark, mono-light, mono-dark, classic) or a theme YAML
    /// file; wins over the YAML's `theme:` name and keeps its overrides
    #[arg(short, long, value_name = "THEME|FILE")]
    theme: Option<String>,

    /// List the built-in themes
    #[arg(long)]
    list_themes: bool,

    /// Print a theme as YAML, a starting point for a custom one (14 KB)
    #[arg(long, value_name = "THEME")]
    print_theme: Option<String>,

    /// Flow direction, top to bottom or left to right; the YAML's `direction:` wins
    #[arg(long, value_enum, default_value_t = CliDirection::Tb)]
    direction: CliDirection,

    /// Gap between ranks in px (default: scaled to node size); the YAML's wins
    #[arg(long, value_name = "PIXELS")]
    rank_spacing: Option<u32>,

    /// Gap between neighbouring nodes in px (default: scaled); the YAML's wins
    #[arg(long, value_name = "PIXELS")]
    node_spacing: Option<u32>,

    /// SVG engine: auto (the draw.io CLI if installed, else native), drawio, native
    #[arg(long, default_value = "auto")]
    svg_engine: String,

    /// SVG: add hover highlight, tooltips and step playback to what the YAML's
    /// `interactive:` sets
    #[arg(long)]
    interactive: bool,

    /// Exit 1 if layout anomalies (overlaps, arrows through nodes) remain; the file is still written
    #[arg(long)]
    strict: bool,

    /// Skip the final polish pass (small port and waypoint clean-ups)
    #[arg(long)]
    no_polish: bool,

    /// YAML file overriding the layout engine's constants (spacing unit, font size, thresholds).
    #[arg(long, value_name = "FILE")]
    design_config: Option<String>,
}

/// Diagram flow direction.
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
enum CliDirection {
    // Top to bottom.
    Tb,
    // Left to right.
    Lr,
}

/// Layout framework to use for spatial positioning.
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
enum LayoutEngine {
    // Pick from the graph's shape.
    Auto,
    // Layered: hierarchies, flows, grouped architectures.
    Sugiyama,
    // Force-directed: dense webs.
    Force,
    // Compound spring embedder: disconnected components.
    #[value(name = "fcose")]
    FCose,
}

impl LayoutEngine {
    /// The forced framework this flag value maps to, or `None` for `Auto` (meaning:
    /// let the topology dispatcher's own choice stand).
    fn as_framework(&self) -> Option<rdg_dispatch::LayoutFramework> {
        match self {
            LayoutEngine::Auto => None,
            LayoutEngine::Sugiyama => Some(rdg_dispatch::LayoutFramework::Sugiyama),
            LayoutEngine::Force => Some(rdg_dispatch::LayoutFramework::ForceDirected),
            LayoutEngine::FCose => Some(rdg_dispatch::LayoutFramework::FCose),
        }
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

fn main() {
    let cli = Cli::parse();
    let mut report = Report::new(cli.format);
    let outcome = run(&cli, &mut report);
    let json = report.is_json();
    match outcome {
        Ok(code) => {
            report.finish(None);
            std::process::exit(code);
        }
        Err(e) => {
            if !json {
                eprintln!("Error: {e:?}");
            }
            report.finish(Some(&e));
            std::process::exit(1);
        }
    }
}

/// The whole pipeline; returns the exit code on success.
fn run(cli: &Cli, report: &mut Report) -> Result<i32> {
    // --- Informational flags --------------------------------------------------
    if let Some(name) = &cli.example {
        print!("{}", if name.is_empty() { DiagramPayload::example_yaml() } else { guide::example(name).map_err(|e| anyhow::anyhow!(e))? });
        return Ok(0);
    }
    if cli.schema {
        print!("{}", DiagramPayload::json_schema());
        return Ok(0);
    }
    if let Some(topic) = &cli.guide {
        print!("{}", guide::text(topic));
        return Ok(0);
    }
    if cli.list_themes {
        for (name, src) in rdg_render_core::theme::BUILTIN {
            let about = src.lines().next().unwrap_or("").trim_start_matches('#').trim();
            println!("{name:<12} {about}");
        }
        return Ok(0);
    }
    if let Some(name) = &cli.print_theme {
        print!("{}", resolve_theme(Some(name), None)?.to_yaml());
        return Ok(0);
    }
    if cli.list_icons {
        let keys = rdg_icons::icon_keys();
        if report.is_json() {
            let list: Vec<String> = keys.iter().map(|k| report::esc(k)).collect();
            println!("[{}]", list.join(","));
        } else {
            println!("{}", keys.join("\n"));
        }
        std::process::exit(0);
    }

    // --- 1. Read YAML input -------------------------------------------------
    let yaml = match cli.input.as_deref().or(cli.input_pos.as_deref()) {
        None | Some("-") => {
            let mut buf = String::new();
            std::io::stdin()
                .read_to_string(&mut buf)
                .context("failed to read YAML from stdin")?;
            buf
        }
        Some(path) => fs::read_to_string(path)
            .with_context(|| format!("failed to read input file '{path}'"))?,
    };

    if rdg_schema::chart::is_chart_kind(&yaml) {
        return run_chart(cli, report, &yaml);
    }

    // --- 2. Deserialise payload ---------------------------------------------
    // A `diagram_type` rdg does not know leaves the kind to the content, so it is told:
    // as the error when the YAML then fails to parse (a chart under a misspelt kind is
    // read as a diagram and fails on its first chart key), else as a warning.
    let unknown_kind = stated_kind(&yaml).filter(|k| !k.is_empty() && k != "auto" && rdg_schema::graph_kind(k).is_none());
    // The hint gives a graph kind's own name, not the alias the word came nearest to
    // (`flowchat` is one letter from `flow`), and names the alias when it is another word.
    let kind_hint = |k: &str| match nearest_kind(k) {
        Some(near) => match rdg_schema::graph_kind(near).map(|kind| if kind == "er" { "erd" } else { kind }) {
            Some(kind) if !kind.starts_with(near) && !near.starts_with(kind) => format!("did you mean `{kind}` (also written `{near}`)?"),
            Some(kind) => format!("did you mean `{kind}`?"),
            None => format!("did you mean `{near}`?"),
        },
        None => "kinds: architecture, flowchart, sequence, class, erd, state, and the charts (bar, line, pie, gantt, …): `rdg --help`".into(),
    };
    let payload = match DiagramPayload::from_yaml(&yaml) {
        Ok(payload) => payload,
        Err(e) => {
            // A document that does not scan is told so first: the typed read stops at the
            // first key a diagram does not have, which in a chart is its first chart key.
            if let Err(scan) = serde_yaml::from_str::<serde_yaml::Value>(&yaml) {
                report.parse_error(&scan.into(), true);
                anyhow::bail!("the YAML does not parse (nothing was written)");
            }
            if let Some(k) = &unknown_kind {
                report.diagnostic(&validate::Diagnostic { level: validate::Level::Error, path: "diagram_type".into(), message: format!("unknown diagram_type `{k}`"), hint: Some(kind_hint(k)) });
            }
            // Under a misspelt chart kind the parse error is about a diagram's keys: noise.
            if !unknown_kind.as_deref().and_then(nearest_kind).is_some_and(|near| rdg_schema::chart::CHART_KINDS.contains(&near)) {
                report.parse_error(&e, true);
            }
            anyhow::bail!("the YAML does not match the rdg schema (nothing was written); `rdg --guide schema` lists every key");
        }
    };
    let kind = match payload.resolved_diagram_type() {
        "er" => "erd",
        kind => kind,
    };
    report.kind(kind);
    if let Some(k) = &unknown_kind {
        report.diagnostic(&validate::Diagnostic { level: validate::Level::Warning, path: "diagram_type".into(), message: format!("unknown diagram_type `{k}`: read as {kind}"), hint: Some(kind_hint(k)) });
    }

    // --- 2a. Custom icons: the `icons:` map, plus any `icon: *.svg` on a node or group,
    // registered before validation so `--check` accepts them.
    let base_dir = cli.input.as_deref().or(cli.input_pos.as_deref()).filter(|p| *p != "-").and_then(|p| std::path::Path::new(p).parent().map(std::path::Path::to_path_buf));
    load_custom_icons(&payload, base_dir.as_deref())?;

    // --- 2b. Semantic checks: report every problem at once, fail on errors ---------
    let diagnostics = validate::validate(&payload);
    for d in &diagnostics {
        report.diagnostic(d);
    }
    let errors = diagnostics.iter().filter(|d| d.level == validate::Level::Error).count();
    if errors > 0 {
        anyhow::bail!("{errors} error(s) in the YAML payload — fix them and re-run (nothing was written)");
    }

    // --- 2c. Theme: CLI name/file, else the YAML's; YAML overrides layered on top -------
    let theme = resolve_theme(cli.theme.as_deref(), payload.theme.as_ref())
        .map_err(|e| anyhow::anyhow!("theme: {e:#}"))?;
    for d in validate::validate_against_theme(&payload, &theme) {
        report.diagnostic(&d);
    }

    // `rdg-schema`'s `Direction` has no dependency on `rdg-layout` (to avoid a crate
    // cycle), so the CLI is what maps between the schema's and the layout engine's
    // otherwise-identical direction types.
    let cli_direction = match cli.direction {
        CliDirection::Tb => rdg_layout::LayoutDirection::TopToBottom,
        CliDirection::Lr => rdg_layout::LayoutDirection::LeftToRight,
    };
    let direction = match payload.resolved_direction() {
        Some(rdg_schema::Direction::TopToBottom) => rdg_layout::LayoutDirection::TopToBottom,
        Some(rdg_schema::Direction::LeftToRight) => rdg_layout::LayoutDirection::LeftToRight,
        None => cli_direction,
    };

    // Base design tokens: built-in defaults, optionally overridden wholesale by
    // `--design-config` (a YAML file setting any subset of `DesignTokens`'s fields —
    // see that struct's own docs). This is the one thing in the pipeline read from an
    // external file rather than computed; everything else derives from it.
    let mut tokens = load_design_tokens(cli.design_config.as_deref())?;
    if cli.no_polish {
        tokens.polish_enabled = false;
    }
    // Text, icon and badge sizes come from the theme, so boxes fit what's drawn.
    theme.apply_to_tokens(&mut tokens);

    // --- 3. Build petgraph --------------------------------------------------
    // Moved ahead of the spacing block below: computing a proportional
    // `rank_spacing`/`node_spacing` default needs this diagram's own node sizes,
    // which needs the compiled graph. `build_graph` only depends on `payload`, so
    // nothing else here needed to move with it.
    let mut compiled = build_graph(&payload)?;
    if cli.interactive {
        compiled.interactive = compiled.interactive.union(rdg_schema::Interactive::RECOMMENDED);
    }
    rdg_render_core::look::prepare_graph(&theme, &mut compiled);
    // A node's arrow to itself is a cycle too, but nothing is reversed for it.
    if !compiled.cycle_arrows.is_empty() {
        let arrows: Vec<String> =
            compiled.cycle_arrows.iter().map(|(from, to, label)| format!("`{from}` → `{to}`{}", label.as_ref().map_or(String::new(), |l| format!(" ({:?})", l.replace('\n', " "))))).collect();
        report.warning(
            &format!("cycles in the graph were broken automatically: {} {} against the flow", arrows.join(", "), if arrows.len() == 1 { "points" } else { "point" }),
            "expected for a loop (a retry, a return to an earlier state): keep it. Otherwise that edge points the wrong way: swap its `from` and `to`",
        );
    }
    if cli.check {
        report.note(&format!(
            "✓ valid: {kind}, {} node(s), {} {}, {} group(s){}",
            payload.nodes.len(),
            compiled.graph.edge_count(),
            if compiled.diagram_type == "sequence" { "message(s)" } else { "edge(s)" },
            payload.groups.len(),
            if report.warnings() == 0 { String::new() } else { format!(", {} warning(s)", report.warnings()) }
        ));
        return Ok(0);
    }

    // --- Spacing: proportional by default, explicit override wins ------------
    // `rank_spacing`/`node_spacing`, when neither a YAML nor CLI value is given, are
    // computed here from this diagram's own average node size rather than a flat
    // pixel constant unrelated to it — see the CLI flags' own help text and
    // `DesignTokens::rank_spacing_fraction`/`node_spacing_fraction`.
    let default_node_w = LayoutConfig::default().node_width;
    let default_node_h = LayoutConfig::default().node_height;
    let (avg_node_w, avg_node_h) =
        rdg_layout::estimate_average_node_size(&compiled, default_node_w, default_node_h, &tokens);
    // rank_spacing runs along the flow direction (vertical in tb, horizontal in lr);
    // node_spacing runs across it — the proportion each uses swaps with direction,
    // same as the layout engines' own axis handling.
    let (along_dim, across_dim) = match direction {
        rdg_layout::LayoutDirection::TopToBottom => (avg_node_h, avg_node_w),
        rdg_layout::LayoutDirection::LeftToRight => (avg_node_w, avg_node_h),
    };
    let auto_rank_spacing = ((along_dim * tokens.rank_spacing_fraction).round() as u32).max(4);
    let auto_node_spacing = ((across_dim * tokens.node_spacing_fraction).round() as u32).max(4);

    // Flat `rank_spacing`/`node_spacing` (YAML or CLI flag) win over the grouped
    // `spacing.rank`/`spacing.node` object, which wins over the proportional default.
    let spacing = payload.spacing.as_ref();
    let rank_spacing = payload
        .rank_spacing
        .or_else(|| spacing.and_then(|s| s.rank))
        .or(cli.rank_spacing)
        .unwrap_or(auto_rank_spacing);
    let node_spacing = payload
        .node_spacing
        .or_else(|| spacing.and_then(|s| s.node))
        .or(cli.node_spacing)
        .unwrap_or(auto_node_spacing);
    let group_gap_x = spacing.and_then(|s| s.group_gap_x).unwrap_or(tokens.group_gap());
    let group_gap_y = spacing.and_then(|s| s.group_gap_y).unwrap_or(tokens.group_gap());
    let canvas = payload.canvas.as_ref();
    let margin = canvas.and_then(|c| c.margin);
    let margin_x = margin.unwrap_or(tokens.margin_x());
    let margin_y = margin.unwrap_or(tokens.margin_y());
    let background = canvas.and_then(|c| c.background.as_deref());

    // --- 4. Topology dispatch + layout, self-reviewed ------------------------
    let topology = rdg_dispatch::analyze(&compiled, &tokens);
    let mut decision = rdg_dispatch::dispatch(&topology, &tokens);
    if let Some(forced) = cli.layout.as_framework() {
        decision.framework = forced;
    }
    if compiled.diagram_type != "sequence" {
        report_dispatch(report, &decision, cli.layout == LayoutEngine::Auto);
    }

    let layout_config = LayoutConfig {
        rank_spacing,
        node_spacing,
        direction,
        fold: payload.fold,
        margin_x,
        margin_y,
        group_gap_x,
        group_gap_y,
        tokens,
        ..LayoutConfig::default()
    };
    let max_passes = layout_config.tokens.max_review_passes;
    let mut reviewed = compute_reviewed_layout(&compiled, &layout_config, max_passes, &decision)
        .context("layout computation failed")?;
    // Title, description and legend go into the diagram's largest white patches; then the
    // margin is applied evenly around everything (see `rdg_render_core::frame`).
    rdg_render_core::frame::place_frame(
        &compiled,
        &mut reviewed.layout,
        &mut reviewed.edge_plans,
        &theme,
        &layout_config.tokens,
        margin_x,
        margin_y,
    );
    // Advisories (a route looping round the drawing, a tangled route) name layout
    // problems wider spacing cannot fix: told, not failed on.
    let (advisories, remaining_anomalies): (Vec<_>, Vec<_>) =
        reviewed.remaining_anomalies(&compiled, &layout_config.tokens).into_iter().partition(|a| a.kind.is_advisory());
    for a in &advisories {
        report.advisory(&format!("{:?}", a.kind), &a.description);
    }
    report_review(report, &reviewed, remaining_anomalies.len());
    for a in &remaining_anomalies {
        report.anomaly(&format!("{:?}", a.kind), &a.description);
    }
    if switches::debug(Topic::Anomalies) {
        for a in &remaining_anomalies {
            eprintln!("  [{:?}] {}", a.kind, a.description);
        }
    }
    let layout_result = &reviewed.layout;
    let edge_plans = &reviewed.edge_plans;
    if switches::debug(Topic::Metrics) {
        eprintln!("metrics: final");
    }
    let m = rdg_render_core::review::spacing_metrics(&compiled, layout_result, edge_plans, &layout_config.tokens);
    let ann = rdg_render_core::annotate::place_edge_annotations(&compiled, layout_result, edge_plans, &layout_config.tokens, rdg_render_core::annotate::Seat::OnLine);
    if layout_result.sequence_info.is_none() {
        let (width, height) = rdg_render_core::canvas::content_bounds(&compiled, layout_result, edge_plans, &layout_config.tokens)
            .map_or((0.0, 0.0), |b| rdg_render_core::canvas::canvas_size(&b));
        report.quality(report::Quality {
            edges: compiled.graph.edge_count(),
            crossings: m.crossings,
            bends: m.bends,
            max_bends: m.max_bends,
            close_parallels: m.close_parallels,
            foreign_crossings: m.foreign_crossings,
            crossings_near_bend: m.crossings_near_bend,
            detours: m.detours,
            floating_labels: ann.floating.len(),
            width,
            height,
        });
    }
    if switches::debug(Topic::Spacing) {
        let fmt = |v: Option<f64>| v.map_or("-".to_string(), |v| format!("{v:.1}"));
        eprintln!(
            "spacing: arrow={} node_gap={} port_pitch={} jogs={} crossings={} near_bend={} border_hugs={} bends={} spine_bends={} len={:.0} off_centre={} foreign={} dangling={} close={} zigzags={} detours={} max_bends={} overbent={} excess={} box_slack={:.0} title_room={:.0} near_straight={} hooks={} loops={} diagonals={} band_room={:.0} siblings={}/{} ladders_broken={}  [arrow: {}; pitch: {}]",
            fmt(m.min_arrow_len),
            fmt(m.min_node_gap),
            fmt(m.min_port_pitch),
            m.micro_jogs,
            m.crossings,
            m.crossings_near_bend,
            m.border_hugs,
            m.bends,
            m.spine_bends,
            m.total_len,
            m.off_centre_faces,
            m.foreign_crossings,
            m.dangling_junctions,
            m.close_parallels,
            m.zigzags,
            m.detours,
            m.max_bends,
            m.overbent,
            m.excess_bends,
            m.box_slack,
            m.title_room,
            m.near_straight,
            m.hooks,
            m.loops,
            m.diagonals,
            m.band_room,
            m.unaligned_siblings,
            m.sibling_pairs,
            m.broken_ladders,
            m.min_arrow_edge.as_deref().unwrap_or("-"),
            m.min_pitch_face.as_deref().unwrap_or("-")
        );
        eprintln!("labels: floating={}", ann.floating.len());
        for f in &ann.floating {
            eprintln!("floating: {f}");
        }
        for d in &m.detour_list {
            eprintln!("detour: {d}");
        }
        for c in &m.close_list {
            eprintln!("close: {c}");
        }
    }

    // --- 5. Render ----------------------------------------------------------
    let output_path = Path::new(&cli.output);
    let is_svg = output_path.extension().and_then(|e| e.to_str()) == Some("svg");

    if is_svg {
        let drawio_xml = render_drawio(&compiled, layout_result, edge_plans, &theme, background, &layout_config.tokens)
            .context("draw.io XML rendering failed")?;

        let mut rendered_exact_drawio = false;
        // The draw.io export cannot carry interactive effects (docs section 300).
        let interactive = compiled.interactive.any();
        if interactive && cli.svg_engine != "native" {
            report.note("→  interactive effects: rendered with the native SVG engine (the draw.io export cannot carry them)");
        }
        if cli.svg_engine != "native" && !interactive {
            if let Some(()) = try_export_svg_via_drawio_cli(&drawio_xml, output_path, theme.mode == rdg_render_core::theme::Mode::Dark) {
                rendered_exact_drawio = true;
            }
        }

        if !rendered_exact_drawio {
            if cli.svg_engine == "drawio" && !interactive {
                anyhow::bail!(
                    "Exact draw.io export was requested (--svg-engine=drawio), but drawio CLI is not installed or failed"
                );
            }
            let svg_content = render_svg(&compiled, layout_result, edge_plans, &theme, background, &layout_config.tokens)
                .context("SVG rendering failed")?;
            fs::write(&cli.output, svg_content)
                .with_context(|| format!("failed to write output to '{}'", cli.output))?;
        } else {
            report.note("✓ Rendered exact draw.io SVG export via drawio CLI");
        }
    } else {
        let content = render_drawio(&compiled, layout_result, edge_plans, &theme, background, &layout_config.tokens)
            .context("draw.io XML rendering failed")?;
        fs::write(&cli.output, content)
            .with_context(|| format!("failed to write output to '{}'", cli.output))?;
    }

    report.written(&cli.output);

    Ok(if cli.strict && !remaining_anomalies.is_empty() { 1 } else { 0 })
}

/// The theme to render with. A theme *file* on the command line is used as written; a
/// theme *name* on the command line replaces the YAML's name but keeps its overrides
/// (so one diagram renders in any theme); otherwise the YAML's `theme:` decides.
/// Registers the diagram's custom icons: every `icons:` entry (an SVG file path relative
/// to the YAML's directory, or inline `<svg>` markup) and every node or group `icon:`
/// that names a `.svg` file.
fn load_custom_icons(payload: &DiagramPayload, base_dir: Option<&std::path::Path>) -> Result<()> {
    let load = |key: &str, value: &str| -> Result<()> {
        let v = value.trim();
        let svg = if v.starts_with('<') {
            v.to_string()
        } else {
            let path = base_dir.map_or_else(|| std::path::PathBuf::from(v), |d| d.join(v));
            fs::read_to_string(&path).with_context(|| format!("icon `{key}`: cannot read '{}'", path.display()))?
        };
        rdg_icons::register_icon(key, &svg)
    };
    for (key, value) in &payload.icons {
        load(key, value)?;
    }
    let file_icons = payload.nodes.iter().filter_map(|n| n.icon.as_deref()).chain(payload.groups.iter().filter_map(|g| g.icon.as_deref()));
    for icon in file_icons {
        if icon.to_ascii_lowercase().ends_with(".svg") && !payload.icons.contains_key(icon) {
            load(icon, icon)?;
        }
    }
    Ok(())
}

/// The chart pipeline: no graph, layout passes or review; payload → scene → file.
fn run_chart(cli: &Cli, report: &mut Report, yaml: &str) -> Result<i32> {
    let payload = match rdg_schema::chart::ChartPayload::from_yaml(yaml) {
        Ok(payload) => payload,
        Err(e) => {
            report.parse_error(&e, false);
            let kind = stated_kind(yaml).unwrap_or_default();
            anyhow::bail!("the YAML does not match the {kind} chart's keys (nothing was written); `rdg --guide {kind}` lists them");
        }
    };
    report.kind(&payload.diagram_type.trim().to_ascii_lowercase());
    let theme = resolve_theme(cli.theme.as_deref(), payload.theme.as_ref()).map_err(|e| anyhow::anyhow!("theme: {e:#}"))?;
    let issues = rdg_chart::validate(&payload, &theme);
    for i in &issues {
        let level = if i.error { validate::Level::Error } else { validate::Level::Warning };
        report.diagnostic(&validate::Diagnostic { level, path: i.path.clone(), message: i.message.clone(), hint: i.hint.clone() });
    }
    let errors = issues.iter().filter(|i| i.error).count();
    if errors > 0 {
        anyhow::bail!("{errors} error(s) in the YAML payload — fix them and re-run (nothing was written)");
    }
    for d in validate::chart_direction_spelling(yaml).into_iter().chain(validate::chart_marks(yaml)) {
        report.diagnostic(&d);
    }
    let scene = rdg_chart::layout(&payload, &theme)?;
    if cli.check {
        let warnings = if report.warnings() == 0 { String::new() } else { format!(", {} warning(s)", report.warnings()) };
        report.note(&format!("✓ valid: {} chart, {} item(s){warnings}", payload.diagram_type, scene.items.len()));
        return Ok(0);
    }
    for n in &scene.notes {
        report.advisory("chart", n);
    }
    let is_svg = Path::new(&cli.output).extension().and_then(|e| e.to_str()) == Some("svg");
    let fx = payload.interactive.unwrap_or_default().union(if cli.interactive { rdg_schema::Interactive::RECOMMENDED } else { rdg_schema::Interactive::default() });
    let content = if is_svg { rdg_render_svg::render_chart_svg(&scene, &theme, fx)? } else { rdg_render_drawio::render_chart_drawio(&scene)? };
    fs::write(&cli.output, content).with_context(|| format!("failed to write output to '{}'", cli.output))?;
    report.written(&cli.output);
    Ok(0)
}

/// The `diagram_type` the YAML states (or its aliases `type`, `kind`), trimmed and in
/// lower case; `None` when it states none or does not parse.
fn stated_kind(yaml: &str) -> Option<String> {
    let serde_yaml::Value::Mapping(m) = serde_yaml::from_str(yaml).ok()? else { return None };
    ["diagram_type", "type", "kind"].iter().find_map(|k| m.get(*k)?.as_str()).map(|k| k.trim().to_ascii_lowercase())
}

/// The kind an unknown `diagram_type` most likely means: the same letters without
/// separators or a closing "chart" or "diagram" (`bar_chart`, `Sequence Diagram`), a
/// kind it starts or ends with (`stacked_bar`), else the nearest spelling.
fn nearest_kind(word: &str) -> Option<&'static str> {
    let names = || rdg_schema::GRAPH_KINDS.iter().flat_map(|(_, names)| names.iter().copied()).chain(rdg_schema::chart::CHART_KINDS.iter().copied());
    let squeezed: String = word.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    let stem = ["chart", "diagram", "graph", "plot"].iter().find_map(|s| squeezed.strip_suffix(s)).unwrap_or(&squeezed);
    names()
        .find(|n| *n == squeezed || *n == stem)
        .or_else(|| names().filter(|n| n.len() >= 3 && (stem.starts_with(n) || stem.ends_with(n))).max_by_key(|n| n.len()))
        .or_else(|| rdg_schema::closest_match(word, names()))
}

fn resolve_theme(cli: Option<&str>, yaml: Option<&serde_yaml::Value>) -> Result<rdg_render_core::theme::Theme> {
    use rdg_render_core::theme::{DEFAULT_THEME, Theme};
    use serde_yaml::Value;
    if let Some(path) = cli.filter(|p| p.ends_with(".yaml") || p.ends_with(".yml")) {
        let src = fs::read_to_string(path).with_context(|| format!("failed to read theme file '{path}'"))?;
        return Theme::from_yaml(&src).with_context(|| format!("in theme file '{path}'"));
    }
    match (cli, yaml) {
        (Some(name), Some(Value::Mapping(m))) => {
            let mut m = m.clone();
            m.insert(Value::from("extends"), Value::from(name));
            Theme::from_value(Value::Mapping(m), DEFAULT_THEME)
        }
        (Some(name), _) => Theme::builtin(name),
        (None, Some(v)) => Theme::from_value(v.clone(), DEFAULT_THEME),
        (None, None) => Theme::builtin(DEFAULT_THEME),
    }
}

/// Loads [`DesignTokens`] from `path` if given, falling back to built-in defaults
/// otherwise. The file only needs to set the fields it wants to override — every
/// field is independently defaulted (`#[serde(default)]` on the struct), so e.g. a
/// file containing just `unit: 10.0` overrides the spacing scale while every other
/// token (font size, thresholds, algorithm budgets, ...) keeps its default.
fn load_design_tokens(path: Option<&str>) -> Result<DesignTokens> {
    let Some(path) = path else {
        return Ok(DesignTokens::default());
    };
    let content = fs::read_to_string(path)
        .with_context(|| format!("failed to read design-tokens file '{path}'"))?;
    serde_yaml::from_str(&content)
        .with_context(|| format!("failed to parse design-tokens file '{path}' as YAML"))
}

/// Prints a one-line stderr summary of the topology dispatcher's choice: the framework,
/// its complexity estimate, and the deciding metric(s). Silent when the user explicitly
/// forced a framework via `--layout` — there's nothing to report in that case, the
/// choice was theirs, not the analyzer's.
fn report_dispatch(report: &mut Report, decision: &rdg_dispatch::AlgorithmDecision, was_auto: bool) {
    let framework = match decision.framework {
        rdg_dispatch::LayoutFramework::Sugiyama => "sugiyama",
        rdg_dispatch::LayoutFramework::ForceDirected => "force-directed",
        rdg_dispatch::LayoutFramework::FCose => "fcose",
    };
    report.layout(framework);
    if !was_auto {
        return;
    }
    report.note(&format!(
        "→  layout: {framework} ({}), routing: orthogonal search — {}",
        decision.complexity_estimate,
        decision.preprocessing_steps.join("; ")
    ));
}

/// Prints a concise stderr summary of the self-review retry loop: nothing at all for a
/// clean first pass, one line per retry otherwise, and a final resolved/remaining summary.
fn report_review(report: &Report, reviewed: &rdg_render_core::review::ReviewedLayout, final_count: usize) {
    if reviewed.passes.len() == 1 && reviewed.passes[0].anomaly_count == 0 {
        return;
    }
    for pass in &reviewed.passes {
        if pass.anomaly_count > 0 {
            report.note(&format!(
                "⚠  pass {}: {} anomal{} detected (rank_spacing={}, node_spacing={}){}",
                pass.attempt,
                pass.anomaly_count,
                if pass.anomaly_count == 1 { "y" } else { "ies" },
                pass.rank_spacing,
                pass.node_spacing,
                if pass.attempt < reviewed.passes.len() as u32 {
                    " — retrying with wider spacing"
                } else {
                    ""
                },
            ));
        }
    }
    // What matters is the layout `rdg` actually writes: the fewest-anomaly pass (widening
    // spacing helps a layered layout almost monotonically, but for the force-directed/fCoSE
    // engines a wider scale can just as easily make crossings worse, so the last pass isn't
    // necessarily the best) *after* the final polish pass, which can clear an anomaly the
    // review loop had given up on. `final_count` is that post-polish figure — the same one
    // `--strict` acts on — so this summary can never contradict the exit code.
    if final_count == 0 {
        if reviewed.passes.len() > 1 {
            report.note(&format!("✓  resolved after {} pass(es)", reviewed.passes.len()));
        } else {
            report.note("✓  resolved by the polish pass");
        }
    } else {
        report.note(&format!(
            "✗  {} anomal{} {} in the best attempt tried ({} pass(es)) — writing it anyway",
            final_count,
            if final_count == 1 { "y" } else { "ies" },
            if final_count == 1 { "remains" } else { "remain" },
            reviewed.passes.len(),
        ));
    }
}

/// Attempts to export exact draw.io SVG using the drawio desktop CLI if available in PATH or Applications.
fn try_export_svg_via_drawio_cli(drawio_xml: &str, output_path: &Path, dark: bool) -> Option<()> {
    let candidates = [
        "drawio",
        "/opt/homebrew/bin/drawio",
        "/Applications/draw.io.app/Contents/MacOS/draw.io",
    ];

    let mut temp_path = std::env::temp_dir();
    let unique_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(12345);
    temp_path.push(format!("rdg_export_{unique_id}.drawio"));

    fs::write(&temp_path, drawio_xml).ok()?;

    let theme_arg = if dark { "dark" } else { "light" };

    let mut exported = false;
    for cmd in candidates {
        let status = std::process::Command::new(cmd)
            .arg("-x")
            .arg("-f")
            .arg("svg")
            .arg("-e")
            .arg("--embed-svg-fonts")
            .arg("true")
            .arg("--theme")
            .arg(theme_arg)
            .arg("-o")
            .arg(output_path)
            .arg(&temp_path)
            .status();

        if let Ok(s) = status {
            if s.success() && output_path.exists() {
                exported = true;
                break;
            }
        }
    }

    let _ = fs::remove_file(&temp_path);

    if exported {
        strip_svg_unsupported_fallback(output_path);
        Some(())
    } else {
        None
    }
}

/// The draw.io CLI always appends a `<switch>` fallback to its SVG export — a link
/// reading "Text is not SVG - cannot display", meant for viewers that don't support
/// the `requiredFeatures` primary branch. Real browsers (this output's actual target
/// per rdg's own docs: "embed in docs, Markdown, HTML") satisfy that feature check and
/// never show it, but several common non-browser SVG consumers — librsvg-based tools
/// (`rsvg-convert`, GNOME's thumbnailer) among them — evaluate it differently and
/// render the fallback text as visible on-canvas content instead, confirmed directly
/// while visually reviewing rendered sample diagrams. rdg's own content never needs
/// that fallback (it's plain rects/paths/text, not the HTML-label case the check
/// exists for), so it's dead weight at best and a rendering artifact at worst —
/// stripped here rather than left for every downstream viewer to handle differently.
/// Best-effort: a failure to re-read/rewrite the file just leaves draw.io's own output
/// as-is, no different from before this post-processing step existed.
fn strip_svg_unsupported_fallback(output_path: &Path) {
    let Ok(svg) = fs::read_to_string(output_path) else {
        return;
    };
    const MARKER: &str = "<switch><g requiredFeatures=";
    const CLOSE: &str = "</switch>";
    let Some(start) = svg.find(MARKER) else {
        return;
    };
    let Some(close_rel) = svg[start..].find(CLOSE) else {
        return;
    };
    let end = start + close_rel + CLOSE.len();
    let mut cleaned = String::with_capacity(svg.len() - (end - start));
    cleaned.push_str(&svg[..start]);
    cleaned.push_str(&svg[end..]);
    let _ = fs::write(output_path, cleaned);
}
