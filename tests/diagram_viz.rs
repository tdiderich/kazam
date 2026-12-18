use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kazam"))
        .args(args)
        .output()
        .unwrap()
}

fn ok(result: Output) -> String {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

fn viz(file: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kazam"))
        .arg("viz")
        .arg(file)
        .args(args)
        .output()
        .unwrap()
}

const PAGE: &str = r#"
title: Diagram examples
shell: standard
components:
  - type: sankey
    title: Request flow
    flows:
      - {source: Incoming, target: Matched, value: 12.5}
      - {source: Incoming, target: Queued, value: 2}
  - type: venn
    title: Team overlap
    default_view: table
    sets:
      - {label: Engineering, color: teal}
      - {label: Success, color: green}
    overlaps:
      - {sets: [0, 1], label: Launch}
  - type: org_chart
    title: Team
    people:
      - name: Morgan
        title: Director
        reports:
          - {name: Riley, title: Lead}
  - type: architecture
    title: App architecture
    nodes:
      - {id: web, label: Website}
      - {id: api, label: Backend}
    connections:
      - {from: web, to: api, label: request}
  - type: graph
    title: Review graph
    nodes:
      - {id: draft, label: Draft}
      - {id: done, label: Done}
    edges:
      - {from: draft, to: done, label: approved}
  - type: pipeline
    title: Source to report
    inputs: [{label: Source data}]
    stages:
      - {label: Transform, capabilities: [{label: Normalize}]}
    outputs: [{label: Report}]
  - type: chart
    kind: bar
    title: Existing chart
    data: [{label: A, value: 3}]
"#;

#[test]
fn page_and_cli_share_existing_diagram_yaml() {
    let repo = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let page = repo.path().join("index.yaml");
    fs::write(&page, PAGE).unwrap();
    fs::write(
        repo.path().join("kazam.yaml"),
        "name: Demo\nnav: [{label: Examples, href: index.html}]\n",
    )
    .unwrap();
    ok(cli(&[
        "build",
        repo.path().to_str().unwrap(),
        "--out",
        out.path().to_str().unwrap(),
    ]));
    let html = fs::read_to_string(out.path().join("index.html")).unwrap();
    for (i, title, marker, meaning) in [
        (1, "Request flow", "c-sankey-link", "Matched"),
        (2, "Team overlap", "c-venn-svg", "Launch"),
        (3, "Team", "c-org-chart", "Riley"),
        (4, "App architecture", "arch-arrow", "Backend"),
        (5, "Review graph", "graph-arrow", "approved"),
        (6, "Source to report", "pipe-arrow", "Normalize"),
    ] {
        assert!(html.contains(marker) && html.contains(meaning), "{title}");
        let index = i.to_string();
        let inline = ok(viz(&page, &["--component", &index, "--width", "40"]));
        assert!(
            inline.contains(title) && inline.contains(meaning),
            "{inline}"
        );
        let ascii = ok(viz(&page, &["--component", &index, "--ascii"]));
        assert!(ascii.is_ascii(), "{ascii}");
        let svg = ok(viz(&page, &["--component", &index, "--format", "svg"]));
        assert!(
            svg.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg""#),
            "{svg}"
        );
        assert!(svg.contains(title) && svg.contains(meaning), "{svg}");
        assert!(!svg.contains("<figure") && !svg.contains("var(--"), "{svg}");
    }
    let old_selector = ok(viz(&page, &["--chart", "1"]));
    assert!(old_selector.contains("Existing chart") && !old_selector.contains("Request flow"));
    assert!(String::from_utf8_lossy(&viz(&page, &[]).stderr).contains("found 7 visual components"));
    assert!(
        String::from_utf8_lossy(&viz(&page, &["--chart", "1", "--component", "1"]).stderr)
            .contains("cannot be used with")
    );
}

#[test]
fn diagrams_guard_cycles_and_escape_labels() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("flow.yaml");
    fs::write(&file, "type: sankey\nflows: [{source: X, target: Y, value: 1}, {source: Y, target: X, value: 1}]\n").unwrap();
    let fail = viz(&file, &["--format", "svg"]);
    assert!(!fail.status.success() && fail.stdout.is_empty());
    assert!(String::from_utf8_lossy(&fail.stderr).contains("does not support cycles"));

    fs::write(
        &file,
        r#"type: sankey
title: '<script>alert(1)</script>'
flows:
  - {source: "\u001b[31m Input", target: "Output & test", value: 0.00125}
"#,
    )
    .unwrap();
    let terminal = ok(viz(&file, &["--ascii"]));
    assert!(terminal.is_ascii() && !terminal.contains('\u{1b}'));
    assert!(terminal.contains("Input -> Output & test  0.00125"));
    let svg = ok(viz(&file, &["--format", "svg"]));
    assert!(!svg.contains("<script>") && !svg.contains('\u{1b}'));
    assert!(svg.contains("&lt;script&gt;") && svg.contains("Output &amp; test: 0.00125"));
}
