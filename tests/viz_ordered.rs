use std::{fs, path::Path, process::Command};

#[test]
fn ordered_diagrams_share_the_page_yaml_across_outputs() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/ordered-diagrams");
    let yaml = fixture.join("index.yaml");
    let out = tempfile::tempdir().unwrap();
    let bin = env!("CARGO_BIN_EXE_kazam");
    let build = Command::new(bin)
        .arg("build")
        .arg(&fixture)
        .arg("--out")
        .arg(out.path())
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let html = fs::read_to_string(out.path().join("index.html")).unwrap();
    for (index, native, first, second) in [
        ("1", "c-tree", "Launch readiness", "Check the fixtures"),
        ("2", "c-timeline", "Prepare", "Verify"),
        ("3", "c-sequence", "Keep the input", "Check the output"),
    ] {
        assert!(html.contains(native) && html.contains(first) && html.contains(second));
        for format in ["terminal", "svg"] {
            let result = Command::new(bin)
                .arg("viz")
                .arg(&yaml)
                .args(["--component", index, "--format", format, "--ascii"])
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{index}/{format}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            let output = String::from_utf8(result.stdout).unwrap();
            let a = output.find(first).expect("first label");
            let b = output.find(second).expect("second label");
            assert!(a < b, "authored order changed: {output}");
            assert_eq!(output.starts_with("<svg"), format == "svg");
            assert!(!output.contains("<script"));
            if index == "1" {
                assert!(output.contains("Build team") && output.contains("blocked"));
            }
            if index == "3" {
                assert!(output.contains("highlights: intake"));
            }
        }
    }
}
