#![allow(clippy::unwrap_used)]

use std::process::{Command, Output};

fn gpowl(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gpowl"))
        .args(args)
        .env_remove("GPOWL_CONFIG")
        .output()
        .unwrap()
}

fn config() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("c.toml");
    std::fs::write(&path, "interval_ms = 200\n").unwrap();
    let text = path.display().to_string();
    (dir, text)
}

#[test]
fn snapshot_json_csv_and_table() {
    let (_dir, c) = config();
    let json = gpowl(&["--demo", "-c", &c, "snapshot", "-f", "json"]);
    assert!(json.status.success());
    let value: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(value["gpus"].as_array().unwrap().len(), 2);
    let csv = gpowl(&["--demo", "-c", &c, "snapshot", "-f", "csv"]);
    assert_eq!(String::from_utf8_lossy(&csv.stdout).lines().count(), 3);
    let table = gpowl(&["--demo", "-c", &c, "snapshot", "-p"]);
    assert!(String::from_utf8_lossy(&table.stdout).contains("python"));
}

#[test]
fn stream_stops_after_count() {
    let (_dir, c) = config();
    let out = gpowl(&["--demo", "-c", &c, "stream", "-n", "2"]);
    assert_eq!(String::from_utf8_lossy(&out.stdout).lines().count(), 2);
}

#[test]
fn errors_are_reported_with_a_failing_status() {
    let missing = gpowl(&["-c", "does-not-exist.toml", "snapshot"]);
    assert!(!missing.status.success());
    assert!(!gpowl(&["--demo", "-i", "1", "snapshot"]).status.success());
}

#[test]
fn config_init_does_not_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.toml").display().to_string();
    assert!(gpowl(&["-c", &path, "config", "init"]).status.success());
    assert!(!gpowl(&["-c", &path, "config", "init"]).status.success());
    assert!(gpowl(&["-c", &path, "config", "init", "--force"])
        .status
        .success());
}

#[cfg(feature = "web")]
#[test]
fn refuses_exposed_server_without_token() {
    let out = gpowl(&["--demo", "serve", "--bind", "0.0.0.0", "--port", "0"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("without authentication"));
}
