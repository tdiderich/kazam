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
    assert!(line.contains("<polyline"));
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
