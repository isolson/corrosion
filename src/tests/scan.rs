use super::*;
use std::{os::unix::fs::symlink, path::Path};

fn fixture(name: &str, to: &Path) {
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::copy(format!("tests/fixtures/{name}"), to).unwrap();
}
// (Type, Codec, Width, Height, Channels) for each stream.
fn summary(streams: &[V]) -> Vec<(String, String, V, V, V)> {
    streams
        .iter()
        .filter(|s| s["Type"] != "Subtitle")
        .map(|s| {
            (
                s["Type"].as_str().unwrap().into(),
                s["Codec"].as_str().unwrap().into(),
                s["Width"].clone(),
                s["Height"].clone(),
                s["Channels"].clone(),
            )
        })
        .collect()
}
fn video(codec: &str) -> (String, String, V, V, V) {
    ("Video".into(), codec.into(), json!(160), json!(90), V::Null)
}
fn audio(codec: &str, channels: u64) -> (String, String, V, V, V) {
    (
        "Audio".into(),
        codec.into(),
        V::Null,
        V::Null,
        json!(channels),
    )
}

#[test]
fn container_headers_report_codecs_size_channels_and_duration() {
    for (name, streams, ticks) in [
        // moov after mdat
        (
            "h264-aac.mp4",
            vec![video("h264"), audio("aac", 2)],
            10_000_000,
        ),
        // faststart, hvc1 sample entry, dac3
        (
            "hevc-ac3.mp4",
            vec![video("hevc"), audio("ac3", 6)],
            10_190_000,
        ),
        // vp09 sample entry, dec3
        (
            "vp9-eac3.mp4",
            vec![video("vp9"), audio("eac3", 6)],
            10_190_000,
        ),
        (
            "dual.mkv",
            vec![video("hevc"), audio("aac", 2), audio("ac3", 2)],
            10_270_000,
        ),
        (
            "h264-dts.mkv",
            vec![video("h264"), audio("dts", 6)],
            4_060_000,
        ),
        ("blue.webm", vec![video("vp9")], 30_000_000),
    ] {
        let f = fs::File::open(format!("tests/fixtures/{name}")).unwrap();
        let len = f.metadata().unwrap().len();
        let tracks = if name.ends_with(".mp4") {
            container::mp4(&f, len)
        } else {
            container::mkv(&f, len)
        }
        .unwrap_or_else(|| panic!("{name}"));
        assert_eq!(summary(&tracks.streams), streams, "{name}");
        assert_eq!(tracks.ticks, ticks, "{name}");
    }
}

#[test]
fn container_headers_tolerate_truncated_and_foreign_input() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cut");
    for name in [
        "h264-aac.mp4",
        "hevc-ac3.mp4",
        "dual.mkv",
        "h264-dts.mkv",
        "blue.ts",
    ] {
        let data = fs::read(format!("tests/fixtures/{name}")).unwrap();
        for end in (0..data.len()).step_by(61) {
            fs::write(&path, &data[..end]).unwrap();
            let f = fs::File::open(&path).unwrap();
            let len = end as u64;
            let _ = (container::mp4(&f, len), container::mkv(&f, len));
        }
    }
    let ts = fs::File::open("tests/fixtures/blue.ts").unwrap();
    assert!(container::mkv(&ts, 5640).is_none());
}

#[test]
fn unchanged_files_reuse_cached_probes_and_changes_are_detected() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    let shows = dir.path().join("Shows");
    fixture("h264-aac.mp4", &movies.join("A/A.mp4"));
    fixture("dual.mkv", &movies.join("B/B.mkv"));
    fixture("vp9-eac3.mp4", &shows.join("Show/Season 1/E1.mp4"));
    let scan = |cache: &library::Probes| {
        library::scan(
            std::slice::from_ref(&movies),
            std::slice::from_ref(&shows),
            cache,
            &Default::default(),
            &[],
            &Default::default(),
            "",
        )
    };
    let streams = |s: &library::Scan, name: &str| {
        let it = s
            .items
            .iter()
            .find(|i| i.path.file_name().unwrap() == name)
            .unwrap();
        summary(it.data()["MediaStreams"].as_array().unwrap())
    };
    let cold = scan(&Default::default());
    assert_eq!(cold.probed, 3);
    let warm = scan(&cold.probes);
    assert_eq!(warm.probed, 0);
    assert_eq!(
        warm.items.iter().map(|i| i.data()).collect::<Vec<_>>(),
        cold.items.iter().map(|i| i.data()).collect::<Vec<_>>()
    );

    // Same size and mtime: the cached probe wins and the file is not read.
    let a = movies.join("A/A.mp4");
    let mtime = a.metadata().unwrap().modified().unwrap();
    let len = a.metadata().unwrap().len() as usize;
    fs::write(&a, vec![0u8; len]).unwrap();
    fs::File::options()
        .write(true)
        .open(&a)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    let hit = scan(&warm.probes);
    assert_eq!(hit.probed, 0);
    assert_eq!(streams(&hit, "A.mp4"), vec![video("h264"), audio("aac", 2)]);

    // A new mtime forces a probe of that file only.
    fs::File::options()
        .write(true)
        .open(&a)
        .unwrap()
        .set_modified(mtime + Duration::from_secs(1))
        .unwrap();
    let changed = scan(&hit.probes);
    assert_eq!(changed.probed, 1);
    assert!(streams(&changed, "A.mp4").is_empty());

    // Deleted files leave the index and the cache; added files are probed.
    fs::remove_file(movies.join("B/B.mkv")).unwrap();
    fixture("h264-dts.mkv", &movies.join("C/C.mkv"));
    let next = scan(&changed.probes);
    assert_eq!(next.probed, 1);
    assert!(!next.items.iter().any(|i| i.path.ends_with("B/B.mkv")));
    assert!(!next.probes.keys().any(|p| p.ends_with("B/B.mkv")));
    assert_eq!(
        streams(&next, "C.mkv"),
        vec![video("h264"), audio("dts", 6)]
    );
    assert_eq!(next.probes.len(), 3);
}

fn config(dir: &Path, movies: &Path) -> Config {
    serde_json::from_value(json!({
        "movies": [movies],
        "state": dir.join("state"),
        "api_key": id(),
    }))
    .unwrap()
}

#[test]
fn persisted_index_loads_without_scanning_and_survives_corruption() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    fixture("h264-aac.mp4", &movies.join("Film.mp4"));
    let cache = library::cache_path(&dir.path().join("state"));

    // Missing cache: start empty, scan, persist privately.
    let app = Server::new(config(dir.path(), &movies));
    assert!(app.items.read().unwrap().is_empty());
    app.scan_now();
    assert_eq!(app.items.read().unwrap().len(), 2);
    let mode = fs::metadata(&cache).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let leftovers = fs::read_dir(dir.path()).unwrap().flatten();
    let leftovers = leftovers
        .filter(|e| !["thumb-cache", "subtitle-cache"].contains(&&*e.file_name().to_string_lossy()))
        .count();
    assert_eq!(leftovers, 2, "no temporary files remain");

    // Warm start: items are present before any scan touches the library.
    let warm = Server::new(config(dir.path(), &movies));
    assert_eq!(warm.items.read().unwrap().len(), 2);

    // Items load only under a configured root, checked in canonical form.
    let other = dir.path().join("Other");
    fs::create_dir_all(&other).unwrap();
    let mut cfg = config(dir.path(), &movies);
    cfg.movies.push(other.clone());
    assert_eq!(Server::new(cfg).items.read().unwrap().len(), 2);
    let moved = Server::new(config(dir.path(), &other));
    assert!(moved.items.read().unwrap().is_empty());
    assert_eq!(library::load_scan_caches(&moved.cfg).0.len(), 1);
    let mut forged: V = serde_json::from_slice(&fs::read(&cache).unwrap()).unwrap();
    forged["items"][1]["root"] = json!("/");
    forged["items"][1]["path"] = json!("/etc/hosts");
    fs::write(&cache, forged.to_string()).unwrap();
    let app = Server::new(config(dir.path(), &movies));
    let roots = app
        .items
        .read()
        .unwrap()
        .iter()
        .map(|i| i.path.clone())
        .collect::<Vec<_>>();
    assert_eq!(roots, [movies.canonicalize().unwrap()]);

    // Corrupt or truncated cache: start empty, then rebuild on scan.
    let whole = fs::read(&cache).unwrap();
    for bad in [&b"{not json"[..], &whole[..40], &b""[..]] {
        fs::write(&cache, bad).unwrap();
        let app = Server::new(config(dir.path(), &movies));
        assert!(app.items.read().unwrap().is_empty());
        app.scan_now();
        assert_eq!(app.items.read().unwrap().len(), 2);
    }
}

#[test]
fn single_listing_scanner_rejects_symlinked_media_art_subtitles_and_nfo() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Movies");
    let outside = dir.path().join("outside");
    fixture("dual.mkv", &root.join("Film/Film.mkv"));
    fixture("dual.mkv", &outside.join("Hidden.mkv"));
    fs::write(
        outside.join("film.nfo"),
        "<movie><title>Leaked</title></movie>",
    )
    .unwrap();
    fs::write(
        outside.join("sub.srt"),
        "1\n00:00:01,000 --> 00:00:02,000\nx",
    )
    .unwrap();
    image::RgbImage::new(4, 6)
        .save(outside.join("art.png"))
        .unwrap();
    let film = root.join("Film");
    symlink(outside.join("Hidden.mkv"), film.join("Linked.mkv")).unwrap();
    symlink(outside.join("film.nfo"), film.join("Film.nfo")).unwrap();
    symlink(outside.join("sub.srt"), film.join("Film.en.srt")).unwrap();
    symlink(outside.join("art.png"), film.join("poster.png")).unwrap();
    symlink(&outside, root.join("LinkedDir")).unwrap();

    let scan = library::scan(
        std::slice::from_ref(&root),
        &[],
        &Default::default(),
        &Default::default(),
        &[],
        &Default::default(),
        "",
    );
    let paths = scan
        .items
        .iter()
        .map(|i| i.path.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        paths,
        vec![
            root.canonicalize().unwrap(),
            film.canonicalize().unwrap().join("Film.mkv")
        ]
    );
    let data = scan.items[1].data();
    assert_eq!(data["Name"], "Film");
    assert!(data["ImageTags"]["Primary"].is_null());
    assert!(
        !data["MediaStreams"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["Type"] == "Subtitle")
    );
    assert_eq!(scan.probes.len(), 1);
}

