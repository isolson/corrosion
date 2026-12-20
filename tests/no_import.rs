#![cfg(not(feature = "jellyfin-import"))]

#[test]
fn unavailable_import_exits_without_touching_state() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("config"), "{}").unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_corrosion"))
        .current_dir(dir.path())
        .args(["config", "import", "jellyfin.db"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("jellyfin-import"));
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
}
