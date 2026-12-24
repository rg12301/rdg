//! Binary-level integration tests for the `rdg` CLI.
//!
//! Runs the actual compiled binary via `std::process::Command` (no test-only
//! dev-dependency needed — Cargo provides `CARGO_BIN_EXE_rdg` to integration tests in a
//! package with a `[[bin]]` target). These exist because Phase G found zero test coverage
//! at the binary level: every other test in the workspace exercises a library crate
//! directly and never goes through argument parsing, stdin/stdout, or process exit codes.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_rdg")
}

fn repo_doc(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs")
        .join(name)
}

fn run_with_stdin(args: &[&str], stdin: &str) -> std::process::Output {
    let mut child = Command::new(bin())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn rdg binary");
    child
        .stdin
        .take()
        .expect("child stdin")
        .write_all(stdin.as_bytes())
        .expect("failed to write to child stdin");
    child.wait_with_output().expect("failed to wait on child")
}

#[test]
fn test_example_flag_prints_valid_yaml_to_stdout() {
    let output = Command::new(bin())
        .arg("--example")
        .output()
        .expect("run rdg --example");
    assert!(output.status.success());
    let yaml = String::from_utf8(output.stdout).expect("stdout should be UTF-8");
    assert!(yaml.contains("nodes:"));
    assert!(yaml.contains("edges:"));
}

#[test]
fn test_schema_flag_prints_json_schema_to_stdout() {
    let output = Command::new(bin())
        .arg("--schema")
        .output()
        .expect("run rdg --schema");
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).expect("stdout should be UTF-8");
    assert!(text.contains("\"$schema\""));
    assert!(text.trim_start().starts_with('{'));
}

#[test]
fn test_stdin_yaml_renders_svg_successfully() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_stdin.svg");
    let yaml = "nodes:\n  - id: n1\n    label: Client\n  - id: n2\n    label: Server\nedges:\n  - from: n1\n    to: n2\n";
    let output = run_with_stdin(
        &["-o", out_path.to_str().unwrap(), "--svg-engine", "native"],
        yaml,
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let content = std::fs::read_to_string(&out_path).expect("output file should exist");
    assert!(content.starts_with("<?xml"));
    assert!(content.contains("<svg"));
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn test_real_architecture_fixture_renders_cleanly() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_architecture.svg");
    let output = Command::new(bin())
        .args([
            "-i",
            repo_doc("architecture.yaml").to_str().unwrap(),
            "-o",
            out_path.to_str().unwrap(),
            "--svg-engine",
            "native",
        ])
        .output()
        .expect("run rdg on architecture.yaml");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    // A real, reasonable diagram should self-review clean: the self-review loop may need a
    // wider retry pass (that's what it's for), but no anomaly may remain in the result.
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("remains in the best attempt"),
        "anomalies remain after the retry budget: {stderr}"
    );
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn test_invalid_yaml_exits_nonzero_with_error_on_stderr() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_invalid.svg");
    let output = run_with_stdin(&["-o", out_path.to_str().unwrap()], "not: valid: yaml: {{");
    assert!(!output.status.success());
    assert!(!String::from_utf8_lossy(&output.stderr).is_empty());
    assert!(
        !out_path.exists(),
        "no output file should be written on a parse error"
    );
}

#[test]
fn test_unknown_edge_endpoint_exits_nonzero() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_unknown_edge.svg");
    let yaml = "nodes:\n  - id: n1\n    label: A\nedges:\n  - from: n1\n    to: ghost\n";
    let output = run_with_stdin(&["-o", out_path.to_str().unwrap()], yaml);
    assert!(!output.status.success());
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn test_strict_flag_fails_when_anomalies_remain() {
    // An explicit size far too small for its content is a `LabelOverflow` anomaly that
    // widening spacing can never fix — exactly the case `--strict` exists to catch.
    let out_path = std::env::temp_dir().join("rdg_cli_test_strict.svg");
    let yaml = "nodes:\n  - id: n1\n    label: \"A very very very long label indeed\"\n    width: 10\n    height: 10\n  - id: n2\n    label: B\nedges:\n  - from: n1\n    to: n2\n";

    let lenient = run_with_stdin(
        &["-o", out_path.to_str().unwrap(), "--svg-engine", "native"],
        yaml,
    );
    assert!(
        lenient.status.success(),
        "without --strict, rdg should still write its best attempt"
    );
    assert!(out_path.exists());
    let _ = std::fs::remove_file(&out_path);

    let strict = run_with_stdin(
        &[
            "-o",
            out_path.to_str().unwrap(),
            "--svg-engine",
            "native",
            "--strict",
        ],
        yaml,
    );
    assert!(
        !strict.status.success(),
        "--strict should exit non-zero when anomalies remain"
    );
    // --strict still writes the best attempt — it only changes the exit code.
    assert!(out_path.exists());
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn test_strict_flag_succeeds_on_a_clean_diagram() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_strict_clean.svg");
    let yaml = "nodes:\n  - id: n1\n    label: A\n  - id: n2\n    label: B\nedges:\n  - from: n1\n    to: n2\n";
    let output = run_with_stdin(
        &[
            "-o",
            out_path.to_str().unwrap(),
            "--svg-engine",
            "native",
            "--strict",
        ],
        yaml,
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn test_output_extension_selects_drawio_format() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_format.drawio");
    let yaml = "nodes:\n  - id: n1\n    label: A\n  - id: n2\n    label: B\nedges:\n  - from: n1\n    to: n2\n";
    let output = run_with_stdin(&["-o", out_path.to_str().unwrap()], yaml);
    assert!(output.status.success());
    let content = std::fs::read_to_string(&out_path).expect("output file should exist");
    assert!(content.contains("<mxfile"));
    let _ = std::fs::remove_file(&out_path);
}

// -----------------------------------------------------------------------
// Topology dispatcher (`--layout auto|sugiyama|force|fcose`)
// -----------------------------------------------------------------------

#[test]
fn test_layout_force_renders_successfully() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_layout_force.svg");
    let yaml = "nodes:\n  - id: a\n    label: A\n  - id: b\n    label: B\nedges:\n  - from: a\n    to: b\n";
    let output = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native", "--layout", "force"], yaml);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn test_layout_fcose_renders_successfully() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_layout_fcose.svg");
    let yaml = "nodes:\n  - id: a\n    label: A\n  - id: b\n    label: B\nedges:\n  - from: a\n    to: b\n";
    let output = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native", "--layout", "fcose"], yaml);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn test_custom_icons_from_file_and_inline_svg() {
    let dir = std::env::temp_dir().join("rdg_cli_test_custom_icons");
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(dir.join("ledger.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"48\" height=\"48\"><rect width=\"48\" height=\"48\" fill=\"#0f766e\"/></svg>").unwrap();
    let yaml = dir.join("d.yaml");
    std::fs::write(
        &yaml,
        "icons:\n  acme: '<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"><circle cx=\"5\" cy=\"5\" r=\"4\" fill=\"#f59e0b\"/></svg>'\nnodes:\n  - {id: w, title: Web, type: client, icon: acme}\n  - {id: d, title: ledger, type: database, db_type: ledger.svg}\n  - {id: x, title: Other, type: service, icon: ./ledger.svg}\nedges: [{from: w, to: d}, {from: w, to: x}]\n",
    )
    .unwrap();
    let out_path = dir.join("d.svg");
    let output = Command::new(bin()).args(["-i", yaml.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"]).output().expect("run rdg");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(!stderr.contains("unknown icon"), "custom icons must validate: {stderr}");
    let svg = std::fs::read_to_string(&out_path).unwrap();
    assert!(svg.contains("#f59e0b") && svg.contains("#0f766e"), "both custom icons drawn");
    let check = Command::new(bin()).args(["--check", "-i", yaml.to_str().unwrap()]).output().expect("run rdg");
    assert!(check.status.success());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_layout_auto_on_dense_graph_reports_capped_layered() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_layout_auto_dense.svg");
    // 5 nodes, 12 edges: density 2.4, above the dispatcher's dense threshold.
    let yaml = "nodes:\n  - {id: a, label: A}\n  - {id: b, label: B}\n  - {id: c, label: C}\n  - {id: d, label: D}\n  - {id: e, label: E}\nedges:\n  - {from: a, to: b}\n  - {from: a, to: c}\n  - {from: a, to: d}\n  - {from: b, to: c}\n  - {from: b, to: d}\n  - {from: b, to: e}\n  - {from: c, to: d}\n  - {from: c, to: e}\n  - {from: d, to: e}\n  - {from: a, to: e}\n  - {from: d, to: a}\n  - {from: e, to: c}\n";
    let output = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("layered with ranks capped"), "expected a dense graph to stay layered with capped ranks, got: {stderr}");
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn test_layout_auto_on_disconnected_graph_reports_fcose() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_layout_auto_disconnected.svg");
    let yaml = "nodes:\n  - {id: a, label: A}\n  - {id: b, label: B}\n  - {id: c, label: C}\n  - {id: d, label: D}\nedges:\n  - {from: a, to: b}\n  - {from: c, to: d}\n";
    let output = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("fcose"), "expected auto-dispatch to fcose, got: {stderr}");
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn test_explicit_layout_flag_suppresses_dispatch_report() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_layout_explicit_quiet.svg");
    let yaml = "nodes:\n  - id: a\n    label: A\n  - id: b\n    label: B\nedges:\n  - from: a\n    to: b\n";
    let output = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native", "--layout", "force"], yaml);
    assert!(output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("dispatch:"), "an explicit --layout choice shouldn't print a dispatch report: {stderr}");
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn test_force_and_fcose_layouts_are_deterministic_across_runs() {
    let yaml = "nodes:\n  - {id: a, label: A}\n  - {id: b, label: B}\n  - {id: c, label: C}\n  - {id: d, label: D}\nedges:\n  - {from: a, to: b}\n  - {from: b, to: c}\n  - {from: c, to: d}\n  - {from: d, to: a}\n  - {from: a, to: c}\n";
    for layout in ["force", "fcose"] {
        let out1 = std::env::temp_dir().join(format!("rdg_cli_test_det_{layout}_1.svg"));
        let out2 = std::env::temp_dir().join(format!("rdg_cli_test_det_{layout}_2.svg"));
        run_with_stdin(&["-o", out1.to_str().unwrap(), "--svg-engine", "native", "--layout", layout], yaml);
        run_with_stdin(&["-o", out2.to_str().unwrap(), "--svg-engine", "native", "--layout", layout], yaml);
        let c1 = std::fs::read_to_string(&out1).expect("first run should produce output");
        let c2 = std::fs::read_to_string(&out2).expect("second run should produce output");
        assert_eq!(c1, c2, "{layout} layout should be byte-for-byte deterministic across runs");
        let _ = std::fs::remove_file(&out1);
        let _ = std::fs::remove_file(&out2);
    }
}

/// Regression test for a real determinism bug: `ideal_edge_length` (in `rdg-layout`)
/// used to sum node diagonals via `HashMap::values()`, whose iteration order is
/// randomized per *process* — a non-associative float summation order that fed into
/// fCoSE's spectral MDS draft, which is sensitive enough to tiny input differences
/// (particularly with near-symmetric/disconnected structure) to land on a visibly
/// different layout. The trivial 4-node single-component graph in the test above
/// never triggered it — the summation-order noise was too small to flip anything
/// discrete for a graph that simple. A multi-component graph with repeated,
/// near-symmetric per-component shape (three near-identical 2-node components) is
/// exactly the kind of case where it did: confirmed directly, several consecutive
/// runs of the unfixed binary on a real sample of this shape produced distinct
/// outputs more often than not.
#[test]
fn test_fcose_disconnected_components_are_deterministic_across_many_runs() {
    let yaml = "nodes:\n  - {id: a1, label: A1}\n  - {id: a2, label: A2}\n  - {id: b1, label: B1}\n  - {id: b2, label: B2}\n  - {id: c1, label: C1}\n  - {id: c2, label: C2}\nedges:\n  - {from: a1, to: a2}\n  - {from: b1, to: b2}\n  - {from: c1, to: c2}\n";
    let mut outputs = std::collections::HashSet::new();
    for i in 0..6 {
        let out_path =
            std::env::temp_dir().join(format!("rdg_cli_test_det_fcose_disconnected_{i}.svg"));
        run_with_stdin(
            &["-o", out_path.to_str().unwrap(), "--svg-engine", "native", "--layout", "fcose"],
            yaml,
        );
        let content = std::fs::read_to_string(&out_path).expect("run should produce output");
        outputs.insert(content);
        let _ = std::fs::remove_file(&out_path);
    }
    assert_eq!(
        outputs.len(),
        1,
        "fCoSE layout on a disconnected multi-component graph must be byte-for-byte \
         deterministic across process runs, got {} distinct outputs across 6 runs",
        outputs.len()
    );
}

/// Whitespace regression guard over every bundled diagram: no arrow may shrink to a
/// stub of its own arrowhead, and no two connection points may coincide on a face. Reads
/// the `RDG_DEBUG_SPACING` line rdg prints (see `rdg_render_core::review::spacing_metrics`).
#[test]
fn test_bundled_diagrams_keep_arrows_and_ports_readable() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut checked = 0;
    // Whole-suite polish budgets (measured after polish: 1 micro-jog, 24 crossings across the
    // bundled diagrams; unpolished it was 11 and 54). A little headroom keeps unrelated
    // layout changes from tripping this, while a real regression in polish still does.
    let (mut total_jogs, mut total_crossings) = (0.0_f64, 0.0_f64);
    // Crossings right at a bend/arrow end, and arrows tracing a group border (measured
    // with the search router: 4 and 0).
    let (mut total_near_bend, mut total_border_hugs) = (0.0_f64, 0.0_f64);
    for dir in ["examples", "docs"] {
        // `docs/*.yaml`, and `examples/<name>/<name>.yaml` (one folder per example).
        let entries = |d: &Path| -> Vec<std::path::PathBuf> {
            std::fs::read_dir(d).expect("read fixture dir").filter_map(|e| e.ok().map(|e| e.path())).collect()
        };
        let mut files: Vec<_> = entries(&root.join(dir))
            .into_iter()
            .flat_map(|p| if p.is_dir() { entries(&p) } else { vec![p] })
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("yaml"))
            .collect();
        files.sort();
        for file in files {
            let out_path = std::env::temp_dir().join(format!(
                "rdg_cli_test_spacing_{}.svg",
                file.file_stem().unwrap().to_string_lossy()
            ));
            let output = Command::new(bin())
                .env("RDG_DEBUG_SPACING", "1")
                .args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"])
                .output()
                .expect("run rdg");
            assert!(output.status.success(), "{}: {}", file.display(), String::from_utf8_lossy(&output.stderr));
            let stderr = String::from_utf8_lossy(&output.stderr);
            let line = stderr.lines().find(|l| l.starts_with("spacing:")).expect("spacing line");
            let field = |name: &str| -> Option<f64> {
                line.split_whitespace()
                    .find_map(|t| t.strip_prefix(name))
                    .and_then(|v| v.parse().ok())
            };
            // "-" (nothing to measure, e.g. a sequence diagram) parses to None and is skipped.
            if let Some(arrow) = field("arrow=") {
                assert!(arrow >= 20.0, "{}: shortest arrow is {arrow}px — {line}", file.display());
            }
            if let Some(pitch) = field("port_pitch=") {
                assert!(pitch >= 8.0, "{}: ports only {pitch}px apart — {line}", file.display());
            }
            // A bundle junction is a dot on another arrow's line, never a loose end.
            assert_eq!(field("dangling="), Some(0.0), "{}: a bundle junction with no line through it — {line}", file.display());
            total_jogs += field("jogs=").unwrap_or(0.0);
            total_crossings += field("crossings=").unwrap_or(0.0);
            total_near_bend += field("near_bend=").unwrap_or(0.0);
            total_border_hugs += field("border_hugs=").unwrap_or(0.0);
            let svg = std::fs::read_to_string(&out_path).expect("read rendered svg");
            let split = split_bus_dots(&svg);
            assert!(split.is_empty(), "{}: one bus meeting drawn as two dots: {split:?}", file.display());
            let _ = std::fs::remove_file(&out_path);
            checked += 1;
        }
    }
    // Budgets re-baselined for v1.3.0's 21 fixtures (measured: jogs 1, crossings 66 —
    // 41 of them in the 46-edge `marketplace_platform`, 13 in the dense `social_graph`
    // block — crossings at a bend 9, border hugs 1): a regression doubles a number, a
    // routing tweak moves it by a few.
    assert!(checked >= 20, "expected to check the bundled fixtures, checked {checked}");
    // A "jog" is now any interior leg under 24px (was 12px), so this counts small steps
    // between a port stub and its lane too (measured: 6).
    assert!(total_jogs <= 8.0, "micro-jogs across bundled diagrams: {total_jogs} (budget 8)");
    // Twenty-six large fixtures joined the set in rounds 5 and 6 (the ride-hailing and
    // game backends alone have 40-50 crossings each; measured total 276 over 49).
    assert!(total_crossings <= 300.0, "crossings across bundled diagrams: {total_crossings} (budget 300)");
    assert!(total_near_bend <= 14.0, "crossings at a bend/arrow end: {total_near_bend} (budget 14)");
    // A "hug" is now a leg within one lane (22px) of a border for over 24px, not within
    // 8px (measured: 12 over 21 fixtures, the router pays 2px/px to avoid them).
    // Measured 49 over the 49 fixtures of round 6 (one per fixture on average).
    assert!(total_border_hugs <= 58.0, "arrows tracing a group border: {total_border_hugs} (budget 58)");
}

