use serde_json::Value;
use std::{
    collections::HashSet,
    io::Write,
    process::{Command, Output, Stdio},
};

fn viz(args: &[&str], input: Option<&[u8]>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kazam"));
    command.arg("viz").args(args);
    if let Some(input) = input {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    } else {
        command.output().unwrap()
    }
}
fn ok(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn every_listed_example_is_valid_yaml_and_renders_everywhere() {
    let listing: Vec<Value> = serde_json::from_str(&ok(viz(&["--list", "--json"], None))).unwrap();
    assert!(listing.len() >= 17);
    let human = ok(viz(&["--list"], None));
    let mut ids = HashSet::new();
    let dir = tempfile::tempdir().unwrap();
    let mut page = String::from("title: Visualization examples\nshell: standard\ncomponents:\n");
    let mut native_labels = Vec::new();
    for entry in &listing {
        let id = entry["id"].as_str().unwrap();
        assert!(ids.insert(id), "duplicate ID {id}");
        assert!(human.contains(id) && entry["question"].as_str().unwrap().ends_with('?'));
        assert!(entry["page_html"].as_bool().unwrap());
        assert_eq!(entry["formats"], serde_json::json!(["terminal", "svg"]));

        let source = ok(viz(&["--example", id], None));
        let data: serde_yaml::Value = serde_yaml::from_str(&source).unwrap();
        assert_eq!(data["type"].as_str(), entry["type"].as_str());
        assert_eq!(data["kind"].as_str(), entry["kind"].as_str());
        let marker = match id {
            "tree" => "Launch readiness".into(),
            "timeline" => "Prepare".into(),
            "sequence" => "Keep the input shared across formats.".into(),
            _ => data["title"].as_str().unwrap().to_string(),
        };
        native_labels.push(marker);
        if id == "sequence" {
            page.push_str("  - type: box\n    id: release\n    components:\n      - {type: box, id: intake, body: Read the source YAML.}\n      - {type: box, id: launch, body: Review the output.}\n");
        }
        let mut lines = source.lines();
        page.push_str("  - ");
        page.push_str(lines.next().unwrap());
        page.push('\n');
        for line in lines {
            page.push_str("    ");
            page.push_str(line);
            page.push('\n');
        }
        let terminal = ok(viz(&["-", "--width", "44"], Some(source.as_bytes())));
        assert!(
            !terminal.trim().is_empty() && !terminal.contains('\u{1b}'),
            "bad text for {id}"
        );
        let svg = ok(viz(&["-", "--format", "svg"], Some(source.as_bytes())));
        assert!(
            svg.starts_with("<svg") && svg.contains("http://www.w3.org/2000/svg"),
            "bad SVG for {id}"
        );
    }
    for id in [
        "bar",
        "pie",
        "timeseries",
        "histogram",
        "scatter",
        "tree",
        "timeline",
        "sequence",
    ] {
        assert!(ids.contains(id));
    }
    std::fs::write(dir.path().join("index.yaml"), page).unwrap();
    let site = dir.path().join("site");
    let built = Command::new(env!("CARGO_BIN_EXE_kazam"))
        .args(["build"])
        .arg(dir.path())
        .arg("--out")
        .arg(&site)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let html = std::fs::read_to_string(site.join("index.html")).unwrap();
    for marker in native_labels {
        assert!(
            html.contains(&marker),
            "native page did not render {marker}"
        );
    }
}

#[test]
fn invalid_catalog_requests_fail_without_polluting_stdout() {
    for args in [
        &["--example", "not-here"][..],
        &["--json", "-"][..],
        &["--list", "--example", "bar"][..],
        &["--list", "-"][..],
        &["--example", "bar", "--format", "svg"][..],
    ] {
        let output = viz(args, None);
        assert!(!output.status.success(), "{args:?} unexpectedly succeeded");
        assert!(
            output.stdout.is_empty(),
            "{args:?} printed to stdout on failure"
        );
        assert!(!output.stderr.is_empty(), "{args:?} produced no diagnostic");
    }
    let error = viz(&["--example", "not-here"], None);
    assert!(String::from_utf8_lossy(&error.stderr).contains("kazam viz --list"));
}