#[tokio::test]
async fn cached_items_still_refuse_paths_that_became_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    fixture("dual.mkv", &movies.join("Film/Film.mkv"));
    Server::new(config(dir.path(), &movies)).scan_now();
    // Swap the folder for a symlink after indexing, then load the stale index.
    let moved = dir.path().join("moved");
    fs::rename(movies.join("Film"), &moved).unwrap();
    symlink(&moved, movies.join("Film")).unwrap();
    let app = Server::new(config(dir.path(), &movies));
    let k = app.items.read().unwrap()[1].key.clone();
    let base = serve(app.clone().router()).await;
    let res = Client::new()
        .get(format!("{base}/Videos/{k}/stream"))
        .header("x-emby-token", &app.cfg.api_key)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
}

// The listener answers while the first scan is blocked, and cached items are
// served meanwhile. The scan result replaces them when it finishes.
#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn health_and_cached_items_answer_while_the_first_scan_runs() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    fixture("dual.mkv", &movies.join("Old.mkv"));
    Server::new(config(dir.path(), &movies)).scan_now();
    fixture("h264-aac.mp4", &movies.join("New.mp4"));

    let app = Server::new(config(dir.path(), &movies));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    // Hold the scan gate so the background scan cannot finish.
    let block = app.scan_gate.lock().unwrap();
    tokio::spawn(start(app.clone(), listener));
    let http = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let get = |path: &str| {
        http.get(format!("{base}{path}"))
            .header("x-emby-token", &app.cfg.api_key)
    };
    let health = value(get("/health")).await;
    assert_eq!(health, json!({"healthy":true,"scanning":true}));
    let names = |v: V| {
        v["Items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["Name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(value(get("/Items?Recursive=true")).await), ["Old"]);

    drop(block);
    for _ in 0..200 {
        if value(get("/health")).await["scanning"] == false {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(value(get("/health")).await["scanning"], false);
    let mut now = names(value(get("/Items?Recursive=true")).await);
    now.sort();
    assert_eq!(now, ["New", "Old"]);
}

// A root that cannot be listed (mount not ready, permission error, missing)
// keeps its previous items and probes. A readable empty root has no items.
#[test]
fn unreadable_roots_keep_their_index_and_empty_roots_do_not() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    let shows = dir.path().join("Shows");
    fixture("h264-aac.mp4", &movies.join("A/A.mp4"));
    fixture("vp9-eac3.mp4", &shows.join("Show/Season 1/E1.mp4"));
    let scan = |prev: &library::Scan| {
        library::scan(
            std::slice::from_ref(&movies),
            std::slice::from_ref(&shows),
            &prev.probes,
            &prev.nfos,
            &prev.items,
            &Default::default(),
            "",
        )
    };
    let keys = |s: &library::Scan| s.items.iter().map(|i| i.key.clone()).collect::<Vec<_>>();
    let first = library::scan(
        std::slice::from_ref(&movies),
        std::slice::from_ref(&shows),
        &Default::default(),
        &Default::default(),
        &[],
        &Default::default(),
        "",
    );
    assert_eq!((first.items.len(), first.unreadable), (6, 0));

    let mode = |m| fs::set_permissions(&movies, fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    let denied = scan(&first);
    mode(0o755);
    assert_eq!((denied.unreadable, denied.probed), (1, 0));
    assert_eq!(keys(&denied), keys(&first));
    assert_eq!(denied.probes.len(), 2);

    let away = dir.path().join("away");
    fs::rename(&movies, &away).unwrap();
    let missing = scan(&denied);
    fs::rename(&away, &movies).unwrap();
    assert_eq!(missing.unreadable, 1);
    assert_eq!(keys(&missing), keys(&first));
    assert_eq!(missing.probes.len(), 2);

    fs::remove_dir_all(movies.join("A")).unwrap();
    let empty = scan(&missing);
    assert_eq!(empty.unreadable, 0);
    let kinds = empty.items.iter().map(|i| i.kind()).collect::<Vec<_>>();
    assert_eq!(
        kinds,
        [
            "CollectionFolder",
            "CollectionFolder",
            "Series",
            "Season",
            "Episode"
        ]
    );
    assert_eq!(empty.probes.len(), 1);
}

fn mp4_with_duration(scale: u32, duration: u64) -> Vec<u8> {
    let atom = |kind: &[u8], body: &[u8]| {
        [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
    };
    let mut mvhd = vec![1, 0, 0, 0];
    mvhd.extend([0; 16]);
    mvhd.extend(scale.to_be_bytes());
    mvhd.extend(duration.to_be_bytes());
    let moov = atom(b"moov", &atom(b"mvhd", &mvhd));
    [atom(b"ftyp", b"isom\0\0\0\0"), moov].concat()
}
fn mkv_with_duration(scale: u64, duration: f64) -> Vec<u8> {
    let el = |id: &[u8], body: &[u8]| {
        let size = (body.len() as u64 | 1 << 56).to_be_bytes();
        [id, &size[..], body].concat()
    };
    let info = [
        el(&[0x2A, 0xD7, 0xB1], &scale.to_be_bytes()),
        el(&[0x44, 0x89], &duration.to_bits().to_be_bytes()),
    ]
    .concat();
    let track = el(
        &[0xAE],
        &[el(&[0x83], &[1]), el(&[0x86], b"V_VP9")].concat(),
    );
    let segment = [
        el(&[0x15, 0x49, 0xA9, 0x66], &info),
        el(&[0x16, 0x54, 0xAE, 0x6B], &track),
    ];
    [
        el(&[0x1A, 0x45, 0xDF, 0xA3], &[]),
        el(&[0x18, 0x53, 0x80, 0x67], &segment.concat()),
    ]
    .concat()
}

#[test]
fn run_time_ticks_stay_within_a_signed_64_bit_value() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f");
    let ticks = |data: Vec<u8>, mkv: bool| {
        fs::write(&path, &data).unwrap();
        let f = fs::File::open(&path).unwrap();
        let len = data.len() as u64;
        let t = if mkv {
            container::mkv(&f, len)
        } else {
            container::mp4(&f, len)
        };
        t.unwrap().ticks
    };
    let max = i64::MAX as u64;
    assert_eq!(ticks(mp4_with_duration(1, u64::MAX - 1), false), max);
    assert_eq!(ticks(mp4_with_duration(1000, 90_000), false), 900_000_000);
    for (duration, want) in [
        (1e300, max),
        (f64::INFINITY, max),
        (f64::NAN, 0),
        (-5.0, 0),
        (f64::NEG_INFINITY, 0),
        (1500.0, 15_000_000),
    ] {
        assert_eq!(
            ticks(mkv_with_duration(1_000_000, duration), true),
            want,
            "{duration}"
        );
    }
    assert_eq!(ticks(mkv_with_duration(u64::MAX, 1e10), true), max);
}

// A client that gives up on /Library/Refresh must not release the scan lock
// while its scan still runs. A second refresh waits instead of overlapping.
#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn abandoned_refresh_keeps_the_scan_lock_until_its_scan_ends() {
    use std::sync::atomic::Ordering::SeqCst;
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    fixture("dual.mkv", &movies.join("Film.mkv"));
    let app = Server::new(config(dir.path(), &movies));
    app.scan_now();
    app.scans[1].store(0, SeqCst);
    let base = serve(app.clone().router()).await;
    let http = |timeout| {
        Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(timeout))
            .build()
            .unwrap()
    };
    let token = app.cfg.api_key.clone();
    let refresh = |timeout| {
        http(timeout)
            .post(format!("{base}/Library/Refresh"))
            .header("x-emby-token", &token)
            .send()
    };
    let scanning = || async {
        let h = http(2000)
            .get(format!("{base}/health"))
            .send()
            .await
            .unwrap();
        h.json::<V>().await.unwrap()["scanning"] == true
    };
    // Block the scan, then let the first client time out and disconnect.
    let block = app.scan_gate.lock().unwrap();
    assert!(refresh(300).await.is_err());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(app.scans[0].load(SeqCst), 1);
    assert!(scanning().await, "lock released while the scan still runs");
    let second = tokio::spawn(refresh(10_000));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(app.scans[1].load(SeqCst), 1, "scans overlapped");
    assert!(scanning().await);
    drop(block);
    assert_eq!(second.await.unwrap().unwrap().status(), 204);
    assert!(!scanning().await);
    assert_eq!(app.scans[1].load(SeqCst), 1, "scans overlapped");
    assert_eq!(library::load_scan_caches(&app.cfg).0.len(), 1);
}

// cargo test --release scan_benchmark -- --ignored --nocapture
#[test]
#[ignore]
fn scan_benchmark() {
    let dir = tempfile::tempdir().unwrap();
    let (movies, shows) = (dir.path().join("Movies"), dir.path().join("Shows"));
    let names = [
        "h264-aac.mp4",
        "hevc-ac3.mp4",
        "vp9-eac3.mp4",
        "dual.mkv",
        "h264-dts.mkv",
    ];
    for i in 0..500 {
        let name = names[i % names.len()];
        let ext = name.rsplit('.').next().unwrap();
        let (d, stem) = if i % 2 == 0 {
            (movies.join(format!("Film {i}")), format!("Film {i}"))
        } else {
            let season = format!("Show {}/Season {}", i % 10, i % 3 + 1);
            (shows.join(season), format!("Episode {i}"))
        };
        fixture(name, &d.join(format!("{stem}.{ext}")));
        let nfo = format!("<movie><title>{stem}</title><mpaa>PG</mpaa></movie>");
        fs::write(d.join(format!("{stem}.nfo")), nfo).unwrap();
        fs::write(
            d.join(format!("{stem}.en.srt")),
            "1\n00:00:01,000 --> 00:00:02,000\nx",
        )
        .unwrap();
        if i % 2 == 0 {
            image::RgbImage::new(4, 6)
                .save(d.join("poster.jpg"))
                .unwrap();
        }
    }
    let mut cache = library::Probes::new();
    let mut nfos = library::Nfos::new();
    let mut prev = Vec::new();
    for run in ["cold", "warm", "warm"] {
        let t = Instant::now();
        let scan = library::scan(
            std::slice::from_ref(&movies),
            std::slice::from_ref(&shows),
            &cache,
            &nfos,
            &prev,
            &Default::default(),
            "",
        );
        let n = (scan.items.len(), scan.probed, scan.nfo_read);
        eprintln!(
            "{run}: {} items, {} probed, {} NFOs read, {:?}",
            n.0,
            n.1,
            n.2,
            t.elapsed()
        );
        cache = scan.probes;
        nfos = scan.nfos;
        prev = scan.items;
    }
}