/// Pairs of junction dots in `svg` that stand within a port pitch of each other: a bus's
/// members meet its trunk at one point under one dot (docs sections 64 and 82). The
/// lineup's slide once moved a trunk's drop while a member that took a sibling's end for
/// its host stayed behind, drawing two dots 1 to 5 px apart.
fn split_bus_dots(svg: &str) -> Vec<((f64, f64), (f64, f64))> {
    // A junction dot: a filled circle a stroke's width plus 2 px across, its numbers
    // written with one decimal (icons' circles are whole numbers).
    let num = |tag: &str, key: &str| -> Option<f64> { tag.split(&format!(" {key}=\"")).nth(1)?.split('"').next().filter(|v| v.contains('.'))?.parse().ok() };
    let dots: Vec<(f64, f64)> = svg
        .split("<circle")
        .skip(1)
        .map(|c| c.split('>').next().unwrap_or(""))
        .filter(|c| !c.contains("stroke"))
        .filter_map(|c| Some((num(c, "cx")?, num(c, "cy")?, num(c, "r")?)))
        .filter(|&(_, _, r)| (3.0..5.0).contains(&r))
        .map(|(x, y, _)| (x, y))
        .collect();
    dots.iter().enumerate().flat_map(|(i, a)| dots[i + 1..].iter().filter(|b| (a.0 - b.0).hypot(a.1 - b.1) < 12.0).map(move |b| (*a, *b))).collect()
}

#[test]
fn test_json_report_lists_anomalies_and_advisories_separately() {
    let yaml = "nodes:\n  - {id: a, label: A}\n  - {id: b, label: B}\nedges:\n  - {from: a, to: b}\n";
    let output = run_with_stdin(&["--format", "json", "-o", "/dev/null", "--svg-engine", "native"], yaml);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let json = String::from_utf8(output.stdout).expect("stdout should be UTF-8");
    // Both keys are always present (empty arrays here), and quality follows them.
    assert!(json.contains("\"anomalies\":[]"), "{json}");
    assert!(json.contains("\"advisories\":[]"), "{json}");
    assert!(json.contains("\"quality\":{"), "{json}");
    // Nothing is printed on stderr in json mode (advisories go into the object).
    assert!(!String::from_utf8_lossy(&output.stderr).contains("advisory"));
}

#[test]
fn test_an_arrow_with_a_listed_end_is_one_trunk_with_its_label_once() {
    let yaml = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/fan_arrows/fan_arrows.yaml")).unwrap();
    // The extension picks the format, so the SVG goes to a file (stdout has none).
    let out_path = std::env::temp_dir().join("rdg_cli_test_fan_arrows.svg");
    let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], &yaml);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    // One label per arrow, whatever the number of nodes at its listed end.
    for text in ["gRPC", "publish", "scrape"] {
        assert_eq!(svg.matches(&format!(">{text}<")).count(), 1, "label {text}");
    }
    let dio = run_with_stdin(&["-o", "/dev/stdout"], &yaml);
    let xml = String::from_utf8(dio.stdout).unwrap();
    // Two fan-ins of three: two members each join a trunk, ending at a free point
    // rather than a node; one fan-out of three: two members branch off a trunk from
    // one. An edge's line is one cell per stroke (`<id>` and `<id>_trunk<n>`, docs
    // section 62), so ends are counted per edge; the legend's sample lines are not
    // arrows.
    let mut edges: std::collections::BTreeMap<&str, (bool, bool)> = std::collections::BTreeMap::new();
    for cell in xml.split("<mxCell ").filter(|c| c.starts_with("id=\"e_")) {
        let head = cell.split('>').next().unwrap_or("");
        if !head.contains("edge=\"1\"") {
            continue;
        }
        let id = cell.split('"').nth(1).unwrap_or("");
        // A label's leader is no part of the line.
        if id.ends_with("_leader") {
            continue;
        }
        let entry = edges.entry(id.split("_trunk").next().unwrap_or(id)).or_default();
        entry.0 |= head.contains(" source=");
        entry.1 |= head.contains(" target=");
    }
    assert_eq!(edges.values().filter(|(_, t)| !t).count(), 4, "{xml}");
    assert_eq!(edges.values().filter(|(s, _)| !s).count(), 2, "{xml}");
    // Each member's free end is its bundle's one junction dot (docs section 64): an oval
    // at the end of each fan-in member, at the start of each fan-out member.
    assert_eq!(xml.matches("endArrow=oval").count(), 4, "{xml}");
    assert_eq!(xml.matches("startArrow=oval").count(), 2, "{xml}");
}

/// The tight-titles bet is settled on the drawings the reader sees, compacted and
/// finished (docs section 65): on youtube_architecture the uncompacted drawings rated
/// tight better (3876 against 3947), the finished ones rate wide better (3803 against
/// 3780), so the default render is the wide one.
#[test]
fn test_the_titles_bet_judges_the_finished_drawings() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/youtube_architecture/youtube_architecture.yaml");
    let render = |titles: Option<&str>| {
        let mut cmd = Command::new(bin());
        if let Some(t) = titles {
            cmd.env("RDG_TITLES", t);
        }
        let out = cmd.args(["-i", file.to_str().unwrap(), "-o", "/dev/stdout", "--svg-engine", "native"]).output().expect("run rdg");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        out.stdout
    };
    assert!(render(None) == render(Some("wide")), "the default render is not the wide-titles one");
}

