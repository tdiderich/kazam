use std::{fs, path::Path, process::Command};

const PAGE: &str = r#"
title: Measurement examples
shell: standard
components:
  - type: radar
    title: Quarterly readiness
    axes: [Speed, Coverage, Quality, Comfort]
    max: 10
    curves:
      - {label: Now, values: [4, 6, 7, 5]}
  - type: quadrant
    title: Prioritization
    x_axis: Effort
    y_axis: Impact
    quadrants: [Strategic bets, Quick wins, Defer, Busywork]
    points:
      - {label: Alerts, x: 0.2, y: 0.8}
      - {label: Refactor, x: 0.7, y: 0.5}
      - {label: "界界界界界界界界界界界界界界界界界界界界界界界界界界界界界界界界界界界界界界界界", x: 0.1, y: 0.4}
  - type: gauge
    title: First-month progress
    columns: 2
    max: 200
    items:
      - {label: Sign-ups, value: 148}
      - {label: Active, value: 75}
"#;

fn invoke(args: &[&str]) -> String {
    let p = Command::new(env!("CARGO_BIN_EXE_kazam"))
        .args(args)
        .output()
        .unwrap();
    assert!(p.status.success(), "{}", String::from_utf8_lossy(&p.stderr));
    String::from_utf8(p.stdout).unwrap()
}

fn viz(path: &Path, args: &[&str]) -> String {
    let mut command = vec!["viz", path.to_str().unwrap()];
    command.extend(args);
    invoke(&command)
}

#[test]
fn dashboard_measurements_share_one_yaml_in_three_formats() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let page = dir.path().join("index.yaml");
    fs::write(&page, PAGE).unwrap();
    fs::write(
        dir.path().join("kazam.yaml"),
        "name: Demo\nnav: [{label: Examples, href: index.html}]\n",
    )
    .unwrap();
    invoke(&[
        "build",
        dir.path().to_str().unwrap(),
        "--out",
        out.path().to_str().unwrap(),
    ]);
    let html = fs::read_to_string(out.path().join("index.html")).unwrap();
    for (n, title, marker, datum) in [
        ("1", "Quarterly readiness", "c-radar-curve", "Coverage"),
        ("2", "Prioritization", "c-quadrant-cross", "Alerts"),
        ("3", "First-month progress", "c-gauge-ring", "148"),
    ] {
        assert!(html.contains(marker) && html.contains(datum), "{title}");
        let terminal = viz(&page, &["--component", n, "--width", "42"]);
        assert!(
            terminal.contains(title) && terminal.contains(datum),
            "{terminal}"
        );
        let svg = viz(&page, &["--component", n, "--format", "svg"]);
        assert!(
            svg.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg""#),
            "{svg}"
        );
        assert!(svg.contains(title) && svg.contains(datum), "{svg}");
        assert!(!svg.contains("var(--"), "{svg}");
    }
    let gauge_term = viz(&page, &["--component", "3", "--ascii"]);
    assert!(gauge_term.is_ascii() && gauge_term.contains("148 / 200"));
    let radar_term = viz(&page, &["--component", "1", "--ascii"]);
    assert!(radar_term.is_ascii() && radar_term.contains('#'));
}

#[test]
fn malformed_radar_length_returns_error_not_panic() {
    let dir = tempfile::tempdir().unwrap();
    let page = dir.path().join("chart.yaml");
    fs::write(
        &page,
        "type: radar\naxes: [A, B, C]\ncurves: [{label: Short, values: [1, 2, 3, 4]}]\n",
    )
    .unwrap();
    let p = Command::new(env!("CARGO_BIN_EXE_kazam"))
        .args(["viz", page.to_str().unwrap(), "--format", "svg"])
        .output()
        .unwrap();
    assert!(!p.status.success() && p.stdout.is_empty());
    assert!(String::from_utf8_lossy(&p.stderr).contains("one finite nonnegative value per axis"));
}