#[test]
fn hidden_files_and_folders_are_never_indexed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Movies");
    fixture("dual.mkv", &root.join("Film/Film.mkv"));
    for hidden in [
        "Film/.remux_Film.mkv",
        "Film/._Film.mkv",
        ".Trash-1000/Old/Old.mkv",
        ".hidden/Other.mkv",
    ] {
        fixture("dual.mkv", &root.join(hidden));
    }
    image::RgbImage::new(4, 6)
        .save(root.join("Film/._poster.png"))
        .unwrap();
    let scan = library::scan(
        std::slice::from_ref(&root),
        &[],
        &Default::default(),
        &Default::default(),
        &[],
        &Default::default(),
        "",
    );
    let names = scan
        .items
        .iter()
        .map(|i| i.path.file_name().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(names, ["Movies", "Film.mkv"]);
    assert!(scan.items[1].data()["ImageTags"]["Primary"].is_null());
}

// A capped user who may see an episode must also be able to load its parent backdrop.
#[test]
fn parent_backdrop_links_only_when_the_series_is_no_stricter() {
    let dir = tempfile::tempdir().unwrap();
    let shows = dir.path().join("Shows");
    let series = shows.join("Bare");
    fixture("dual.mkv", &series.join("Season 1/E1.mkv"));
    fs::write(
        series.join("Season 1/E1.nfo"),
        "<episodedetails><mpaa>G</mpaa><episode>1</episode></episodedetails>",
    )
    .unwrap();
    image::RgbImage::new(16, 8)
        .save(series.join("fanart.png"))
        .unwrap();
    let episode = || {
        let scan = library::scan(
            &[],
            std::slice::from_ref(&shows),
            &Default::default(),
            &Default::default(),
            &[],
            &Default::default(),
            "",
        );
        let e = scan.items.iter().find(|i| i.kind() == "Episode").unwrap();
        e.data().clone()
    };
    // An unrated series is hidden from capped users who see the G episode.
    assert!(episode()["ParentBackdropItemId"].is_null());
    fs::write(series.join("tvshow.nfo"), "<tvshow><mpaa>G</mpaa></tvshow>").unwrap();
    let e = episode();
    assert_eq!(e["ParentBackdropItemId"], e["SeriesId"]);
    assert_eq!(e["ParentBackdropImageTags"].as_array().unwrap().len(), 1);
}