/// Two groups side by side keep at least a group's padding through the compaction: on
/// cicd_environments the pass along the flow slides CI up beside Source (0.02 px apart
/// across, so the two are not ordered), and the pass across used to keep the gap they
/// had then, leaving the two borders on one line.
#[test]
fn test_side_by_side_groups_keep_a_group_padding_apart() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/cicd_environments/cicd_environments.yaml");
    let out_path = std::env::temp_dir().join("rdg_cli_test_cicd_groups.svg");
    let out = Command::new(bin()).args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"]).output().expect("run rdg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    // A group's box is the dashed rect with the 10 px corner; (x0, y0, x1, y1).
    let num = |tag: &str, key: &str| -> f64 { tag.split(&format!(" {key}=\"")).nth(1).and_then(|s| s.split('"').next()).and_then(|v| v.parse().ok()).expect("a number") };
    let rects: Vec<(f64, f64, f64, f64)> = svg
        .split("<rect")
        .skip(1)
        .map(|r| r.split('>').next().unwrap_or(""))
        .filter(|r| r.contains("rx=\"10.0\"") && r.contains("stroke-dasharray=\"6 4\""))
        .map(|r| (num(r, "x"), num(r, "y"), num(r, "x") + num(r, "width"), num(r, "y") + num(r, "height")))
        .collect();
    assert_eq!(rects.len(), 5, "{rects:?}");
    // The default theme's group padding (`DesignTokens::group_pad`).
    let gap = 32.0;
    for (i, a) in rects.iter().enumerate() {
        for b in &rects[i + 1..] {
            let holds = |p: &(f64, f64, f64, f64), q: &(f64, f64, f64, f64)| p.0 <= q.0 && p.1 <= q.1 && p.2 >= q.2 && p.3 >= q.3;
            if holds(a, b) || holds(b, a) {
                continue;
            }
            // Side by side (overlapping in one axis), the borders stand the gap apart in
            // the other; groups diagonal to each other are not side by side.
            let (gx, gy) = ((b.0 - a.2).max(a.0 - b.2), (b.1 - a.3).max(a.1 - b.3));
            assert!(gx.min(gy) >= 0.0 || gx.max(gy) >= gap, "groups {a:?} and {b:?} stand {gx} x {gy} px apart");
        }
    }
}

/// A straight arrow meets the face it holds alone at the face's middle: on
/// cicd_environments the build stage's bus member came straight down into lint + audit
/// 16 px right of its middle, where placement had left the two nodes; the lineup pass
/// slides build across onto lint's middle.
#[test]
fn test_a_straight_arrow_meets_a_lone_face_at_its_middle() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/cicd_environments/cicd_environments.yaml");
    let out_path = std::env::temp_dir().join("rdg_cli_test_cicd_lineup.svg");
    let out = Command::new(bin()).args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"]).output().expect("run rdg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    // lint's tile is the last rect drawn before its name.
    let head = &svg[..svg.find("lint + audit").expect("lint's name")];
    let tile = head.rsplit("<rect").next().unwrap();
    let num = |key: &str| -> f64 { tile.split(&format!(" {key}=\"")).nth(1).and_then(|s| s.split('"').next()).and_then(|v| v.parse().ok()).expect("a number") };
    let (x0, top, w) = (num("x"), num("y"), num("width"));
    // The arrow into lint ends on the tile's top: its path's last point.
    let ends: Vec<f64> = svg
        .split("<path d=\"")
        .skip(1)
        .filter_map(|p| {
            let n: Vec<f64> = p.split('"').next()?.split(' ').filter_map(|t| t.parse().ok()).collect();
            let [.., x, y] = n[..] else { return None };
            ((y - top).abs() < 0.5 && x > x0 && x < x0 + w).then_some(x)
        })
        .collect();
    assert_eq!(ends.len(), 1, "{ends:?}");
    assert!((ends[0] - (x0 + w / 2.0)).abs() <= 1.0, "the arrow meets lint's top at {} against its middle {}", ends[0], x0 + w / 2.0);
}

/// A bent arrow meets the face it holds alone at the face's middle: on
/// cicd_environments build's bus branch turned left at its joint and dropped into unit
/// tests 11 px right of the tile's middle, where the search router had put its port at
/// the near end of the face; the lineup pass slides the drop onto the middle, the leg
/// from the joint stretching.
#[test]
fn test_a_bent_arrow_meets_a_lone_face_at_its_middle() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/cicd_environments/cicd_environments.yaml");
    let out_path = std::env::temp_dir().join("rdg_cli_test_cicd_lineup_bent.svg");
    let out = Command::new(bin()).args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"]).output().expect("run rdg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    // unit tests' tile is the last rect drawn before its name.
    let head = &svg[..svg.find("unit tests").expect("unit tests' name")];
    let tile = head.rsplit("<rect").next().unwrap();
    let num = |key: &str| -> f64 { tile.split(&format!(" {key}=\"")).nth(1).and_then(|s| s.split('"').next()).and_then(|v| v.parse().ok()).expect("a number") };
    let (x0, top, w) = (num("x"), num("y"), num("width"));
    // The branch into unit tests ends on the tile's top: its path's last point.
    let ends: Vec<f64> = svg
        .split("<path d=\"")
        .skip(1)
        .filter_map(|p| {
            let n: Vec<f64> = p.split('"').next()?.split(' ').filter_map(|t| t.parse().ok()).collect();
            let [.., x, y] = n[..] else { return None };
            ((y - top).abs() < 0.5 && x > x0 && x < x0 + w).then_some(x)
        })
        .collect();
    assert_eq!(ends.len(), 1, "{ends:?}");
    assert!((ends[0] - (x0 + w / 2.0)).abs() <= 1.0, "the branch meets unit tests' top at {} against its middle {}", ends[0], x0 + w / 2.0);
}

/// A bent end whose slide onto its face's middle would cut the leg before it under a
/// stub slides as far as the stub allows: on ride_hailing_platform trip-service's ETA
/// arrow came down into eta-service 11 px left of its middle, the full slide leaving
/// the leg out of trip-service 17 px long.
#[test]
fn test_a_bent_end_slides_part_way_to_a_lone_face_middle() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/ride_hailing_platform/ride_hailing_platform.yaml");
    let out_path = std::env::temp_dir().join("rdg_cli_test_ride_lineup_partial.svg");
    let out = Command::new(bin()).args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"]).output().expect("run rdg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    // eta-service's tile is the last rect drawn before its name.
    let head = &svg[..svg.find("eta-service").expect("eta-service's name")];
    let tile = head.rsplit("<rect").next().unwrap();
    let num = |key: &str| -> f64 { tile.split(&format!(" {key}=\"")).nth(1).and_then(|s| s.split('"').next()).and_then(|v| v.parse().ok()).expect("a number") };
    let (x0, top, w) = (num("x"), num("y"), num("width"));
    // The ETA arrow ends on the tile's top: its path's last point.
    let ends: Vec<f64> = svg
        .split("<path d=\"")
        .skip(1)
        .filter_map(|p| {
            let n: Vec<f64> = p.split('"').next()?.split(' ').filter_map(|t| t.parse().ok()).collect();
            let [.., x, y] = n[..] else { return None };
            ((y - top).abs() < 0.5 && x > x0 && x < x0 + w).then_some(x)
        })
        .collect();
    assert_eq!(ends.len(), 1, "{ends:?}");
    assert!((ends[0] - (x0 + w / 2.0)).abs() <= 4.0, "the ETA arrow meets eta-service's top at {} against its middle {}", ends[0], x0 + w / 2.0);
}

/// A straight arrow slides along a shared face onto the middle of the face it holds
/// alone: on booking_domain_model AggregateRoot's events aggregation came down into
/// DomainEvent 28 px left of its middle, AggregateRoot's bottom also holding the
/// inheritance from Hotel; no node can move there, but the line can.
#[test]
fn test_a_straight_arrow_slides_onto_a_lone_face_middle() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/booking_domain_model/booking_domain_model.yaml");
    let out_path = std::env::temp_dir().join("rdg_cli_test_booking_lineup_slide.svg");
    let out = Command::new(bin()).args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"]).output().expect("run rdg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    // DomainEvent's box is the last rect drawn before its name.
    let head = &svg[..svg.find(">DomainEvent<").expect("DomainEvent's name")];
    let tile = head.rsplit("<rect").next().unwrap();
    let num = |key: &str| -> f64 { tile.split(&format!(" {key}=\"")).nth(1).and_then(|s| s.split('"').next()).and_then(|v| v.parse().ok()).expect("a number") };
    let (x0, top, w) = (num("x"), num("y"), num("width"));
    // The aggregation ends on the box's top: its path's last point.
    let ends: Vec<f64> = svg
        .split("<path d=\"")
        .skip(1)
        .filter_map(|p| {
            let n: Vec<f64> = p.split('"').next()?.split(' ').filter_map(|t| t.parse().ok()).collect();
            let [.., x, y] = n[..] else { return None };
            ((y - top).abs() < 0.5 && x > x0 && x < x0 + w).then_some(x)
        })
        .collect();
    assert_eq!(ends.len(), 1, "{ends:?}");
    assert!((ends[0] - (x0 + w / 2.0)).abs() <= 1.0, "the aggregation meets DomainEvent's top at {} against its middle {}", ends[0], x0 + w / 2.0);
}

/// The ports of a face several arrows share spread round its middle: on
/// document_approval_states the three arrows at Changes requested's top met it 46 and
/// 18 px left of its middle and 1 px right, all bunched to the left.
#[test]
fn test_shared_face_ports_spread_round_its_middle() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/document_approval_states/document_approval_states.yaml");
    let out_path = std::env::temp_dir().join("rdg_cli_test_document_lineup_shared.svg");
    let out = Command::new(bin()).args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"]).output().expect("run rdg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    // The state's box is the last rect drawn before its name.
    let head = &svg[..svg.find(">Changes requested<").expect("the state's name")];
    let tile = head.rsplit("<rect").next().unwrap();
    let num = |key: &str| -> f64 { tile.split(&format!(" {key}=\"")).nth(1).and_then(|s| s.split('"').next()).and_then(|v| v.parse().ok()).expect("a number") };
    let (x0, top, w) = (num("x"), num("y"), num("width"));
    // Every path that starts or ends on the box's top.
    let ends: Vec<f64> = svg
        .split("<path d=\"")
        .skip(1)
        .flat_map(|p| {
            let n: Vec<f64> = p.split('"').next().unwrap().split(' ').filter_map(|t| t.parse().ok()).collect();
            [(n[0], n[1]), (n[n.len() - 2], n[n.len() - 1])]
        })
        .filter(|&(x, y)| (y - top).abs() < 0.5 && x > x0 && x < x0 + w)
        .map(|(x, _)| x)
        .collect();
    assert_eq!(ends.len(), 3, "{ends:?}");
    let mean = ends.iter().sum::<f64>() / 3.0;
    assert!((mean - (x0 + w / 2.0)).abs() <= 2.0, "the ports at Changes requested's top {ends:?} centre on {mean} against its middle {}", x0 + w / 2.0);
}

/// Lining arrows up brings no line onto a group title it kept off: on docs/lld the
/// raw YAML arrow into DiagramPayload, slid onto its middle, ran down through the
/// crates/rdg-schema title.
#[test]
fn test_a_lined_up_arrow_keeps_off_a_group_title() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/lld.yaml");
    let out_path = std::env::temp_dir().join("rdg_cli_test_lld_lineup_title.svg");
    let out = Command::new(bin()).args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"]).output().expect("run rdg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    // The title's two lines, in a monospace face (0.6 em a character).
    let line = |text: &str| -> (f64, f64, f64) {
        let tag = svg[..svg.find(&format!(">{text}</text>")).expect("a title line")].rsplit("<text").next().unwrap();
        let num = |key: &str| -> f64 { tag.split(&format!(" {key}=\"")).nth(1).and_then(|s| s.split('"').next()).and_then(|v| v.parse().ok()).expect("a number") };
        (num("x"), num("y"), num("font-size"))
    };
    let ((x, top, size), (_, bottom, _)) = (line("crates/rdg-schema"), line("(Schema &amp; Presets)"));
    let title = (x, top - size, x + "(Schema & Presets)".len() as f64 * 0.6 * size, bottom + 3.0);
    // Every drawn line's points (a curve's control point stands at its corner).
    for d in svg.split("<path d=\"M ").skip(1).filter_map(|p| p.split('"').next()) {
        let (mut pts, mut nums, mut want) = (Vec::new(), Vec::new(), 2);
        for t in std::iter::once("M").chain(d.split(' ')) {
            match t {
                "M" | "L" => want = 2,
                "Q" => want = 4,
                "A" => want = 7,
                _ => {
                    nums.push(t.parse::<f64>().expect("a path number"));
                    if nums.len() == want {
                        if want == 4 {
                            pts.push((nums[0], nums[1]));
                        }
                        pts.push((nums[want - 2], nums[want - 1]));
                        nums.clear();
                    }
                }
            }
        }
        for w in pts.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            let crosses = x0.min(x1) < title.2 && x0.max(x1) > title.0 && y0.min(y1) < title.3 && y0.max(y1) > title.1;
            assert!(!crosses, "the line M {d} crosses the crates/rdg-schema title {title:?}");
        }
    }
}

