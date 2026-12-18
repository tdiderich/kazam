use unicode_width::UnicodeWidthStr;

use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

fn viz(input: &str, args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_kazam"))
        .args(["viz", "-"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn stdout(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout).unwrap()
}

fn failed(output: Output) -> String {
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    String::from_utf8(output.stderr).unwrap()
}

const BAR: &str = r#"
type: chart
kind: bar
title: Current state
orientation: horizontal
data:
  - { label: Ready, value: 7 }
  - { label: Reopened, value: -1.125 }
  - { label: Queued, value: 0 }
"#;

#[test]
fn same_file_emits_inline_text_and_standalone_svg() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chart.yaml");
    std::fs::write(&path, BAR).unwrap();
    let run = |args: &[&str]| {
        stdout(
            Command::new(env!("CARGO_BIN_EXE_kazam"))
                .arg("viz")
                .arg(&path)
                .args(args)
                .output()
                .unwrap(),
        )
    };
    let terminal = run(&["--width", "40"]);
    assert!(terminal.contains("Ready"));
    assert!(terminal.contains("-1.125"));
    assert!(terminal.contains("Queued"));
    assert!(terminal.contains('█'));
    assert!(terminal.contains('▓'));
    assert!(terminal.contains('│'));
    assert!(terminal.lines().all(|l| l.width() <= 40));
    assert!(!terminal.contains('\u{1b}'));
    let svg = run(&["--format", "svg"]);
    assert!(svg.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg""#));
    assert!(svg.ends_with("</svg>\n"));
    assert!(svg.contains("Reopened: -1.125"));
    assert!(svg.contains("Queued: 0"));
    assert!(svg.contains("Current state"));
    assert!(svg.contains(r#"class="c-chart-bar""#));
    assert!(!svg.contains("var(--chart-"));
    assert!(!svg.contains("<figure"));
}

#[test]
fn full_page_requires_a_chart_number_if_ambiguous() {
    let doc = r#"
title: Page
shell: standard
components:
  - type: callout
    body: Select a chart.
  - type: section
    components:
      - type: chart
        kind: bar
        title: First nested chart
        data: [{ label: A, value: 1 }]
  - type: chart
    kind: timeseries
    title: Second chart
    series:
      - label: North
        points:
          - { label: Week 1, value: 0.125 }
          - { label: Week 2, value: 0 }
      - label: South
        points:
          - { label: Week 1, value: 2 }
          - { label: Week 2, value: 3 }
"#;
    assert!(failed(viz(doc, &[])).contains("found 2 charts"));
    assert!(failed(viz(doc, &["--chart", "0"])).contains("out of range"));
    assert!(failed(viz(doc, &["--chart", "3"])).contains("out of range"));
    assert!(stdout(viz(doc, &["--chart", "1"])).contains("First nested chart"));
    let line = stdout(viz(doc, &["--chart", "2", "--format", "svg"]));
    assert!(line.contains("Second chart"));
    assert!(line.contains("North / Week 1: 0.125"));
    assert!(line.contains(r#"class="c-chart-line""#));
}

#[test]
fn pie_zero_slice_and_markup_and_terminal_controls_are_safe() {
    let doc = r#"
type: chart
kind: pie
title: "<script>x</script>"
data:
  - { label: "\u001b[31m⛄", value: 4 }
  - { label: "not used", value: 0 }
"#;
    let plain = stdout(viz(doc, &["--width", "32"]));
    assert!(!plain.contains('\u{1b}'));
    assert!(plain.contains("100.0%"));
    let svg = stdout(viz(doc, &["--format", "svg"]));
    assert!(!svg.contains("<script>"));
    assert!(svg.contains("&lt;script&gt;"));
    assert!(svg.contains("<circle"));
    assert!(svg.contains("not used: 0"));
    assert!(!svg.contains('\u{1b}'));
}

#[test]
fn invalid_input_is_reported_only_on_stderr() {
    assert!(failed(viz("type: markdown\n", &[])).contains("unsupported component"));
    assert!(failed(viz(
        "type: chart\nkind: pie\ndata: [{label: x, value: -1}]\n",
        &[]
    ))
    .contains("negative"));
    assert!(failed(viz(
        "type: chart\nkind: bar\ndata: [{label: x, value: .nan}]\n",
        &[]
    ))
    .contains("finite"));
    assert!(
        failed(viz("type: chart\nkind: bar\ndata: []\nseries: []\n", &[])).contains("not both")
    );
}

#[test]
fn no_data_is_explicit_and_zero_is_not_no_data() {
    let empty = "type: chart\nkind: timeseries\ndata: []\n";
    assert_eq!(stdout(viz(empty, &[])), "No data\n");
    assert!(stdout(viz(empty, &["--format", "svg"])).contains("No data"));
    let zero = "type: chart\nkind: timeseries\ndata: [{ label: Day 1, value: 0 }]\n";
    let svg = stdout(viz(zero, &["--format", "svg"]));
    assert!(svg.contains("<circle"));
    assert!(!svg.contains("No data"));
    let zero_plot = stdout(viz(zero, &[]));
    assert!(zero_plot.contains("Day 1"));
    assert!(zero_plot.contains("0 → 0"));
}

#[test]
fn terminal_graphics_are_chart_first_and_ascii_is_opt_in() {
    let line = r#"
type: chart
kind: timeseries
title: Build time
data:
  - { label: Start, value: 92 }
  - { label: Mid, value: 63 }
  - { label: End, value: 36 }
"#;
    let unicode = stdout(viz(line, &["--width", "40"]));
    assert!(unicode.lines().filter(|row| row.contains('│')).count() >= 6);
    assert!(unicode
        .chars()
        .any(|c| ('\u{2801}'..='\u{28ff}').contains(&c)));
    assert!(unicode.contains('└'));
    assert!(unicode.contains("92 → 36"));
    assert!(unicode.lines().all(|row| row.width() <= 40));
    let ascii = stdout(viz(line, &["--width", "40", "--ascii"]));
    assert!(ascii.is_ascii());
    assert!(ascii.lines().filter(|row| row.contains('|')).count() >= 6);
    assert!(ascii.contains("92 -> 36"));

    let pie = r#"
type: chart
kind: pie
data: [{label: Build, value: 4}, {label: Test, value: 2}, {label: Review, value: 1}]
"#;
    let art = stdout(viz(pie, &["--width", "40"]));
    let rows: Vec<_> = art.lines().collect();
    assert!(rows[4].trim().chars().count() > rows[0].trim().chars().count());
    assert!(art.contains('░') || art.contains('▒'));
    assert!(art.contains("Build  4 (57.1%)"));
    assert!(stdout(viz(pie, &["--ascii"])).is_ascii());
    assert!(stdout(viz(BAR, &["--ascii"])).is_ascii());
}

#[test]
fn same_fixture_builds_web_terminal_and_svg_with_matching_data() {
    let yaml = include_str!("fixtures/chart-output-parity.yaml");
    let dir = tempfile::tempdir().unwrap();
    let page = dir.path().join("index.yaml");
    let out = dir.path().join("output");
    std::fs::write(&page, yaml).unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_kazam"))
        .arg("build")
        .arg(dir.path())
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let html = std::fs::read_to_string(out.join("index.html")).unwrap();
    assert!(html.contains("c-chart-scatter-point"));
    assert!(html.contains("c-chart-hist-bin"));
    assert!(html.contains("Steady (2.5, 130)"));
    assert!(html.contains("[0, 2): 2 observations"));
    assert!(html.contains("[2, 5]: 3 observations"));
    for (i, title, graphic) in [
        ("1", "Work and latency", "c-chart-scatter-point"),
        ("2", "Build duration", "c-chart-hist-bin"),
        ("3", "Signed series and gaps", "c-chart-line"),
        ("4", "Zero is a measurement", "c-chart-dot"),
    ] {
        let terminal = stdout(viz(yaml, &["--chart", i, "--width", "38"]));
        let ascii = stdout(viz(yaml, &["--chart", i, "--width", "38", "--ascii"]));
        assert!(terminal.contains(title));
        assert!(ascii.is_ascii());
        assert!(terminal.lines().all(|line| line.width() <= 38));
        let svg = stdout(viz(yaml, &["--chart", i, "--format", "svg"]));
        assert!(svg.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg""#));
        assert!(svg.contains(graphic));
        assert!(!svg.contains("No data"));
        assert!(svg.contains(title));
    }
    assert!(stdout(viz(yaml, &["--chart", "2"])).contains("[2, 5]: 3"));
    let gaps = stdout(viz(yaml, &["--chart", "3", "--format", "svg"]));
    // The signed partial series has two move commands and no connector;
    // the zero series is continuous. Both SVG paths use the shared geometry.
    let paths: Vec<_> = gaps
        .split('<')
        .filter(|p| p.contains(r#"class="c-chart-line""#))
        .collect();
    assert_eq!(paths.len(), 2);
    assert_eq!(paths[0].matches('M').count(), 2);
    assert!(!paths[0].contains('L'));
    assert_eq!(paths[1].matches('L').count(), 2);
    assert!(gaps.contains("Partial - Mon: -3"));
    assert!(gaps.contains("Zero - Tue: 0"));
    // Standalone exports resolve CSS variables to RGB. Compare geometry,
    // not the browser-theme stroke attribute.
    for p in paths {
        assert!(html.contains(p.split(" stroke=").next().unwrap()));
    }
    let terminal = stdout(viz(yaml, &["--chart", "3", "--width", "38", "--ascii"]));
    let (partial, zero) = terminal.split_once("[Zero]").unwrap();
    assert!(partial.contains("Tue"));
    assert_eq!(partial.matches('*').count(), 2);
    assert!(partial
        .lines()
        .filter_map(|line| line.split_once('|'))
        .all(|(_, plot)| !plot.contains('.')));
    assert!(zero.contains("0 -> 0"));
}

#[test]
fn bare_statistical_configs_validate_before_emitting_either_format() {
    let scatter = "type: chart\nkind: scatter\npoints: [{x: -2, y: 1.5, label: '<em>safe</em>'}]\n";
    let svg = stdout(viz(scatter, &["--format", "svg"]));
    assert!(svg.contains("&lt;em&gt;safe&lt;/em&gt;"));
    assert!(svg.contains("(-2, 1.5)"));
    assert!(stdout(viz(scatter, &["--ascii"])).contains('*'));
    assert!(failed(viz(scatter, &["--chart", "2"])).contains("only component 1"));

    let equal = "type: chart\nkind: histogram\nobservations: [0, 2, 4]\nbin_edges: [0, 2, 4]\n";
    assert!(stdout(viz(equal, &[])).contains("[2, 4]: 2"));
    assert!(stdout(viz(equal, &["--format", "svg"])).contains("[0, 2): 1 observations"));
    assert!(failed(viz(
        &equal.replace("[0, 2, 4]", "[4, 2, 0]"),
        &["--format", "svg"]
    ))
    .contains("strictly increasing"));
    assert!(failed(viz(
        &equal.replace("observations: [0, 2, 4]", "observations: [-1, 2, 4]"),
        &[]
    ))
    .contains("inside"));
    assert!(failed(viz(
        "type: chart\nkind: scatter\npoints: [{x: .inf, y: 0}]\n",
        &["--format", "svg"]
    ))
    .contains("finite"));
    assert!(failed(viz(
        "type: chart\nkind: scatter\npoints: []\ndata: []\n",
        &[]
    ))
    .contains("points only"));
    let too_many = format!(
        "type: chart\nkind: scatter\npoints: [{}]\n",
        vec!["{x: 1, y: 2}"; 241].join(",")
    );
    assert!(failed(viz(&too_many, &[])).contains("240"));
}

#[test]
fn invalid_histogram_reports_the_same_error_on_page_and_in_viz() {
    let yaml = "title: Invalid bins\nshell: standard\ncomponents:\n  - type: chart\n    kind: histogram\n    observations: [100]\n    bin_edges: [0, 1]\n";
    let dir = tempfile::tempdir().unwrap();
    let page = dir.path().join("index.yaml");
    std::fs::write(&page, yaml).unwrap();
    let checked = Command::new(env!("CARGO_BIN_EXE_kazam"))
        .args(["validate", "--file"])
        .arg(page)
        .output()
        .unwrap();
    let needle = "observations must be finite and inside the bin_edges range";
    assert!(!checked.status.success());
    assert!(String::from_utf8_lossy(&checked.stdout).contains(needle));
    assert!(failed(viz(yaml, &["--format", "svg"])).contains(needle));
}