// Warm scans reuse parsed NFOs by (path, size, mtime) and never open them.
// A change or a symlink invalidates the entry; fail-closed ratings hold.
#[test]
fn unchanged_nfos_are_not_reread_and_changes_or_symlinks_invalidate_them() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    let shows = dir.path().join("Shows");
    fixture("h264-aac.mp4", &movies.join("A/A.mp4"));
    fixture("vp9-eac3.mp4", &shows.join("Show/Season 1/E1.mp4"));
    let nfo = movies.join("A/A.nfo");
    let write = |body: &str| fs::write(&nfo, body).unwrap();
    write("<movie><title>Alpha</title><mpaa>PG</mpaa><genre>Drama</genre></movie>");
    fs::write(
        shows.join("Show/tvshow.nfo"),
        "<tvshow><title>The Show</title><mpaa>TV-PG</mpaa></tvshow>",
    )
    .unwrap();
    fs::write(
        shows.join("Show/Season 1/E1.nfo"),
        "<episodedetails><title>Opener</title><mpaa>TV-G</mpaa></episodedetails>",
    )
    .unwrap();
    let empty = library::Scan {
        complete: true,
        items: vec![],
        probes: Default::default(),
        nfos: Default::default(),
        probed: 0,
        nfo_read: 0,
        unreadable: 0,
    };
    let scan = |prev: &library::Scan| {
        library::scan(
            std::slice::from_ref(&movies),
            std::slice::from_ref(&shows),
            &prev.probes,
            &prev.nfos,
            &prev.items,
            &Default::default(),
            "",
        )
    };
    let movie = |s: &library::Scan| {
        let it = s.items.iter().find(|i| i.kind() == "Movie").unwrap();
        (
            it.data()["Name"].as_str().unwrap().to_owned(),
            it.strictness(),
        )
    };
    let names = |s: &library::Scan| {
        let mut v = s
            .items
            .iter()
            .map(|i| i.data()["Name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        v.sort();
        v
    };
    let cold = scan(&empty);
    assert_eq!(cold.nfo_read, 3);
    assert_eq!(cold.nfos.len(), 3);
    assert_eq!(movie(&cold), ("Alpha".into(), 10));
    let warm = scan(&cold);
    assert_eq!(warm.nfo_read, 0);
    assert_eq!(names(&warm), names(&cold));
    assert_eq!(warm.items[1].data()["Genres"], json!(["Drama"]));
    assert_eq!(movie(&warm), ("Alpha".into(), 10));

    // A new size, then the same size with a new mtime, are read again.
    write("<movie><title>Alpha Two</title><mpaa>R</mpaa></movie>");
    let changed = scan(&warm);
    assert_eq!(changed.nfo_read, 1);
    assert_eq!(movie(&changed), ("Alpha Two".into(), 17));
    write("<movie><title>Alpha Six</title><mpaa>R</mpaa></movie>");
    let later = std::time::SystemTime::now() + Duration::from_secs(60);
    fs::File::options()
        .write(true)
        .open(&nfo)
        .unwrap()
        .set_modified(later)
        .unwrap();
    let touched = scan(&changed);
    assert_eq!(touched.nfo_read, 1);
    assert_eq!(movie(&touched), ("Alpha Six".into(), 17));

    // An empty rating stays unrated, cold and warm: only uncapped users see it.
    write("<movie><title>Alpha</title><mpaa></mpaa></movie>");
    let unrated = scan(&touched);
    assert_eq!(movie(&unrated), ("Alpha".into(), u32::MAX));
    let unrated = scan(&unrated);
    assert_eq!(unrated.nfo_read, 0);
    assert_eq!(movie(&unrated), ("Alpha".into(), u32::MAX));

    // A symlinked NFO is never read, even with a cached entry for its path.
    let outside = dir.path().join("outside.nfo");
    fs::write(&outside, "<movie><title>Leak</title><mpaa>G</mpaa></movie>").unwrap();
    fs::remove_file(&nfo).unwrap();
    symlink(&outside, &nfo).unwrap();
    let linked = scan(&unrated);
    assert_eq!(linked.nfo_read, 0);
    assert_eq!(movie(&linked), ("A".into(), u32::MAX));
    assert!(!linked.nfos.keys().any(|p| p.ends_with("A.nfo")));

    // Invalid XML parses to no fields, and the cache keeps that result.
    fs::remove_file(&nfo).unwrap();
    write("<movie><title>Broken");
    let broken = scan(&linked);
    assert_eq!(broken.nfo_read, 1);
    assert_eq!(movie(&broken), ("A".into(), u32::MAX));
    assert_eq!(scan(&broken).nfo_read, 0);
    assert_eq!(movie(&scan(&broken)), ("A".into(), u32::MAX));
}

#[tokio::test]
async fn radarr_and_sonarr_kodi_metadata_and_media_updated_end_to_end() {
    let png = |to: &Path, w: u32, h: u32| {
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        image::RgbImage::new(w, h).save(to).unwrap();
    };
    let s = Site::new(json!({})).await;
    let root = s._dir.path();

    // Radarr Kodi/Emby movie output: <stem>.nfo with "Rated PG-13", <stem>-poster/fanart.
    let movie_dir = root.join("Movies/Arrival (2016) {tmdb-329865}");
    let movie_mp4 = movie_dir.join("Arrival (2016) Bluray-1080p.mp4");
    fixture("h264-aac.mp4", &movie_mp4);
    fs::write(
        movie_mp4.with_extension("nfo"),
        "<movie><title>Arrival</title><mpaa>Rated PG-13</mpaa><year>2016</year><plot>Linguist meets visitors.</plot><genre>Sci-Fi</genre></movie>",
    )
    .unwrap();
    png(
        &movie_dir.join("Arrival (2016) Bluray-1080p-poster.png"),
        12,
        18,
    );
    png(
        &movie_dir.join("Arrival (2016) Bluray-1080p-fanart.png"),
        32,
        18,
    );

    // Sonarr Kodi/Emby TV output: tvshow.nfo with US:TV-Y7, season posters in series root,
    // episode NFO with <aired> and no <mpaa>, plus <stem>-thumb.png.
    let show = root.join("Shows/Cartoon");
    fs::create_dir_all(show.join("Season 1")).unwrap();
    fs::create_dir_all(show.join("Season 0")).unwrap();
    fs::write(
        show.join("tvshow.nfo"),
        "<tvshow><title>Cartoon Show</title><mpaa>US:TV-Y7</mpaa><premiered>2024-01-10</premiered><genre>Animation</genre></tvshow>",
    )
    .unwrap();
    png(&show.join("poster.png"), 12, 18);
    png(&show.join("fanart.png"), 32, 18);
    png(&show.join("season01-poster.png"), 10, 15);
    png(&show.join("season-specials-poster.png"), 14, 21);

    let ep1 = show.join("Season 1/Cartoon - S01E01 - First Day.mp4");
    fixture("h264-aac.mp4", &ep1);
    fs::write(
        ep1.with_extension("nfo"),
        "<episodedetails><title>First Day</title><season>1</season><episode>1</episode><aired>2024-03-15</aired><plot>Pilot plot.</plot></episodedetails>",
    )
    .unwrap();
    png(
        &show.join("Season 1/Cartoon - S01E01 - First Day-thumb.png"),
        16,
        9,
    );

    let spec = show.join("Season 0/Cartoon - S00E01 - Holiday.mp4");
    fixture("h264-aac.mp4", &spec);
    fs::write(
        spec.with_extension("nfo"),
        "<episodedetails><title>Holiday Special</title><season>0</season><episode>1</episode><aired>2024-12-20</aired></episodedetails>",
    )
    .unwrap();

    // Symlinked season02-poster in series root must be ignored.
    let ep2 = show.join("Season 2/Cartoon - S02E01 - Return.mp4");
    fixture("h264-aac.mp4", &ep2);
    let outside = root.join("outside-poster.png");
    png(&outside, 12, 18);
    symlink(&outside, show.join("season02-poster.png")).unwrap();

    // Explicit unrated episode under TV-Y7 series must remain blocked for capped users.
    let unrated = show.join("Season 1/Cartoon - S01E02 - Unrated.mp4");
    fixture("h264-aac.mp4", &unrated);
    fs::write(
        unrated.with_extension("nfo"),
        "<episodedetails><title>Unrated Cut</title><season>1</season><episode>2</episode><mpaa>NR</mpaa></episodedetails>",
    )
    .unwrap();

    // Create a capped kids user (cap=7) and verify non-admin cannot call Media/Updated.
    let kid = s
        .post(
            "/account/users",
            json!({"Username":"kid7","MaxParentalRatingScore":7}),
        )
        .await;
    let pw = s
        .post("/account/passwords", json!({"UserId":kid["Id"]}))
        .await;
    let login = value(
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":"kid7","Pw":pw["Password"]})),
    )
    .await;
    let kid_req = |method, path: &str| {
        s.public(method, path)
            .header("x-emby-token", login["AccessToken"].as_str().unwrap())
    };
    expect(kid_req("POST", "/Library/Media/Updated"), 403).await;

    // Radarr/Sonarr Connect webhook triggers scan via POST /Library/Media/Updated.
    expect(
        s.req("POST", "/Library/Media/Updated")
            .json(&json!({"Updates":[{"Path":movie_mp4,"UpdateType":"Created"}]})),
        204,
    )
    .await;

    // Admin sees Arrival with parsed "Rated PG-13" + local poster/backdrop.
    let arrival = s.get("/Items?SearchTerm=Arrival").await["Items"][0].clone();
    assert_eq!(arrival["Name"], "Arrival");
    assert_eq!(arrival["OfficialRating"], "Rated PG-13");
    assert_eq!(arrival["Genres"], json!(["Sci-Fi"]));
    assert!(!arrival["ImageTags"]["Primary"].is_null());
    assert!(!arrival["BackdropImageTags"].as_array().unwrap().is_empty());

    // Capped user (cap=7) cannot see Arrival (PG-13=13) or the explicit NR episode,
    // but sees Cartoon Show (US:TV-Y7=7), its seasons, and its Sonarr episodes.
    assert!(
        value(kid_req("GET", "/Items?SearchTerm=Arrival")).await["Items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let cartoon = value(kid_req("GET", "/Items?SearchTerm=Cartoon")).await["Items"][0].clone();
    let cid = dashed(&cartoon["Id"]);
    assert_eq!(cartoon["Name"], "Cartoon Show");
    assert_eq!(cartoon["OfficialRating"], "US:TV-Y7");

    let seasons = value(kid_req("GET", &format!("/Shows/{cid}/Seasons"))).await["Items"]
        .as_array()
        .unwrap()
        .clone();
    let s0 = seasons.iter().find(|x| x["IndexNumber"] == 0).unwrap();
    let s1 = seasons.iter().find(|x| x["IndexNumber"] == 1).unwrap();
    let s2 = seasons.iter().find(|x| x["IndexNumber"] == 2).unwrap();
    // Series-root season posters served for Season 0 and Season 1; symlinked Season 2 skipped.
    assert!(!s0["ImageTags"]["Primary"].is_null());
    assert!(!s1["ImageTags"]["Primary"].is_null());
    assert!(s2["ImageTags"]["Primary"].is_null());
    let s1_img = expect(
        kid_req(
            "GET",
            &format!("/Items/{}/Images/Primary", dashed(&s1["Id"])),
        ),
        200,
    )
    .await;
    assert_eq!(
        s1_img.bytes().await.unwrap(),
        fs::read(show.join("season01-poster.png")).unwrap()
    );
    let s0_img = expect(
        kid_req(
            "GET",
            &format!("/Items/{}/Images/Primary", dashed(&s0["Id"])),
        ),
        200,
    )
    .await;
    assert_eq!(
        s0_img.bytes().await.unwrap(),
        fs::read(show.join("season-specials-poster.png")).unwrap()
    );

    // Episodes inherit US:TV-Y7 rating, parse <aired> as PremiereDate, and serve -thumb.png.
    let eps = value(kid_req("GET", &format!("/Shows/{cid}/Episodes"))).await["Items"]
        .as_array()
        .unwrap()
        .clone();
    let mut ep_names: Vec<&str> = eps.iter().map(|e| e["Name"].as_str().unwrap()).collect();
    ep_names.sort();
    assert_eq!(
        ep_names,
        ["Cartoon - S02E01 - Return", "First Day", "Holiday Special"]
    );
    let first = eps.iter().find(|e| e["Name"] == "First Day").unwrap();
    assert_eq!(first["OfficialRating"], "US:TV-Y7");
    assert_eq!(first["PremiereDate"], "2024-03-15T00:00:00.0000000Z");
    assert_eq!(first["ProductionYear"], 2024);
    assert!(!first["ImageTags"]["Primary"].is_null());
    expect(
        kid_req("GET", &format!("/Videos/{}/stream", dashed(&first["Id"]))),
        200,
    )
    .await;
}

// Matroska chapters: (start ns, name, hidden) atoms in one edition.
fn mkv_chapter_edition(flags: &[(&[u8], u8)], atoms: &[(u64, Option<&str>, bool)]) -> Vec<u8> {
    let el = |id: &[u8], body: &[u8]| {
        let size = (body.len() as u64 | 1 << 56).to_be_bytes();
        [id, &size[..], body].concat()
    };
    let mut body: Vec<u8> = flags.iter().flat_map(|(id, v)| el(id, &[*v])).collect();
    for (start, name, hidden) in atoms {
        let mut atom = el(&[0x91], &start.to_be_bytes());
        if *hidden {
            atom.extend(el(&[0x98], &[1]));
        }
        if let Some(name) = name {
            atom.extend(el(&[0x80], &el(&[0x85], name.as_bytes())));
        }
        body.extend(el(&[0xB6], &atom));
    }
    el(&[0x45, 0xB9], &body)
}
// Info and Tracks, then the Chapters element either before the first cluster
// or after it, where only the SeekHead points to it.
fn mkv_with_chapters(editions: &[Vec<u8>], after_cluster: bool) -> Vec<u8> {
    let el = |id: &[u8], body: &[u8]| {
        let size = (body.len() as u64 | 1 << 56).to_be_bytes();
        [id, &size[..], body].concat()
    };
    let info = el(
        &[0x15, 0x49, 0xA9, 0x66],
        &el(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()),
    );
    let tracks = el(
        &[0x16, 0x54, 0xAE, 0x6B],
        &el(
            &[0xAE],
            &[el(&[0x83], &[1]), el(&[0x86], b"V_VP9")].concat(),
        ),
    );
    let chapters = el(&[0x10, 0x43, 0xA7, 0x70], &editions.concat());
    let cluster = el(&[0x1F, 0x43, 0xB6, 0x75], &el(&[0xE7], &[0]));
    let seek = |offset: u64| {
        el(
            &[0x11, 0x4D, 0x9B, 0x74],
            &el(
                &[0x4D, 0xBB],
                &[
                    el(&[0x53, 0xAB], &[0x10, 0x43, 0xA7, 0x70]),
                    el(&[0x53, 0xAC], &offset.to_be_bytes()),
                ]
                .concat(),
            ),
        )
    };
    let segment = if after_cluster {
        // The SeekHead's own length is fixed, so measure it with a placeholder offset.
        let head = seek(0).len() + info.len() + tracks.len() + cluster.len();
        [seek(head as u64), info, tracks, cluster, chapters].concat()
    } else {
        [info, tracks, chapters, cluster].concat()
    };
    [
        el(&[0x1A, 0x45, 0xDF, 0xA3], &[]),
        el(&[0x18, 0x53, 0x80, 0x67], &segment),
    ]
    .concat()
}
// Nero chpl inside moov/udta: (start in 100 ns, title).
fn mp4_with_chapters(version: u8, list: &[(u64, &str)]) -> Vec<u8> {
    let atom = |kind: &[u8], body: &[u8]| {
        [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
    };
    let mut chpl = vec![version, 0, 0, 0];
    if version >= 1 {
        chpl.extend([0; 4]);
    }
    chpl.push(list.len() as u8);
    for (start, title) in list {
        chpl.extend(start.to_be_bytes());
        chpl.push(title.len() as u8);
        chpl.extend(title.as_bytes());
    }
    let mut mvhd = vec![0; 12];
    mvhd.extend(1000u32.to_be_bytes());
    mvhd.extend(60_000u32.to_be_bytes());
    let moov = atom(
        b"moov",
        &[atom(b"mvhd", &mvhd), atom(b"udta", &atom(b"chpl", &chpl))].concat(),
    );
    [atom(b"ftyp", b"isom\0\0\0\0"), moov].concat()
}
fn chapter_list(t: &container::Tracks) -> Vec<(u64, V)> {
    t.chapters
        .iter()
        .map(|c| (c["StartPositionTicks"].as_u64().unwrap(), c["Name"].clone()))
        .collect()
}

#[test]
fn chapters_come_from_the_default_matroska_edition_and_the_mp4_chapter_list() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f");
    let read = |data: Vec<u8>, mkv: bool| {
        fs::write(&path, &data).unwrap();
        let f = fs::File::open(&path).unwrap();
        let len = data.len() as u64;
        if mkv {
            container::mkv(&f, len)
        } else {
            container::mp4(&f, len)
        }
        .unwrap()
    };
    let hidden_edition = mkv_chapter_edition(
        &[(&[0x45, 0xBD], 1)],
        &[(5_000_000_000, Some("Hidden edition"), false)],
    );
    let ordered = mkv_chapter_edition(
        &[(&[0x45, 0xDD], 1), (&[0x45, 0xDB], 1)],
        &[(1, Some("Ordered"), false)],
    );
    let main = mkv_chapter_edition(
        &[(&[0x45, 0xDB], 1)],
        &[
            (600_000_000_000, Some("Finale"), false),
            (0, Some("Opening"), false),
            (90_000_000_000, Some("Credits cut"), true),
            (61_500_000_000, None, false),
        ],
    );
    let want = vec![
        (0, json!("Opening")),
        (615_000_000, V::Null),
        (6_000_000_000, json!("Finale")),
    ];
    let editions = [hidden_edition, ordered, main];
    assert_eq!(
        chapter_list(&read(mkv_with_chapters(&editions, false), true)),
        want
    );
    assert_eq!(
        chapter_list(&read(mkv_with_chapters(&editions, true), true)),
        want,
        "via SeekHead"
    );
    // No default edition: the first visible one.
    let plain = mkv_chapter_edition(&[], &[(2_000_000_000, Some("Only"), false)]);
    assert_eq!(
        chapter_list(&read(mkv_with_chapters(&[plain], false), true)),
        [(20_000_000, json!("Only"))]
    );
    assert!(
        read(mkv_with_duration(1_000_000, 1500.), true)
            .chapters
            .is_empty()
    );

    let list = [(0, "Cold open"), (12_340_000_000, "Act One")];
    for version in [0, 1] {
        assert_eq!(
            chapter_list(&read(mp4_with_chapters(version, &list), false)),
            [(0, json!("Cold open")), (12_340_000_000, json!("Act One"))],
            "chpl v{version}"
        );
    }
    // A count past the last entry yields no chapters and keeps the rest of the probe.
    let mut overcount = mp4_with_chapters(1, &list);
    let count = overcount.windows(4).position(|w| w == b"chpl").unwrap() + 4 + 8;
    overcount[count] = 9;
    let probe = read(overcount, false);
    assert!(probe.chapters.is_empty());
    assert_eq!(probe.ticks, 600_000_000);
}

#[tokio::test]
async fn web_lists_can_skip_chapters_without_changing_playback_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    fixture("h264-aac-chapters.mp4", &movies.join("Film.mp4"));
    let app = Server::new(config(dir.path(), &movies));
    app.scan_now();
    let base = serve(app.clone().router()).await;
    let http = Client::new();
    let get = |path: &str| {
        http.get(format!("{base}{path}"))
            .header("x-emby-token", &app.cfg.api_key)
    };
    let path = "/Items?Recursive=true&IncludeItemTypes=Movie";
    let full = value(get(path)).await;
    let mut expected = full.clone();
    let item = &mut expected["Items"][0];
    let chapters = item.as_object_mut().unwrap().remove("Chapters").unwrap();
    let id = item["Id"].as_str().unwrap();
    let detail = value(get(&format!("/Items/{id}?EnableChapters=false"))).await;
    assert_eq!(detail["Chapters"], chapters);
    assert_eq!(
        value(get(&format!("{path}&EnableChapters=false"))).await,
        expected
    );
}

#[test]
fn items_carry_chapters_only_when_the_file_has_them() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    let main = mkv_chapter_edition(
        &[],
        &[(0, Some("Start")), (30_000_000_000, Some("Middle"))].map(|(t, n)| (t, n, false)),
    );
    fs::create_dir_all(movies.join("Marked")).unwrap();
    fs::write(
        movies.join("Marked/Marked.mkv"),
        mkv_with_chapters(&[main], false),
    )
    .unwrap();
    fixture("h264-aac.mp4", &movies.join("Plain/Plain.mp4"));
    let scan = library::scan(
        std::slice::from_ref(&movies),
        &[],
        &Default::default(),
        &Default::default(),
        &[],
        &Default::default(),
        "",
    );
    let movie = |name: &str| {
        scan.items
            .iter()
            .find(|i| i.data()["Name"] == name)
            .unwrap()
    };
    assert_eq!(
        movie("Marked").data()["Chapters"],
        json!([
            {"StartPositionTicks": 0, "Name": "Start", "ImageDateModified": "1970-01-01T00:00:00Z"},
            {"StartPositionTicks": 300_000_000, "Name": "Middle", "ImageDateModified": "1970-01-01T00:00:00Z"}
        ])
    );
    assert!(movie("Plain").data().get("Chapters").is_none());
}

// ffmpeg writes both a Nero chpl list and a QuickTime chapter text track.
// The list gives the chapters; the text track is not a subtitle stream.
#[test]
fn ffmpeg_chapters_read_from_chpl_and_its_chapter_track_is_not_a_subtitle() {
    let f = fs::File::open("tests/fixtures/h264-aac-chapters.mp4").unwrap();
    let tracks = container::mp4(&f, f.metadata().unwrap().len()).unwrap();
    let kinds: Vec<_> = tracks.streams.iter().map(|s| s["Type"].clone()).collect();
    assert_eq!(kinds, [json!("Video"), json!("Audio")]);
    assert_eq!(
        chapter_list(&tracks),
        [
            (0, json!("Cold Open")),
            (4_000_000, json!("The Climb")),
            (7_000_000, json!("Summit"))
        ]
    );
}

// One 3840x1600 video track with `fourcc` and an optional Dolby Vision config box.
fn dv_mp4(fourcc: &[u8; 4], config: Option<(&[u8; 4], u8, u8)>) -> Vec<u8> {
    let atom = |kind: &[u8], body: &[u8]| {
        [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
    };
    let mut entry = vec![0; 78];
    entry[24..28].copy_from_slice(&[0x0F, 0x00, 0x06, 0x40]);
    if let Some((name, profile, compat)) = config {
        // version 1.0, profile and level 6, rpu and bl present, compatibility id.
        let bits = u16::from(profile) << 9 | 6 << 3 | 0b101;
        let record = [&[1, 0][..], &bits.to_be_bytes(), &[compat << 4], &[0; 19]].concat();
        entry.extend(atom(name, &record));
    }
    let stsd = atom(
        b"stsd",
        &[&[0; 4][..], &1u32.to_be_bytes(), &atom(fourcc, &entry)].concat(),
    );
    let hdlr = atom(b"hdlr", &[&[0; 8][..], b"vide", &[0; 13]].concat());
    let minf = atom(b"minf", &atom(b"stbl", &stsd));
    let trak = atom(b"trak", &atom(b"mdia", &[hdlr, minf].concat()));
    let moov = atom(b"moov", &trak);
    [atom(b"ftyp", b"isom\0\0\0\0"), moov].concat()
}

#[test]
fn dolby_vision_mp4_reports_the_base_codec_and_range() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dv.mp4");
    let none = V::Null;
    for (fourcc, config, codec, range, kind, profile) in [
        // Profile 8.1: HDR10 base layer.
        (
            b"dvh1",
            Some((b"dvcC", 8, 1)),
            "hevc",
            "HDR",
            "DOVIWithHDR10",
            json!(8),
        ),
        (
            b"hvc1",
            Some((b"dvcC", 8, 1)),
            "hevc",
            "HDR",
            "DOVIWithHDR10",
            json!(8),
        ),
        (
            b"dvhe",
            Some((b"dvcC", 8, 4)),
            "hevc",
            "HDR",
            "DOVIWithHLG",
            json!(8),
        ),
        // Profile 9: SDR H.264 base layer.
        (
            b"dva1",
            Some((b"dvcC", 9, 2)),
            "h264",
            "SDR",
            "DOVIWithSDR",
            json!(9),
        ),
        // Profile 5: no compatible base layer.
        (
            b"dvh1",
            Some((b"dvcC", 5, 0)),
            "hevc",
            "HDR",
            "DOVI",
            json!(5),
        ),
        (b"dvhe", None, "hevc", "HDR", "DOVI", none.clone()),
        // Plain HEVC has no range fields.
        (b"hvc1", None, "hevc", "", "", none.clone()),
    ] {
        fs::write(&path, dv_mp4(fourcc, config)).unwrap();
        let f = fs::File::open(&path).unwrap();
        let s = &container::mp4(&f, f.metadata().unwrap().len())
            .unwrap()
            .streams[0];
        let tag = std::str::from_utf8(fourcc).unwrap();
        assert_eq!(s["Codec"], codec, "{tag}");
        assert_eq!(
            (s["Width"].clone(), s["Height"].clone()),
            (json!(3840), json!(1600))
        );
        assert_eq!(s["VideoRange"].as_str().unwrap_or(""), range, "{tag}");
        assert_eq!(s["VideoRangeType"].as_str().unwrap_or(""), kind, "{tag}");
        assert_eq!(s["DvProfile"], profile, "{tag}");
    }
}

// Upgrading from a version 1 `.library` cache serves existing items immediately
// and reuses cached probes and NFOs without re-probing unchanged files.
#[tokio::test]
async fn version_1_library_cache_serves_immediately_and_reuses_probes_and_nfos() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    let shows = dir.path().join("Shows");
    let movie_dir = movies.join("Alpha (2020)");
    let movie_file = movie_dir.join("Alpha (2020).mp4");
    let movie_nfo = movie_dir.join("Alpha (2020).nfo");
    let movie_srt = movie_dir.join("Alpha (2020).en.srt");
    let ep_dir = shows.join("Drift/Season 01");
    let ep_file = ep_dir.join("Drift S01E01.mp4");
    fixture("h264-aac-chapters.mp4", &movie_file);
    fixture("h264-aac.mp4", &ep_file);
    fs::write(
        &movie_nfo,
        "<movie><title>Alpha Rising</title><plot>A climb.</plot><mpaa>PG-13</mpaa><genre>Drama</genre><year>2020</year><premiered>2020-05-01</premiered></movie>",
    )
    .unwrap();
    fs::write(&movie_srt, "1\n00:00:01,000 --> 00:00:02,000\nHi\n").unwrap();

    let c_movies = fs::canonicalize(&movies).unwrap();
    let c_shows = fs::canonicalize(&shows).unwrap();
    let c_movie = fs::canonicalize(&movie_file).unwrap();
    let c_nfo = fs::canonicalize(&movie_nfo).unwrap();
    let c_srt = fs::canonicalize(&movie_srt).unwrap();
    let c_ep = fs::canonicalize(&ep_file).unwrap();
    let stat = |p: &Path| {
        let m = fs::symlink_metadata(p).unwrap();
        (m.len(), (m.mtime(), m.mtime_nsec()))
    };
    let (m_size, m_mtime) = stat(&c_movie);
    let (n_size, n_mtime) = stat(&c_nfo);
    let (e_size, e_mtime) = stat(&c_ep);
    let m_key = hash(&c_movie.to_string_lossy())[..32].to_owned();
    let e_key = hash(&c_ep.to_string_lossy())[..32].to_owned();
    let s_key = hash(&c_shows.join("Drift").to_string_lossy())[..32].to_owned();
    let sn_key = hash(&c_shows.join("Drift/Season 01").to_string_lossy())[..32].to_owned();

    let v1_streams = json!([
        {"Type":"Video","Codec":"h264","Width":160,"Height":90,"Index":0},
        {"Type":"Audio","Codec":"aac","Channels":2,"Index":1},
        {"Type":"Subtitle","Codec":"subrip","Language":"eng","IsExternal":true,"IsTextSubtitleStream":true,"Index":2}
    ]);
    let v1_chapters = json!([
        {"StartPositionTicks":0,"Name":"Cold Open"},
        {"StartPositionTicks":4000000,"Name":"The Climb"}
    ]);
    let v1_cache = json!({
        "version": 1,
        "items": [
            {
                "path": c_movie,
                "root": c_movies,
                "key": m_key,
                "data": {
                    "Id": m_key,
                    "Name": "Alpha Rising",
                    "Type": "Movie",
                    "IsFolder": false,
                    "ParentId": hash(&c_movies.to_string_lossy())[..32],
                    "Overview": "A climb.",
                    "ProductionYear": 2020,
                    "PremiereDate": "2020-05-01T00:00:00.0000000Z",
                    "Genres": ["Drama"],
                    "OfficialRating": "PG-13",
                    "PrimaryImageAspectRatio": 0.6666666666666666,
                    "ImageTags": {},
                    "BackdropImageTags": [],
                    "Chapters": v1_chapters,
                    "MediaStreams": v1_streams,
                    "MediaSources": [{
                        "Id": m_key,
                        "Container": "mp4",
                        "Size": m_size,
                        "RunTimeTicks": 10000000,
                        "MediaStreams": v1_streams
                    }]
                },
                "images": {},
                "subs": { "2": c_srt },
                "rating": { "Known": 13 },
                "modified": null
            },
            {
                "path": c_ep,
                "root": c_shows,
                "key": e_key,
                "data": {
                    "Id": e_key,
                    "Name": "Drift S01E01",
                    "Type": "Episode",
                    "IsFolder": false,
                    "ParentId": sn_key,
                    "SeriesId": s_key,
                    "SeriesName": "Drift",
                    "SeasonId": sn_key,
                    "IndexNumber": 1,
                    "ParentIndexNumber": 1,
                    "Overview": "",
                    "Genres": [],
                    "OfficialRating": "",
                    "PrimaryImageAspectRatio": 0.6666666666666666,
                    "ImageTags": {},
                    "BackdropImageTags": [],
                    "MediaStreams": [],
                    "MediaSources": [{
                        "Id": e_key,
                        "Container": "mp4",
                        "Size": e_size,
                        "RunTimeTicks": 10000000,
                        "MediaStreams": []
                    }]
                },
                "images": {},
                "subs": {},
                "rating": "Missing",
                "modified": null
            }
        ],
        "probes": {
            c_movie.to_string_lossy().into_owned(): {
                "size": m_size,
                "mtime": m_mtime,
                "streams": [
                    {"Type":"Video","Codec":"h264","Width":160,"Height":90},
                    {"Type":"Audio","Codec":"aac","Channels":2}
                ],
                "ticks": 10000000,
                "chapters": v1_chapters,
                "version": 4
            },
            c_ep.to_string_lossy().into_owned(): {
                "size": e_size,
                "mtime": e_mtime,
                "streams": [
                    {"Type":"Video","Codec":"h264","Width":160,"Height":90},
                    {"Type":"Audio","Codec":"aac","Channels":2}
                ],
                "ticks": 10000000,
                "chapters": [],
                "version": 4
            }
        },
        "nfos": {
            c_nfo.to_string_lossy().into_owned(): {
                "size": n_size,
                "mtime": n_mtime,
                "fields": {
                    "title": "Alpha Rising",
                    "plot": "A climb.",
                    "mpaa": "PG-13",
                    "year": "2020",
                    "premiered": "2020-05-01"
                },
                "genres": ["Drama"],
                "streams": [],
                "version": 4
            }
        }
    });

    let cfg = Config {
        movies: vec![movies],
        shows: vec![shows],
        state: dir.path().join("state.json"),
        origin: "https://tv.example.com".into(),
        api_key: "k".repeat(64),
        listen: "127.0.0.1:0".into(),
        ..Default::default()
    };
    fs::write(
        library::cache_path(&cfg.state),
        serde_json::to_vec(&v1_cache).unwrap(),
    )
    .unwrap();

    // First boot serves immediately from the version 1 cache before any scan runs.
    let app = Server::new(cfg);
    let get = |uri: &str| {
        let app = app.clone();
        let uri = uri.to_owned();
        async move {
            let req = Request::builder()
                .uri(&uri)
                .header("x-emby-token", &app.cfg.api_key)
                .body(Body::empty())
                .unwrap();
            let res = handle(State(app), req).await;
            assert_eq!(res.status(), 200);
            let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap();
            serde_json::from_slice::<V>(&bytes).unwrap()
        }
    };
    let movies_res = get("/Items?IncludeItemTypes=Movie&Recursive=true").await;
    assert_eq!(movies_res["TotalRecordCount"], 1);
    let item = &movies_res["Items"][0];
    assert_eq!(item["Name"], "Alpha Rising");
    assert_eq!(item["Overview"], "A climb.");
    assert_eq!(item["ProductionYear"], 2020);
    assert_eq!(item["PremiereDate"], "2020-05-01T00:00:00.0000000Z");
    assert_eq!(item["OfficialRating"], "PG-13");
    assert_eq!(item["Genres"], json!(["Drama"]));
    assert_eq!(item["Chapters"].as_array().unwrap().len(), 2);
    assert!(
        item["MediaStreams"]
            .as_array()
            .unwrap()
            .iter()
            .any(|st| st["Type"] == "Subtitle" && st["Language"] == "eng")
    );
    let eps_res = get("/Items?IncludeItemTypes=Episode&Recursive=true").await;
    assert_eq!(eps_res["TotalRecordCount"], 1);
    assert_eq!(eps_res["Items"][0]["SeriesName"], "Drift");

    // The first scan reuses cached probes and NFOs without re-opening unchanged files.
    let (probes, nfos) = library::load_scan_caches(&app.cfg);
    let prev = app.items.read().unwrap().clone();
    let imported = library::Imported::load(&app.cfg.state);
    let scan = library::scan(
        &app.cfg.movies,
        &app.cfg.shows,
        &probes,
        &nfos,
        &prev,
        &imported,
        &app.tag_key,
    );
    assert_eq!(scan.probed, 0);
    assert_eq!(scan.nfo_read, 0);
    library::save(&app.cfg, &scan).unwrap();

    // Saving upgrades the cache to version 2, which loads cleanly on the next start.
    let saved: V =
        serde_json::from_slice(&fs::read(library::cache_path(&app.cfg.state)).unwrap()).unwrap();
    assert_eq!(saved["version"], 2);
    assert!(
        library::load_items(&app.cfg, &app.tag_key)
            .iter()
            .any(|i| i.key == m_key)
    );
}