/// The title a lined-up arrow keeps off is the text as drawn, not the router's wider
/// title zone: on k8s_deployment the cloud load balancer's arrow came straight down into
/// ingress-nginx 15 px right of its middle; slid onto the middle it passes 7 px right of
/// the end of the "ns: ingress" title, inside the zone but clear of the text.
#[test]
fn test_a_lined_up_arrow_passes_beside_a_group_title() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/k8s_deployment/k8s_deployment.yaml");
    let out_path = std::env::temp_dir().join("rdg_cli_test_k8s_lineup_title.svg");
    let out = Command::new(bin()).args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"]).output().expect("run rdg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    let num = |tag: &str, key: &str| -> f64 { tag.split(&format!(" {key}=\"")).nth(1).and_then(|s| s.split('"').next()).and_then(|v| v.parse().ok()).expect("a number") };
    // ingress-nginx's tile is the last rect drawn before its name.
    let tile = svg[..svg.find(">ingress-nginx<").expect("ingress-nginx's name")].rsplit("<rect").next().unwrap();
    let (x0, top, w) = (num(tile, "x"), num(tile, "y"), num(tile, "width"));
    // The title's text, in a monospace face (0.6 em a character).
    let title = svg[..svg.find(">ns: ingress</text>").expect("the ingress title")].rsplit("<text").next().unwrap();
    let (tx, ty, size) = (num(title, "x"), num(title, "y"), num(title, "font-size"));
    let text = (tx, ty - size, tx + "ns: ingress".len() as f64 * 0.6 * size, ty + 3.0);
    // The arrow into ingress-nginx: one vertical line ending on the tile's top.
    let lines: Vec<Vec<f64>> = svg
        .split("<path d=\"")
        .skip(1)
        .filter_map(|p| {
            let n: Vec<f64> = p.split('"').next()?.split(' ').filter_map(|t| t.parse().ok()).collect();
            let [.., x, y] = n[..] else { return None };
            ((y - top).abs() < 0.5 && x > x0 && x < x0 + w).then_some(n)
        })
        .collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
    let n = &lines[0];
    assert!(n.len() == 4 && n[0] == n[2], "the arrow into ingress-nginx bends: {n:?}");
    assert!((n[0] - (x0 + w / 2.0)).abs() <= 1.0, "the arrow meets ingress-nginx's top at {} against its middle {}", n[0], x0 + w / 2.0);
    let crosses = n[0] > text.0 && n[0] < text.2 && n[1].min(n[3]) < text.3 && n[1].max(n[3]) > text.1;
    assert!(!crosses, "the arrow at x {} crosses the ns: ingress title {text:?}", n[0]);
}

/// Every straight leg stays straight through the pixel snap: on healthcare_records_platform
/// three arrows whose snap was refused kept their ports as fractions of node boxes the
/// snap had moved, so each first or last leg ran a fraction of a pixel out of line.
#[test]
fn test_no_leg_slants_by_a_fraction_of_a_pixel() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/healthcare_records_platform/healthcare_records_platform.yaml");
    let out_path = std::env::temp_dir().join("rdg_cli_test_healthcare_slant.svg");
    let out = Command::new(bin()).args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"]).output().expect("run rdg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    for d in svg.split("<path d=\"M ").skip(1).filter_map(|p| p.split('"').next()) {
        // Each line command's two ends: off by under a pixel on one axis while running on
        // along the other is a slant.
        let (mut prev, mut nums, mut cmd) = (None::<(f64, f64)>, Vec::new(), "M");
        for t in d.split(' ') {
            if matches!(t, "L" | "Q" | "A") {
                cmd = t;
                continue;
            }
            let Ok(v) = t.parse::<f64>() else { break };
            nums.push(v);
            let want = match cmd {
                "Q" => 4,
                "A" => 7,
                _ => 2,
            };
            if nums.len() == want {
                let p = (nums[want - 2], nums[want - 1]);
                if let (Some(a), "L") = (prev, cmd) {
                    let (dx, dy) = ((p.0 - a.0).abs(), (p.1 - a.1).abs());
                    assert!(!((dx > 0.01 && dx < 1.0 && dy > 2.0) || (dy > 0.01 && dy < 1.0 && dx > 2.0)), "the leg {a:?} -> {p:?} of M {d} slants");
                }
                prev = Some(p);
                nums.clear();
            }
        }
    }
}

/// A group keeps the room its title asked for only left of the nodes an arrow enters over
/// the title: on cicd_environments the staging bus from deploy staging came down into e2e
/// suite 13 px right of its middle, and the report join from e2e suite into Release
/// manager 20 px left of the manager's middle. Lining either up grew the staging box by
/// the 16 px its title had pushed the content right, up against the same-digest arrow
/// outside it, though no arrow enters staging from above.
#[test]
fn test_a_bus_meets_its_faces_at_their_middles_in_a_titled_group() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/cicd_environments/cicd_environments.yaml");
    let out_path = std::env::temp_dir().join("rdg_cli_test_cicd_staging_bus.svg");
    let out = Command::new(bin()).args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"]).output().expect("run rdg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    let num = |tag: &str, key: &str| -> f64 { tag.split(&format!(" {key}=\"")).nth(1).and_then(|s| s.split('"').next()).and_then(|v| v.parse().ok()).expect("a number") };
    for name in ["e2e suite", "Release manager"] {
        // A node's tile is the last rounded rect drawn before its name (its icon may hold rects).
        let tile = svg[..svg.find(&format!(">{name}<")).expect("the node's name")].rsplit("<rect").find(|t| t.contains("rx=\"10.0\"")).unwrap();
        let (x0, top, w) = (num(tile, "x"), num(tile, "y"), num(tile, "width"));
        let ends: Vec<f64> = svg
            .split("<path d=\"")
            .skip(1)
            .filter_map(|p| {
                let n: Vec<f64> = p.split('"').next()?.split(' ').filter_map(|t| t.parse().ok()).collect();
                let [.., x, y] = n[..] else { return None };
                ((y - top).abs() < 0.5 && x > x0 && x < x0 + w).then_some(x)
            })
            .collect();
        assert!(!ends.is_empty(), "no arrow ends on {name}");
        for x in ends {
            assert!((x - (x0 + w / 2.0)).abs() <= 1.0, "the bus meets {name} at {x} against its middle {}", x0 + w / 2.0);
        }
    }
}

/// A column slides as one, and the group the compactor sized grows round it, to let a
/// straight arrow meet a face at its middle: on cicd_environments the publish arrow came
/// straight down from lint + audit into the Container registry 22 px right of the
/// registry's middle. lint slides onto it taking build (joined by a straight line) and
/// unit tests (within the node spacing ahead of it) along, and the CI group grows by the
/// 22 px they reach past its padding.
#[test]
fn test_a_group_grows_to_let_a_straight_arrow_meet_a_face_middle() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/cicd_environments/cicd_environments.yaml");
    let out_path = std::env::temp_dir().join("rdg_cli_test_cicd_lineup_grow.svg");
    let out = Command::new(bin()).args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"]).output().expect("run rdg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    // The registry is drawn as its bare icon, the last icon before its name.
    let head = &svg[..svg.find(">Container registry<").expect("the registry's name")];
    let icon = head.rsplit("<svg class=\"node-tech-icon\"").next().unwrap();
    let num = |key: &str| -> f64 { icon.split(&format!(" {key}=\"")).nth(1).and_then(|s| s.split('"').next()).and_then(|v| v.parse().ok()).expect("a number") };
    let (x0, top, w) = (num("x"), num("y"), num("width"));
    // The publish arrow ends just above the icon.
    let ends: Vec<f64> = svg
        .split("<path d=\"")
        .skip(1)
        .filter_map(|p| {
            let n: Vec<f64> = p.split('"').next()?.split(' ').filter_map(|t| t.parse().ok()).collect();
            let [.., x, y] = n[..] else { return None };
            (y > top - 16.0 && y < top + 4.0 && x > x0 && x < x0 + w).then_some(x)
        })
        .collect();
    assert!(!ends.is_empty(), "no arrow ends on the registry");
    for x in ends {
        assert!((x - (x0 + w / 2.0)).abs() <= 1.0, "the publish arrow meets the registry at {x} against its middle {}", x0 + w / 2.0);
    }
}

/// Renders example `name` to SVG with the native engine.
fn render_example(name: &str) -> String {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../examples/{name}/{name}.yaml"));
    let out_path = std::env::temp_dir().join(format!("rdg_cli_test_{name}_ports.svg"));
    let out = Command::new(bin()).args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"]).output().expect("run rdg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    svg
}

/// Both ends of every drawn path.
fn path_ends(svg: &str) -> Vec<(f64, f64)> {
    svg.split("<path d=\"")
        .skip(1)
        .flat_map(|p| {
            let n: Vec<f64> = p.split('"').next().unwrap().split(' ').filter_map(|t| t.parse().ok()).collect();
            [(n[0], n[1]), (n[n.len() - 2], n[n.len() - 1])]
        })
        .collect()
}

/// A number attribute of an SVG tag.
fn attr(tag: &str, key: &str) -> Option<f64> {
    tag.split(&format!(" {key}=\"")).nth(1).and_then(|s| s.split('"').next()).and_then(|v| v.parse().ok())
}

/// A port on a table's or class's side names a row, so it sits on a row's middle, never
/// on a divider or the title band (docs section 76): on warehouse StockItem's lower right
/// port stood on its fields/methods divider, on booking a left port of Room just under
/// the title band's line. A face holding more ports than rows keeps them as routed.
#[test]
fn test_a_table_side_port_sits_on_a_row() {
    let band = rdg_layout::DesignTokens::default().field_row_height() / 4.0;
    for name in ["warehouse_domain_model", "booking_domain_model", "plugin_system_classes"] {
        let svg = render_example(name);
        let ends = path_ends(&svg);
        // A card is a box followed by a divider across its width; its rows are the
        // left-aligned texts up to the next box, each middle 0.35 em over its baseline.
        for card in svg.split("<rect ").skip(1) {
            let tag = card.split('>').next().unwrap();
            let (Some(x), Some(y), Some(w), Some(h)) = (attr(tag, "x"), attr(tag, "y"), attr(tag, "width"), attr(tag, "height")) else { continue };
            if !card.contains(&format!("<line x1=\"{x:.1}\" y1=")) || !card.contains(&format!(" x2=\"{:.1}\"", x + w)) {
                continue;
            }
            let rows: Vec<f64> = card.split("<text").skip(1).filter(|t| t.contains("text-anchor=\"start\"")).filter_map(|t| Some(attr(t, "y")? - 0.35 * attr(t, "font-size")?)).collect();
            for side in [x, x + w] {
                let ports: Vec<f64> = ends.iter().filter(|e| (e.0 - side).abs() < 0.5 && e.1 > y && e.1 < y + h).map(|e| e.1).collect();
                if ports.len() > rows.len() {
                    continue;
                }
                for p in &ports {
                    assert!(rows.iter().any(|r| (p - r).abs() <= band), "{name}: the port at ({side}, {p}) on the card at y={y} is off its rows {rows:?}");
                }
            }
        }
    }
}

