#![cfg(unix)]

use serde_json::{Value, json};
use std::{
    fs,
    net::TcpListener,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

struct KillOnDrop(Child);
impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn sigterm_exits_cleanly_and_flushes_buffered_progress() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    fs::create_dir_all(&movies).unwrap();
    fs::write(movies.join("film.mkv"), include_bytes!("fixtures/dual.mkv")).unwrap();
    fs::write(
        movies.join("film.nfo"),
        "<movie><title>Film</title></movie>",
    )
    .unwrap();

    let config = dir.path().join("config.json");
    let state = dir.path().join("state.json");
    let port = TcpListener::bind("127.0.0.1:0").unwrap();
    let listen = port.local_addr().unwrap().to_string();
    drop(port);
    let api_key = uuid::Uuid::new_v4().to_string();
    fs::write(
        &config,
        json!({
            "movies": [movies],
            "shows": [],
            "state": state,
            "api_key": api_key,
            "listen": listen,
        })
        .to_string(),
    )
    .unwrap();

    let mut child = KillOnDrop(
        Command::new(env!("CARGO_BIN_EXE_corrosion"))
            .arg(&config)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let base = format!("http://{listen}");
        let auth = format!(
            "MediaBrowser Client=\"Roku\", Device=\"Roku\", Version=\"1.2\", Token=\"{api_key}\""
        );

        // Wait for startup scan to finish so the movie is indexed.
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(res) = http.get(format!("{base}/health")).send().await
                && res.status().is_success()
                && let Ok(v) = res.json::<Value>().await
                && v["healthy"] == true
                && v["scanning"] == false
            {
                break;
            }
            assert!(Instant::now() < deadline, "server did not become ready");
            tokio::time::sleep(Duration::from_millis(25)).await;
        }

        let items: Value = http
            .get(format!("{base}/Items"))
            .header("authorization", &auth)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let item_id = items["Items"][0]["Id"].as_str().unwrap().to_owned();

        for ticks in [1_000_u64, 555_555_u64] {
            let res = http
                .post(format!("{base}/Sessions/Playing/Progress"))
                .header("authorization", &auth)
                .json(&json!({"ItemId": item_id, "PositionTicks": ticks}))
                .send()
                .await
                .unwrap();
            assert_eq!(res.status(), 204);
        }

        let before: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
        let admin = "fe33aa1c45244eff8b212fe6dbd319cb";
        assert_eq!(
            before["users"][admin]["watch"][&item_id]["PlaybackPositionTicks"],
            1_000
        );

        // Send SIGTERM and verify clean exit with buffered progress persisted.
        let status = Command::new("kill")
            .args(["-TERM", &child.0.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success());

        let exit_deadline = Instant::now() + Duration::from_secs(5);
        let exit = loop {
            if let Some(exit) = child.0.try_wait().unwrap() {
                break exit;
            }
            assert!(
                Instant::now() < exit_deadline,
                "server did not exit on SIGTERM"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        assert!(exit.success(), "expected clean exit, got {exit:?}");

        let after: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
        assert_eq!(
            after["users"][admin]["watch"][&item_id]["PlaybackPositionTicks"],
            555_555
        );
    });
}