fn mp4_atom(kind: &[u8], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
}
fn audio_trak(object: u8, handler: &[u8], udta: &[u8]) -> Vec<u8> {
    let config = [&[4, 13, object][..], &[0; 12]].concat();
    let es = [&[0, 0, 0, 0, 3, 18, 0, 0, 0][..], &config].concat();
    let mut entry = vec![0; 28];
    entry[17] = 6;
    entry.extend(mp4_atom(b"esds", &es));
    let stsd = [&[0, 0, 0, 0, 0, 0, 0, 1][..], &mp4_atom(b"mp4a", &entry)].concat();
    let hdlr = mp4_atom(
        b"hdlr",
        &[&[0; 8][..], b"soun", &[0; 12], handler, &[0]].concat(),
    );
    let minf = mp4_atom(b"minf", &mp4_atom(b"stbl", &mp4_atom(b"stsd", &stsd)));
    let mut mdia = mp4_atom(b"mdia", &[hdlr, minf].concat());
    if !udta.is_empty() {
        mdia.extend(mp4_atom(b"udta", udta));
    }
    mp4_atom(b"trak", &mdia)
}

// DTS in an mp4a entry is named by its esds object type. ffmpeg writes such files.
#[test]
fn mp4_audio_reports_dts_and_commentary() {
    let role = b"\0\0\0\0urn:mpeg:dash:role:2011\0commentary\0";
    let moov = [
        audio_trak(0xA9, b"Commentary", &mp4_atom(b"name", b"DTS-LolHD")),
        audio_trak(0xA5, b"Main", &mp4_atom(b"name", b"Commentary")),
        audio_trak(0xAD, b"", &mp4_atom(b"kind", role)),
    ]
    .concat();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.mp4");
    fs::write(&path, mp4_atom(b"moov", &moov)).unwrap();
    let f = fs::File::open(&path).unwrap();
    let got = container::mp4(&f, f.metadata().unwrap().len())
        .unwrap()
        .streams;
    let field = |k: &str| got.iter().map(|s| s[k].clone()).collect::<Vec<_>>();
    assert_eq!(field("Codec"), [json!("dts"), json!("ac3"), json!("opus")]);
    assert_eq!(field("Channels")[0], 6);
    assert_eq!(
        field("Title"),
        [json!("DTS-LolHD"), json!("Commentary"), V::Null]
    );
    assert_eq!(field("IsCommentary"), [V::Null, V::Null, json!(true)]);
}