/// Two cards one above the other whose faces overlap across the flow are joined by one
/// straight line through the overlap, whatever faces the search took: on plugin
/// "MetricsPlugin realizes Handler" left MetricsPlugin's right face at its title band and
/// turned up into Handler's bottom, a bend where the cards share a column.
#[test]
fn test_a_card_under_another_meets_it_by_a_straight_line() {
    let svg = render_example("plugin_system_classes");
    // A card's box is the last rect drawn before its name.
    let card = |name: &str| {
        let head = &svg[..svg.find(&format!(">{name}<")).expect("the card's name")];
        let tag = head.rsplit("<rect ").next().unwrap().split('>').next().unwrap();
        (attr(tag, "x").unwrap(), attr(tag, "y").unwrap(), attr(tag, "width").unwrap(), attr(tag, "height").unwrap())
    };
    let (top, low) = (card("Handler"), card("MetricsPlugin"));
    let (x0, x1) = (top.0.max(low.0), (top.0 + top.2).min(low.0 + low.2));
    assert!(x1 > x0 && top.1 + top.3 < low.1, "Handler {top:?} no longer stands over MetricsPlugin {low:?}");
    let straight = svg.split("<path d=\"").skip(1).any(|p| {
        let n: Vec<f64> = p.split('"').next().unwrap().split(' ').filter_map(|t| t.parse().ok()).collect();
        let [ax, ay, bx, by] = n[..] else { return false };
        (ax - bx).abs() < 0.5 && (x0..=x1).contains(&ax) && ay.min(by) < top.1 + top.3 + 15.0 && ay.max(by) > low.1 - 15.0
    });
    assert!(straight, "no straight line joins Handler {top:?} and MetricsPlugin {low:?}");
}

/// A bent arrow between two cards that the finished drawing puts one over the other
/// becomes a straight line (docs section 81): on warehouse, "PickList has assignee User"
/// ran down from PickList's bottom and turned into User's left face, though compaction
/// left the two cards with widths in common.
#[test]
fn test_a_bent_arrow_between_cards_that_come_to_overlap_goes_straight() {
    let svg = render_example("warehouse_domain_model");
    // A card's box is the last rect drawn before its bold name.
    let card = |name: &str| {
        let head = &svg[..svg.find(&format!("font-weight=\"bold\" fill=\"#111827\">{name}<")).expect("the card's name")];
        let tag = head.rsplit("<rect ").next().unwrap().split('>').next().unwrap();
        (attr(tag, "x").unwrap(), attr(tag, "y").unwrap(), attr(tag, "width").unwrap(), attr(tag, "height").unwrap())
    };
    let (top, low) = (card("PickList"), card("User"));
    let (x0, x1) = (top.0.max(low.0), (top.0 + top.2).min(low.0 + low.2));
    assert!(x1 > x0 && top.1 + top.3 < low.1, "PickList {top:?} no longer stands over User {low:?}");
    let straight = svg.split("<path d=\"").skip(1).any(|p| {
        let n: Vec<f64> = p.split('"').next().unwrap().split(' ').filter_map(|t| t.parse().ok()).collect();
        let [ax, ay, bx, by] = n[..] else { return false };
        (ax - bx).abs() < 0.5 && (x0..=x1).contains(&ax) && ay.min(by) < top.1 + top.3 + 15.0 && ay.max(by) > low.1 - 15.0
    });
    assert!(straight, "no straight line joins PickList {top:?} and User {low:?}");
}

/// An arrow end at a state's pill meets the drawn outline: on tcp the "close / timeout"
/// arrow stopped 8 px short of CLOSED's rounded end, in the empty corner of its box.
#[test]
fn test_an_arrow_end_meets_a_pill_outline() {
    for name in ["tcp_connection_states", "order_state_machine", "document_approval_states"] {
        let svg = render_example(name);
        let ends = path_ends(&svg);
        for tag in svg.split("<rect ").skip(1).map(|t| t.split('>').next().unwrap()) {
            let (Some(x), Some(y), Some(w), Some(h), Some(r)) = (attr(tag, "x"), attr(tag, "y"), attr(tag, "width"), attr(tag, "height"), attr(tag, "rx")) else { continue };
            if r <= 6.0 || (r - (0.4 * h).min(w / 2.0)).abs() > 0.1 {
                continue;
            }
            for &(ex, ey) in &ends {
                // How far the end stands outside the pill's outline.
                let (cx, cy) = (ex.clamp(x + r, x + w - r), ey.clamp(y + r, y + h - r));
                let gap = (ex - cx).hypot(ey - cy) - r;
                assert!(!(1.0..12.0).contains(&gap), "{name}: the arrow end at ({ex}, {ey}) stops {gap:.1} px short of the pill at ({x}, {y})");
            }
        }
    }
}

/// The arrows on a crowded state face meet its outline near square (docs section 80):
/// on tcp the "close / timeout" arrow met CLOSED's lower curve 42 degrees off square and
/// left SYN_SENT's top on its curve at 29, where neighbours on the face held its end
/// back; on document approval "reject" left Technical review's curve at 22.
#[test]
fn test_an_arrow_meets_a_crowded_pill_face_near_square() {
    for name in ["tcp_connection_states", "document_approval_states", "order_state_machine"] {
        let svg = render_example(name);
        // Each end of every path with the point its last leg comes from.
        let ends: Vec<((f64, f64), (f64, f64))> = svg
            .split("<path d=\"")
            .skip(1)
            .filter_map(|p| {
                let n: Vec<f64> = p.split('"').next().unwrap().split(' ').filter_map(|t| t.parse().ok()).collect();
                let k = n.len();
                (k >= 4).then(|| [((n[0], n[1]), (n[2], n[3])), ((n[k - 2], n[k - 1]), (n[k - 4], n[k - 3]))])
            })
            .flatten()
            .collect();
        for tag in svg.split("<rect ").skip(1).map(|t| t.split('>').next().unwrap()) {
            let (Some(x), Some(y), Some(w), Some(h), Some(r)) = (attr(tag, "x"), attr(tag, "y"), attr(tag, "width"), attr(tag, "height"), attr(tag, "rx")) else { continue };
            if r <= 6.0 || (r - (0.4 * h).min(w / 2.0)).abs() > 0.1 {
                continue;
            }
            for &((ex, ey), (px, py)) in &ends {
                let (cx, cy) = (ex.clamp(x + r, x + w - r), ey.clamp(y + r, y + h - r));
                let (dx, dy) = (ex - cx, ey - cy);
                // Only ends on a curve: there the outline's normal points from the corner's centre.
                if (dx.hypot(dy) - r).abs() > 1.0 || dx.abs() < 1e-6 || dy.abs() < 1e-6 {
                    continue;
                }
                let (lx, ly) = (ex - px, ey - py);
                let tilt = ((lx * dx + ly * dy).abs() / (lx.hypot(ly) * dx.hypot(dy))).acos().to_degrees();
                assert!(tilt <= 20.0, "{name}: the arrow end at ({ex}, {ey}) meets the pill at ({x}, {y}) {tilt:.0} degrees off square");
            }
        }
    }
}

/// A label keeps off the caption under a logo or tile, which has no border to tell the
/// two apart (docs section 77): a lane when level beside it, 1.5 units above or below.
/// On youtube "HTTPS video playback" sat 6 px over Global CDN's name and "gRPC" 13 px
/// beside API Gateway's, on kubernetes "DNS resolve" 6 px under CoreDNS's.
#[test]
fn test_a_label_keeps_off_a_caption() {
    let t = rdg_layout::DesignTokens::default();
    // The SVG's text boxes differ from the layout's by a few tenths.
    let (beside, over) = (t.channel_pitch() - 1.0, t.px(1.5) - 1.0);
    for name in ["youtube_architecture", "kubernetes_cluster"] {
        let svg = render_example(name);
        // A caption is the run of text lines straight after a logo's or tile's icon, each
        // line centred on its x with its baseline 0.75 down its line height.
        let mut captions = Vec::new();
        for icon in svg.split("class=\"node-tech-icon\"").skip(1) {
            let Some((_, mut rest)) = icon.split_once("</svg>") else { continue };
            let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            while let Some(line) = rest.trim_start().strip_prefix("<text") {
                let (tag, body) = line.split_once('>').unwrap();
                let (body, after) = body.split_once("</text>").unwrap();
                let text: String = body.split('<').map(|s| s.split_once('>').map_or(s, |(_, t)| t)).collect();
                let (x, y, fs) = (attr(tag, "x").unwrap(), attr(tag, "y").unwrap(), attr(tag, "font-size").unwrap());
                let (w, lh) = (text.trim().chars().count() as f64 * t.char_width(fs), t.line_height(fs));
                b = (b.0.min(x - w / 2.0), b.1.min(y - 0.75 * lh), b.2.max(x + w / 2.0), b.3.max(y + 0.25 * lh));
                rest = after;
            }
            if b.0 < b.2 {
                captions.push(b);
            }
        }
        assert!(!captions.is_empty(), "{name}: no captions found");
        // A label is its text over a 2 px-cornered backdrop.
        for seg in svg.split("<rect").skip(1) {
            let (tag, rest) = seg.split_once('>').unwrap();
            let Some(text) = rest.trim_start().strip_prefix("<text").filter(|_| attr(tag, "rx") == Some(2.0)) else { continue };
            let label = text.split_once('>').and_then(|(_, s)| s.split_once('<')).map_or("", |(l, _)| l);
            let (x, y) = (attr(tag, "x").unwrap(), attr(tag, "y").unwrap());
            let (x1, y1) = (x + attr(tag, "width").unwrap(), y + attr(tag, "height").unwrap());
            for c in &captions {
                let (gx, gy) = ((c.0 - x1).max(x - c.2), (c.1 - y1).max(y - c.3));
                assert!(gy >= 0.0 || gx >= beside, "{name}: {label:?} stands {gx:.1} px beside a caption");
                assert!(gx >= 0.0 || gy >= over, "{name}: {label:?} stands {gy:.1} px above or below a caption");
            }
        }
    }
}

/// A label does not stand level with another arrow's horizontal leg that ends a little
/// short of it: read along the line, the text continues that leg and names it. On
/// tcp_connection_states "active open / SYN" sat beside its own drop at exactly the
/// height of the "close / timeout" arrow's leg into CLOSED, 22 px further on.
#[test]
fn test_a_label_does_not_continue_another_arrows_leg() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_label_in_line.svg");
    let yaml = "diagram_type: state
