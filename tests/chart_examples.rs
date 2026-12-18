use std::{fs, path::Path, process::Command};

#[test]
fn chart_pages_render_in_html_terminal_and_svg() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/charts");
    let out = tempfile::tempdir().unwrap();
    let bin = env!("CARGO_BIN_EXE_kazam");
    let validation = Command::new(bin)
        .arg("validate")
        .arg(&dir)
        .output()
        .unwrap();
    assert!(
        validation.status.success(),
        "{}",
        String::from_utf8_lossy(&validation.stdout)
    );
    let build = Command::new(bin)
        .arg("build")
        .arg(&dir)
        .arg("--out")
        .arg(out.path())
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );

    for (page, title, kind) in [
        ("index", "Requests by region", "bar"),
        ("trend", "Weekly builds", "timeseries"),
        ("share", "Review outcomes", "pie"),
    ] {
        let html = fs::read_to_string(out.path().join(format!("{page}.html"))).unwrap();
        assert!(
            html.contains(title) && html.contains(&format!("c-chart-{kind}")),
            "{page}"
        );
        let yaml = dir.join(format!("{page}.yaml"));
        for format in ["terminal", "svg"] {
            let result = Command::new(bin)
                .arg("viz")
                .arg(&yaml)
                .args(["--format", format])
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{page}/{format}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            let output = String::from_utf8(result.stdout).unwrap();
            assert!(output.contains(title), "{page}/{format}: {output}");
            assert_eq!(output.trim_start().starts_with("<svg"), format == "svg");
        }
    }
}