#[test]
fn mp4_audio_skips_commentary_named_only_in_the_handler() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Film.mp4");
    let moov = [
        audio_trak(0x40, b"Commentary", &[]),
        audio_trak(0x40, b"Main", &[]),
    ]
    .concat();
    fs::write(&path, mp4_atom(b"moov", &moov)).unwrap();
    let scan = library::scan(
        &[dir.path().to_owned()],
        &[],
        &Default::default(),
        &Default::default(),
        &[],
        &Default::default(),
        "",
    );
    let film = scan
        .items
        .iter()
        .find(|i| i.path.ends_with("Film.mp4"))
        .unwrap();
    let source = &film.data()["MediaSources"][0];
    assert_eq!(source["DefaultAudioStreamIndex"], 1);
    assert_eq!(source["MediaStreams"][0]["Title"], "Commentary");
    assert_eq!(source["MediaStreams"][1]["Title"], "Main");
}

#[test]
fn matroska_audio_reports_title_and_commentary_flag() {
    let el = |id: &[u8], body: &[u8]| {
        [id, &(body.len() as u64 | 1 << 56).to_be_bytes()[..], body].concat()
    };
    let track = el(
        &[0xAE],
        &[
            el(&[0x83], &[2]),
            el(&[0x86], b"A_AC3"),
            el(&[0x53, 0x6E], b"Cast"),
            el(&[0x55, 0xAF], &[1]),
        ]
        .concat(),
    );
    let bytes = [
        el(&[0x1A, 0x45, 0xDF, 0xA3], &[]),
        el(
            &[0x18, 0x53, 0x80, 0x67],
            &el(&[0x16, 0x54, 0xAE, 0x6B], &track),
        ),
    ]
    .concat();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.mkv");
    fs::write(&path, bytes).unwrap();
    let f = fs::File::open(&path).unwrap();
    let s = &container::mkv(&f, f.metadata().unwrap().len())
        .unwrap()
        .streams[0];
    assert_eq!(
        (&s["Title"], &s["IsCommentary"]),
        (&json!("Cast"), &json!(true))
    );
}

fn genre_config(root: &Path) -> Config {
    let file = root.join("rules.json");
    fs::write(
        &file,
        json!({
            "overrides":[{"kind":"Series","title":"City Clinic","year":2021,"genre":"Medical"}],
            "assignments":[
                {"kind":"Movie","title":"Far Away","year":2001,"genre":"Adventure"},
                {"kind":"Movie","title":"Far Away","year":2020,"genre":"Science Fiction"},
                {"kind":"Series","title":"City Clinic","year":2021,"genre":"Comedy"}
            ],
            "rules":[
                {"genre":"Family","all":["Animation","Family"]},
                {"genre":"Mystery","any":["Mystery"],"phrases":["private detective"]},
                {"genre":"Comedy","any":["Comedy"]}
            ],
            "fallback":"Unclassified"
        })
        .to_string(),
    )
    .unwrap();
    parse_config(json!({"movies":[root.join("Movies")],"shows":[root.join("Shows")],"state":root.join("state"),
        "api_key":id(),"genre_rules_file":file,"scan_interval_seconds":900}).to_string().as_bytes()).unwrap()
}