nodes:
  - {id: closed, label: CLOSED, type: state}
  - {id: syn_sent, label: SYN_SENT, type: state}
  - {id: end, label: \"\", type: end}
edges:
  - {from: closed, to: syn_sent, label: \"active open / SYN\"}
  - {from: syn_sent, to: closed, label: \"close / timeout\"}
  - {from: closed, to: end}
";
    let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    // The label's 2 px-cornered backdrop is the rect drawn just before its text.
    let head = &svg[..svg.find("active open / SYN").expect("the label")];
    let tag = head.rsplit("<rect").next().unwrap();
    let (x, y, w, h) = (attr(tag, "x").unwrap(), attr(tag, "y").unwrap(), attr(tag, "width").unwrap(), attr(tag, "height").unwrap());
    // "close / timeout" is the one arrow drawn upwards (SYN_SENT is under CLOSED); its
    // corners are the points of its M and L steps and the control points of its rounded
    // turns (Q).
    let t = rdg_layout::DesignTokens::default();
    let (air, reach) = (t.px(0.5), t.px(4.5));
    for d in svg.split("<path d=\"").skip(1).map(|p| p.split('"').next().unwrap()) {
        let tokens: Vec<&str> = d.split(' ').collect();
        let mut pts = Vec::new();
        let mut i = 0;
        while i < tokens.len() {
            if let (Some(px), Some(py)) = (tokens.get(i + 1).and_then(|v| v.parse::<f64>().ok()), tokens.get(i + 2).and_then(|v| v.parse::<f64>().ok())) {
                pts.push((px, py));
            }
            i += if tokens[i] == "Q" { 5 } else { 3 };
        }
        if pts.len() < 2 || pts[pts.len() - 1].1 >= pts[0].1 {
            continue;
        }
        for s in pts.windows(2).filter(|s| (s[0].1 - s[1].1).abs() < 0.5) {
            let gap = (s[0].0.min(s[1].0) - (x + w)).max(x - s[0].0.max(s[1].0));
            let level = s[0].1 > y - air && s[0].1 < y + h + air;
            assert!(!(level && (0.0..=reach).contains(&gap)), "\"active open / SYN\" at y {y}..{} stands level with a leg of \"close / timeout\" at y {} ending {gap:.1} px short of it", y + h, s[0].1);
        }
    }
}

/// Each operand of an `alt` starts from the state the fragment started in (docs section
/// 86): a call made before the fragment and answered in both operands keeps its
/// receiver's activation bar in the `else` operand too, restored at the separator. The
/// bar used to stop at the first operand's reply, and the else operand showed none.
#[test]
fn test_an_activation_bar_is_restored_in_each_alt_operand() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_alt_activation.svg");
    let yaml = "participants:
  - {id: a, label: Client}
  - {id: b, label: Server}
sequence:
  - {from: a, to: b, label: ask}
  - alt: ok
    steps:
      - {from: b, to: a, label: yes, style: reply}
    else:
      label: busy
      steps:
        - {from: b, to: a, label: no, style: reply}
";
    let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    let bar_w = rdg_layout::DesignTokens::default().seq_activation_width;
    // Activation bars are the rects one bar wide; the separator is the frame's one
    // horizontal dashed line.
    let bars: Vec<(f64, f64)> = svg
        .split("<rect")
        .skip(1)
        .filter(|tag| attr(tag, "width").is_some_and(|w| (w - bar_w).abs() < 0.05))
        .map(|tag| (attr(tag, "y").unwrap(), attr(tag, "y").unwrap() + attr(tag, "height").unwrap()))
        .collect();
    let sep = svg
        .split("<line")
        .skip(1)
        .find(|tag| tag.contains("stroke-dasharray") && attr(tag, "y1") == attr(tag, "y2"))
        .and_then(|tag| attr(tag, "y1"))
        .expect("the else separator");
    assert_eq!(bars.len(), 2, "one bar per operand: {bars:?}");
    assert!(bars.iter().any(|&(_, y1)| y1 < sep), "a bar in the first operand: {bars:?}, separator at {sep}");
    assert!(bars.iter().any(|&(y0, y1)| (y0 - sep).abs() < 0.05 && y1 > sep), "a bar from the separator down the else operand: {bars:?}, separator at {sep}");
}

/// In a sequence diagram an async message is a solid line with an open head and a reply
/// is dashed (UML; docs section 87), in every theme. Both used to be dashed, so in the
/// black-and-white themes a fire-and-forget event read as a return value. The legend's
/// async sample is solid too.
#[test]
fn test_an_async_message_is_solid_and_a_reply_dashed_in_a_sequence() {
    let yaml = "legend: true
participants:
  - {id: a, label: Client}
  - {id: b, label: Server}
sequence:
  - {from: a, to: b, label: event, style: async}
  - {from: b, to: a, label: done, style: reply}
";
    for theme in ["light", "mono-light"] {
        let out_path = std::env::temp_dir().join(format!("rdg_cli_test_async_solid_{theme}.svg"));
        let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native", "--theme", theme], yaml);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let svg = std::fs::read_to_string(&out_path).unwrap();
        let _ = std::fs::remove_file(&out_path);
        // Messages are the paths with an arrowhead, top to bottom: the async one, then
        // the reply.
        let mut msgs: Vec<(f64, bool)> = svg
            .split("<path")
            .skip(1)
            .map(|tag| tag.split('>').next().unwrap())
            .filter(|tag| tag.contains("marker-end"))
            .map(|tag| {
                let d = tag.split(" d=\"M ").nth(1).unwrap();
                (d.split(' ').nth(1).unwrap().parse().unwrap(), tag.contains("stroke-dasharray"))
            })
            .collect();
        msgs.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(msgs.iter().map(|m| m.1).collect::<Vec<_>>(), [false, true], "{theme}: (async, reply) dashed: {msgs:?}");
        // The legend's line samples are 22 px long; the only labelled message style is async.
        let samples: Vec<&str> = svg
            .split("<line")
            .skip(1)
            .map(|tag| tag.split('>').next().unwrap())
            .filter(|tag| attr(tag, "x2").zip(attr(tag, "x1")).is_some_and(|(x2, x1)| (x2 - x1 - 22.0).abs() < 0.05))
            .collect();
        assert_eq!(samples.len(), 1, "{theme}: one legend sample: {samples:?}");
        assert!(!samples[0].contains("stroke-dasharray"), "{theme}: the async legend sample is solid: {}", samples[0]);
    }
}

/// A theme's `sequence.message_styles` entry overrides only the fields it sets of the edge
/// style of the same name (docs section 98): a diagram's `edge_styles.async.color` reaches
/// its async messages, which stay solid, and its own `message_styles.async.color` wins
/// over both. The light theme's entry used to replace the edge style whole, so the colour
/// override showed in flow drawings and not in sequences.
#[test]
fn test_an_edge_style_override_reaches_a_sequence_message() {
    let message = |theme: &str| {
        let yaml = format!(
            "theme: {theme}
participants:
  - {{id: a, label: Client}}
  - {{id: b, label: Server}}
sequence:
  - {{from: a, to: b, label: event, style: async}}
"
        );
        let out_path = std::env::temp_dir().join(format!("rdg_cli_test_message_override_{}.svg", theme.len()));
        let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], &yaml);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let svg = std::fs::read_to_string(&out_path).unwrap();
        let _ = std::fs::remove_file(&out_path);
        let tags: Vec<String> = svg.split("<path").skip(1).map(|t| t.split('>').next().unwrap().to_string()).filter(|t| t.contains("marker-end")).collect();
        assert_eq!(tags.len(), 1, "one message: {tags:?}");
        tags[0].clone()
    };
    let edge = message("{edge_styles: {async: {color: \"#d00000\"}}}");
    assert!(edge.contains("stroke=\"#d00000\""), "the edge style's colour reaches the message: {edge}");
    assert!(!edge.contains("stroke-dasharray"), "the message stays solid: {edge}");
    let own = message("{edge_styles: {async: {color: \"#d00000\"}}, sequence: {message_styles: {async: {color: \"#00a000\"}}}}");
    assert!(own.contains("stroke=\"#00a000\""), "the message style's own colour wins: {own}");
    assert!(!own.contains("stroke-dasharray"), "the message stays solid: {own}");
}

/// A message label sits in a clear stretch of its arrow (docs section 88): centred over
/// an arrow that passes a participant mid-call, its backdrop used to cut that
/// participant's lifeline and activation bar, so the bar read as interrupted.
#[test]
fn test_a_message_label_does_not_sit_on_a_lifeline_or_bar_it_passes() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_label_clear_stretch.svg");
    let yaml = "participants:
  - {id: a, label: Client}
  - {id: b, label: Server}
  - {id: c, label: Store}
sequence:
  - {from: a, to: b, label: ask}
  - {from: b, to: c, label: lookup}
  - {from: c, to: b, label: found, style: reply}
  - {from: a, to: c, label: notify}
  - {from: b, to: a, label: done, style: reply}
";
    let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    let bar_w = rdg_layout::DesignTokens::default().seq_activation_width;
    let rect = |tag: &str| (attr(tag, "x").unwrap(), attr(tag, "y").unwrap(), attr(tag, "width").unwrap(), attr(tag, "height").unwrap());
    let rects: Vec<&str> = svg.split("<rect").skip(1).map(|tag| tag.split('>').next().unwrap()).collect();
    // Label backdrops are the plain rects (no stroke, no corner radius); bars are one bar wide.
    let labels: Vec<_> = rects.iter().filter(|t| !t.contains("stroke") && !t.contains("rx") && attr(t, "x").is_some()).map(|t| rect(t)).collect();
    let bars: Vec<_> = rects.iter().filter(|t| attr(t, "width").is_some_and(|w| (w - bar_w).abs() < 0.05)).map(|t| rect(t)).collect();
    let lifelines: Vec<(f64, f64, f64)> = svg
        .split("<line")
        .skip(1)
        .filter(|tag| attr(tag, "x1").is_some() && attr(tag, "x1") == attr(tag, "x2"))
        .map(|tag| (attr(tag, "x1").unwrap(), attr(tag, "y1").unwrap(), attr(tag, "y2").unwrap()))
        .collect();
    assert_eq!(labels.len(), 5, "{labels:?}");
    assert!(!bars.is_empty() && lifelines.len() == 3, "{bars:?} {lifelines:?}");
    for &(x, y, w, h) in &labels {
        for &(lx, y0, y1) in &lifelines {
            assert!(!(x < lx && lx < x + w && y0 < y + h && y1 > y), "label {:?} on the lifeline at {lx}", (x, y, w, h));
        }
        for &(bx, by, bw, bh) in &bars {
            assert!(!(bx < x + w && bx + bw > x && by < y + h && by + bh > y), "label {:?} on the bar {:?}", (x, y, w, h), (bx, by, bw, bh));
        }
    }
}

/// An activation bar hides the lifeline under it (docs section 89): it is drawn after the
/// lifeline with an opaque fill, in SVG and draw.io. Its tint used to be the category
/// colour at 0.28 opacity, so the dashed lifeline showed through every bar.
#[test]
fn test_an_activation_bar_hides_the_lifeline_under_it() {
    let yaml = "participants:
  - {id: a, label: Client}
  - {id: b, label: Server}
sequence:
  - {from: a, to: b, label: ask}
  - {from: b, to: a, label: answer, style: reply}
";
    let bar_w = rdg_layout::DesignTokens::default().seq_activation_width;
    for theme in ["light", "mono-light"] {
        let out_path = std::env::temp_dir().join(format!("rdg_cli_test_opaque_bar_{theme}.svg"));
        let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native", "--theme", theme], yaml);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let svg = std::fs::read_to_string(&out_path).unwrap();
        let _ = std::fs::remove_file(&out_path);
        // The bar is the rect one bar wide; Server's lifeline the vertical line through it.
        let tags = |name: &str| svg.match_indices(name).map(|(i, _)| (i, svg[i..].split('>').next().unwrap())).collect::<Vec<_>>();
        let (at, bar) = tags("<rect").into_iter().find(|(_, tag)| attr(tag, "width").is_some_and(|w| (w - bar_w).abs() < 0.05)).expect("an activation bar");
        let bx = attr(bar, "x").unwrap();
        let (line_at, _) = tags("<line")
            .into_iter()
            .find(|(_, tag)| attr(tag, "x1") == attr(tag, "x2") && attr(tag, "x1").is_some_and(|x| x > bx && x < bx + bar_w))
            .expect("the lifeline under the bar");
        assert!(line_at < at, "{theme}: the bar is drawn over the lifeline");
        assert!(!bar.contains("opacity"), "{theme}: the bar is opaque: {bar}");
        assert!(!bar.contains("fill=\"none\""), "{theme}: the bar is filled: {bar}");
    }
    let out_path = std::env::temp_dir().join("rdg_cli_test_opaque_bar.drawio");
    let out = run_with_stdin(&["-o", out_path.to_str().unwrap()], yaml);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let xml = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    let bar = xml.split("id=\"seq_activation_0\"").nth(1).expect("an activation bar cell").split('>').next().unwrap();
    assert!(!bar.contains("Opacity") && !bar.contains("fillColor=none"), "draw.io: the bar is opaque: {bar}");
    assert!(xml.find("_lifeline\"").is_some_and(|l| l < xml.find("seq_activation_0").unwrap()), "draw.io: the bar is drawn over the lifeline");
}

