use std::{fs, path::Path, process::Command};

fn render(source: &str) -> (String, String) {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let page = dir.path().join("index.yaml");
    fs::write(
        dir.path().join("kazam.yaml"),
        "name: Sample\ntheme: light\nnav: [{label: Example, href: index.html}]\n",
    )
    .unwrap();
    fs::write(
        &page,
        format!(
            "title: Examples\nshell: standard\ncomponents:\n  - {}",
            source.trim().replace('\n', "\n    ")
        ),
    )
    .unwrap();
    let commit = |args: &[&Path]| {
        let result = Command::new(env!("CARGO_BIN_EXE_kazam"))
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap()
    };
    commit(&[
        Path::new("build"),
        dir.path(),
        Path::new("--out"),
        out.path(),
    ]);
    (
        fs::read_to_string(out.path().join("index.html")).unwrap(),
        commit(&[
            Path::new("viz"),
            &page,
            Path::new("--format"),
            Path::new("svg"),
        ]),
    )
}

#[test]
fn venn_svg_matches_default_matrix_or_circle_view() {
    let source = r#"
type: venn
title: Overlap
default_view: table
sets:
  - {label: Engineering (18), color: teal}
  - {label: Success (11), color: green}
  - {label: Design (9), color: yellow}
overlaps:
  - {sets: [1, 0], label: Shared work}
  - {sets: [0, 1, 2], label: Across the team}
"#;
    let (page, svg) = render(source);
    assert!(page.contains("data-venn-panel=\"table\"><table"));
    assert!(svg.contains("<g class=\"c-venn-matrix\">"));
    assert!(!svg.contains("<circle"));
    assert!(page.contains(">18</td>") && svg.contains(">18</text>"));
    for s in ["Engineering", "Shared work", "Across the team"] {
        assert!(page.contains(s) && svg.contains(s), "{s}");
    }
    let (page, svg) = render(&source.replace("default_view: table", "default_view: venn"));
    assert!(page.contains("data-venn-panel=\"venn\""));
    assert!(svg.contains("<circle class=\"c-venn-circle"));
    assert!(!svg.contains("<g class=\"c-venn-matrix\">"));
}

#[test]
fn org_svg_places_reports_on_one_level_and_keeps_native_card_details() {
    let (page, svg) = render(
        r#"
type: org_chart
title: Team
people:
  - name: Morgan
    title: Director
    reports:
      - {name: Riley, title: Engineer, tags: [{label: Platform, color: green}]}
      - {name: Alex, title: Manager, color: teal}
"#,
    );
    assert!(page.contains("c-org-children"));
    assert_eq!(svg.matches("<g class=\"c-org-card\">").count(), 3);
    assert!(svg.contains("y=\"186\" text-anchor=\"middle\">Riley"));
    assert!(svg.contains("y=\"186\" text-anchor=\"middle\">Alex"));
    assert!(svg.contains("c-org-connector\" d="));
    assert!(page.contains("Platform") && svg.contains(">Platform</text>"));
}

#[test]
fn radar_svg_preserves_the_page_series_legend_and_signal_palette() {
    let (page, svg) = render(
        r#"
type: radar
title: Readiness
palette: signal
axes: [Speed, Coverage, Quality]
max: 10
curves:
  - {label: Baseline, values: [4, 6, 7]}
  - {label: Target, values: [7, 8, 8]}
"#,
    );
    assert!(page.contains("c-chart-legend-item"));
    let (_, legend) = svg.split_once("<g class=\"c-radar-legend\">").unwrap();
    assert!(legend.contains(">Baseline</text>"));
    assert!(legend.contains(">Target</text>"));
    assert!(legend.contains("fill=\"#3CCECE\""));
    assert!(legend.contains("fill=\"#34D399\""));
    assert!(!svg.contains("var(--"));
}