fn check_genre(app: &App, kind: &str, genre: &str) {
    let items = app.items.read().unwrap();
    let mut count = 0;
    for it in items.iter().filter(|i| i.kind() == kind) {
        count += 1;
        assert_eq!(it.data()["Genres"], json!([genre]));
        assert_eq!(
            it.data()["GenreItems"],
            json!([{"Name":genre,"Id":&hash(genre)[..32]}])
        );
    }
    assert!(count > 0);
}

#[test]
fn genre_rules_survive_remux_restart_and_preserve_source_tags() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let movies = root.join("Movies");
    let old = movies.join("Far Away (2020).mkv");
    fixture("dual.mkv", &old);
    let series = root.join("Shows/City Clinic (2021)");
    fixture("h264-aac.mp4", &series.join("Season 1/Visit S01E01.mp4"));
    let side = series.join("tvshow.nfo");
    let xml = "<tvshow><genre>Comedy</genre><genre>Drama</genre></tvshow>";
    fs::write(&side, xml).unwrap();
    let app = Server::new(genre_config(root));
    app.scan_now();
    check_genre(&app, "Movie", "Science Fiction");
    fs::rename(old, root.join("original.mkv")).unwrap();
    fixture("h264-aac.mp4", &movies.join("Far.Away.2020.1080p.mp4"));
    app.scan_now();
    let warm = Server::new(genre_config(root));
    for a in [&app, &warm] {
        check_genre(a, "Movie", "Science Fiction");
        for kind in ["Series", "Season", "Episode"] {
            check_genre(a, kind, "Medical");
        }
    }
    assert_eq!(fs::read_to_string(side).unwrap(), xml);
    let mut raw = genre_config(root);
    raw.genre_rules = None;
    let unmodified = Server::new(raw);
    assert_eq!(
        unmodified
            .items
            .read()
            .unwrap()
            .iter()
            .find(|i| i.kind() == "Series")
            .unwrap()
            .data()["Genres"],
        json!(["Comedy", "Drama"])
    );
}

