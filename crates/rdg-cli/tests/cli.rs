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
fn test_layout_auto_on_disconnected_graph_stays_layered() {
    // Disconnection alone does not leave the layered layout: each component is
    // ranked in its own layers, side by side (docs section 103).
    let out_path = std::env::temp_dir().join("rdg_cli_test_layout_auto_disconnected.svg");
    let yaml = "nodes:\n  - {id: a, label: A}\n  - {id: b, label: B}\n  - {id: c, label: C}\n  - {id: d, label: D}\nedges:\n  - {from: a, to: b}\n  - {from: c, to: d}\n";
    let output = run_with_stdin(&["-o", out_path.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("layout: sugiyama") && stderr.contains("2 disconnected components"), "expected a disconnected graph to stay layered, got: {stderr}");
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
            // Charts have no arrows or ports (and no layout passes to report on).
            .filter(|p| !rdg_schema::chart::is_chart_kind(&std::fs::read_to_string(p).expect("read fixture")))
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

/// A layout bet is settled on the finished drawings (docs section 108): fintech's layout
/// without side columns scored better than the side-column one as freshly routed (8509
/// against 8695) and worse once both were compacted and finished (8282 against 7692),
/// and the raw choice shipped 20 crossings, its data arrows run through Accounts.
#[test]
fn test_a_layout_bet_is_settled_on_the_finished_drawing() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/fintech_core_banking/fintech_core_banking.yaml");
    let out_path = std::env::temp_dir().join("rdg_cli_test_finished_bet.svg");
    let out = Command::new(bin())
        .env("RDG_DEBUG_SPACING", "1")
        .args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"])
        .output()
        .expect("run rdg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let _ = std::fs::remove_file(&out_path);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let line = stderr.lines().find(|l| l.starts_with("spacing:")).expect("spacing line");
    let crossings: usize = line.split_whitespace().find_map(|t| t.strip_prefix("crossings=")).and_then(|v| v.parse().ok()).expect("crossings field");
    assert!(crossings <= 13, "fintech's arrows cross {crossings} times — {line}");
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
/// finished (docs section 65): on custom_style in mono-light the uncompacted drawings
/// rate tight better (860 against 915), and so do the compacted ones before finishing
/// (761 against 851); the finished ones rate wide better (716 against 698), so the
/// default render is the wide one.
#[test]
fn test_the_titles_bet_judges_the_finished_drawings() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/custom_style/custom_style.yaml");
    let render = |titles: Option<&str>| {
        let mut cmd = Command::new(bin());
        if let Some(t) = titles {
            cmd.env("RDG_TITLES", t);
        }
        let out = cmd.args(["-i", file.to_str().unwrap(), "-o", "/dev/stdout", "-t", "mono-light", "--svg-engine", "native"]).output().expect("run rdg");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        out.stdout
    };
    assert!(render(None) == render(Some("wide")), "the default render is not the wide-titles one");
}

/// The titles bet counts the labels each drawing leaves without a seat on their own line
/// (docs section 412): on youtube_architecture the two finished drawings stand a point
/// apart on arrows, page and title room (tight 3799, wide 3800), and the tight one sets
/// seven labels off their lines where the wide one sets five, "PUT segments" on a leader
/// between two parallel lines among them, so the default render is the wide one.
#[test]
fn test_the_titles_bet_counts_labels_with_no_seat_on_their_line() {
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
    assert!(render(Some("tight")) != render(Some("wide")), "the two drawings are one: the bet is not put to the test");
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

/// Two nodes a straight arrow joins stand on one middle when each can give way a little
/// (docs section 424): the CDN stood 22 px right of the API Gateway above it, since
/// neither had room to go the whole way.
#[test]
fn test_two_nodes_nearly_in_one_column_meet_part_way() {
    let yaml = r#"
direction: tb
groups:
  - {id: edge, label: Edge, nodes: [db, app, orders]}
nodes:
  - {id: partner, label: Partner integrations, type: client}
  - {id: gateway, label: API Gateway, type: gateway}
  - {id: cdn, label: CDN, type: proxy}
  - {id: db, label: DB, type: client}
  - {id: app, label: Rider app, type: gateway}
  - {id: orders, label: order-service, type: proxy}
edges:
  - {from: partner, to: gateway}
  - {from: partner, to: db}
  - {from: gateway, to: cdn}
  - {from: gateway, to: db}
  - {from: gateway, to: app}
  - {from: cdn, to: db}
  - {from: db, to: orders}
"#;
    let out = std::env::temp_dir().join(format!("rdg_cli_test_near_column_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", out.to_str().unwrap(), "-t", "light", "--svg-engine", "native"], yaml);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&out).expect("output file should exist");
    let _ = std::fs::remove_file(&out);
    // A name is centred under its tile.
    let middle = |name: &str| -> f64 {
        let head = &svg[..svg.find(&format!("<tspan>{name}<")).expect("the node's name")];
        head.rsplit("<text x=\"").next().and_then(|t| t.split('"').next()).and_then(|v| v.parse().ok()).expect("a number")
    };
    let (gateway, cdn) = (middle("API Gateway"), middle("CDN"));
    assert!((gateway - cdn).abs() <= 1.0, "the API Gateway's middle is at {gateway}, the CDN's at {cdn}");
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
    let icon = head.rsplit("<use class=\"node-tech-icon\"").next().unwrap();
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

/// Renders example `name` to SVG with the native engine. The file is this call's own (the
/// process and a count): two tests render the same example, and so may another checkout's run.
fn render_example(name: &str) -> String {
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../examples/{name}/{name}.yaml"));
    let out_path = std::env::temp_dir().join(format!("rdg_cli_test_{name}_ports_{}_{call}.svg", std::process::id()));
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
/// lld's review loop sends "pass: clean" to both backends down one line that parts
/// below it: the text was written twice, once beside the shared line for each arrow.
#[test]
fn test_two_arrows_that_leave_as_one_line_say_their_label_once() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/lld.yaml");
    let out_path = std::env::temp_dir().join("rdg_cli_test_lld_label_once.svg");
    let out = Command::new(bin()).args(["-i", file.to_str().unwrap(), "-o", out_path.to_str().unwrap(), "--svg-engine", "native"]).output().expect("run rdg");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let svg = std::fs::read_to_string(&out_path).unwrap();
    let _ = std::fs::remove_file(&out_path);
    assert_eq!(svg.matches(">pass: clean<").count(), 1, "the shared line says its label once");
}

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

/// A bent arrow drops a step that the compaction left needless: on ride hailing,
/// "trip-service TripUpdated trip-events" ran up from trip-service, stepped 25 px aside
/// under a box the compaction had since moved away, and ran on up the same way (five
/// bends where three do).
#[test]
fn test_a_bent_arrow_drops_a_step_between_legs_that_run_on() {
    let svg = render_example("ride_hailing_platform");
    // A tile is the last placed rect drawn before its caption (its glyph may hold rects).
    let head = &svg[..svg.find("<tspan>trip-service<").expect("the tile's caption")];
    let (x, y, w) = head
        .rsplit("<rect ")
        .map(|t| format!(" {}", t.split('>').next().unwrap()))
        .find_map(|tag| Some((attr(&tag, "x")?, attr(&tag, "y")?, attr(&tag, "width")?)))
        .expect("trip-service's tile");
    // The async (dashed) arrow that leaves the tile's top.
    let path = svg
        .split("<path d=\"")
        .skip(1)
        .find(|p| {
            let n: Vec<f64> = p.split('"').next().unwrap().split(' ').filter_map(|t| t.parse().ok()).collect();
            p.split('>').next().unwrap().contains("stroke-dasharray") && (n[1] - y).abs() < 0.5 && (x..=x + w).contains(&n[0]) && n[3] < y
        })
        .expect("the TripUpdated arrow leaves trip-service's top");
    let bends = path.split('"').next().unwrap().matches(" Q ").count();
    assert!(bends <= 3, "the arrow keeps a needless step: {bends} bends in {}", path.split('"').next().unwrap());
}

/// The label placer keeps the air between labels that the lineup's judge holds them to,
/// so a step the judge would drop is not refused over a label the placer crowded: on
/// youtube the "query" arrow kept a needless step because its label, moved onto the
/// long leg, came within 14 px of "GET".
#[test]
fn test_a_label_keeps_the_air_the_lineup_holds_labels_to() {
    let svg = render_example("youtube_architecture");
    // A logo is the last icon placed before its caption.
    let head = &svg[..svg.find("<tspan>Search Index<").expect("the logo's caption")];
    let (x, y, w) = head
        .rsplit("<use class=\"node-tech-icon\"")
        .map(|t| format!(" {}", t.split('>').next().unwrap()))
        .find_map(|tag| Some((attr(&tag, "x")?, attr(&tag, "y")?, attr(&tag, "width")?)))
        .expect("Search Index's logo");
    // The one arrow into it, from Recommendation Service, ends on its top: on the ink, which may
    // lie anywhere down to the logo's middle (docs section 419). The icons' own paths are in the
    // defs, before the canvas.
    let path = svg[svg.rfind("</defs>").unwrap()..]
        .split("<path d=\"")
        .skip(1)
        .map(|p| p.split('"').next().unwrap())
        .find(|d| {
            let n: Vec<f64> = d.split(' ').filter_map(|t| t.parse().ok()).collect();
            let (ex, ey) = (n[n.len() - 2], n[n.len() - 1]);
            (x..=x + w).contains(&ex) && (y - 8.0..=y + w / 2.0).contains(&ey) && n[1] < y
        })
        .expect("the query arrow ends on Search Index's top");
    let bends = path.matches(" Q ").count();
    assert!(bends <= 2, "the arrow keeps a needless step: {bends} bends in {path}");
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
            if (r - 20.0).abs() > 0.1 {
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

/// Every state is one shape: a taller box keeps the corners of a one-line one, in SVG and
/// draw.io (docs section 427). On tcp CLOSED (92 px) and SYN_SENT (72 px) were lozenges
/// beside LISTEN (50 px).
#[test]
fn test_a_tall_state_has_the_corners_of_a_short_one() {
    let svg = render_example("tcp_connection_states");
    let mut heights = Vec::new();
    for tag in svg.split("<rect ").skip(1).map(|t| t.split('>').next().unwrap()) {
        let (Some(w), Some(h), Some(r)) = (attr(tag, "width"), attr(tag, "height"), attr(tag, "rx")) else { continue };
        // The states are the drawing's 120 px wide boxes.
        if w == 120.0 {
            assert_eq!(r, 20.0, "a state {h} px tall has another corner radius");
            heights.push(h);
        }
    }
    heights.sort_by(f64::total_cmp);
    heights.dedup();
    assert!(heights.len() >= 2, "states of one height prove nothing: {heights:?}");

    let out_path = std::env::temp_dir().join(format!("rdg_cli_test_state_corners_{}.drawio", std::process::id()));
    let yaml = "diagram_type: state\nnodes: [{id: a, title: Idle, type: state}, {id: b, title: Busy, type: state, height: 120}]\nedges: [{from: a, to: b}]\n";
    let output = run_with_stdin(&["-o", out_path.to_str().unwrap()], yaml);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let xml = std::fs::read_to_string(&out_path).expect("drawio written");
    let _ = std::fs::remove_file(&out_path);
    // An absolute `arcSize` is a diameter.
    assert_eq!(xml.matches("rounded=1;absoluteArcSize=1;arcSize=40;").count(), 2, "{xml}");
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
            if (r - 20.0).abs() > 0.1 {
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
            let Some((_, mut rest)) = icon.split_once("/>") else { continue };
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

// -----------------------------------------------------------------------
// Charts (`diagram_type: bar`): their own pipeline, same CLI
// -----------------------------------------------------------------------

const BAR_YAML: &str = "diagram_type: bar\ntitle: Revenue\ncategories: [Q1, Q2, Q3]\nseries:\n  - {name: North, values: [4, 5, 6]}\n  - {name: South, values: [3, -1, 4]}\n";

/// Every start tag of a well-formed XML document `xml`, by name.
fn xml_tags(xml: &str) -> Vec<String> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().check_end_names = true;
    let mut tags = Vec::new();
    loop {
        match reader.read_event().expect("well-formed XML") {
            Event::Start(e) | Event::Empty(e) => tags.push(String::from_utf8_lossy(e.name().as_ref()).into_owned()),
            Event::Eof => return tags,
            _ => {}
        }
    }
}

#[test]
fn test_bar_chart_renders_to_svg_and_drawio() {
    let svg_path = std::env::temp_dir().join("rdg_cli_test_bar.svg");
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], BAR_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    // Six bars, each titled with its series, category and value.
    assert_eq!(svg.matches("<title>").count(), 6, "{svg}");
    assert!(svg.contains("<title>South · Q2: \u{2212}1</title>"));
    assert!(xml_tags(&svg).first().is_some_and(|t| t == "svg"));
    let _ = std::fs::remove_file(&svg_path);

    let drawio_path = std::env::temp_dir().join("rdg_cli_test_bar.drawio");
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], BAR_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    let tags = xml_tags(&xml);
    assert_eq!(&tags[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
    assert!(xml.contains(r#"<mxCell id="1" parent="0"/>"#) && xml.contains(r#"id="chart-1""#));
    assert!(xml.contains("absoluteArcSize=1;arcSize=8;"), "bars are rounded rects");
    let _ = std::fs::remove_file(&drawio_path);
}

#[test]
fn test_bar_chart_check_prints_valid() {
    let output = run_with_stdin(&["--check", "-o", "unused.svg"], BAR_YAML);
    assert!(output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("✓ valid: bar chart"), "stderr: {stderr}");
}

const LINE_YAML: &str = "diagram_type: line\ntitle: Latency\ncategories: [2026-01-05, 2026-01-12, 2026-01-19]\nseries:\n  - {name: p50, values: [120, null, 131]}\n  - {name: p99, values: [480, 455, 610]}\n";
const AREA_YAML: &str = "diagram_type: area\nstack: stacked\ncategories: [2024-01, 2024-02, 2024-03]\nseries:\n  - {name: EMEA, values: [3, 4, 5]}\n  - {name: APAC, values: [2, 3, 3]}\n";

#[test]
fn test_line_and_area_charts_render_to_svg_and_drawio() {
    for (kind, yaml) in [("line", LINE_YAML), ("area", AREA_YAML)] {
        let svg_path = std::env::temp_dir().join(format!("rdg_cli_test_{kind}.svg"));
        let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], yaml);
        assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
        let svg = std::fs::read_to_string(&svg_path).expect("svg written");
        assert!(xml_tags(&svg).first().is_some_and(|t| t == "svg"));
        let drawio_path = std::env::temp_dir().join(format!("rdg_cli_test_{kind}.drawio"));
        let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], yaml);
        assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
        let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
        assert_eq!(&xml_tags(&xml)[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
        if kind == "line" {
            // The null leaves p50 two lone points (markers, no line): one polyline (p99),
            // three p99 markers and two p50 ones.
            assert_eq!(svg.matches("<polyline").count(), 1, "{svg}");
            assert_eq!(svg.matches("<circle").count(), 5, "{svg}");
            assert!(svg.contains("<title>p50 · 2026-01-19: 131</title>"));
            assert!(xml.contains("endArrow=none;startArrow=none;") && xml.contains("rounded=0;"), "lines are free polyline edges");
        } else {
            assert!(svg.contains("Mar") && svg.contains("2024"), "a time axis: {svg}");
            assert_eq!(xml.matches("shape=stencil(").count(), 2, "each band an editable stencil shape");
        }
        let _ = std::fs::remove_file(&svg_path);
        let _ = std::fs::remove_file(&drawio_path);
        let output = run_with_stdin(&["--check", "-o", "unused.svg"], yaml);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success() && stderr.contains(&format!("✓ valid: {kind} chart")), "stderr: {stderr}");
    }
}

#[test]
fn test_bar_chart_error_names_its_field_path() {
    let yaml = "diagram_type: bar\ncategories: [A, B]\nseries:\n  - {name: a, values: [1, 2]}\n  - {name: b, values: [1]}\n";
    let output = run_with_stdin(&["-o", "unused.svg"], yaml);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("series[1].values"), "stderr: {stderr}");
}

// -----------------------------------------------------------------------
// Pie and donut charts
// -----------------------------------------------------------------------

const DONUT_YAML: &str = "diagram_type: donut\ntitle: Spend\ndata: {Compute: 48, Storage: 21, Network: 12, Support: 6, Licences: 4}\ncenter_label: per month\n";

#[test]
fn test_donut_chart_renders_to_svg_and_drawio() {
    let svg_path = std::env::temp_dir().join(format!("rdg_cli_test_donut_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], DONUT_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    // Five slices, each titled with its value and percent; the total in the hole.
    assert_eq!(svg.matches("<title>").count(), 5, "{svg}");
    assert!(svg.contains("<title>Compute: 48 (53%)</title>"), "{svg}");
    assert!(svg.contains(">91</text>") && svg.contains(">per month</text>"));
    assert!(xml_tags(&svg).first().is_some_and(|t| t == "svg"));
    let _ = std::fs::remove_file(&svg_path);

    let drawio_path = std::env::temp_dir().join(format!("rdg_cli_test_donut_{}.drawio", std::process::id()));
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], DONUT_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    assert_eq!(&xml_tags(&xml)[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
    assert_eq!(xml.matches("shape=mxgraph.basic.partConcEllipse;").count(), 5, "slices are draw.io's own ring shapes");
    assert!(xml.contains("startAngle=0;endAngle=0.5275;arcWidth=0.4;"), "{xml}");
    let _ = std::fs::remove_file(&drawio_path);

    let output = run_with_stdin(&["--check", "-o", "unused.svg"], "diagram_type: pie\ndata: {a: 3, b: 1}\n");
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("✓ valid: pie chart"));
}

#[test]
fn test_pie_chart_error_names_its_field_path() {
    let output = run_with_stdin(&["-o", "unused.svg"], "diagram_type: pie\ndata: {a: 3, b: -1}\n");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("data.b"), "stderr: {stderr}");
}

// -----------------------------------------------------------------------
// Mindmaps
// -----------------------------------------------------------------------

const MINDMAP_YAML: &str = "diagram_type: mindmap\ntitle: Launch\nroot:\n  label: Launch plan\n  children:\n    - {label: Marketing, children: [Blog post, Launch video]}\n    - {label: Engineering, children: [Load test]}\n    - Support\n";

#[test]
fn test_mindmap_renders_to_svg_and_drawio() {
    let svg_path = std::env::temp_dir().join(format!("rdg_cli_test_mindmap_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], MINDMAP_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    assert!(xml_tags(&svg).first().is_some_and(|t| t == "svg"));
    // Six branches (three first-level, three deeper) drawn as curves, every topic's text present.
    assert_eq!(svg.matches(r#"fill="none" stroke="#).count(), 6, "{svg}");
    for label in ["Launch plan", "Marketing", "Blog post", "Load test", "Support"] {
        assert!(svg.contains(&format!(">{label}</text>")), "{label}");
    }
    let _ = std::fs::remove_file(&svg_path);

    let drawio_path = std::env::temp_dir().join(format!("rdg_cli_test_mindmap_{}.drawio", std::process::id()));
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], MINDMAP_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    assert_eq!(&xml_tags(&xml)[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
    // Branches are curved edges attached to the topics' cells; topics are one cell each.
    assert_eq!(xml.matches("curved=1;").count(), 6);
    assert_eq!(xml.matches(r#" source="chart-"#).count(), 6);
    assert!(xml.contains("shape=partialRectangle;top=0;left=0;right=0;bottom=1;"), "deeper topics stand on an underline");
    assert!(xml.contains(r#"value="Blog post""#));
    let _ = std::fs::remove_file(&drawio_path);
}

#[test]
fn test_mindmap_check_prints_valid() {
    let output = run_with_stdin(&["--check", "-o", "unused.svg"], MINDMAP_YAML);
    assert!(output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("✓ valid: mindmap chart"), "stderr: {stderr}");
}

// -----------------------------------------------------------------------
// Gantt charts and timelines
// -----------------------------------------------------------------------

const GANTT_YAML: &str = "diagram_type: gantt\ntitle: Plan\ntoday: 2026-03-10\nsections:\n  - name: Build\n    tasks:\n      - {id: api, label: API, start: 2026-03-02, duration: 1w}\n      - {id: ui, label: UI, after: api, duration: 5d, progress: 50}\n      - {label: Beta, after: [api, ui], milestone: true}\n";

#[test]
fn test_gantt_chart_renders_to_svg_and_drawio() {
    let svg_path = std::env::temp_dir().join(format!("rdg_cli_test_gantt_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], GANTT_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    assert!(xml_tags(&svg).first().is_some_and(|t| t == "svg"));
    assert!(svg.contains("<title>API · Mar 2, 2026, 7d</title>"), "{svg}");
    assert!(svg.contains(">Today</text>") && svg.contains("<polygon"), "a today line and a milestone diamond: {svg}");
    let _ = std::fs::remove_file(&svg_path);

    let drawio_path = std::env::temp_dir().join(format!("rdg_cli_test_gantt_{}.drawio", std::process::id()));
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], GANTT_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    assert_eq!(&xml_tags(&xml)[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
    assert_eq!(xml.matches("rhombus;").count(), 1, "the milestone is a rhombus");
    // Three dependencies, each a real edge between two cells.
    assert_eq!(xml.matches("edgeStyle=orthogonalEdgeStyle;").count(), 3, "{xml}");
    assert_eq!(xml.matches(" edge=\"1\" parent=\"1\" source=\"chart-").count(), 3, "{xml}");
    let _ = std::fs::remove_file(&drawio_path);

    let output = run_with_stdin(&["--check", "-o", "unused.svg"], GANTT_YAML);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("✓ valid: gantt chart"));
}

#[test]
fn test_gantt_chart_errors_name_the_cycle_and_the_unknown_id() {
    let cycle = "diagram_type: gantt\ntasks:\n  - {id: a, label: A, after: b, duration: 1d}\n  - {id: b, label: B, after: a, duration: 1d}\n";
    let output = run_with_stdin(&["-o", "unused.svg"], cycle);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("a dependency cycle: a → b → a"), "stderr: {stderr}");
    let unknown = "diagram_type: gantt\ntasks:\n  - {id: spec, label: Spec, start: 2026-03-02, duration: 1d}\n  - {label: Build, after: spek, duration: 1d}\n";
    let stderr = String::from_utf8_lossy(&run_with_stdin(&["-o", "unused.svg"], unknown).stderr).to_string();
    assert!(stderr.contains("tasks[1].after") && stderr.contains("did you mean `spec`?"), "stderr: {stderr}");
}

const TIMELINE_YAML: &str = "diagram_type: timeline\ntitle: History\nevents:\n  - {date: 2019-06, label: First commit, section: Code}\n  - {date: 2021-03-14, label: v1.0, detail: after a long beta, section: Releases}\n  - {date: 2022-01, end: 2022-09, label: Rewrite, section: Code}\n";

#[test]
fn test_timeline_renders_to_svg_and_drawio_across_and_down() {
    for direction in ["horizontal", "vertical"] {
        let yaml = format!("{TIMELINE_YAML}direction: {direction}\n");
        let svg_path = std::env::temp_dir().join(format!("rdg_cli_test_timeline_{direction}_{}.svg", std::process::id()));
        let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], &yaml);
        assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
        let svg = std::fs::read_to_string(&svg_path).expect("svg written");
        assert!(xml_tags(&svg).first().is_some_and(|t| t == "svg"));
        assert!(svg.contains("<title>Rewrite · Jan – Sep 2022</title>"), "{svg}");
        assert!(svg.contains(">Releases</text>"), "two sections: a legend: {svg}");
        let _ = std::fs::remove_file(&svg_path);

        let drawio_path = std::env::temp_dir().join(format!("rdg_cli_test_timeline_{direction}_{}.drawio", std::process::id()));
        let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], &yaml);
        assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
        let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
        assert_eq!(&xml_tags(&xml)[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
        assert_eq!(xml.matches("ellipse;").count(), 2, "two dots: {xml}");
        let _ = std::fs::remove_file(&drawio_path);

        let output = run_with_stdin(&["--check", "-o", "unused.svg"], &yaml);
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("✓ valid: timeline chart"));
    }
}

// -----------------------------------------------------------------------
// Sankey
// -----------------------------------------------------------------------

const SANKEY_YAML: &str = "diagram_type: sankey\ntitle: Funnel\nunits: users\nlinks:\n  - {from: Visits, to: Signup, value: 1200}\n  - {from: Visits, to: Bounced, value: 3800}\n  - {from: Signup, to: Paid, value: 300}\n";

#[test]
fn test_sankey_renders_to_svg_and_drawio() {
    let svg_path = std::env::temp_dir().join(format!("rdg_cli_test_sankey_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], SANKEY_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    assert!(xml_tags(&svg).first().is_some_and(|t| t == "svg"));
    // Three bands as filled ribbons (two cubic edges each), each node named with its value.
    assert_eq!(svg.matches("<title>").count(), 3 + 4, "{svg}");
    let bands: Vec<&str> = svg.lines().filter(|l| l.contains(r#"fill-opacity="0.35""#)).collect();
    assert_eq!(bands.len(), 3);
    assert!(bands.iter().all(|b| b.matches('C').count() == 2 && b.contains('Z')), "{bands:?}");
    for label in ["Visits 5,000 users", "Signup 1,200 users", "Paid 300 users"] {
        assert!(svg.contains(&format!(">{label}</text>")), "{label}");
    }
    let _ = std::fs::remove_file(&svg_path);

    let drawio_path = std::env::temp_dir().join(format!("rdg_cli_test_sankey_{}.drawio", std::process::id()));
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], SANKEY_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    assert_eq!(&xml_tags(&xml)[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
    // Bands are stencil shapes at the theme's opacity; nodes are plain rect vertices.
    assert_eq!(xml.matches("shape=stencil(").count(), 3);
    assert_eq!(xml.matches("fillOpacity=35;").count(), 3);
    assert_eq!(xml.matches(r##"style="rounded=0;fillColor=#"##).count(), 4);
    let _ = std::fs::remove_file(&drawio_path);
}

// -----------------------------------------------------------------------
// Heatmaps
// -----------------------------------------------------------------------

const HEATMAP_YAML: &str = "diagram_type: heatmap\ntitle: Deploys\nrows: [Mon, Tue, Wed]\ncolumns: [\"00\", \"06\", \"12\"]\nvalues: [[1, 5, 30], [0, null, 41], [2, 6, 12]]\nlegend_title: Deploys\n";

#[test]
fn test_heatmap_renders_to_svg_and_drawio() {
    let svg_path = std::env::temp_dir().join(format!("rdg_cli_test_heatmap_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], HEATMAP_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    assert!(xml_tags(&svg).first().is_some_and(|t| t == "svg"));
    // Eight filled cells titled with their place and value, one empty outlined cell, a gradient legend.
    assert_eq!(svg.matches("<title>").count(), 9, "{svg}");
    assert!(svg.contains("<title>Tue · 06: no data</title>") && svg.contains("<title>Wed · 12: 12</title>"));
    assert!(svg.contains("<linearGradient id=\"ramp-0\"") && svg.contains("fill=\"url(#ramp-0)\""));
    assert!(svg.contains(">41</text>") && svg.contains(">No data</text>"));
    let _ = std::fs::remove_file(&svg_path);

    let drawio_path = std::env::temp_dir().join(format!("rdg_cli_test_heatmap_{}.drawio", std::process::id()));
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], HEATMAP_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    assert_eq!(&xml_tags(&xml)[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
    // Every cell, the empty ones too, is a plain rectangle; the legend is draw.io gradients.
    assert!(!xml.contains("shape=stencil"), "no stencils");
    assert_eq!(xml.matches("rounded=0;fillColor=none;html=1;strokeColor=").count(), 2, "the empty cell and its legend key");
    assert_eq!(xml.matches("gradientDirection=east;").count(), 6, "one piece per interval of the 7-stop ramp");
    let _ = std::fs::remove_file(&drawio_path);
}

#[test]
fn test_sankey_cycle_is_rejected_with_its_path() {
    let output = run_with_stdin(&["--check", "-o", "unused.svg"], "diagram_type: sankey\nlinks: [{from: A, to: B, value: 1}, {from: B, to: A, value: 1}]\n");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("A → B → A"), "stderr: {stderr}");
    let output = run_with_stdin(&["--check", "-o", "unused.svg"], SANKEY_YAML);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("✓ valid: sankey chart"));
}

#[test]
fn test_heatmap_check_prints_valid_and_a_ragged_matrix_fails() {
    let output = run_with_stdin(&["--check", "-o", "unused.svg"], HEATMAP_YAML);
    assert!(output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("✓ valid: heatmap chart"), "stderr: {stderr}");
    let ragged = HEATMAP_YAML.replace("[2, 6, 12]", "[2, 6]");
    let output = run_with_stdin(&["--check", "-o", "unused.svg"], &ragged);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("values[2]"), "stderr: {stderr}");
}

// -----------------------------------------------------------------------
// Treemaps
// -----------------------------------------------------------------------

const TREEMAP_YAML: &str = "diagram_type: treemap\ntitle: Spend\nunits: $K\nitems:\n  - {label: Compute, children: [{label: EC2, value: 40}, {label: Lambda, value: 8}]}\n  - {label: Storage, children: [{label: S3, value: 14}, {label: EBS, value: 7}]}\n  - {label: Network, value: 9}\n";

#[test]
fn test_treemap_renders_to_svg_and_drawio() {
    let svg_path = std::env::temp_dir().join(format!("rdg_cli_test_treemap_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], TREEMAP_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    assert!(xml_tags(&svg).first().is_some_and(|t| t == "svg"));
    // Two headers and five leaves, each titled with its path and value.
    assert_eq!(svg.matches("<title>").count(), 7, "{svg}");
    assert!(svg.contains("<title>Compute: 48 $K</title>") && svg.contains("<title>Compute › EC2: 40 $K</title>"));
    assert!(svg.contains(">EC2</text>") && svg.contains(">40 $K</text>"));
    let _ = std::fs::remove_file(&svg_path);

    let drawio_path = std::env::temp_dir().join(format!("rdg_cli_test_treemap_{}.drawio", std::process::id()));
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], TREEMAP_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    assert_eq!(&xml_tags(&xml)[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
    // Every cell is one rect vertex with its text as its own label, editable in place,
    // and its path and value as its hover tooltip.
    assert!(!xml.contains("shape=stencil"), "no stencils");
    assert!(xml.contains(r#"label="EC2&lt;br&gt;40 $K" tooltip="Compute › EC2: 40 $K">"#), "{xml}");
    assert!(xml.contains(r#"label="Compute" tooltip="Compute: 48 $K">"#) && xml.contains(r#"<mxCell style="rounded=0;fillColor=#257de0;"#), "{xml}");
    let _ = std::fs::remove_file(&drawio_path);
}

#[test]
fn test_treemap_check_prints_valid_and_a_sum_mismatch_fails() {
    let output = run_with_stdin(&["--check", "-o", "unused.svg"], TREEMAP_YAML);
    assert!(output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("✓ valid: treemap chart"), "stderr: {stderr}");
    let wrong = TREEMAP_YAML.replace("{label: Storage, children", "{label: Storage, value: 20, children");
    let output = run_with_stdin(&["--check", "-o", "unused.svg"], &wrong);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("items[1].value") && stderr.contains("20") && stderr.contains("21"), "stderr: {stderr}");
}

const SCATTER_YAML: &str = "diagram_type: scatter\ntitle: Latency\nx: {title: p50 (ms), log: true}\nseries:\n  - name: Web\n    points: [{x: 42, y: 0.3, label: checkout}, {x: 120, y: 1.8, label: search}]\n  - name: Batch\n    points: [[300, 0.1], [450, 0.4]]\n";

#[test]
fn test_scatter_chart_renders_to_svg_and_drawio() {
    let svg_path = std::env::temp_dir().join("rdg_cli_test_scatter.svg");
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], SCATTER_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    // Four points, translucent, each titled with its series, label and coordinates; Web's
    // are dots and Batch's squares, and each legend swatch is its series' marker.
    assert_eq!((svg.matches("<circle").count(), svg.matches("<polygon").count()), (3, 3), "{svg}");
    assert!(svg.contains("<title>Web: checkout: (42, 0.3)</title>"), "{svg}");
    assert!(svg.contains("fill-opacity=\"0.85\""));
    assert!(xml_tags(&svg).first().is_some_and(|t| t == "svg"));
    let _ = std::fs::remove_file(&svg_path);

    let drawio_path = std::env::temp_dir().join("rdg_cli_test_scatter.drawio");
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], SCATTER_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    assert_eq!(&xml_tags(&xml)[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
    assert_eq!((xml.matches("ellipse;").count(), xml.matches("rounded=0;html=1;").count()), (3, 3), "points are editable ellipses and squares");
    assert!(xml.contains("fillOpacity=85.1;"));
    let _ = std::fs::remove_file(&drawio_path);

    let output = run_with_stdin(&["--check", "-o", "unused.svg"], SCATTER_YAML);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("✓ valid: scatter chart"));
}

#[test]
fn test_quadrant_chart_renders_and_rejects_a_point_off_the_square() {
    let yaml = "diagram_type: quadrant\nx: {title: Effort, low: Low, high: High}\ny: {title: Impact}\nquadrants: {top_left: Quick wins}\npoints:\n  - {label: SSO, x: 0.25, y: 0.8}\n  - {label: Billing, x: 0.9, y: 0.65}\n";
    let svg_path = std::env::temp_dir().join("rdg_cli_test_quadrant.svg");
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], yaml);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    assert!(svg.contains(">Quick wins<") && svg.contains(">SSO<") && svg.contains(">Billing<"));
    let _ = std::fs::remove_file(&svg_path);
    let drawio_path = std::env::temp_dir().join("rdg_cli_test_quadrant.drawio");
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], yaml);
    assert!(output.status.success());
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    assert!(xml_tags(&xml).iter().filter(|t| *t == "mxCell").count() > 10);
    let _ = std::fs::remove_file(&drawio_path);
    let output = run_with_stdin(&["--check", "-o", "unused.svg"], yaml);
    assert!(String::from_utf8_lossy(&output.stderr).contains("✓ valid: quadrant chart"));

    let bad = yaml.replace("x: 0.9", "x: 1.4");
    let output = run_with_stdin(&["-o", "unused.svg"], &bad);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("points[1].x"), "stderr: {stderr}");
}

// -----------------------------------------------------------------------
// Trees and org charts
// -----------------------------------------------------------------------

const ORGCHART_YAML: &str = "diagram_type: orgchart\ntitle: Team\nbranch_colors: true\npeople:\n  - {id: ceo, label: CEO, detail: Ada Byron}\n  - {id: cto, label: CTO, detail: Grace Hopper, parent: ceo}\n  - {label: CFO, parent: ceo}\n  - {label: Backend, parent: cto}\n  - {label: Frontend, parent: cto}\n";

#[test]
fn test_tree_renders_to_svg_and_drawio_and_names_a_broken_entry() {
    let svg_path = std::env::temp_dir().join(format!("rdg_cli_test_tree_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], ORGCHART_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    assert!(xml_tags(&svg).first().is_some_and(|t| t == "svg"));
    // Four connectors in two families, each family one path of square elbows with no
    // heads (each stretch drawn once); every card's text present.
    assert_eq!(svg.matches(r##"fill="none" stroke="#9aa3b2""##).count(), 2, "{svg}");
    assert!(svg.contains(r#"<path d="M142 175V157H266V175M204 139V157""#), "{svg}");
    for label in [">CEO<", ">Ada Byron<", ">CTO<", ">Frontend<"] {
        assert!(svg.contains(label), "{label}");
    }
    let _ = std::fs::remove_file(&svg_path);

    let drawio_path = std::env::temp_dir().join(format!("rdg_cli_test_tree_{}.drawio", std::process::id()));
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], ORGCHART_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    assert_eq!(&xml_tags(&xml)[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
    // Every connector a real orthogonal edge attached to its two cards.
    assert_eq!(xml.matches("edgeStyle=orthogonalEdgeStyle;").count(), 4, "{xml}");
    assert_eq!(xml.matches(" edge=\"1\" parent=\"1\" source=\"chart-").count(), 4, "{xml}");
    assert!(xml.contains("endArrow=none;"));
    assert!(xml.contains(r#"value="CEO&lt;br&gt;&lt;span"#), "the card is one cell, its detail in it");
    let _ = std::fs::remove_file(&drawio_path);

    let output = run_with_stdin(&["--check", "-o", "unused.svg"], ORGCHART_YAML);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("✓ valid: orgchart chart"), "stderr: {}", String::from_utf8_lossy(&output.stderr));

    let bad = ORGCHART_YAML.replace("{label: CFO, parent: ceo}", "{label: CFO, parent: cfo}");
    let output = run_with_stdin(&["--check", "-o", "unused.svg"], &bad);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("people[2].parent"), "stderr: {stderr}");
}

#[test]
fn test_gitgraph_chart_renders_and_rejects_a_merge_of_an_unknown_branch() {
    let yaml = "diagram_type: gitgraph\ncommits:\n  - {branch: main, message: Init, tag: v1.0}\n  - {branch: feature/login, message: Add login form}\n  - {branch: main, message: Fix typo}\n  - {merge: feature/login, into: main, tag: v1.1}\n";
    let svg_path = std::env::temp_dir().join("rdg_cli_test_gitgraph.svg");
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], yaml);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    assert!(svg.contains(">feature/login<") && svg.contains(">v1.1<") && svg.contains(">Add login form<"));
    let _ = std::fs::remove_file(&svg_path);
    let drawio_path = std::env::temp_dir().join("rdg_cli_test_gitgraph.drawio");
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], yaml);
    assert!(output.status.success());
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    // Every connector is an edge attached at both ends.
    let edges = xml.matches("edge=\"1\"").count();
    assert_eq!(edges, 4, "{xml}");
    assert_eq!(xml.matches(" source=\"").count(), edges);
    assert_eq!(xml.matches(" target=\"").count(), edges);
    let _ = std::fs::remove_file(&drawio_path);
    let output = run_with_stdin(&["--check", "-o", "unused.svg"], yaml);
    assert!(String::from_utf8_lossy(&output.stderr).contains("✓ valid: gitgraph chart"));

    let bad = yaml.replace("merge: feature/login", "merge: feature/logn");
    let output = run_with_stdin(&["-o", "unused.svg"], &bad);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("commits[3].merge") && stderr.contains("feature/login"), "stderr: {stderr}");
}

#[test]
fn test_venn_renders_circles_to_svg_and_drawio_and_refuses_four_sets() {
    let yaml = "diagram_type: venn\nsets:\n  - {id: web, label: Web, size: 48200}\n  - {id: app, label: Mobile app, size: 31500}\noverlaps:\n  - {sets: [web, app], size: 12900, label: Both}\n";
    let svg_path = std::env::temp_dir().join("rdg_cli_test_venn.svg");
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], yaml);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    assert_eq!(svg.matches("<circle").count(), 4, "a fill and an outline per set");
    assert!(svg.contains(">Web<") && svg.contains(">Both<") && svg.contains(">12.9K<"));
    let _ = std::fs::remove_file(&svg_path);
    let drawio_path = std::env::temp_dir().join("rdg_cli_test_venn.drawio");
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], yaml);
    assert!(output.status.success());
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    assert_eq!(xml.matches("ellipse;").count(), 4, "fills and outlines are editable ellipses");
    assert!(xml.contains("fillOpacity="));
    let _ = std::fs::remove_file(&drawio_path);
    let output = run_with_stdin(&["--check", "-o", "unused.svg"], yaml);
    assert!(String::from_utf8_lossy(&output.stderr).contains("✓ valid: venn chart"));

    let output = run_with_stdin(&["-o", "unused.svg"], "diagram_type: venn\nsets: [a, b, c, d]\n");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("UpSet"), "stderr: {stderr}");
}

const RADAR_YAML: &str = "diagram_type: radar\ntitle: Database choice\nmax: 5\naxes: [Reads, Writes, Scaling, Ops, Ecosystem, Cost]\nseries:\n  - {name: Postgres, values: [4.5, 3.5, 2, 4.5, 5, 4]}\n  - {name: Cockroach, values: [3, 3.5, 5, 3, 2.5, 2.5]}\n";

#[test]
fn test_radar_chart_renders_to_svg_and_drawio() {
    let svg_path = std::env::temp_dir().join(format!("rdg_cli_test_radar_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], RADAR_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    assert!(xml_tags(&svg).first().is_some_and(|t| t == "svg"));
    // Two translucent polygons and a dot per value, every spoke named.
    assert_eq!(svg.matches("fill-opacity=\"0.15\"").count(), 2, "{svg}");
    assert_eq!(svg.matches("<circle").count(), 12, "{svg}");
    assert!(svg.contains("<title>Cockroach · Scaling: 5</title>") && svg.contains(">Ecosystem</text>"), "{svg}");
    let _ = std::fs::remove_file(&svg_path);

    let drawio_path = std::env::temp_dir().join(format!("rdg_cli_test_radar_{}.drawio", std::process::id()));
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], RADAR_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    assert_eq!(&xml_tags(&xml)[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
    // The polygons (and the five rings) are editable stencils, spoke names text cells.
    assert_eq!(xml.matches("shape=stencil(").count(), 7, "{xml}");
    assert_eq!(xml.matches("fillOpacity=15;").count(), 2);
    assert!(xml.contains(r#"value="Ecosystem" style="text;"#), "{xml}");
    let _ = std::fs::remove_file(&drawio_path);

    let output = run_with_stdin(&["--check", "-o", "unused.svg"], RADAR_YAML);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("✓ valid: radar chart"));
    let output = run_with_stdin(&["--check", "-o", "unused.svg"], &RADAR_YAML.replace("[4.5, 3.5, 2,", "[4.5, -3.5, 2,"));
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("series[0].values[1]") && stderr.contains("below 0"), "stderr: {stderr}");
}

// -----------------------------------------------------------------------
// Histograms, waterfalls and funnels
// -----------------------------------------------------------------------

/// Renders `yaml` to .svg and .drawio under `name`, checks both are well formed, and
/// returns their text.
fn render_both(name: &str, yaml: &str) -> (String, String) {
    let mut out = Vec::new();
    for ext in ["svg", "drawio"] {
        let path = std::env::temp_dir().join(format!("rdg_cli_test_{name}_{}.{ext}", std::process::id()));
        let output = run_with_stdin(&["-o", path.to_str().unwrap()], yaml);
        assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
        out.push(std::fs::read_to_string(&path).expect("written"));
        let _ = std::fs::remove_file(&path);
    }
    assert!(xml_tags(&out[0]).first().is_some_and(|t| t == "svg"));
    assert_eq!(&xml_tags(&out[1])[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
    (out.remove(0), out.remove(0))
}

/// `--check` on `yaml`: whether it passed, and what it printed.
fn check(yaml: &str) -> (bool, String) {
    let output = run_with_stdin(&["--check", "-o", "unused.svg"], yaml);
    (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
}

const HISTOGRAM_YAML: &str = "diagram_type: histogram\ntitle: Latency\nbin_width: 10\nx: {title: ms}\nvalues: [3, 8, 12, 14, 15, 27]\n";

#[test]
fn test_histogram_renders_bins_on_round_edges_and_refuses_rows() {
    let (svg, xml) = render_both("histogram", HISTOGRAM_YAML);
    // Three bins of 10, each titled with its edges and count.
    assert_eq!(svg.matches("<title>").count(), 3, "{svg}");
    assert!(svg.contains("<title>0\u{2013}10: 2</title>") && svg.contains("<title>20\u{2013}30: 1</title>"), "{svg}");
    assert!(svg.contains(">ms</text>") && svg.contains(">30</text>"));
    assert_eq!(xml.matches("rounded=1;").count(), 3, "{xml}");
    let (ok, stderr) = check(HISTOGRAM_YAML);
    assert!(ok && stderr.contains("✓ valid: histogram chart"), "stderr: {stderr}");
    let (ok, stderr) = check("diagram_type: histogram\nvalues: [[1, 2], [3, 4]]\n");
    assert!(!ok && stderr.contains("values"), "stderr: {stderr}");
}

const WATERFALL_YAML: &str = "diagram_type: waterfall\ntitle: Bridge\nsteps:\n  - {label: Start, value: 10, total: true}\n  - {label: Up, value: 4}\n  - {label: Down, value: -3}\n  - {label: End, total: true}\n";

#[test]
fn test_waterfall_renders_signed_steps_and_names_a_wrong_total() {
    let (svg, xml) = render_both("waterfall", WATERFALL_YAML);
    for want in ["<title>Start: 10</title>", "<title>Up: +4</title>", "<title>Down: \u{2212}3</title>", "<title>End: 11</title>", ">Increase<", ">Decrease<"] {
        assert!(svg.contains(want), "{want}: {svg}");
    }
    // Three connectors, edges with no heads, between the four bars.
    assert!(xml.matches("endArrow=none;startArrow=none;").count() >= 3, "{xml}");
    let (ok, stderr) = check(WATERFALL_YAML);
    assert!(ok && stderr.contains("✓ valid: waterfall chart"), "stderr: {stderr}");
    let (ok, stderr) = check(&WATERFALL_YAML.replace("{label: End, total: true}", "{label: End, value: 12, total: true}"));
    assert!(!ok && stderr.contains("steps[3].value") && stderr.contains("11"), "stderr: {stderr}");
}

const FUNNEL_YAML: &str = "diagram_type: funnel\ntitle: Signup\ndata: {Visited: 1000, Signed up: 250, Paid: 20}\n";

#[test]
fn test_funnel_renders_shares_and_warns_on_a_widening_stage() {
    let (svg, xml) = render_both("funnel", FUNNEL_YAML);
    for want in ["<title>Signed up: 250</title>", ">of first · of previous<", ">100%<", ">25% · 25%<", ">2.0% · 8.0%<"] {
        assert!(svg.contains(want), "{want}: {svg}");
    }
    assert!(xml.contains(r#"value="2.0% · 8.0%""#), "{xml}");
    let (ok, stderr) = check(FUNNEL_YAML);
    assert!(ok && stderr.contains("✓ valid: funnel chart"), "stderr: {stderr}");
    let (ok, stderr) = check(&FUNNEL_YAML.replace("Paid: 20", "Paid: 400"));
    assert!(ok && stderr.contains("data.Paid"), "a warning, not an error: {stderr}");
}

// -----------------------------------------------------------------------
// Kanban boards
// -----------------------------------------------------------------------

const KANBAN_YAML: &str = "diagram_type: kanban\ntitle: Sprint\ncolumns:\n  - name: To do\n    cards: [Fix login, {label: Docs, tag: docs}]\n  - name: Doing\n    wip: 1\n    cards:\n      - {label: Cache, tag: [api, web], assignee: Ana, priority: urgent}\n      - {label: Retry, priority: low}\n  - Done\n";

#[test]
fn test_kanban_renders_lanes_and_cards_and_names_a_bad_limit() {
    let svg_path = std::env::temp_dir().join(format!("rdg_cli_test_kanban_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], KANBAN_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    assert!(xml_tags(&svg).first().is_some_and(|t| t == "svg"));
    for text in [">To do<", ">Done<", ">Fix login<", ">2 / 1 over limit<", ">Urgent<", ">Ana<", ">web<"] {
        assert!(svg.contains(text), "{text}");
    }
    let _ = std::fs::remove_file(&svg_path);

    let drawio_path = std::env::temp_dir().join(format!("rdg_cli_test_kanban_{}.drawio", std::process::id()));
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], KANBAN_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    assert_eq!(&xml_tags(&xml)[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
    // A swimlane per column; each card a container inside one, so it moves with its column.
    assert_eq!(xml.matches("style=\"swimlane;").count(), 3, "{xml}");
    assert_eq!(xml.matches("style=\"container=1;").count(), 4, "{xml}");
    assert!(xml.contains(r#"value="Fix login""#));
    let _ = std::fs::remove_file(&drawio_path);

    let output = run_with_stdin(&["--check", "-o", "unused.svg"], KANBAN_YAML);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("✓ valid: kanban chart"), "stderr: {}", String::from_utf8_lossy(&output.stderr));

    let output = run_with_stdin(&["--check", "-o", "unused.svg"], &KANBAN_YAML.replace("wip: 1", "wip: 0"));
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("columns[1].wip"), "stderr: {stderr}");
}

// -----------------------------------------------------------------------
// User journeys
// -----------------------------------------------------------------------

const JOURNEY_YAML: &str = "diagram_type: journey\ntitle: Onboarding\nsections:\n  - name: Sign up\n    steps:\n      - {label: Find pricing, score: 4, actors: [Admin]}\n      - {label: Verify email, score: 2, actors: [Admin, Mailer]}\n  - name: Set up\n    steps:\n      - {label: Connect SSO, score: 1, actors: [Admin, IT]}\n";

#[test]
fn test_journey_renders_its_score_track_and_names_a_bad_score() {
    let svg_path = std::env::temp_dir().join(format!("rdg_cli_test_journey_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", svg_path.to_str().unwrap()], JOURNEY_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&svg_path).expect("svg written");
    assert!(xml_tags(&svg).first().is_some_and(|t| t == "svg"));
    assert_eq!(svg.matches("<circle").count(), 3, "a dot per step");
    assert_eq!(svg.matches("<polyline").count(), 1, "one line through the scores");
    for text in [">Sign up<", ">Set up<", ">Connect SSO<", ">Mailer<", ">IT<"] {
        assert!(svg.contains(text), "{text}");
    }
    let _ = std::fs::remove_file(&svg_path);

    let drawio_path = std::env::temp_dir().join(format!("rdg_cli_test_journey_{}.drawio", std::process::id()));
    let output = run_with_stdin(&["-o", drawio_path.to_str().unwrap()], JOURNEY_YAML);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let xml = std::fs::read_to_string(&drawio_path).expect("drawio written");
    assert_eq!(&xml_tags(&xml)[..4], ["mxfile", "diagram", "mxGraphModel", "root"]);
    assert_eq!(xml.matches("style=\"container=1;").count(), 3, "a step card holds its chips: {xml}");
    let _ = std::fs::remove_file(&drawio_path);

    let output = run_with_stdin(&["--check", "-o", "unused.svg"], JOURNEY_YAML);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("✓ valid: journey chart"), "stderr: {}", String::from_utf8_lossy(&output.stderr));

    let output = run_with_stdin(&["--check", "-o", "unused.svg"], &JOURNEY_YAML.replace("score: 1", "score: 6"));
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("sections[1].steps[0].score") && stderr.contains("Connect SSO"), "stderr: {stderr}");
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

/// A fragment guard reads like a message label (docs section 135): it sits on a plate of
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

/// A note's kind colours follow the theme (docs section 136): every theme took one light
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

/// Each crow's-foot end states its minimum and maximum, the maximum at the table (docs
/// section 100): `zero_to_many` drew the parent's end as "zero or one" and the child's as
/// a bare crow's foot, the reverse of "a parent has zero or many children", and draw.io's
/// one-bar `ERone` showed where the SVG drew two bars.
#[test]
fn test_an_er_end_states_its_minimum_and_maximum() {
    let yaml = "diagram_type: erd\nnodes:\n  - {id: a, label: a, type: table}\n  - {id: b, label: b, type: table}\n  - {id: c, label: c, type: table}\n  - {id: d, label: d, type: table}\nedges:\n  - {from: a, to: b, edge_style: zero_to_many}\n  - {from: a, to: c, edge_style: one_to_one}\n  - {from: a, to: d, edge_style: \"1:0..1\"}\n";
    let dir = std::env::temp_dir();
    let render = |ext: &str| {
        let out = dir.join(format!("rdg_cli_test_er_ends_{}.{ext}", std::process::id()));
        let output = run_with_stdin(&["-o", out.to_str().unwrap(), "--svg-engine", "native"], yaml);
        assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
        let content = std::fs::read_to_string(&out).expect("output file should exist");
        let _ = std::fs::remove_file(&out);
        content
    };
    let drawio = render("drawio");
    let mut ends: Vec<&str> = drawio
        .split("endArrow=")
        .skip(1)
        .filter(|s| s.contains("startArrow=ERmandOne;"))
        .map(|s| s.split(';').next().unwrap())
        .collect();
    ends.sort_unstable();
    assert_eq!(ends, ["ERmandOne", "ERzeroToMany", "ERzeroToOne"], "the child ends of edges whose parent end is `||`");
    let svg = render("svg");
    for family in ["er-mand-one", "er-zero-many", "er-zero-one"] {
        assert!(svg.contains(&format!("<marker id=\"marker-{family}-")), "no {family} marker");
    }
    assert!(!svg.contains("marker-arrow"), "an ER end fell back to the flow arrowhead");
}

/// An arrow on a table's side reads as naming the row it meets, so a relationship leaves
/// the parent at its primary key and enters the child at the foreign key named for that
/// parent (docs section 107): the side ports went to the nearest free row, so `loans`
/// was entered at its title band and on a divider, and `books` left between two rows.
#[test]
fn test_a_relationship_meets_the_rows_its_keys_name() {
    let yaml = "diagram_type: erd\ndirection: LR\nnodes:\n  - {id: members, label: members, type: table, fields: [\"id UUID PK\", \"name TEXT\", \"email TEXT\"]}\n  - {id: books, label: books, type: table, fields: [\"id UUID PK\", \"title TEXT\", \"isbn TEXT\"]}\n  - {id: loans, label: loans, type: table, fields: [\"id UUID PK\", \"due_at DATE\", \"book_id UUID FK\", \"member_id UUID FK\", \"note TEXT\"]}\nedges:\n  - {from: members, to: loans, edge_style: one_to_many}\n  - {from: books, to: loans, edge_style: one_to_many}\n";
    let out = std::env::temp_dir().join(format!("rdg_cli_test_er_rows_{}.drawio", std::process::id()));
    let output = run_with_stdin(&["-o", out.to_str().unwrap()], yaml);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let drawio = std::fs::read_to_string(&out).expect("output file should exist");
    let _ = std::fs::remove_file(&out);
    let cell = |id: &str| drawio.split("<mxCell ").find(|c| c.starts_with(&format!("id=\"{id}\""))).unwrap_or_else(|| panic!("no cell {id}"));
    let height = |id: &str| attr(cell(id).split("<mxGeometry").nth(1).unwrap(), "height").unwrap();
    let tokens = rdg_layout::DesignTokens::default();
    let row = |i: usize| tokens.field_header_height() + tokens.field_compartment_pad(false) + (i as f64 + 0.5) * tokens.field_row_height();
    for (parent, fk) in [("members", 3), ("books", 2)] {
        let edge = drawio.split("<mxCell ").find(|c| c.contains("edge=\"1\"") && c.contains(&format!("source=\"{parent}\""))).unwrap_or_else(|| panic!("no edge from {parent}"));
        let style = |key: &str| edge.split(&format!("{key}=")).nth(1).and_then(|s| s.split(';').next()).and_then(|v| v.parse::<f64>().ok()).unwrap_or_else(|| panic!("{parent}: no {key}"));
        for (end, node, want, x, y) in [("leaves", parent, row(0), "exitX", "exitY"), ("enters", "loans", row(fk), "entryX", "entryY")] {
            assert!(style(x) == 0.0 || style(x) == 1.0, "{parent}'s arrow {end} {node} off its sides");
            let at = style(y) * height(node);
            assert!((at - want).abs() <= tokens.field_row_height() / 4.0, "{parent}'s arrow {end} {node} at {at:.1}, not its key row's middle {want:.1}");
        }
    }
}

/// A class card files `cb: Fn(i32)` as an attribute (its `(` comes after the colon), so
/// the divider falls before the operation, and any node type with fields (here an `enum`,
/// with its «enumeration» line) is sized for every row it draws (docs section 102).
#[test]
fn test_a_card_holds_every_row_it_lists() {
    let yaml = "diagram_type: class\nnodes:\n  - {id: shape, label: Shape, type: class, fields: [\"- cb: Fn(i32)\", \"+ origin: Point = (0, 0)\", \"+ reset()\"]}\n  - {id: status, label: Status, type: enum, fields: [PENDING, PAID, FAILED, REFUNDED]}\nedges:\n  - {from: shape, to: status}\n";
    let dir = std::env::temp_dir();
    let render = |ext: &str| {
        let out = dir.join(format!("rdg_cli_test_card_rows_{}.{ext}", std::process::id()));
        let output = run_with_stdin(&["-o", out.to_str().unwrap(), "--svg-engine", "native"], yaml);
        assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
        let content = std::fs::read_to_string(&out).expect("output file should exist");
        let _ = std::fs::remove_file(&out);
        content
    };
    let svg = render("svg");
    // A card is its box and what is drawn up to the next box.
    let card = |title: &str| svg.split("<rect ").skip(1).find(|c| c.contains(&format!(">{title}</text>"))).unwrap_or_else(|| panic!("no card {title}"));
    let rows = |card: &str| -> Vec<(String, f64)> {
        card.split("<text").skip(1).filter(|t| t.contains("monospace")).map(|t| (t.split('>').nth(1).unwrap().split('<').next().unwrap().to_string(), attr(t, "y").unwrap())).collect()
    };
    for title in ["Shape", "Status"] {
        let c = card(title);
        let tag = c.split('>').next().unwrap();
        let (top, bottom) = (attr(tag, "y").unwrap(), attr(tag, "y").unwrap() + attr(tag, "height").unwrap());
        for (text, y) in rows(c) {
            assert!(y > top && y <= bottom, "{title}: row {text} at y={y} lies outside its card {top}..{bottom}");
        }
    }
    let shape = card("Shape");
    let at = |text: &str| rows(shape).into_iter().find(|(t, _)| t == text).unwrap_or_else(|| panic!("no row {text}")).1;
    // The lines across the card: the title band's, then the compartment divider.
    let lines: Vec<f64> = shape.split("<line ").skip(1).filter_map(|l| attr(l, "y1")).collect();
    let divider = *lines.get(1).expect("Shape draws no compartment divider");
    assert!(at("- cb") < divider && at("+ origin") < divider && at("+ reset()") > divider, "the divider at {divider} does not part the attributes from the operation");
    assert!(card("Status").contains(">«enumeration»</text>"), "the enum card names no «enumeration»");
    assert!(render("drawio").contains("&amp;lt;&amp;lt;enumeration&amp;gt;&amp;gt;"), "the draw.io enum card names no «enumeration»");
}

/// One unconnected class (an enum nothing points at) left the hierarchy layered: the
/// auto layout sent any graph of several components to the spring embedder, which
/// turned a hierarchy over and brought inheritance arrows into the superclass from
/// the side (docs section 103).
#[test]
fn test_a_stray_node_keeps_the_hierarchy_layered() {
    let yaml = "diagram_type: class\nnodes:\n  - {id: animal, label: Animal, type: abstract_class, fields: [\"# name: String\", \"+ speak(): String\"]}\n  - {id: dog, label: Dog, type: class, fields: [\"+ speak(): String\"]}\n  - {id: cat, label: Cat, type: class, fields: [\"+ speak(): String\"]}\n  - {id: color, label: Color, type: enum, fields: [RED, GREEN]}\nedges:\n  - {from: dog, to: animal, edge_style: inheritance}\n  - {from: cat, to: animal, edge_style: inheritance}\n";
    let out = std::env::temp_dir().join(format!("rdg_cli_test_stray_node_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", out.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&out).expect("output file should exist");
    let _ = std::fs::remove_file(&out);
    // (top, bottom) of a card: its box and what is drawn up to the next box.
    let card = |title: &str| {
        let c = svg.split("<rect ").skip(1).find(|c| c.contains(&format!(">{title}</text>"))).unwrap_or_else(|| panic!("no card {title}"));
        let tag = c.split('>').next().unwrap();
        (attr(tag, "y").unwrap(), attr(tag, "y").unwrap() + attr(tag, "height").unwrap())
    };
    let (top, bottom) = card("Animal");
    for sub in ["Dog", "Cat"] {
        assert!(card(sub).0 > top, "the superclass Animal (y={top}) is not above {sub} (y={})", card(sub).0);
    }
    // The inheritance arrows: solid, with the hollow triangle at their head end.
    let heads: Vec<(f64, f64)> = svg
        .split("<path d=\"")
        .skip(1)
        .filter(|p| p.split('>').next().unwrap().contains("marker-uml-triangle") && !p.split('>').next().unwrap().contains("stroke-dasharray"))
        .map(|p| {
            let n: Vec<f64> = p.split('"').next().unwrap().split(' ').filter_map(|t| t.parse().ok()).collect();
            (n[n.len() - 2], n[n.len() - 1])
        })
        .collect();
    assert_eq!(heads.len(), 2, "two inheritance arrows");
    for (x, y) in heads {
        // The line ends at the hollow head's back, a head's 7 px from its tip (docs section 425).
        assert_eq!(y, bottom + 7.0, "an inheritance arrow's head at ({x}, {y}) does not enter Animal from below (its bottom is y={bottom})");
    }
}

/// Three `fault` transitions into one state, drawn as three separate arrows, each keep
/// their trigger in a state diagram: an unlabelled transition is a completion
/// transition, so a folded one would read as firing by itself. An architecture diagram
/// still says a fan of identical labels once (docs section 104).
/// One arrow from two nodes in two boxes into a third box: the bundle cannot ladder
/// "register", so its members are drawn apart, and each names what it does; "land"
/// joins one trunk, which says it once (docs section 134).
#[test]
fn test_every_arrow_of_a_list_says_what_it_does() {
    let yaml = "groups:\n  - {id: g1, label: Left, nodes: [a]}\n  - {id: g2, label: Right, nodes: [b]}\n  - {id: p, label: Platform, nodes: [hub, other]}\nnodes:\n  - {id: a, label: Alpha}\n  - {id: b, label: Beta}\n  - {id: hub, label: Hub}\n  - {id: other, label: Other}\nedges:\n  - {from: [a, b], to: hub, label: register}\n  - {from: [a, b], to: other, label: land}\n";
    let out = std::env::temp_dir().join(format!("rdg_cli_test_list_says_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", out.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&out).expect("output file should exist");
    let _ = std::fs::remove_file(&out);
    assert_eq!(svg.matches(">register</text>").count(), 2, "each arrow drawn apart names what it does");
    assert_eq!(svg.matches(">land</text>").count(), 1, "a trunk says its label once");
}

#[test]
fn test_a_state_transition_keeps_its_trigger() {
    let body = "nodes:\n  - {id: s, label: \"\", type: start}\n  - {id: a, label: Idle, type: state}\n  - {id: b, label: Active, type: state}\n  - {id: c, label: Error, type: state}\n  - {id: d, label: Stopped, type: state}\nedges:\n  - {from: s, to: a}\n  - {from: a, to: b, label: start}\n  - {from: b, to: a, label: stop}\n  - {from: b, to: c, label: fault}\n  - {from: a, to: c, label: fault}\n  - {from: d, to: c, label: fault}\n  - {from: c, to: d, label: halt}\n";
    let render = |kind: &str, ext: &str| {
        let out = std::env::temp_dir().join(format!("rdg_cli_test_state_trigger_{kind}_{}.{ext}", std::process::id()));
        let output = run_with_stdin(&["-o", out.to_str().unwrap(), "--svg-engine", "native"], &format!("diagram_type: {kind}\n{body}"));
        assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
        let content = std::fs::read_to_string(&out).expect("output file should exist");
        let _ = std::fs::remove_file(&out);
        content
    };
    assert_eq!(render("state", "svg").matches(">fault</text>").count(), 3, "every fault transition should name its trigger");
    assert_eq!(render("state", "drawio").matches("value=\"fault\"").count(), 3, "every draw.io fault transition should name its trigger");
    assert_eq!(render("architecture", "svg").matches(">fault</text>").count(), 1, "an architecture fan says its label once");
}

#[test]
fn test_an_unlabelled_marker_prints_no_caption() {
    // Every alias drawn as a marker is a marker without a caption too, whatever its case
    // (docs section 106): no id under the dot or diamond.
    let yaml = "diagram_type: state\nnodes:\n  - {id: s0, type: initial}\n  - {id: idle, label: Idle, type: state}\n  - {id: j, type: Branch}\n  - {id: busy, label: Busy, type: state}\n  - {id: done, type: final_state}\nedges:\n  - {from: s0, to: idle}\n  - {from: idle, to: j}\n  - {from: j, to: busy, label: work}\n  - {from: j, to: done, label: quit}\n  - {from: busy, to: done}\n";
    let render = |ext: &str| {
        let out = std::env::temp_dir().join(format!("rdg_cli_test_marker_caption_{}.{ext}", std::process::id()));
        let output = run_with_stdin(&["-o", out.to_str().unwrap(), "--svg-engine", "native"], yaml);
        assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
        let content = std::fs::read_to_string(&out).expect("output file should exist");
        let _ = std::fs::remove_file(&out);
        content
    };
    let (svg, drawio) = (render("svg"), render("drawio"));
    for id in ["s0", "j", "done"] {
        assert!(!svg.contains(&format!(">{id}<")), "the svg captions the marker {id}");
        assert!(!drawio.contains(&format!("value=\"{id}\"")) && !drawio.contains(&format!("&gt;{id}&lt;")), "the draw.io file captions the marker {id}");
    }
    assert!(svg.contains(">Idle<") && drawio.contains("&gt;Idle&lt;"), "states keep their names");
}

/// The opening of an icon's first path, which the SVG holds as it is in the icon's
/// document.
fn icon_mark(key: &str) -> String {
    let svg = rdg_icons::icon_document(key, rdg_icons::IconStyle::Color).expect("icon exists");
    let d = svg.split(" d=\"").nth(1).expect("icon has a path");
    d.chars().take(40).collect()
}

#[test]
fn test_a_badge_states_only_what_the_author_declared() {
    // Bank rails, a spring clean, a sweeper, a tooltip's history: ordinary words, not
    // technology (docs section 105). FastAPI in `technology` and `language: go` are stated.
    let yaml = "diagram_type: architecture\ngroups:\n  - {id: rails, label: External rails, nodes: [swift]}\n  - {id: jobs, label: Spring cleanup jobs, nodes: [sweeper, ported]}\nnodes:\n  - {id: swift, label: SWIFT, type: external}\n  - {id: sweeper, label: Phoenix sweeper, type: function}\n  - {id: ported, label: Gin reconciler, metadata: ported from Python last year}\n  - {id: api, label: Orders API, technology: FastAPI}\n  - {id: ledger, label: Ledger, language: go}\nedges:\n  - {from: api, to: swift}\n  - {from: api, to: ledger}\n  - {from: sweeper, to: ledger}\n  - {from: ported, to: ledger}\n";
    let out = std::env::temp_dir().join(format!("rdg_cli_test_badges_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", out.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&out).expect("output file should exist");
    let _ = std::fs::remove_file(&out);
    for caption in ["[Swift]", "[Ruby]", "[Java]", "[elixir]", "[Python]"] {
        assert!(!svg.contains(caption), "{caption} was guessed from a name");
    }
    for key in ["swift", "ruby", "java", "elixir"] {
        assert!(!svg.contains(&icon_mark(key)), "a {key} logo was guessed from a name");
    }
    assert_eq!(svg.matches("[Go]").count(), 1, "only the node declaring go says Go");
    assert!(svg.contains("[FastAPI]"), "the stated technology is the caption");
    assert!(svg.contains(&icon_mark("python")) && svg.contains(&icon_mark("go")), "declared badges are drawn");
}

/// The `id="…"` values a draw.io file names more than once (docs section 101).
fn repeated_cell_ids(drawio: &str) -> Vec<String> {
    let mut ids: Vec<&str> = drawio.split(" id=\"").skip(1).filter_map(|s| s.split('"').next()).collect();
    ids.sort_unstable();
    let mut repeated: Vec<String> = ids.windows(2).filter(|w| w[0] == w[1]).map(|w| w[0].to_string()).collect();
    repeated.dedup();
    repeated
}

#[test]
fn test_a_drawio_file_names_every_cell_once() {
    // A two-way pair (one of them reversed by cycle breaking) and two parallel arrows,
    // each numbered, so the step badges are drawn too.
    let yaml = "numbered: true\nnodes:\n  - {id: a, label: a}\n  - {id: b, label: b}\n  - {id: c, label: c}\nedges:\n  - {from: a, to: b, label: go}\n  - {from: b, to: a, label: back}\n  - {from: b, to: c, label: one}\n  - {from: b, to: c, label: two}\n";
    let out = std::env::temp_dir().join(format!("rdg_cli_test_cell_ids_{}.drawio", std::process::id()));
    let output = run_with_stdin(&["-o", out.to_str().unwrap()], yaml);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let drawio = std::fs::read_to_string(&out).expect("output file should exist");
    let _ = std::fs::remove_file(&out);
    assert!(drawio.contains("id=\"step_"), "the arrows should carry step badges");
    assert_eq!(repeated_cell_ids(&drawio), Vec::<String>::new(), "ids named twice");
    for id in ["e_a_b", "e_b_a", "e_b_c", "e_b_c_2"] {
        assert!(drawio.contains(&format!(" id=\"{id}\"")), "no cell {id}");
    }
}

/// Rendering every fixture again here takes minutes in a debug build, so this reads the
/// bundled outputs, which are regenerated with every change to the renderer.
#[test]
fn test_every_bundled_drawio_names_every_cell_once() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let entries = |d: &Path| -> Vec<PathBuf> { std::fs::read_dir(d).expect("read fixture dir").filter_map(|e| e.ok().map(|e| e.path())).collect() };
    let mut files: Vec<PathBuf> = ["examples", "docs"]
        .iter()
        .flat_map(|dir| entries(&root.join(dir)))
        .flat_map(|p| if p.is_dir() { entries(&p) } else { vec![p] })
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("drawio"))
        .collect();
    files.sort();
    let bad: Vec<String> = files
        .iter()
        .filter_map(|file| {
            let repeated = repeated_cell_ids(&std::fs::read_to_string(file).expect("read .drawio"));
            (!repeated.is_empty()).then(|| format!("{}: {repeated:?}", file.display()))
        })
        .collect();
    assert!(files.len() > 40, "only {} bundled .drawio files found", files.len());
    assert!(bad.is_empty(), "ids named twice:\n{}", bad.join("\n"));
}

/// A class association is a plain line, and each end states its multiplicity beside
/// the line near its own class, clear of both boxes; in draw.io each is a label cell of
/// the edge at its source or target end (docs section 113).
#[test]
fn test_an_association_draws_plain_and_its_ends_state_their_multiplicities() {
    let yaml = "diagram_type: class\nnodes:\n  - {id: customer, label: Customer, type: class, fields: [\"- name: String\"]}\n  - {id: order, label: Order, type: class, fields: [\"- total: Money\"]}\nedges:\n  - {from: customer, to: order, edge_style: association, from_label: \"1\", to_label: \"0..*\"}\n";
    let dir = std::env::temp_dir();
    let (svg_out, drawio_out) = (dir.join(format!("rdg_cli_test_assoc_{}.svg", std::process::id())), dir.join(format!("rdg_cli_test_assoc_{}.drawio", std::process::id())));
    for out in [&svg_out, &drawio_out] {
        let output = run_with_stdin(&["-o", out.to_str().unwrap(), "--svg-engine", "native"], yaml);
        assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    }
    let svg = std::fs::read_to_string(&svg_out).expect("svg written");
    let drawio = std::fs::read_to_string(&drawio_out).expect("drawio written");
    let _ = (std::fs::remove_file(&svg_out), std::fs::remove_file(&drawio_out));
    // The one edge: no marker at either end.
    let paths: Vec<&str> = svg.split("<path d=\"M ").skip(1).map(|p| p.split('>').next().unwrap()).filter(|t| t.contains("fill=\"none\"")).collect();
    assert_eq!(paths.len(), 1, "{paths:?}");
    assert!(!paths[0].contains("marker-"), "an association has no arrowhead: {}", paths[0]);
    let n: Vec<f64> = paths[0].split('"').next().unwrap().split(' ').filter_map(|t| t.parse().ok()).collect();
    let (tail, head) = ((n[0], n[1]), (n[n.len() - 2], n[n.len() - 1]));
    // (x, y, w, h) of the rect whose drawing holds `text`.
    let rect_of = |text: &str| {
        let c = svg.split("<rect ").skip(1).find(|c| c.contains(&format!(">{text}</text>"))).unwrap_or_else(|| panic!("no {text}"));
        let tag = format!(" {}", c.split('>').next().unwrap());
        (attr(&tag, "x").unwrap(), attr(&tag, "y").unwrap(), attr(&tag, "width").unwrap(), attr(&tag, "height").unwrap())
    };
    let gap = |a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)| ((a.0 - b.0 - b.2).max(b.0 - a.0 - a.2).max(0.0)).hypot((a.1 - b.1 - b.3).max(b.1 - a.1 - a.3).max(0.0));
    let to_point = |r: (f64, f64, f64, f64), p: (f64, f64)| gap(r, (p.0, p.1, 0.0, 0.0));
    let (customer, order) = (rect_of("Customer"), rect_of("Order"));
    for (text, end, other) in [("1", tail, head), ("0..*", head, tail)] {
        let r = rect_of(text);
        assert!(gap(r, customer) >= 1.0 && gap(r, order) >= 1.0, "{text} at {r:?} touches a class box");
        assert!(to_point(r, end) <= 30.0, "{text} at {r:?} stands {:.0}px from its end {end:?}", to_point(r, end));
        assert!(to_point(r, end) < to_point(r, other), "{text} at {r:?} is nearer the other end");
    }
    // draw.io: label cells of the edge at its source (x=-1) and target (x=1) ends.
    for (id, value, x) in [("e_customer_order_from", "1", "-1"), ("e_customer_order_to", "0..*", "1")] {
        let cell = drawio.split(&format!("<mxCell id=\"{id}\"")).nth(1).unwrap_or_else(|| panic!("no cell {id}"));
        let cell = cell.split("</mxCell>").next().unwrap();
        assert!(cell.contains(&format!("value=\"{value}\"")) && cell.contains("connectable=\"0\"") && cell.contains("parent=\"e_customer_order\""), "{cell}");
        assert!(cell.contains(&format!("<mxGeometry x=\"{x}\" relative=\"1\"")) && cell.contains("as=\"offset\""), "{cell}");
        let offset = cell.split("<mxPoint").nth(1).unwrap();
        let (dx, dy) = (attr(offset, "x").unwrap(), attr(offset, "y").unwrap());
        assert!(dx.hypot(dy) <= 40.0, "{id} stands ({dx}, {dy}) from its end");
    }
}

/// A class diagram's plain arrow is a navigable association: an open head, not the
/// flow's filled one (docs section 113).
#[test]
fn test_an_unstyled_class_edge_gets_an_open_head() {
    let yaml = "diagram_type: class\nnodes:\n  - {id: cart, label: Cart, type: class, fields: [\"- items: List\"]}\n  - {id: item, label: Item, type: class, fields: [\"- sku: String\"]}\nedges:\n  - {from: cart, to: item}\n";
    let out = std::env::temp_dir().join(format!("rdg_cli_test_open_head_{}.svg", std::process::id()));
    let output = run_with_stdin(&["-o", out.to_str().unwrap(), "--svg-engine", "native"], yaml);
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let svg = std::fs::read_to_string(&out).expect("output file should exist");
    let _ = std::fs::remove_file(&out);
    let edge = svg.split("<path d=\"M ").skip(1).map(|p| p.split('>').next().unwrap()).find(|t| t.contains("marker-end")).expect("an arrow with a head");
    assert!(edge.contains("marker-end=\"url(#marker-open-"), "{edge}");
}

/// No arrow runs through a group's title or within 6 px of its letters (docs section 421):
/// a title in the author's own font and size, one a lined-up arrow stops beside, and one
/// an arrow's track passes under. Each title with its drawn width.
#[test]
fn test_no_arrow_runs_through_or_along_a_groups_title() {
    let cases = [
        ("custom_style", "classic", "Core (custom look)", 138.1),
        ("multi_region_aws", "classic", "VPC 10.1.0.0/16", 80.7),
        ("ml_training_pipeline", "mono-light", "Monitoring", 66.0),
        ("observability_platform", "light", "Instrumented services", 138.6),
    ];
    for (name, theme, title, width) in cases {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../examples/{name}/{name}.yaml"));
        let out = std::env::temp_dir().join(format!("rdg_cli_test_title_{name}_{}.svg", std::process::id()));
        let run = Command::new(bin()).args(["-i", file.to_str().unwrap(), "-o", out.to_str().unwrap(), "-t", theme]).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let svg = std::fs::read_to_string(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        let attr = |tag: &str, key: &str| -> f64 { tag.split(&format!(" {key}=\"")).nth(1).unwrap().split('"').next().unwrap().parse().unwrap() };
        let text = svg.lines().find(|l| l.contains("<text") && l.contains(&format!(">{title}<"))).unwrap();
        let (x, y, size) = (attr(text, "x"), attr(text, "y"), attr(text, "font-size"));
        let (x0, y0, x1, y1) = (x - 6.0, y - 0.73 * size - 6.0, x + width + 6.0, y + 0.2 * size + 6.0);
        for d in svg.lines().filter(|l| l.contains("<path d=\"M ") && l.contains("fill=\"none\"")).map(|l| l.split("d=\"").nth(1).unwrap().split('"').next().unwrap()) {
            // An arrow's path is all M, L and Q; an icon's is not.
            if d.contains(|c: char| c.is_ascii_alphabetic() && !"MLQ".contains(c)) {
                continue;
            }
            let n: Vec<f64> = d.split_whitespace().filter_map(|t| t.parse().ok()).collect();
            for w in n.chunks_exact(2).collect::<Vec<_>>().windows(2) {
                let clear = w[0][0].max(w[1][0]) <= x0 || w[0][0].min(w[1][0]) >= x1 || w[0][1].max(w[1][1]) <= y0 || w[0][1].min(w[1][1]) >= y1;
                assert!(clear, "{name} ({theme}): {w:?} runs within 6 px of the title {title:?} at ({x}, {y})");
            }
        }
    }
}

/// `rdg <args>` with `stdin`: its exit code, stdout and stderr.
fn rdg(args: &[&str], stdin: &str) -> (i32, String, String) {
    let out = run_with_stdin(args, stdin);
    (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

#[test]
fn test_help_is_a_map_and_every_topic_it_names_opens() {
    let (code, help, _) = rdg(&["--help"], "");
    assert_eq!(code, 0);
    assert!(help.len() < 9000, "--help is {} bytes", help.len());
    for part in ["WORKFLOW", "KINDS", "KEYS", "NODE TYPES", "EDGE STYLES", "FEATURES", "REPORT", "Usage: rdg [OPTIONS] [INPUT]"] {
        assert!(help.contains(part), "--help has no {part}");
    }
    // A type drawn with a glyph of its own is one an agent must be able to find here.
    let types = help.split("NODE TYPES").nth(1).unwrap().split("EDGE STYLES").next().unwrap();
    for ty in ["user", "load_balancer", "cdn", "dns", "nat"] {
        assert!(types.split_whitespace().any(|w| w == ty), "NODE TYPES has no {ty}");
    }
    // Every `rdg --guide <topic>` the help and the pages print opens a page.
    let (_, all, _) = rdg(&["--guide", "all"], "");
    let text = format!("{help}{all}");
    let mut named: Vec<&str> = text.split("rdg --guide ").skip(1).map(|t| t.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').next().unwrap()).filter(|t| !t.is_empty()).collect();
    named.sort_unstable();
    named.dedup();
    assert!(named.len() > 5, "{named:?}");
    for name in named {
        let (code, out, err) = rdg(&["--guide", name], "");
        assert!(code == 0 && out.len() > 40, "rdg --guide {name}: {err}");
    }
    let (code, index, _) = rdg(&["--guide"], "");
    assert!(code == 0 && index.contains("gantt") && index.contains("interactive") && index.len() < 4000, "{index}");
    let (code, out, err) = rdg(&["--guide", "gant"], "");
    assert!(code == 2 && out.is_empty() && err.contains("did you mean `gantt`?"), "{err}");
    let (code, _, err) = rdg(&["--example", "nope"], "");
    assert!(code == 1 && err.contains("no example named `nope`"), "{err}");
}

#[test]
fn test_every_example_prints_yaml_that_checks_clean() {
    let (_, help, _) = rdg(&["--help"], "");
    for kind in ["minimal", "architecture", "flowchart", "sequence", "class", "erd", "state", "gantt", "pie", "tree", "layout", "interactive", "theming"] {
        let (code, yaml, err) = rdg(&["--example", kind], "");
        assert!(code == 0, "--example {kind}: {err}");
        let (code, json, _) = rdg(&["--check", "--format", "json"], &yaml);
        assert!(code == 0 && json.contains("\"errors\":[],\"warnings\":[]"), "--example {kind}: {json}");
    }
    // The YAML in --help is the minimal example.
    let (_, minimal, _) = rdg(&["--example", "minimal"], "");
    assert!(help.contains(minimal.lines().next().unwrap()));
}

#[test]
fn test_the_json_report_names_the_kind_and_the_key_to_fix() {
    let json = |yaml: &str| rdg(&["--check", "--format", "json"], yaml);
    let (code, out, _) = json("nodes: [{id: a, type: start}, {id: b, type: end}]\nedges: [{from: a, to: b}]\n");
    assert!(code == 0 && out.starts_with("{\"ok\":true,\"diagram_type\":\"flowchart\",\"output\":null,"), "{out}");
    let (_, out, _) = json("diagram_type: er\nnodes: [{id: a, fields: ['id: int [PK]']}, {id: b, fields: ['a_id: int [FK]']}]\nedges: [{from: a, to: b, edge_style: one_to_many}]\n");
    assert!(out.contains("\"diagram_type\":\"erd\""), "{out}");
    let (_, out, _) = json("diagram_type: donut\ndata: {a: 1, b: 2}\n");
    assert!(out.contains("\"ok\":true,\"diagram_type\":\"donut\""), "{out}");
    // A key in the wrong place: one error, with where the key belongs.
    let (code, out, err) = json("rank: 1\nnodes: [{id: a}]\n");
    assert_eq!(code, 1);
    assert!(out.contains("\"ok\":false,\"diagram_type\":null") && out.contains("\"errors\":[{\"path\":null,\"message\":\"unknown field `rank`\",\"hint\":\"`rank` is a key of a node or of a group, not of the top level\"}]"), "{out}");
    assert!(err.is_empty(), "{err}");
    // A chart under a misspelt kind: the kind is the error, not the chart's keys.
    let (code, out, _) = json("diagram_type: bar_chart\ncategories: [a]\nseries: [{name: s, values: [1]}]\n");
    assert!(code == 1 && out.contains("\"errors\":[{\"path\":\"diagram_type\",\"message\":\"unknown diagram_type `bar_chart`\",\"hint\":\"did you mean `bar`?\"}]"), "{out}");
    // A diagram under one: drawn, with a warning.
    let (code, out, _) = json("diagram_type: flowchartt\nnodes: [{id: a}, {id: b}]\nedges: [{from: a, to: b}]\n");
    assert!(code == 0 && out.contains("\"warnings\":[{\"path\":\"diagram_type\",\"message\":\"unknown diagram_type `flowchartt`: read as architecture\",\"hint\":\"did you mean `flowchart`?\"}]"), "{out}");
    // The hint gives the kind's own name, whichever alias the word came nearest to.
    for (word, hint) in [
        ("flowchat", "did you mean `flowchart`?"),
        ("flw", "did you mean `flowchart`?"),
        ("architecure", "did you mean `architecture`?"),
        ("arcch", "did you mean `architecture`?"),
        ("sequnce", "did you mean `sequence`?"),
        ("er_diagram", "did you mean `erd`?"),
        ("databse", "did you mean `erd` (also written `database`)?"),
        ("proces", "did you mean `flowchart` (also written `process`)?"),
        ("state_machin", "did you mean `state`?"),
        ("colum", "did you mean `column`?"),
    ] {
        let (_, out, _) = json(&format!("diagram_type: {word}\nnodes: [{{id: a}}, {{id: b}}]\nedges: [{{from: a, to: b}}]\n"));
        assert!(out.contains(&format!("\"message\":\"unknown diagram_type `{word}`: read as architecture\",\"hint\":\"{hint}\"")), "{word}: {out}");
    }
    // A chart's own keys.
    let (code, out, _) = json("diagram_type: bar\ncategories: [a]\nseries: [{name: s, values: [1]}]\nstacked: true\n");
    assert!(code == 1 && out.contains("\"message\":\"unknown field `stacked` (line 4 column 1)\",\"hint\":\"did you mean `stack`?\""), "{out}");
    // Text mode: one line per problem, then the verdict.
    let (code, _, err) = rdg(&["--check"], "rank: 1\nnodes: [{id: a}]\n");
    assert_eq!(code, 1);
    assert_eq!(err.lines().count(), 2, "{err}");
    assert!(err.starts_with("error: unknown field `rank` — `rank` is a key of a node or of a group, not of the top level\nError: the YAML does not match the rdg schema"), "{err}");
    let (_, _, err) = rdg(&["--check"], "nodes: [{id: a}, {id: b}]\nedges: [{from: a, to: b}, {from: b, to: a}]\n");
    assert!(err.contains("— expected for a loop") && err.contains("✓ valid: architecture, 2 node(s), 2 edge(s), 0 group(s), 1 warning(s)"), "{err}");
}

#[test]
fn test_a_chart_that_does_not_scan_is_told_the_yaml_error_not_a_diagrams_keys() {
    // `"\$"` is an escape YAML does not have. The kind cannot be read from a document
    // that does not scan, so the error must be the YAML one, not the first chart key.
    let chart = "diagram_type: bar\ncategories: [a, b]\ny: {format: \"\\$~s\"}\nseries: [{name: s, values: [1, 2]}]\n";
    let (code, out, _) = rdg(&["--check", "--format", "json"], chart);
    assert_eq!(code, 1);
    assert!(out.contains("\"message\":\"found unknown escape character at line 3 column 14, while parsing a quoted scalar (line 3 column 13)\",\"hint\":\"inside \\\"…\\\" a backslash starts an escape"), "{out}");
    assert!(!out.contains("unknown field"), "{out}");
    let (_, _, err) = rdg(&["--check"], chart);
    assert_eq!(err.lines().count(), 2, "{err}");
    assert!(err.ends_with("Error: the YAML does not parse (nothing was written)\n"), "{err}");
    // A diagram with the same slip reads the same; one with a wrong key keeps its error.
    let (_, out, _) = rdg(&["--check", "--format", "json"], "nodes:\n  - {id: a, title: \"\\$x\"}\n");
    assert!(out.contains("found unknown escape character") && out.contains("single quotes"), "{out}");
    let (_, _, err) = rdg(&["--check"], "rank: 1\nnodes: [{id: a}]\n");
    assert!(err.contains("unknown field `rank`") && err.contains("does not match the rdg schema"), "{err}");
}

#[test]
fn test_the_cycle_warning_names_the_arrow_it_reversed() {
    // The retry is the arrow that returns; a second loop adds its own.
    let yaml = "nodes: [{id: build}, {id: test}, {id: fix}, {id: ship}]\nedges:\n  - {from: build, to: test}\n  - {from: test, to: fix}\n  - {from: fix, to: build, label: \"retry\\nonce\"}\n  - {from: test, to: ship}\n";
    let (code, out, _) = rdg(&["--check", "--format", "json"], yaml);
    assert_eq!(code, 0);
    assert!(out.contains("\"message\":\"cycles in the graph were broken automatically: `fix` → `build` (\\\"retry once\\\") points against the flow\",\"hint\":\"expected for a loop"), "{out}");
    let (_, out, _) = rdg(&["--check", "--format", "json"], &format!("{yaml}  - {{from: ship, to: test}}\n"));
    assert!(out.contains("broken automatically: `fix` → `build` (\\\"retry once\\\"), `ship` → `test` point against the flow"), "{out}");
    // An inheritance arrow is stored parent to child: it is still named as written.
    let (_, out, _) = rdg(&["--check", "--format", "json"], "diagram_type: class\nnodes: [{id: a, type: class}, {id: b, type: class}]\nedges: [{from: a, to: b, edge_style: inheritance}, {from: b, to: a, edge_style: inheritance}]\n");
    assert!(out.contains("broken automatically: `a` → `b` points") || out.contains("broken automatically: `b` → `a` points"), "{out}");
    // An arrow from a node to itself reverses nothing: no warning.
    let (_, out, _) = rdg(&["--check", "--format", "json"], "nodes: [{id: a}, {id: b}]\nedges: [{from: a, to: b}, {from: b, to: b, label: retry}]\n");
    assert!(out.contains("\"warnings\":[]"), "{out}");
}

#[test]
fn test_check_warns_on_an_inline_mark_that_is_not_drawn() {
    let (code, out, _) = rdg(&["--check", "--format", "json"], "nodes: [{id: a, title: \"**API**\"}, {id: b, title: DB, subtitle: \"the **source**\"}]\nedges: [{from: a, to: b, label: \"**writes**\"}]\n");
    assert_eq!(code, 0);
    assert!(out.contains("{\"path\":\"edges[0].label\",\"message\":\"`**writes**` is printed as written: inline marks are not drawn in an edge's text\",\"hint\":\"write plain text here; marks are drawn only in a node's `title`, `subtitle`, `description` and `label`\"}"), "{out}");
    assert!(out.contains("{\"path\":\"nodes[0].title\",\"message\":\"`**API**` changes nothing: a node's name is bold already\""), "{out}");
    assert_eq!(out.matches("\"path\"").count(), 2, "the subtitle's mark is drawn: {out}");
    // A chart draws no marks at all.
    let (code, _, err) = rdg(&["--check"], "diagram_type: pie\ntitle: \"**Share**\"\ndata: {a: 1, b: 2}\n");
    assert!(code == 0 && err.contains("warning: title: `**Share**` is printed as written: inline marks are not drawn in a chart") && err.contains("✓ valid: pie chart, ") && err.contains(", 1 warning(s)"), "{err}");
}

#[test]
fn test_a_chart_turns_with_direction_and_check_gives_the_one_spelling() {
    let bar = |line: &str| format!("diagram_type: bar\n{line}\ncategories: [A, B]\nseries: [{{name: s, values: [3, 5]}}]\n");
    let check = |yaml: &str| rdg(&["--check", "--format", "json"], yaml).1;
    assert!(check(&bar("direction: lr")).contains("\"warnings\":[]"));
    assert!(check(&bar("direction: TB")).contains("\"warnings\":[]"));
    assert!(check(&bar("orientation: horizontal")).contains("\"warnings\":[{\"path\":\"orientation\",\"message\":\"`orientation: horizontal` is an older spelling\",\"hint\":\"write `direction: lr`\"}]"));
    assert!(check("diagram_type: timeline\ndirection: vertical\nevents: [{date: 2020, label: A}, {date: 2021, label: B}]\n").contains("{\"path\":\"direction\",\"message\":\"`direction: vertical` is an older spelling\",\"hint\":\"write `direction: tb`\"}"));
    assert!(check("diagram_type: gitgraph\norientation: tb\ncommits: [init, next]\n").contains("\"hint\":\"write `direction: tb`\""));
    let out = check(&bar("direction: sideways"));
    assert!(out.contains("\"ok\":false") && out.contains("{\"path\":\"direction\",\"message\":\"unknown direction `sideways`\",\"hint\":\"expected `tb` or `lr`\"}"), "{out}");
    assert!(check("diagram_type: radar\ndirection: lr\naxes: [a, b, c]\nseries: [{name: s, values: [1, 2, 3]}]\n").contains("`direction` does not apply to a radar chart"));
    // Every spelling draws the same chart.
    let dir = std::env::temp_dir().join(format!("rdg_cli_direction_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let draw = |name: &str, yaml: &str| {
        let out = dir.join(format!("{name}.svg"));
        let (code, _, err) = rdg(&["-o", out.to_str().unwrap()], yaml);
        assert_eq!(code, 0, "{err}");
        std::fs::read(&out).unwrap()
    };
    assert_eq!(draw("a", &bar("direction: lr")), draw("b", &bar("orientation: horizontal")));
    assert_ne!(draw("a", &bar("direction: lr")), draw("c", &bar("direction: tb")));
    for (kind, rest) in [("timeline", "events: [{date: 2020, label: A}, {date: 2021, label: B}]"), ("gitgraph", "commits: [init, {branch: dev, msg: work}]")] {
        let with = |line: &str| format!("diagram_type: {kind}\n{line}\n{rest}\n");
        assert_eq!(draw("d", &with("direction: tb")), draw("e", &with("orientation: vertical")), "{kind}");
        assert_eq!(draw("f", &with("direction: lr")), draw("g", &with("")), "{kind}: lr is the default");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn test_same_rank_holds_across_an_arrow_that_pushes_nothing_down() {
    // primary feeds replica by a `constraint: false` arrow only. Nothing contradicts
    // the list, so --check is quiet and the drawing differs from the one without it;
    // with the arrow constraining, the list is dropped and --check names the pair.
    let fixture = |list: &str, arrow: &str| {
        format!(
            "{list}nodes:\n  - {{id: app, title: App, type: service}}\n  - {{id: primary, title: Primary, type: database}}\n  - {{id: replica, title: Replica, type: database}}\nedges:\n  - {{from: app, to: primary}}\n  - {{from: primary, to: replica, label: replicate{arrow}}}\n"
        )
    };
    let dir = std::env::temp_dir().join(format!("rdg_cli_same_rank_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let draw = |name: &str, yaml: &str| {
        let out = dir.join(format!("{name}.svg"));
        let (code, report, err) = rdg(&["-o", out.to_str().unwrap(), "--format", "json"], yaml);
        assert_eq!(code, 0, "{err}");
        (report, std::fs::read(&out).unwrap())
    };
    let (report, levelled) = draw("levelled", &fixture("same_rank: [[primary, replica]]\n", ", constraint: false"));
    assert!(report.contains("\"warnings\":[]"), "{report}");
    let (_, unhinted) = draw("unhinted", &fixture("", ", constraint: false"));
    assert_ne!(levelled, unhinted, "the list moves replica beside primary");
    let (report, dropped) = draw("dropped", &fixture("same_rank: [[primary, replica]]\n", ""));
    assert!(report.contains("\"path\":\"same_rank[0]\"") && report.contains("`primary` leads to `replica` by a chain of arrows"), "{report}");
    assert_eq!(dropped, draw("plain", &fixture("", "")).1, "a contradicted list changes nothing");
    std::fs::remove_dir_all(&dir).unwrap();
}
