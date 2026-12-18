//! Exercise legacy connector deprecation through the CLI without an API call.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const DEPRECATION: &str = "kazam connect and API-pull .map.yaml recipes are deprecated";

fn connect(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kazam"))
        .args(["connect", "--dir"])
        .arg(dir)
        .args(args)
        .env("HOME", dir)
        .output()
        .expect("run kazam connect")
}

#[test]
fn help_labels_connect_as_deprecated_without_running_it() {
    let project = tempfile::tempdir().unwrap();
    let output = connect(project.path(), &["--help"]);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Deprecated:"));
    assert!(output.stderr.is_empty());
}

#[test]
fn status_preserves_stdout_and_reports_deprecation_on_stderr() {
    let project = tempfile::tempdir().unwrap();
    let output = connect(project.path(), &["status"]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "no connectors/ directory found at {}\n",
            project.path().join("connectors").display()
        )
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains(DEPRECATION));
}

#[test]
fn existing_mapping_still_runs_in_dry_run_mode() {
    let project = tempfile::tempdir().unwrap();
    let connector = project.path().join("connectors/fixture");
    fs::create_dir_all(&connector).unwrap();
    fs::write(
        connector.join("fixture.map.yaml"),
        r#"mapping: fixture
version: "1"
source:
  spec: fixture.json
  api_version: "1"
  base_url: https://example.invalid
  auth:
    type: bearer
    value: fixture
output:
  target: terminal
pulls: {}
"#,
    )
    .unwrap();

    let output = connect(project.path(), &["run", "fixture", "--dry-run"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("kazam connect: running 'fixture'"));
    assert!(!stdout.contains(DEPRECATION));
    assert!(String::from_utf8_lossy(&output.stderr).contains(DEPRECATION));
    assert!(!connector.join(".state.yaml").exists());
}