/// Each participant's head is repeated under its lifeline (docs section 90), as Mermaid
/// and PlantUML draw them, so the bottom of a long diagram says whose lines they are;
/// a destroyed participant ends in its ✕ and gets none. Heads used to be at the top only.
/// The diagram is short, so its theme turns the foot row on (section 92).
#[test]
fn test_participant_heads_repeat_at_the_foot_of_the_lifelines() {
    let yaml = "theme: {sequence: {foot_heads: true}}
participants:
  - {id: a, label: Client}
  - {id: b, label: Server}
  - {id: c, label: Worker}
sequence:
  - {from: a, to: b, label: ask}
  - {from: b, to: c, label: start, create: true}
  - {from: b, to: c, label: stop, destroy: true}
  - {from: b, to: a, label: done, style: reply}
";
    let out_path = std::env::temp_dir().join("rdg_cli_test_foot_heads.svg");
    let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    // The y of each message arrow (the paths with an arrowhead) and of each label text.
    let last_msg = svg
        .split("<path")
        .skip(1)
        .map(|tag| tag.split('>').next().unwrap())
        .filter(|tag| tag.contains("marker-end"))
        .map(|tag| tag.split(" d=\"M ").nth(1).unwrap().split(' ').nth(1).unwrap().parse::<f64>().unwrap())
        .fold(f64::MIN, f64::max);
    let text_ys = |label: &str| -> Vec<f64> { svg.split("<text").skip(1).filter(|t| t.contains(&format!("<tspan>{label}</tspan>"))).map(|t| attr(t, "y").unwrap()).collect() };
    for label in ["Client", "Server"] {
        let ys = text_ys(label);
        assert_eq!(ys.len(), 2, "{label}: a head at the top and one at the foot: {ys:?}");
        assert!(ys.iter().any(|&y| y > last_msg), "{label}: a head below the last message at {last_msg}: {ys:?}");
    }
    assert_eq!(text_ys("Worker").len(), 1, "the destroyed participant's head is not repeated");
}

/// A short sequence diagram draws each participant's head once, at the top (docs section
/// 92): its heads are a glance away from its last message, so a foot row only adds weight.
/// The foot row used to be drawn on every sequence diagram.
#[test]
fn test_a_short_sequence_diagram_has_no_foot_row() {
    let yaml = "participants:
  - {id: a, label: Client}
  - {id: b, label: Server}
sequence:
  - {from: a, to: b, label: ask}
  - {from: b, to: a, label: done, style: reply}
";
    let out_path = std::env::temp_dir().join("rdg_cli_test_no_foot_row.svg");
    let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    for label in ["Client", "Server"] {
        let heads = svg.split("<text").skip(1).filter(|t| t.contains(&format!("<tspan>{label}</tspan>"))).count();
        assert_eq!(heads, 1, "{label}: one head, at the top");
    }
}

/// A plain message's label, and a reply's, is in the theme's label colour, not its line's
/// faint grey (docs section 93); an async message keeps its own colour on its label.
#[test]
fn test_a_plain_message_label_is_in_the_label_colour() {
    let yaml = "participants:
  - {id: a, label: Client}
  - {id: b, label: Server}
sequence:
  - {from: a, to: b, label: ask}
  - {from: b, to: a, label: done, style: reply}
  - {from: a, to: b, label: ping, style: async}
";
    let out_path = std::env::temp_dir().join("rdg_cli_test_message_label_colour.svg");
    let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    let fill = |label: &str| {
        let text = svg.split("<text").skip(1).find(|t| t.contains(&format!(">{label}</text>"))).unwrap_or_else(|| panic!("{label}: no text"));
        text.split("fill=\"").nth(1).and_then(|s| s.split('"').next()).unwrap_or_default().to_string()
    };
    assert_eq!(fill("ask"), "#5b6474", "a plain message's label");
    assert_eq!(fill("done"), "#5b6474", "a reply's label");
    assert_ne!(fill("ping"), "#5b6474", "an async message keeps a colour of its own");
}

/// A coloured message's label keeps its line's hue but reaches WCAG AA contrast (4.5:1)
/// against the label background (docs section 94): the light theme's async orange
/// #ea580c is 3.35:1 on #f7f8fa, so its label is a darker orange; the line keeps #ea580c.
#[test]
fn test_a_coloured_message_label_reaches_aa_contrast() {
    let yaml = "participants:
  - {id: a, label: Client}
  - {id: b, label: Server}
sequence:
  - {from: a, to: b, label: ping, style: async}
";
    let out_path = std::env::temp_dir().join("rdg_cli_test_message_label_contrast.svg");
    let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    let text = svg.split("<text").skip(1).find(|t| t.contains(">ping</text>")).expect("ping label");
    let fill = text.split("fill=\"").nth(1).and_then(|s| s.split('"').next()).unwrap_or_default();
    let luminance = |hex: &str| {
        let ch = |i: usize| {
            let s = f64::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap()) / 255.0;
            if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(1) + 0.7152 * ch(3) + 0.0722 * ch(5)
    };
    let contrast = (luminance("#f7f8fa") + 0.05) / (luminance(fill) + 0.05);
    assert!(contrast >= 4.5, "label {fill} is {contrast:.2}:1 on #f7f8fa");
    assert_ne!(fill, "#5b6474", "the label keeps its message's hue, not the plain label colour");
    assert_ne!(fill, "#ea580c", "the label is darker than its line");
    assert!(svg.contains("stroke=\"#ea580c\""), "the line keeps its colour");
}

/// An edge's label reaches WCAG AA contrast (4.5:1) against the label background in a
/// flowchart too (docs section 99), in SVG and draw.io: the light theme's plain grey
/// #8b95a5 is 2.85:1 on #f7f8fa and the dark theme's #64748b 4.24:1 on #020617, so their
/// labels are darkened or lightened; the lines keep their colours.
#[test]
fn test_an_edge_label_reaches_aa_contrast() {
    let yaml = "nodes:
  - {id: a, label: Client}
  - {id: b, label: Server}
  - {id: c, label: Queue}
edges:
  - {from: a, to: b, label: plain}
  - {from: a, to: c, label: queued, edge_style: async}
";
    let luminance = |hex: &str| {
        let ch = |i: usize| {
            let s = f64::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap()) / 255.0;
            if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(1) + 0.7152 * ch(3) + 0.0722 * ch(5)
    };
    let contrast = |a: &str, b: &str| {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    };
    let value = |s: &str, key: &str| s.split(key).nth(1).and_then(|v| v.split(['"', ';']).next()).unwrap_or_default().to_string();
    for (theme, bg, lines) in [("light", "#f7f8fa", ["#8b95a5", "#ea580c"]), ("dark", "#020617", ["#64748b", ""])] {
        let out_path = std::env::temp_dir().join(format!("rdg_cli_test_edge_label_contrast_{theme}.svg"));
        let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native", "--theme", theme], yaml);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let svg = std::fs::read_to_string(&out_path).unwrap();
        let _ = std::fs::remove_file(&out_path);
        for label in ["plain", "queued"] {
            let text = svg.split("<text").skip(1).find(|t| t.contains(&format!(">{label}</text>"))).unwrap_or_else(|| panic!("{theme}: no {label} label"));
            let fill = value(text, "fill=\"");
            let c = contrast(&fill, bg);
            assert!(c >= 4.5, "{theme} SVG: label {label} {fill} is {c:.2}:1 on {bg}");
        }
        for line in lines.iter().filter(|l| !l.is_empty()) {
            assert!(svg.contains(&format!("stroke=\"{line}\"")), "{theme} SVG: the line keeps {line}");
        }

        let out_path = std::env::temp_dir().join(format!("rdg_cli_test_edge_label_contrast_{theme}.drawio"));
        let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--theme", theme], yaml);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let xml = std::fs::read_to_string(&out_path).unwrap();
        let _ = std::fs::remove_file(&out_path);
        for label in ["plain", "queued"] {
            let cell = xml.split("<mxCell").skip(1).find(|c| c.contains(&format!("value=\"{label}\""))).unwrap_or_else(|| panic!("{theme}: no {label} cell"));
            let font = value(cell, "fontColor=");
            let c = contrast(&font, bg);
            assert!(c >= 4.5, "{theme} draw.io: label {label} {font} is {c:.2}:1 on {bg}");
        }
        for line in lines.iter().filter(|l| !l.is_empty()) {
            assert!(xml.contains(&format!("strokeColor={line};")), "{theme} draw.io: the line keeps {line}");
        }
    }
}

/// A participant destroyed in one operand of an `alt` comes back after it (docs section
/// 91): the operand may not run, so a message after the fragment still ends on a drawn
/// stretch of its receiver's lifeline. The ✕ used to end the lifeline for good.
#[test]
fn test_a_participant_destroyed_in_one_branch_comes_back_after_it() {
    let yaml = "participants:
  - {id: a, label: Client}
  - {id: b, label: Session}
sequence:
  - alt: logout
    steps:
      - {from: a, to: b, label: end, destroy: true}
    else:
      label: keep
      steps:
        - {from: a, to: b, label: touch}
  - {from: a, to: b, label: after}
";
    let out_path = std::env::temp_dir().join("rdg_cli_test_destroy_in_branch.svg");
    let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    // The last message arrow, `M x y H end`: where it ends and at what y.
    let last = svg.split("<path").skip(1).map(|tag| tag.split('>').next().unwrap()).filter(|tag| tag.contains("marker-end")).last().expect("message arrows");
    let d: Vec<f64> = last.split(" d=\"M ").nth(1).unwrap().split('"').next().unwrap().split(' ').filter_map(|v| v.parse().ok()).collect();
    let (y, end) = (d[1], d[2]);
    let on_a_lifeline = svg.split("<line").skip(1).map(|tag| tag.split('>').next().unwrap()).any(|tag| {
        let (x1, x2, y1, y2) = (attr(tag, "x1").unwrap(), attr(tag, "x2").unwrap(), attr(tag, "y1").unwrap(), attr(tag, "y2").unwrap());
        x1 == x2 && (x1 - end).abs() < 0.05 && y1.min(y2) <= y && y <= y1.max(y2)
    });
    assert!(on_a_lifeline, "the arrow at y {y} ends at x {end} on a drawn lifeline: {last}");
}

#[test]
fn test_check_warns_on_a_message_to_a_destroyed_participant() {
    // `b` is destroyed in the alt's first operand: a later message in that operand and a
    // message after a destroy for good end on no lifeline; the one after the alt does not.
    let yaml = "participants:
  - {id: a, label: Client}
  - {id: b, label: Session}
sequence:
  - alt: logout
    steps:
      - {from: a, to: b, label: end, destroy: true}
      - {from: a, to: b, label: late}
  - {from: a, to: b, label: after}
  - {from: a, to: b, label: close, destroy: true}
  - {from: b, to: a, label: ghost}
";
    let out = run_with_stdin(&["--check"], yaml);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "a warning, not an error: {stderr}");
    assert!(stderr.contains("sequence[0].steps[1].to: `b` was destroyed at sequence[0].steps[0], earlier in this operand, so this arrow ends on no lifeline"), "{stderr}");
    assert!(stderr.contains("sequence[3].from: `b` was destroyed at sequence[2], so this arrow starts on no lifeline"), "{stderr}");
    assert!(!stderr.contains("sequence[1]."), "b is back after the alt: {stderr}");
}