#[tokio::test]
async fn genre_periodic_scan_picks_up_manual_files_and_late_metadata() {
    let d = tempfile::tempdir().unwrap();
    let movies = d.path().join("Movies");
    let app = Server::new(genre_config(d.path()));
    let lock = app.refresh.clone().lock_owned().await;
    let task = tokio::spawn(periodic_scan(
        Arc::downgrade(&app),
        Duration::from_millis(10),
    ));
    fixture("h264-aac.mp4", &movies.join("Far Away.mp4"));
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert!(app.items.read().unwrap().is_empty());
    drop(lock);
    let side = movies.join("movie.nfo");
    for (xml, expected) in [
        ("", "Unclassified"),
        (
            "<plot>A private detective investigates</plot><genre>Comedy</genre>",
            "Mystery",
        ),
        (
            "<genre>Comedy</genre><genre>Animation</genre><genre>Family</genre>",
            "Family",
        ),
        ("<year>2001</year><genre>Comedy</genre>", "Adventure"),
    ] {
        if !xml.is_empty() {
            fs::write(&side, format!("<movie>{xml}</movie>")).unwrap();
        }
        tokio::time::timeout(Duration::from_secs(5), async {
            while !app
                .items
                .read()
                .unwrap()
                .iter()
                .any(|i| i.kind() == "Movie" && i.data()["Genres"] == json!([expected]))
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        check_genre(&app, "Movie", expected);
    }
    task.abort();
}

#[test]
fn genre_validation_rejects_invalid_rules_and_busy_loops() {
    assert!(parse_config(br#"{"scan_interval_seconds":1}"#).is_err());
    assert!(
        library::genres::Rules::parse(
            br#"{"assignments":[],"overrides":[],"rules":[{"genre":"Drama"}],"fallback":"Other"}"#
        )
        .is_none()
    );
}

#[test]
fn genre_remux_without_original_sidecar_reuses_last_pick_until_metadata_returns() {
    let d = tempfile::tempdir().unwrap();
    let movies = d.path().join("Movies");
    let old = movies.join("Example (2022).mkv");
    fixture("dual.mkv", &old);
    fs::write(
        old.with_extension("nfo"),
        "<movie><genre>Mystery</genre></movie>",
    )
    .unwrap();
    let app = Server::new(genre_config(d.path()));
    app.scan_now();
    check_genre(&app, "Movie", "Mystery");
    let new = old.with_extension("mp4");
    fs::remove_file(old.with_extension("nfo")).unwrap();
    fs::rename(old, d.path().join("original.mkv")).unwrap();
    fixture("h264-aac.mp4", &new);
    app.scan_now();
    check_genre(&app, "Movie", "Mystery");
    let warm = Server::new(genre_config(d.path()));
    check_genre(&warm, "Movie", "Mystery");
    warm.scan_now();
    check_genre(&warm, "Movie", "Mystery");

    let mut cfg = genre_config(d.path());
    cfg.genre_rules = library::genres::Rules::parse(
        br#"{"overrides":[],"assignments":[{"kind":"Movie","title":"Example","year":2022,"genre":"Other"}],"rules":[],"fallback":"Other"}"#,
    );
    check_genre(&Server::new(cfg), "Movie", "Other");

    fs::write(
        new.with_extension("nfo"),
        "<movie><genre>Comedy</genre></movie>",
    )
    .unwrap();
    warm.scan_now();
    check_genre(&warm, "Movie", "Comedy");
}

#[test]
fn genre_tag_loss_on_same_path_and_split_phrase_use_fallback() {
    let d = tempfile::tempdir().unwrap();
    let movie = d.path().join("Movies/Private.mkv");
    fixture("dual.mkv", &movie);
    let nfo = movie.with_extension("nfo");
    fs::write(&nfo, "<movie><genre>Comedy</genre></movie>").unwrap();
    let app = Server::new(genre_config(d.path()));
    app.scan_now();
    check_genre(&app, "Movie", "Comedy");

    fs::write(&nfo, "<movie><plot>Detective investigates</plot></movie>").unwrap();
    app.scan_now();
    check_genre(&app, "Movie", "Unclassified");
}

#[tokio::test]
async fn request_file_limits_path_and_identity_to_local_automation() {
    let s = Site::new(json!({})).await;
    let path = s.app.cfg.movies[0].join("film.mkv").canonicalize().unwrap();
    let metadata = path.with_extension("nfo");
    let movie = s.movie().await;
    let id = movie["Id"].as_str().unwrap();
    let route = format!("/Library/RequestFile/{id}");
    expect(s.public("GET", &route), 401).await;
    expect(s.req("GET", &route).header("x-corrosion-public", "1"), 401).await;
    expect(
        s.public("GET", &route)
            .header("x-emby-token", &s.app.cfg.api_key),
        403,
    )
    .await;
    expect(s.req("POST", &route), 403).await;
    expect(s.req("GET", &route), 404).await;
    fs::write(
        &metadata,
        r#"<movie><uniqueid type="tmdb">75</uniqueid></movie>"#,
    )
    .unwrap();
    let response = expect(s.req("GET", &route), 200).await;
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let item: V = response.json().await.unwrap();
    assert_eq!(item["ProviderIds"]["Tmdb"], "75");
    assert_eq!(item["Path"], json!(path));
    assert_eq!(item["MediaSources"][0]["Id"], id);
    assert_eq!(
        item["MediaSources"][0]["Size"],
        fs::metadata(&path).unwrap().len()
    );
    assert_eq!(item["MediaSources"][0]["SupportsDirectPlay"], true);
    let public = s.get(&format!("/Items/{id}")).await;
    assert!(public.get("Path").is_none() && public.get("ProviderIds").is_none());
    for malformed in [
        "<movie><tmdbid>0</tmdbid></movie>",
        "<movie><tmdbid>1</tmdbid><tmdbid>2</tmdbid></movie>",
        "<movie><tmdbid>1<!-- -->2</tmdbid></movie>",
        "<movie><tmdbid>2</tmdbid>",
        "<tvshow><tmdbid>2</tmdbid></tvshow>",
    ] {
        fs::write(&metadata, malformed).unwrap();
        expect(s.req("GET", &route), 404).await;
    }
    fs::write(
        &metadata,
        format!(
            "<movie><tmdbid>1</tmdbid>{}</movie>",
            " ".repeat(512 * 1024)
        ),
    )
    .unwrap();
    expect(s.req("GET", &route), 404).await;
    fs::write(&metadata, "<movie><tmdbid>75</tmdbid></movie>").unwrap();
    fs::write(&path, b"changed").unwrap();
    expect(s.req("GET", &route), 404).await;
}

#[tokio::test]
async fn request_file_checks_the_parent_and_episode_sidecars() {
    let s = Site::new(json!({})).await;
    let series = s.app.cfg.shows[0].join("Drama");
    let show = series.join("tvshow.nfo");
    let episode = series.join("Season 1/episode.nfo");
    let items = s
        .get("/Items?IncludeItemTypes=Episode&Recursive=true")
        .await;
    let id = items["Items"][0]["Id"].as_str().unwrap();
    let route = format!("/Library/RequestFile/{id}");
    fs::write(&episode,r#"<episodedetails><season>1</season><episode>1</episode><uniqueid type="tvdb">107</uniqueid></episodedetails>"#).unwrap();
    expect(s.req("GET", &route), 404).await;
    fs::write(&show, "\u{feff}<tvshow><tvdbid>42</tvdbid></tvshow>").unwrap();
    let item = s.get(&route).await;
    assert_eq!(item["SeriesProviderIds"]["Tvdb"], "42");
    assert_eq!(item["ProviderIds"]["Tvdb"], "107");
    assert_eq!(item["ParentIndexNumber"], 1);
    assert_eq!(item["IndexNumber"], 1);
    fs::write(&episode,"<episodedetails><season>2</season><episode>1</episode><tvdbid>107</tvdbid></episodedetails>").unwrap();
    expect(s.req("GET", &route), 404).await;
    let moved = episode.with_extension("other");
    fs::rename(&episode, &moved).unwrap();
    fs::write(&moved,"<episodedetails><season>1</season><episode>1</episode><tvdbid>107</tvdbid></episodedetails>").unwrap();
    symlink(moved, &episode).unwrap();
    expect(s.req("GET", &route), 404).await;
}

#[tokio::test]
async fn request_file_only_uses_movie_nfo_for_a_matching_folder() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("movies");
    let folder = movies.join("movie-75");
    let film = folder.join("movie-75.mp4");
    fixture("h264-aac.mp4", &film);
    fixture("h264-aac.mp4", &folder.join("other.mp4"));
    fs::write(
        folder.join("movie.nfo"),
        r#"<movie><uniqueid type="tmdb">75</uniqueid></movie>"#,
    )
    .unwrap();
    let s = Site::new(json!({"movies":[movies]})).await;
    let route = |path: &Path| {
        format!(
            "/Library/RequestFile/{}",
            &hash(path.canonicalize().unwrap().to_str().unwrap())[..32]
        )
    };
    let lookup = route(&film);
    assert_eq!(s.get(&lookup).await["ProviderIds"]["Tmdb"], "75");
    expect(s.req("GET", &route(&folder.join("other.mp4"))), 404).await;
    symlink("missing", film.with_extension("nfo")).unwrap();
    expect(s.req("GET", &lookup), 404).await;
}

#[tokio::test]
async fn request_inventory_requires_a_complete_scan_and_coalesces_split_series() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("movies");
    let first = dir.path().join("shows");
    let other = dir.path().join("next");
    let film = movies.join("movie-75/movie-75.mp4");
    fixture("h264-aac.mp4", &film);
    fs::write(
        film.parent().unwrap().join("movie.nfo"),
        "<movie><tmdbid>75</tmdbid></movie>",
    )
    .unwrap();
    let put = |root: &Path, n: u32, provider: u64| {
        let folder = root.join("show");
        let path = folder.join(format!("Season 01/S01E{n:02}.mp4"));
        fixture("h264-aac.mp4", &path);
        fs::write(
            folder.join("tvshow.nfo"),
            "<tvshow><tvdbid>42</tvdbid></tvshow>",
        )
        .unwrap();
        fs::write(path.with_extension("nfo"),format!("<episodedetails><season>1</season><episode>{n}</episode><tvdbid>{provider}</tvdbid></episodedetails>")).unwrap();
    };
    put(&first, 1, 107);
    put(&other, 1, 107);
    put(&other, 2, 108);
    let s =
        Site::new(json!({"movies":[movies],"shows":[first,other],"request_inventory":true})).await;
    let route = "/Library/RequestInventory/Series/42";
    expect(s.public("GET", route), 401).await;
    expect(s.req("GET", route).header("x-corrosion-public", "1"), 401).await;
    expect(s.req("POST", route), 403).await;
    expect(
        s.public("GET", route)
            .header("x-emby-token", &s.app.cfg.api_key),
        403,
    )
    .await;
    for bad in ["Movie/0", "Series/0", "Episode/42"] {
        expect(
            s.req("GET", &format!("/Library/RequestInventory/{bad}")),
            400,
        )
        .await;
    }
    let series = s.get(route).await;
    assert_eq!(series["Episodes"], json!([[1, 1, 107], [1, 2, 108]]));
    assert_eq!(series["Present"], true);
    assert_eq!(series["Roots"].as_array().unwrap().len(), 2);
    assert!(!series.to_string().contains(dir.path().to_str().unwrap()));
    let absent = s.get("/Library/RequestInventory/Series/43").await;
    assert_eq!(absent["Complete"], true);
    assert_eq!(absent["Present"], false);
    assert_eq!(
        s.get("/Library/RequestInventory/Movie/75").await["Present"],
        true
    );
    assert_eq!(
        s.get("/Library/RequestInventory/Movie/76").await["Present"],
        false
    );
    let guard = s.app.refresh.lock().await;
    expect(s.req("GET", route), 503).await;
    drop(guard);
    s.app.scan_now();
    assert_eq!(s.get(route).await, series);
    let alias = film.with_extension("nfo");
    symlink("unreadable", &alias).unwrap();
    s.app.scan_now();
    expect(s.req("GET", "/Library/RequestInventory/Movie/76"), 503).await;
    fs::rename(alias, dir.path().join("removed")).unwrap();
    put(&other, 1, 9999);
    s.app.scan_now();
    expect(s.req("GET", route), 503).await;
    put(&other, 1, 107);
    put(&other, 2, 107);
    s.app.scan_now();
    expect(s.req("GET", route), 503).await;
    put(&other, 2, 108);
    let episode = other.join("show/Season 01/S01E02.nfo");
    let single = fs::read_to_string(&episode).unwrap();
    fs::write(&episode, format!("{single}{single}")).unwrap();
    s.app.scan_now();
    expect(s.req("GET", route), 503).await;
    fs::write(&episode, single).unwrap();
    s.app.scan_now();
    assert_eq!(s.get(route).await, series);
    fs::write(first.join("show/tvshow.nfo"), "<tvshow/>").unwrap();
    s.app.scan_now();
    expect(s.req("GET", "/Library/RequestInventory/Series/43"), 503).await;
    fs::rename(&first, dir.path().join("offline")).unwrap();
    s.app.scan_now();
    expect(s.req("GET", "/Library/RequestInventory/Movie/76"), 503).await;
}

#[tokio::test]
async fn request_inventory_is_opt_in_and_rejects_unidentified_movies() {
    let s = Site::new(json!({})).await;
    let route = "/Library/RequestInventory/Movie/75";
    expect(s.req("GET", route), 404).await;
    let s = Site::new(json!({"request_inventory":true})).await;
    expect(s.req("GET", route), 503).await;
}

#[tokio::test]
async fn request_inventory_backfills_old_metadata_once_and_expires() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("films");
    let film = movies.join("sample.mp4");
    fixture("h264-aac.mp4", &film);
    fs::write(
        film.with_extension("nfo"),
        "<movie><tmdbid>75</tmdbid></movie>",
    )
    .unwrap();
    let s = Site::new(json!({"movies":[movies],"shows":[],"request_inventory":true})).await;
    let cfg = &s.app.cfg;
    let scan = |cache: &library::Probes, nfos: &library::Nfos, enabled| {
        library::scan_libraries(
            (&cfg.movies, &cfg.shows),
            cache,
            nfos,
            &[],
            &Default::default(),
            "",
            enabled,
        )
    };
    let old = scan(&Default::default(), &Default::default(), false);
    let initial = scan(&old.probes, &old.nfos, true);
    assert_eq!((initial.nfo_read, initial.probed), (1, 0));
    library::save(cfg, &initial).unwrap();
    let (cache, nfos) = library::load_scan_caches(cfg);
    let warm = scan(&cache, &nfos, true);
    assert_eq!((warm.nfo_read, warm.probed), (0, 0));
    let route = "/Library/RequestInventory/Movie/75";
    let inventory = warm.inventory(Instant::now());
    *s.app.items.write().unwrap() =
        Arc::new(library::Catalog::new(warm.items).with_inventory(inventory));
    assert_eq!(s.get(route).await["Present"], true);
    let expired = initial.inventory(Instant::now() - Duration::from_secs(1801));
    *s.app.items.write().unwrap() =
        Arc::new(library::Catalog::new(initial.items).with_inventory(expired));
    expect(s.req("GET", route), 503).await;
}

#[tokio::test]
async fn request_inventory_tracks_each_episode_in_one_file_without_claiming_playback() {
    let dir = tempfile::tempdir().unwrap();
    let shows = dir.path().join("shows");
    let show = shows.join("Test");
    let file = show.join("Season 01/S01E02-E03.mp4");
    fixture("h264-aac.mp4", &file);
    fs::write(
        show.join("tvshow.nfo"),
        "<tvshow><tvdbid>42</tvdbid></tvshow>",
    )
    .unwrap();
    let episode = |season: u32, number: u32, id: u64| {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?><episodedetails><season>{season}</season><episode>{number}</episode><tvdbid>{id}</tvdbid></episodedetails>"#
        )
    };
    let write = |tail: &str| {
        fs::write(
            file.with_extension("nfo"),
            format!("\u{feff}{}\n{tail}", episode(1, 2, 102)),
        )
        .unwrap()
    };
    write(&episode(1, 3, 103));
    let site = Site::new(json!({"movies":[],"shows":[shows],"request_inventory":true})).await;
    let route = "/Library/RequestInventory/Series/42";
    for _ in 0..2 {
        assert_eq!(
            site.get(route).await["Episodes"],
            json!([[1, 2, 102], [1, 3, 103]])
        );
        site.app.scan_now();
    }
    let items = site
        .get("/Items?IncludeItemTypes=Episode&Recursive=true")
        .await;
    let id = items["Items"][0]["Id"].as_str().unwrap();
    expect(site.req("GET", &format!("/Library/RequestFile/{id}")), 404).await;
    for bad in [
        episode(1, 3, 102),
        episode(2, 3, 103),
        episode(1, 4, 104),
        episode(1, 3, 0),
        "<movie><tmdbid>17</tmdbid></movie>".into(),
    ] {
        write(&bad);
        site.app.scan_now();
        expect(site.req("GET", route), 503).await;
        assert_eq!(
            site.get("/Library/RequestInventory/Series/43").await["Present"],
            false
        );
    }
}

#[tokio::test]
async fn request_inventory_holds_on_skipped_video_or_an_empty_mount() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("movies");
    let film = movies.join("nested/film.mp4");
    fixture("h264-aac.mp4", &film);
    fs::write(
        film.with_extension("nfo"),
        "<movie><tmdbid>75</tmdbid></movie>",
    )
    .unwrap();
    let s = Site::new(json!({"movies":[movies],"shows":[],"request_inventory":true})).await;
    let route = "/Library/RequestInventory/Movie/76";
    assert_eq!(s.get(route).await["Present"], false);
    for name in [
        "other.WMV",
        "other.mpg",
        "other.m2ts",
        "other.iso",
        "linked-film.mp4",
        "linked-folder",
    ] {
        let extra = film.with_file_name(name);
        if name.starts_with("linked") {
            symlink("offline", &extra).unwrap();
        } else {
            fs::write(&extra, b"skipped").unwrap();
        }
        s.app.scan_now();
        expect(s.req("GET", route), 503).await;
        fs::rename(&extra, dir.path().join(name)).unwrap();
        s.app.scan_now();
        assert_eq!(s.get(route).await["Present"], false);
    }
    fs::rename(film, dir.path().join("unmounted.mp4")).unwrap();
    s.app.scan_now();
    expect(s.req("GET", route), 503).await;
    let staging = movies.join(".staging");
    symlink(dir.path(), &staging).unwrap();
    s.app.scan_now();
    expect(s.req("GET", route), 503).await;
    fs::remove_file(&staging).unwrap();
    fs::create_dir(&staging).unwrap();
    s.app.scan_now();
    assert_eq!(s.get(route).await["Present"], false);
}
