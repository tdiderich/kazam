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
                if format == "svg" {
                    assert!(output.contains("highlights: intake"));
                } else {
                    assert!(output.contains("Highlights:\n  1: intake"));
                }
            }
        }
    }
}

#[test]
fn terminal_sequence_prioritizes_notes_and_keeps_ids_in_the_footer() {
    use unicode_width::UnicodeWidthStr;

    let temp = tempfile::tempdir().unwrap();
    let yaml = temp.path().join("sequence.yaml");
    fs::write(
        &yaml,
        r#"type: sequence
target: long-release-readiness-component
steps:
  - note: Keep the input shared across formats with 東京 and a longer instruction.
    highlight: [a-much-longer-component-id-than-fits-on-one-row]
  - highlight: [launch]
  - note: Check the output before publishing.
"#,
    )
    .unwrap();
    for width in ["32", "40", "72"] {
        for ascii in [false, true] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_kazam"));
            cmd.arg("viz").arg(&yaml).args(["--width", width]);
            if ascii {
                cmd.arg("--ascii");
            }
            let output = cmd.output().unwrap();
            assert!(output.status.success());
            let text = String::from_utf8(output.stdout).unwrap();
            let (steps, footer) = text.split_once("\nTarget: ").unwrap();
            assert!(steps.starts_with("Sequence\n\nStep 1\n  Keep the input"));
            assert!(steps.contains("東京"));
            assert!(steps.contains("\nStep 2\nStep 3\n  Check the output"));
            assert!(!steps.contains("component-id") && !steps.contains("launch"));
            assert!(footer.contains("Highlights:\n  1: "));
            assert!(footer.contains("\n  2: launch"));
            let columns: usize = width.parse().unwrap();
            assert!(
                text.lines().all(|line| line.width() <= columns),
                "{width} columns: {text}"
            );
        }
    }
}