/// A self-call's label keeps off group borders (docs section 96): drawn right of its
/// loop, it ran across the border of its own group when its participant was the group's
/// last, and across the next group's border when a group came next. Its own group's box
/// now holds it, and the next column keeps its usual distance from that border.
#[test]
fn test_a_self_call_label_does_not_cross_a_group_border() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_self_call_group_border.svg");
    let yaml = "participants:
  - {id: x, label: Gateway}
  - {id: a, label: Orders}
  - {id: b, label: Signer}
  - {id: c, label: Customer}
groups:
  - {id: g, label: Core, nodes: [a, b]}
sequence:
  - {from: x, to: x, label: check the rate limit first}
  - {from: x, to: a, label: place}
  - {from: a, to: b, label: sign}
  - {from: b, to: b, label: sign the payload with HMAC}
  - {from: b, to: c, label: deliver}
";
    let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    let t = rdg_layout::DesignTokens::default();
    let cw = t.char_width(t.edge_label_font_size);
    // Group boxes are the dashed rects with rounded corners.
    let borders: Vec<f64> = svg
        .split("<rect")
        .skip(1)
        .map(|tag| tag.split('>').next().unwrap())
        .filter(|tag| tag.contains("rx=") && tag.contains("stroke-dasharray"))
        .flat_map(|tag| [attr(tag, "x").unwrap(), attr(tag, "x").unwrap() + attr(tag, "width").unwrap()])
        .collect();
    assert_eq!(borders.len(), 2, "{borders:?}");
    for label in ["check the rate limit first", "sign the payload with HMAC"] {
        let tag = svg.split("<text").find(|tag| tag.contains(&format!(">{label}<"))).expect("the self-call label");
        let x0 = attr(tag, "x").unwrap();
        let x1 = x0 + label.chars().count() as f64 * cw;
        for &bx in &borders {
            assert!(bx < x0 || bx > x1, "{label:?} [{x0}, {x1}] crosses the group border at {bx}");
        }
    }
}

/// A fragment's side and a group box's border never nearly meet (docs section 97): a
/// `loop` padded round a note over a gateway put its right side 2 px outside the
/// gateway's group border, two lines that read as one thick one. The side now stands at
/// least a group's padding off every group border.
#[test]
fn test_a_fragment_side_keeps_off_a_group_border() {
    let out_path = std::env::temp_dir().join("rdg_cli_test_fragment_group_border.svg");
    let yaml = "participants:
  - {id: web, label: Web App}
  - {id: gw, label: API Gateway}
  - {id: auth, label: auth-api}
groups:
  - {id: edge, label: Edge, nodes: [gw]}
sequence:
  - loop: every 5 min
    steps:
      - {from: web, to: gw, label: refresh token}
      - {note: Silent refresh keeps the session alive, over: [web, gw]}
  - {from: gw, to: auth, label: check}
";
    let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    // Group boxes are the dashed rects with rounded corners; fragments the unfilled square ones.
    let sides = |pick: &dyn Fn(&str) -> bool| -> Vec<f64> {
        svg.split("<rect")
            .skip(1)
            .map(|tag| tag.split('>').next().unwrap())
            .filter(|tag| pick(tag))
            .flat_map(|tag| [attr(tag, "x").unwrap(), attr(tag, "x").unwrap() + attr(tag, "width").unwrap()])
            .collect()
    };
    let borders = sides(&|tag| tag.contains("rx=") && tag.contains("stroke-dasharray"));
    let frames = sides(&|tag| tag.contains("fill=\"none\"") && !tag.contains("rx="));
    assert_eq!((borders.len(), frames.len()), (2, 2), "{borders:?} {frames:?}");
    // A sequence group box's padding round its members' heads: `DesignTokens::px(1.5)`.
    let clear = rdg_layout::DesignTokens::default().px(1.5);
    for &fx in &frames {
        for &bx in &borders {
            assert!((fx - bx).abs() >= clear - 1e-6, "a fragment side at {fx} is {} px from a group border at {bx}", (fx - bx).abs());
        }
    }
}

/// A fragment guard reads like a message label (docs section 100): it sits on a plate of
/// the label background drawn over the lifelines and activation bars, and starts past a
/// bar in its row. Guards had no plate and were drawn first, so a lifeline ran through
/// nearly every one, and a guard starting on an active participant lost its `[` under the bar.
#[test]
fn test_a_fragment_guard_sits_on_a_plate_clear_of_activation_bars() {
    let yaml = "participants:
  - {id: a, label: Client}
  - {id: b, label: Server}
  - {id: c, label: Store}
sequence:
  - {from: a, to: b, label: ask}
  - loop: until the job is ready
    steps:
      - {from: b, to: c, label: poll}
      - {from: c, to: b, label: status, style: reply}
  - alt: found
    steps:
      - {from: b, to: a, label: done, style: reply}
    else:
      label: the store is still busy
      steps:
        - {from: b, to: a, label: later, style: reply}
";
    let tokens = rdg_layout::DesignTokens::default();
    let (bar_w, cw) = (tokens.seq_activation_width, tokens.char_width(tokens.edge_label_font_size));
    let out_path = std::env::temp_dir().join("rdg_cli_test_guard_plate.svg");
    let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    let tags = |name: &str| svg.match_indices(name).map(|(i, _)| (i, svg[i..].split('>').next().unwrap())).collect::<Vec<_>>();
    let rect = |tag: &str| (attr(tag, "x").unwrap(), attr(tag, "y").unwrap(), attr(tag, "width").unwrap(), attr(tag, "height").unwrap());
    let lifelines: Vec<(usize, f64, f64, f64)> = tags("<line")
        .into_iter()
        .filter(|(_, tag)| attr(tag, "x1").is_some() && attr(tag, "x1") == attr(tag, "x2"))
        .map(|(i, tag)| (i, attr(tag, "x1").unwrap(), attr(tag, "y1").unwrap(), attr(tag, "y2").unwrap()))
        .collect();
    let bars: Vec<(usize, (f64, f64, f64, f64))> = tags("<rect").into_iter().filter(|(_, tag)| attr(tag, "width").is_some_and(|w| (w - bar_w).abs() < 0.05)).map(|(i, tag)| (i, rect(tag))).collect();
    let guards: Vec<(usize, &str, f64, f64)> = tags("<text")
        .into_iter()
        .filter_map(|(i, tag)| {
            let body = svg[i..].split('>').nth(1).unwrap().split('<').next().unwrap();
            body.starts_with('[').then(|| (i, body, attr(tag, "x").unwrap(), attr(tag, "y").unwrap()))
        })
        .collect();
    assert_eq!(guards.len(), 3, "{guards:?}");
    assert!(lifelines.len() == 3 && !bars.is_empty(), "{lifelines:?} {bars:?}");
    // The yaml makes the defect: a lifeline runs through a guard, and a guard beside the
    // loop's tab would start in Server's bar.
    let crossed = guards.iter().any(|&(_, g, x, _)| lifelines.iter().any(|&(_, lx, _, _)| x < lx && lx < x + g.chars().count() as f64 * cw));
    assert!(crossed, "a lifeline passes under a guard: {guards:?} {lifelines:?}");
    for &(at, g, x, y) in &guards {
        assert!(lifelines.iter().all(|l| l.0 < at) && bars.iter().all(|b| b.0 < at), "{g} is drawn after every lifeline and bar");
        let (plate_at, plate) = tags("<rect").into_iter().rfind(|(i, _)| *i < at).expect("a rect before the guard");
        assert!(svg[plate_at..at].matches('<').count() == 1, "{g}: its plate is the element just before it");
        let (px, py, pw, ph) = rect(plate);
        let tw = g.chars().count() as f64 * cw;
        assert!(px <= x && px + pw >= x + tw && py < y && py + ph > y, "{g}: the plate {:?} is behind its text at {x}, {y}", (px, py, pw, ph));
        for &(_, (bx, by, bw, bh)) in &bars {
            assert!(!(bx < px + pw && bx + bw > px && by < py + ph && by + bh > py), "{g}: the plate {:?} is on the bar {:?}", (px, py, pw, ph), (bx, by, bw, bh));
        }
    }

    let out_path = std::env::temp_dir().join("rdg_cli_test_guard_plate.drawio");
    let out = run_with_stdin(&["-o", out_path.to_str().unwrap()], yaml);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let xml = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    let last_lifeline = xml.rfind("_lifeline\"").expect("lifeline cells");
    let last_bar = xml.rfind("id=\"seq_activation_").expect("bar cells");
    let cells: Vec<(usize, &str)> = xml.match_indices("_guard\"").map(|(i, _)| (i, xml[i..].split('>').next().unwrap())).collect();
    assert_eq!(cells.len(), 3, "{cells:?}");
    for &(at, cell) in &cells {
        assert!(at > last_lifeline && at > last_bar, "draw.io: the guard is drawn over the lifelines and bars: {cell}");
        assert!(cell.contains("labelBackgroundColor=#"), "draw.io: the guard has a label background: {cell}");
    }
}

/// A note's kind colours follow the theme (docs section 101): every theme took one light
/// pastel palette for `info`/`warning`/`error`/`success` notes, so `dark` drew bright boxes
/// on a black canvas and the mono themes drew blue and red. Dark now gives each kind a
/// dark fill of its hue, and mono-light the plain note's grey (the leading mark says which).
#[test]
fn test_a_notes_kind_colours_follow_the_theme() {
    let yaml = "participants:
  - {id: a, label: Client}
  - {id: b, label: Server}
sequence:
  - {from: a, to: b, label: ask}
  - {note: the cache is warm, over: b, kind: info}
  - {from: b, to: a, label: fail, style: reply}
  - {note: the request timed out, over: a, kind: error}
";
    let grey = |c: &str| c.len() == 7 && c[1..3] == c[3..5] && c[3..5] == c[5..7];
    for (theme, info, error) in [("dark", "#172554", "#450a0a"), ("mono-light", "#f5f5f5", "#f5f5f5")] {
        let check = |what: &str, fills: [String; 2]| {
            assert_eq!(fills, [info.to_string(), error.to_string()], "{theme} {what}: note fills");
            for f in &fills {
                assert!(f != "#dbeafe" && f != "#fee2e2", "{theme} {what}: the light pastel {f}");
                assert!(theme != "mono-light" || grey(f), "{theme} {what}: {f} is not a grey");
            }
        };

        let out_path = std::env::temp_dir().join(format!("rdg_cli_test_note_kinds_{theme}.svg"));
        let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native", "--theme", theme], yaml);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let svg = std::fs::read_to_string(&out_path).unwrap();
        let _ = std::fs::remove_file(&out_path);
        // A note's body is the last filled path before its text.
        let fill_before = |text: &str| -> String {
            let at = svg.find(text).unwrap_or_else(|| panic!("{theme}: no note text {text:?}"));
            let tag = svg[..at].rsplit("<path").find(|tag| !tag.contains("fill=\"none\"")).unwrap();
            tag.split("fill=\"").nth(1).unwrap().split('"').next().unwrap().to_string()
        };
        check("svg", [fill_before("the cache is warm"), fill_before("the request timed out")]);

        let out_path = std::env::temp_dir().join(format!("rdg_cli_test_note_kinds_{theme}.drawio"));
        let out = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--theme", theme], yaml);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let xml = std::fs::read_to_string(&out_path).unwrap();
        let _ = std::fs::remove_file(&out_path);
        let fill_of = |text: &str| -> String {
            let cell = xml.split("id=\"seq_note_").skip(1).map(|c| c.split('>').next().unwrap()).find(|c| c.contains(text)).unwrap_or_else(|| panic!("{theme}: no note cell {text:?}"));
            cell.split("fillColor=").nth(1).unwrap().split(';').next().unwrap().to_string()
        };
        check("draw.io", [fill_of("the cache is warm"), fill_of("the request timed out")]);
    }
}
