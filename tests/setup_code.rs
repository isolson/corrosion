use serde_json::{Value, json};
use std::{fs, net::TcpListener, process::Command};

#[test]
fn cli_setup_code_prints_once_stores_only_a_digest_and_refuses_beside_a_server() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let state = dir.path().join("state");
    let port = TcpListener::bind("127.0.0.1:0").unwrap();
    let listen = port.local_addr().unwrap().to_string();
    drop(port);
    let api_key = uuid::Uuid::new_v4().to_string();
    fs::write(
        &config,
        json!({"state":state,"api_key":api_key,"listen":listen}).to_string(),
    )
    .unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_corrosion"))
            .arg(&config)
            .arg("setup-code")
            .output()
            .unwrap()
    };
    let out = run();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    let code = stdout.strip_suffix('\n').unwrap();
    let parts = code.split('-').collect::<Vec<_>>();
    assert!(parts.len() == 2 && parts.iter().all(|p| p.len() == 5));
    assert!(
        code.bytes()
            .all(|c| c == b'-' || b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789".contains(&c))
    );
    let raw = fs::read_to_string(&state).unwrap();
    assert!(!raw.contains(code) && !raw.contains(&code.replace('-', "")));
    let saved: Value = serde_json::from_str(&raw).unwrap();
    let setup = &saved["setup_code"];
    assert_eq!(setup["attempts"], 0);
    assert_eq!(setup["hash"].as_str().unwrap().len(), 64);
    let ttl = setup["expires_at"].as_i64().unwrap() - chrono::Utc::now().timestamp();
    assert!((86000..=86400).contains(&ttl));
    // A second run replaces the code.
    assert!(run().status.success());
    let before = fs::read(&state).unwrap();
    let again: Value = serde_json::from_slice(&before).unwrap();
    assert_ne!(again["setup_code"]["hash"], setup["hash"]);
    // A running server would never see the code, so refuse.
    let busy = TcpListener::bind(&listen).unwrap();
    let out = run();
    drop(busy);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("running"));
    assert_eq!(fs::read(&state).unwrap(), before);
}
