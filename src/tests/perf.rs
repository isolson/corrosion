// Measurement-driven benchmarks for 10k-item catalog, artwork/logo pipelines, and Live TV hot path.
// Run with: cargo test --release -- --ignored --nocapture perf::
use super::*;
use std::sync::atomic::Ordering::SeqCst;

fn synthetic_item(
    root: &std::path::Path,
    path: &std::path::Path,
    key: String,
    data: V,
    images: Map<String, PathBuf>,
    rating_score: u32,
    modified_secs: u64,
) -> library::Item {
    library::Item::from_synthetic(root, path, key, data, images, rating_score, modified_secs)
}

fn build_10k_catalog(
    root: &std::path::Path,
    poster: &std::path::Path,
) -> (Vec<library::Item>, String, String, String) {
    let words = [
        "Shadow", "Winter", "River", "Empire", "Garden", "Storm", "Night", "Crimson", "Silver",
        "Velvet", "Silent", "Golden", "Broken", "Hidden", "Glass", "Hollow",
    ];
    let genres_pool = [
        "Drama",
        "Comedy",
        "Action",
        "Sci-Fi",
        "Thriller",
        "Horror",
        "Documentary",
        "Animation",
    ];
    let movies_root = root.join("Movies");
    let shows_root = root.join("Shows");
    let movies_view_id = hash("view-movies")[..32].to_owned();
    let shows_view_id = hash("view-shows")[..32].to_owned();

    let mut items = Vec::with_capacity(10_000);
    items.push(synthetic_item(
        &movies_root,
        &movies_root,
        movies_view_id.clone(),
        json!({
            "Id": movies_view_id,
            "Name": "Movies",
            "Type": "CollectionFolder",
            "CollectionType": "movies",
            "IsFolder": true,
            "ParentId": "",
            "Genres": [],
            "GenreItems": [],
            "ImageTags": {},
            "BackdropImageTags": [],
            "MediaSources": [],
            "MediaStreams": [],
            "RunTimeTicks": 0,
            "LocationType": "FileSystem",
            "PlayAccess": "Full"
        }),
        Map::new(),
        0,
        1_700_000_000,
    ));
    items.push(synthetic_item(
        &shows_root,
        &shows_root,
        shows_view_id.clone(),
        json!({
            "Id": shows_view_id,
            "Name": "Shows",
            "Type": "CollectionFolder",
            "CollectionType": "tvshows",
            "IsFolder": true,
            "ParentId": "",
            "Genres": [],
            "GenreItems": [],
            "ImageTags": {},
            "BackdropImageTags": [],
            "MediaSources": [],
            "MediaStreams": [],
            "RunTimeTicks": 0,
            "LocationType": "FileSystem",
            "PlayAccess": "Full"
        }),
        Map::new(),
        0,
        1_700_000_000,
    ));

    let mut first_movie_id = String::new();
    let mut poster_map = Map::new();
    poster_map.insert("Primary".into(), poster.to_path_buf());

    // 2,000 Movies
    for n in 0..2000usize {
        let k = hash(&format!("movie-{n}"))[..32].to_owned();
        if n == 0 {
            first_movie_id = k.clone();
        }
        let name = format!(
            "{} {} {}",
            words[n % words.len()],
            words[(n / words.len()) % words.len()],
            n
        );
        let g1 = genres_pool[n % genres_pool.len()];
        let g2 = genres_pool[(n + 3) % genres_pool.len()];
        let ts = 1_700_000_000u64 + (n as u64) * 3600;
        let dt =
            chrono::DateTime::<chrono::Utc>::from(std::time::UNIX_EPOCH + Duration::from_secs(ts))
                .to_rfc3339_opts(chrono::SecondsFormat::Nanos, true);
        let streams = json!([
            {"Type": "Video", "Index": 0, "Codec": "hevc", "Width": 1920, "Height": 1080},
            {"Type": "Audio", "Index": 1, "Codec": "aac", "Channels": 6}
        ]);
        let source = json!({
            "Id": k,
            "Name": format!("movie_{n}"),
            "Type": "Default",
            "Protocol": "File",
            "Container": "mkv",
            "Size": 4_000_000_000u64,
            "Bitrate": 5_900_000u64,
            "RunTimeTicks": 54_000_000_000u64,
            "MediaStreams": streams,
            "SupportsDirectPlay": true,
            "SupportsDirectStream": true,
            "SupportsTranscoding": false,
            "SupportsProbing": true,
            "IsInfiniteStream": false,
            "RequiresOpening": false,
            "RequiresClosing": false,
            "DefaultAudioStreamIndex": 1,
            "DefaultSubtitleStreamIndex": -1,
            "DirectStreamUrl": format!("/Videos/{k}/stream?Static=true")
        });
        let data = json!({
            "Id": k,
            "Name": name,
            "Type": "Movie",
            "IsFolder": false,
            "ParentId": movies_view_id,
            "LibraryId": movies_view_id,
            "ServerId": info()["Id"],
            "ProductionYear": 1990 + (n % 35),
            "OfficialRating": "PG-13",
            "Overview": "A detailed plot summary describing the characters, stakes, and setting of this film.",
            "Genres": [g1, g2],
            "GenreItems": [
                {"Name": g1, "Id": &hash(g1)[..32]},
                {"Name": g2, "Id": &hash(g2)[..32]}
            ],
            "DateCreated": dt,
            "PrimaryImageAspectRatio": 0.6667,
            "ImageTags": {"Primary": &hash(&format!("img-{n}"))[..32], "Backdrop": &hash(&format!("bg-{n}"))[..32]},
            "BackdropImageTags": [&hash(&format!("bg-{n}"))[..32]],
            "MediaType": "Video",
            "VideoType": "VideoFile",
            "Container": "mkv",
            "RunTimeTicks": 54_000_000_000u64,
            "MediaStreams": streams,
            "MediaSources": [source],
            "LocationType": "FileSystem",
            "PlayAccess": "Full"
        });
        items.push(synthetic_item(
            &movies_root,
            &movies_root.join(format!("movie_{n}.mkv")),
            k,
            data,
            if n == 0 {
                poster_map.clone()
            } else {
                Map::new()
            },
            13,
            ts,
        ));
    }

    // 86 Series, 3 Seasons each (258), 7,654 Episodes (~89 per series) => 10,000 total items
    let mut ep_count = 0usize;
    for s_idx in 0..86usize {
        let sid = hash(&format!("series-{s_idx}"))[..32].to_owned();
        let sname = format!("{} Chronicles {}", words[s_idx % words.len()], s_idx);
        let g1 = genres_pool[s_idx % genres_pool.len()];
        let s_ts = 1_710_000_000u64 + (s_idx as u64) * 86400;
        let s_dt = chrono::DateTime::<chrono::Utc>::from(
            std::time::UNIX_EPOCH + Duration::from_secs(s_ts),
        )
        .to_rfc3339_opts(chrono::SecondsFormat::Nanos, true);
        items.push(synthetic_item(
            &shows_root,
            &shows_root.join(format!("Show_{s_idx}")),
            sid.clone(),
            json!({
                "Id": sid,
                "Name": sname,
                "Type": "Series",
                "IsFolder": true,
                "ParentId": shows_view_id,
                "LibraryId": shows_view_id,
                "ServerId": info()["Id"],
                "ProductionYear": 2005 + (s_idx % 20),
                "OfficialRating": "TV-14",
                "Overview": "An acclaimed multi-season television drama.",
                "Genres": [g1],
                "GenreItems": [{"Name": g1, "Id": &hash(g1)[..32]}],
                "DateCreated": s_dt,
                "PrimaryImageAspectRatio": 0.6667,
                "ImageTags": {"Primary": &hash(&format!("sp-{s_idx}"))[..32], "Backdrop": &hash(&format!("sb-{s_idx}"))[..32]},
                "BackdropImageTags": [&hash(&format!("sb-{s_idx}"))[..32]],
                "MediaSources": [],
                "MediaStreams": [],
                "RunTimeTicks": 0,
                "LocationType": "FileSystem",
                "PlayAccess": "Full"
            }),
            Map::new(),
            14,
            s_ts,
        ));

        for season_num in 1..=3u64 {
            let season_id = hash(&format!("{sid}/{season_num}"))[..32].to_owned();
            items.push(synthetic_item(
                &shows_root,
                &shows_root.join(format!("Show_{s_idx}/Season {season_num}")),
                season_id.clone(),
                json!({
                    "Id": season_id,
                    "Name": format!("Season {season_num}"),
                    "Type": "Season",
                    "IsFolder": true,
                    "ParentId": sid,
                    "SeriesId": sid,
                    "LibraryId": shows_view_id,
                    "IndexNumber": season_num,
                    "Genres": [],
                    "GenreItems": [],
                    "ImageTags": {},
                    "BackdropImageTags": [],
                    "MediaSources": [],
                    "MediaStreams": [],
                    "RunTimeTicks": 0,
                    "LocationType": "FileSystem",
                    "PlayAccess": "Full"
                }),
                Map::new(),
                14,
                s_ts,
            ));

            let eps_in_season = if season_num < 3 { 30 } else { 29 };
            for ep_num in 1..=eps_in_season {
                ep_count += 1;
                let ek = hash(&format!("ep-{s_idx}-{season_num}-{ep_num}"))[..32].to_owned();
                let ts = 1_715_000_000u64 + (ep_count as u64) * 600;
                let dt = chrono::DateTime::<chrono::Utc>::from(
                    std::time::UNIX_EPOCH + Duration::from_secs(ts),
                )
                .to_rfc3339_opts(chrono::SecondsFormat::Nanos, true);
                let streams = json!([
                    {"Type": "Video", "Index": 0, "Codec": "h264", "Width": 1920, "Height": 1080},
                    {"Type": "Audio", "Index": 1, "Codec": "aac", "Channels": 2}
                ]);
                let ep_source = json!({
                    "Id": ek,
                    "Name": format!("S{season_num:02}E{ep_num:02}"),
                    "Type": "Default",
                    "Protocol": "File",
                    "Container": "mkv",
                    "Size": 1_500_000_000u64,
                    "Bitrate": 4_400_000u64,
                    "RunTimeTicks": 27_000_000_000u64,
                    "MediaStreams": streams,
                    "SupportsDirectPlay": true,
                    "SupportsDirectStream": true,
                    "SupportsTranscoding": false,
                    "SupportsProbing": true,
                    "IsInfiniteStream": false,
                    "RequiresOpening": false,
                    "RequiresClosing": false,
                    "DefaultAudioStreamIndex": 1,
                    "DefaultSubtitleStreamIndex": -1,
                    "DirectStreamUrl": format!("/Videos/{ek}/stream?Static=true")
                });
                items.push(synthetic_item(
                    &shows_root,
                    &shows_root.join(format!("Show_{s_idx}/Season {season_num}/S{season_num:02}E{ep_num:02}.mkv")),
                    ek.clone(),
                    json!({
                        "Id": ek,
                        "Name": format!("{} S{:02}E{:02}", words[ep_count % words.len()], season_num, ep_num),
                        "Type": "Episode",
                        "IsFolder": false,
                        "ParentId": season_id,
                        "SeasonId": season_id,
                        "SeriesId": sid,
                        "SeriesName": sname,
                        "LibraryId": shows_view_id,
                        "ParentIndexNumber": season_num,
                        "IndexNumber": ep_num,
                        "ServerId": info()["Id"],
                        "OfficialRating": "TV-14",
                        "Overview": "Episode plot summary text for benchmarking realistic payload sizes.",
                        "Genres": [g1],
                        "GenreItems": [{"Name": g1, "Id": &hash(g1)[..32]}],
                        "DateCreated": dt,
                        "PrimaryImageAspectRatio": 1.7778,
                        "ImageTags": {},
                        "BackdropImageTags": [],
                        "MediaType": "Video",
                        "VideoType": "VideoFile",
                        "Container": "mkv",
                        "RunTimeTicks": 27_000_000_000u64,
                        "MediaStreams": streams,
                        "MediaSources": [ep_source],
                        "LocationType": "FileSystem",
                        "PlayAccess": "Full"
                    }),
                    Map::new(),
                    14,
                    ts,
                ));
            }
        }
    }
    assert_eq!(items.len(), 10_000, "catalog size");
    (items, first_movie_id, movies_view_id, shows_view_id)
}

fn photo_like_image(w: u32, h: u32) -> image::RgbImage {
    // Deterministic rich texture + gradients + sharp edges (approximates real poster/backdrop entropy).
    image::RgbImage::from_fn(w, h, |x, y| {
        let fx = x as f32 / w as f32;
        let fy = y as f32 / h as f32;
        let wave = ((x as f32 * 0.09).sin() * (y as f32 * 0.07).cos() * 48.0) as i32;
        let grain =
            (((x.wrapping_mul(2654435761) ^ y.wrapping_mul(2246822519)) >> 24) as i32) % 28 - 14;
        let edge = if ((x / 40) + (y / 40)) % 7 == 0 {
            30
        } else {
            0
        };
        let r = (fx * 180.0 + 30.0) as i32 + wave + grain + edge;
        let g = (fy * 160.0 + 25.0) as i32 - wave / 2 + grain;
        let b = ((1.0 - fx * fy) * 190.0 + 20.0) as i32 + wave / 3 + grain;
        image::Rgb([
            r.clamp(0, 255) as u8,
            g.clamp(0, 255) as u8,
            b.clamp(0, 255) as u8,
        ])
    })
}

#[tokio::test]
#[ignore]
async fn perf_baseline_suite() {
    let s = Site::new(json!({})).await;
    let root = s._dir.path().canonicalize().unwrap();
    let poster = root.join("Movies/poster_hd.png");
    let backdrop = root.join("Movies/backdrop_hd.png");
    photo_like_image(1000, 1500).save(&poster).unwrap();
    photo_like_image(1920, 1080).save(&backdrop).unwrap();

    let (items, movie_id, _movies_view, shows_view) = build_10k_catalog(&root, &poster);

    // Seed realistic watch state: 50 started series (~1,200 watched episodes) + 300 movies + 8 resumable
    {
        let mut db = s.app.db.lock().unwrap();
        let watch = &mut db.users.get_mut(ADMIN).unwrap().watch;
        let mut count = 0usize;
        for n in 0..300usize {
            let k = hash(&format!("movie-{n}"))[..32].to_owned();
            watch.insert(
                k,
                auth::WatchState {
                    played: true,
                    position_ticks: 0,
                    is_favorite: n % 10 == 0,
                    last_played: Some(Arc::from(format!(
                        "2026-11-{:02}T12:00:00.000000000Z",
                        (n % 28) + 1
                    ))),
                    ..Default::default()
                },
            );
            count += 1;
        }
        for s_idx in 0..50usize {
            let watched_eps = 10 + (s_idx % 25);
            for e in 1..=watched_eps {
                let ek = hash(&format!("ep-{s_idx}-1-{e}"))[..32].to_owned();
                watch.insert(
                    ek,
                    auth::WatchState {
                        played: true,
                        position_ticks: 0,
                        is_favorite: false,
                        last_played: Some(Arc::from(format!(
                            "2026-12-{:02}T{:02}:{:02}:00.000000000Z",
                            (s_idx % 19) + 1,
                            e % 24,
                            s_idx % 60
                        ))),
                        ..Default::default()
                    },
                );
                count += 1;
            }
        }
        for n in 300..308usize {
            let k = hash(&format!("movie-{n}"))[..32].to_owned();
            watch.insert(
                k,
                auth::WatchState {
                    played: false,
                    position_ticks: 12_000_000_000,
                    is_favorite: false,
                    last_played: Some(Arc::from("2026-12-19T10:00:00.000000000Z")),
                    ..Default::default()
                },
            );
            count += 1;
        }
        eprintln!("Seeded watch entries: {count}");
    }

    let t0 = Instant::now();
    let cat = Arc::new(library::Catalog::new(items));
    eprintln!(
        "Catalog::new(10,000 items): {:.2} ms",
        t0.elapsed().as_secs_f64() * 1000.0
    );
    *s.app.items.write().unwrap() = cat;

    let endpoints = [
        (
            "Items Movies Limit=0",
            "/Items?Recursive=true&IncludeItemTypes=Movie&SortBy=SortName&Limit=0".to_owned(),
        ),
        (
            "Items Movies Limit=20 SortName",
            "/Items?Recursive=true&IncludeItemTypes=Movie&SortBy=SortName&Limit=20".to_owned(),
        ),
        (
            "Items All 10k Limit=20 DateCreated",
            "/Items?Recursive=true&SortBy=DateCreated&SortOrder=Descending&Limit=20".to_owned(),
        ),
        (
            "Items All 10k Limit=60 Start=120 SortName",
            "/Items?Recursive=true&SortBy=SortName&Limit=60&StartIndex=120".to_owned(),
        ),
        (
            "Items Series Limit=20",
            "/Items?Recursive=true&IncludeItemTypes=Series&SortBy=SortName&Limit=20".to_owned(),
        ),
        (
            "Items Movie+Series Pool (2086)",
            "/Items?Recursive=true&IncludeItemTypes=Movie,Series&SortBy=SortName".to_owned(),
        ),
        ("Shows/NextUp Limit=20", "/Shows/NextUp?Limit=20".to_owned()),
        ("Shows/NextUp (all 86)", "/Shows/NextUp".to_owned()),
        (
            "Items/Latest Shows Limit=20",
            format!("/Items/Latest?ParentId={shows_view}&Limit=20"),
        ),
        (
            "Items/{id}/Similar Limit=12",
            format!("/Items/{movie_id}/Similar?Limit=12"),
        ),
        ("UserViews", "/UserViews".to_owned()),
        ("Items/Counts", "/Items/Counts".to_owned()),
        ("Genres", "/Genres".to_owned()),
        ("Items/Filters", "/Items/Filters".to_owned()),
        (
            "Search/Hints shadow Limit=24",
            "/Search/Hints?SearchTerm=shadow&Limit=24".to_owned(),
        ),
        ("MediaSegments/{id}", format!("/MediaSegments/{movie_id}")),
        ("UserItems/Resume", "/UserItems/Resume".to_owned()),
    ];

    eprintln!("\n=== 10,000-ITEM CATALOG ENDPOINT LATENCIES (HTTP local, avg of 10 runs) ===");
    for (label, path) in &endpoints {
        // Warmup
        let _ = s.get(path).await;
        let runs = 10u32;
        let start = Instant::now();
        for _ in 0..runs {
            let _ = s.get(path).await;
        }
        let avg_ms = start.elapsed().as_secs_f64() * 1000.0 / runs as f64;
        eprintln!("  {label:<44} {avg_ms:7.2} ms");
    }

    // Full 10k catalog stream (Channels-style /Users/{id}/Items without Limit)
    {
        let path = format!("/Users/{ADMIN}/Items?Recursive=true");
        let _ = expect(s.req("GET", &path), 200)
            .await
            .bytes()
            .await
            .unwrap();
        let runs = 5u32;
        let start = Instant::now();
        let mut bytes = 0usize;
        for _ in 0..runs {
            bytes = expect(s.req("GET", &path), 200)
                .await
                .bytes()
                .await
                .unwrap()
                .len();
        }
        let avg_ms = start.elapsed().as_secs_f64() * 1000.0 / runs as f64;
        eprintln!(
            "  {:<44} {avg_ms:7.2} ms ({:.1} MB)",
            "Users/{id}/Items All 10k (streamed)",
            bytes as f64 / 1048576.0
        );
    }

    // Playback progress ticks (1 persisted + 20 buffered with 1,408 watch entries)
    {
        let body = json!({"ItemId": movie_id, "PositionTicks": 1_000_000});
        let p0 = Instant::now();
        expect(s.req("POST", "/Sessions/Playing/Progress").json(&body), 204).await;
        let persisted_ms = p0.elapsed().as_secs_f64() * 1000.0;
        let runs = 20u32;
        let p1 = Instant::now();
        for n in 1..=runs {
            let tick =
                json!({"ItemId": movie_id, "PositionTicks": 1_000_000 + u64::from(n) * 1000});
            expect(s.req("POST", "/Sessions/Playing/Progress").json(&tick), 204).await;
        }
        let buffered_ms = p1.elapsed().as_secs_f64() * 1000.0 / runs as f64;
        eprintln!(
            "  {:<44} {persisted_ms:7.2} ms (persisted)",
            "POST /Sessions/Playing/Progress"
        );
        eprintln!(
            "  {:<44} {buffered_ms:7.2} ms (buffered)",
            "POST /Sessions/Playing/Progress"
        );
    }

    // Warm image request with 1,500 watch entries on user
    let img_path = format!("/Items/{movie_id}/Images/Primary?maxWidth=480&format=jpg");
    // Cold single-flight test: 8 concurrent requests for the same uncached 480px poster
    s.app.art.forget();
    let decodes_before = s.app.art.decodes.load(SeqCst);
    let sf_start = Instant::now();
    let bodies = futures_util::future::join_all((0..8).map(|_| {
        let req = s.req("GET", &img_path);
        async move { expect(req, 200).await.bytes().await.unwrap() }
    }))
    .await;
    let sf_ms = sf_start.elapsed().as_secs_f64() * 1000.0;
    let sf_decodes = s.app.art.decodes.load(SeqCst) - decodes_before;
    let poster_bytes = bodies[0].len();
    eprintln!("\n=== ARTWORK PIPELINE ===");
    eprintln!(
        "  8x concurrent uncached 480px poster:         decodes={sf_decodes}, wall={sf_ms:.2} ms, size={:.1} KB ({poster_bytes} B)",
        poster_bytes as f64 / 1024.0
    );

    // Warm cached image latency (with 1,508 watch entries on user)
    let runs = 50u32;
    let warm_start = Instant::now();
    for _ in 0..runs {
        let _ = expect(s.req("GET", &img_path), 200)
            .await
            .bytes()
            .await
            .unwrap();
    }
    eprintln!(
        "  Warm cached 480px poster (1508 watch items): {:.2} ms/req",
        warm_start.elapsed().as_secs_f64() * 1000.0 / runs as f64
    );

    // Backdrop 1440px JPEG size
    {
        let mut items = s.app.items.read().unwrap().to_vec();
        // Attach backdrop to movie 0
        let _ = &mut items;
    }
    let backdrop_file = library::open(&root.join("Movies"), &backdrop).unwrap();
    let res = s
        .app
        .art
        .serve_for_bench(backdrop_file, &backdrop, Some(1440), None, "jpg")
        .await
        .unwrap();
    let backdrop_bytes = axum::body::to_bytes(res.into_body(), 10 << 20)
        .await
        .unwrap()
        .len();
    eprintln!(
        "  1440px hero backdrop JPEG:                   size={:.1} KB ({backdrop_bytes} B)",
        backdrop_bytes as f64 / 1024.0
    );

    // Channel logo concurrency & multi-size upstream hits
    #[cfg(feature = "live-tv")]
    {
        use std::sync::atomic::AtomicUsize;
        let hits = Arc::new(AtomicUsize::new(0));
        let h_clone = hits.clone();
        let logo_png = {
            let img = photo_like_image(600, 300);
            let mut buf = std::io::Cursor::new(vec![]);
            image::DynamicImage::ImageRgb8(img)
                .to_rgba8()
                .write_to(&mut buf, image::ImageFormat::Png)
                .unwrap();
            buf.into_inner()
        };
        let logo_bytes = Bytes::from(logo_png);
        let upstream_base = Arc::new(Mutex::new(String::new()));
        let ub = upstream_base.clone();
        let router = Router::new().fallback(move |req: Request| {
            let h = h_clone.clone();
            let b = logo_bytes.clone();
            let ub = ub.clone();
            async move {
                match req.uri().path() {
                    "/list" => {
                        let base = ub.lock().unwrap().clone();
                        format!("#EXTM3U\n#EXTINF:-1 tvg-id=\"ch1\" tvg-logo=\"{base}/logo.png\",Channel 1\nhttp://127.0.0.1:9/ch1\n")
                            .into_response()
                    }
                    "/logo.png" => {
                        h.fetch_add(1, SeqCst);
                        tokio::time::sleep(Duration::from_millis(15)).await;
                        ([("content-type", "image/png")], b).into_response()
                    }
                    _ => MISS.into_response(),
                }
            }
        });
        let base = serve(router).await;
        *upstream_base.lock().unwrap() = base.clone();
        let ls = Site::new(json!({"tuner": {
            "deadline_ms": 2000,
            "playlists": [format!("{base}/list")]
        }}))
        .await;
        ls.app.live.refresh().await.unwrap();
        let ch_id = hash("ch1")[..32].to_owned();
        let logo_url = format!("/Items/{ch_id}/Images/Primary?maxHeight=80&format=png");

        let d0 = ls.app.art.decodes.load(SeqCst);
        let t0 = Instant::now();
        let _ = futures_util::future::join_all((0..8).map(|_| {
            let req = ls.req("GET", &logo_url);
            async move { expect(req, 200).await.bytes().await.unwrap() }
        }))
        .await;
        let logo_sf_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let logo_sf_hits = hits.load(SeqCst);
        let logo_sf_decodes = ls.app.art.decodes.load(SeqCst) - d0;

        // Multi-size requests: 64, 80 (already cached), 256
        expect(
            ls.req(
                "GET",
                &format!("/Items/{ch_id}/Images/Primary?maxHeight=64&format=png"),
            ),
            200,
        )
        .await;
        expect(
            ls.req(
                "GET",
                &format!("/Items/{ch_id}/Images/Primary?maxHeight=256&format=png"),
            ),
            200,
        )
        .await;
        let total_hits = hits.load(SeqCst);

        eprintln!("\n=== CHANNEL LOGO PIPELINE ===");
        eprintln!(
            "  8x concurrent uncached logo (h=80):          upstream_hits={logo_sf_hits}, decodes={logo_sf_decodes}, wall={logo_sf_ms:.2} ms"
        );
        eprintln!(
            "  Multi-size logos (h=80, h=64, h=256):        total_upstream_hits={total_hits}"
        );
    }
}

#[tokio::test]
async fn single_flight_artwork_coalesces_concurrent_decodes_and_survives_leader_disconnect() {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let path = format!("/Items/{k}/Images/Primary?maxWidth=8&format=jpg");
    let before = s.app.art.decodes.load(SeqCst);

    // Hold the decode gate so all 8 concurrent requests overlap on the same uncached key.
    let gate = s.app.art.gate.clone().lock_owned().await;
    let leader = tokio::spawn(s.req("GET", &path).send());
    // Wait until the leader acquires the decode permit.
    tokio::time::timeout(Duration::from_secs(5), async {
        while s.app.art.free() == library::ART_JOBS {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    // Spawn 7 followers while the leader is blocked in spawn_blocking.
    let followers: Vec<_> = (0..7)
        .map(|_| {
            let req = s.req("GET", &path);
            tokio::spawn(async move { expect(req, 200).await.bytes().await.unwrap() })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(50)).await;
    // Disconnect the leader mid-decode: permit must remain held and followers must still succeed.
    leader.abort();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(s.app.art.free(), library::ART_JOBS - 1);
    drop(gate);

    let results = futures_util::future::join_all(followers).await;
    let first = results[0].as_ref().unwrap();
    assert!(!first.is_empty());
    for r in &results {
        assert_eq!(r.as_ref().unwrap(), first);
    }
    // Exactly one decode ran for all 8 concurrent requests.
    assert_eq!(s.app.art.decodes.load(SeqCst) - before, 1);
    tokio::time::timeout(Duration::from_secs(5), async {
        while s.app.art.free() != library::ART_JOBS {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

#[cfg(feature = "live-tv")]
#[tokio::test]
async fn channel_logos_coalesce_concurrent_fetches_and_reuse_raw_bytes_across_sizes() {
    use std::sync::atomic::AtomicUsize;
    let hits = Arc::new(AtomicUsize::new(0));
    let h_clone = hits.clone();
    let logo_png = {
        let img = image::RgbaImage::from_fn(200, 100, |x, y| {
            image::Rgba([(x % 255) as u8, (y % 255) as u8, 128, 255])
        });
        let mut buf = std::io::Cursor::new(vec![]);
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        Bytes::from(buf.into_inner())
    };
    let upstream_base = Arc::new(Mutex::new(String::new()));
    let ub = upstream_base.clone();
    let router = Router::new().fallback(move |req: Request| {
        let h = h_clone.clone();
        let b = logo_png.clone();
        let ub = ub.clone();
        async move {
            match req.uri().path() {
                "/list" => {
                    let base = ub.lock().unwrap().clone();
                    format!("#EXTM3U\n#EXTINF:-1 tvg-id=\"sf\" tvg-logo=\"{base}/logo.png\",SF\nhttp://127.0.0.1:9/sf\n")
                        .into_response()
                }
                "/logo.png" => {
                    h.fetch_add(1, SeqCst);
                    tokio::time::sleep(Duration::from_millis(30)).await;
                    ([("content-type", "image/png")], b).into_response()
                }
                _ => MISS.into_response(),
            }
        }
    });
    let base = serve(router).await;
    *upstream_base.lock().unwrap() = base.clone();
    let s = Site::new(json!({"tuner": {
        "deadline_ms": 2000,
        "playlists": [format!("{base}/list")]
    }}))
    .await;
    s.app.live.refresh().await.unwrap();
    let ch = hash("sf")[..32].to_owned();

    // 8 concurrent requests for the same size: 1 upstream hit and 1 decode.
    let d0 = s.app.art.decodes.load(SeqCst);
    let url80 = format!("/Items/{ch}/Images/Primary?maxHeight=80&format=png");
    let bodies = futures_util::future::join_all((0..8).map(|_| {
        let req = s.req("GET", &url80);
        async move { expect(req, 200).await.bytes().await.unwrap() }
    }))
    .await;
    assert_eq!(hits.load(SeqCst), 1);
    assert_eq!(s.app.art.decodes.load(SeqCst) - d0, 1);
    for b in &bodies {
        assert_eq!(b, &bodies[0]);
    }

    // Requesting additional sizes reuses the cached raw bytes with zero extra upstream hits.
    for h_px in [64u32, 256u32] {
        let res = expect(
            s.req(
                "GET",
                &format!("/Items/{ch}/Images/Primary?maxHeight={h_px}&format=png"),
            ),
            200,
        )
        .await;
        let img = image::load_from_memory(&res.bytes().await.unwrap()).unwrap();
        assert!(img.height() <= h_px);
    }
    assert_eq!(hits.load(SeqCst), 1);
}

#[tokio::test]
async fn paginated_listings_and_limit_zero_preserve_counts_and_sort_order() {
    let s = Site::new(json!({})).await;
    let root = s._dir.path();
    for name in ["Alpha", "Bravo", "Charlie", "Delta", "Echo"] {
        fs::copy(
            root.join("Movies/film.mkv"),
            root.join(format!("Movies/{name}.mkv")),
        )
        .unwrap();
    }
    s.app.scan_now();
    // Limit=0 returns empty items with exact TotalRecordCount.
    let zero = s
        .get("/Items?IncludeItemTypes=Movie&SortBy=SortName&Limit=0")
        .await;
    assert_eq!(zero["Items"].as_array().unwrap().len(), 0);
    assert_eq!(zero["TotalRecordCount"], 7);
    // StartIndex past end returns empty items with exact TotalRecordCount.
    let past = s
        .get("/Items?IncludeItemTypes=Movie&SortBy=SortName&StartIndex=99&Limit=5")
        .await;
    assert_eq!(past["Items"].as_array().unwrap().len(), 0);
    assert_eq!(past["TotalRecordCount"], 7);
    assert_eq!(past["StartIndex"], 99);
    // Paged slices match full sorted list.
    let full: Vec<String> = s.get("/Items?IncludeItemTypes=Movie&SortBy=SortName").await["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["Name"].as_str().unwrap().to_owned())
        .collect();
    let slice: Vec<String> = s
        .get("/Items?IncludeItemTypes=Movie&SortBy=SortName&StartIndex=2&Limit=3")
        .await["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["Name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(slice, full[2..5]);
}

#[tokio::test]
async fn checked_artwork_cache_rejects_deleted_and_symlinked_sources() {
    let s = Site::new(json!({})).await;
    let movie = s.movie().await;
    let k = movie["Id"].as_str().unwrap().to_owned();
    let tag = movie["ImageTags"]["Primary"].as_str().unwrap().to_owned();
    let poster = s._dir.path().join("Movies/poster.png");

    // Populate both RAM and disk thumb-cache for maxWidth=8 with the current tag.
    let tagged_url = format!("/Items/{k}/Images/Primary?maxWidth=8&format=jpg&tag={tag}");
    let res = expect(s.req("GET", &tagged_url), 200).await;
    assert_eq!(
        res.headers()["cache-control"],
        "private, max-age=86400, immutable"
    );
    let cached_bytes = res.bytes().await.unwrap();
    assert_eq!(
        s.app.art.decodes.load(std::sync::atomic::Ordering::SeqCst),
        1
    );

    // Warm RAM and disk thumb-cache hits reuse the cached render with zero extra decodes.
    let ram_hit = expect(s.req("GET", &tagged_url), 200).await;
    assert_eq!(ram_hit.bytes().await.unwrap(), cached_bytes);
    s.app.art.forget();
    let disk_hit = expect(s.req("GET", &tagged_url), 200).await;
    assert_eq!(disk_hit.bytes().await.unwrap(), cached_bytes);
    assert_eq!(
        s.app.art.decodes.load(std::sync::atomic::Ordering::SeqCst),
        1
    );

    // Replacing the source file with a symlink is immediately rejected even for tagged hits.
    let outside = tempfile::tempdir().unwrap();
    let decoy = outside.path().join("decoy.png");
    image::RgbImage::new(8, 8).save(&decoy).unwrap();
    fs::remove_file(&poster).unwrap();
    std::os::unix::fs::symlink(&decoy, &poster).unwrap();
    expect(s.req("GET", &tagged_url), 404).await;

    // Deleting the source file is also immediately rejected even for tagged hits.
    fs::remove_file(&poster).unwrap();
    expect(s.req("GET", &tagged_url), 404).await;
}

#[test]
fn warm_scan_reuses_primary_aspect_and_refreshes_after_restart_change() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    let film_dir = movies.join("Film");
    fs::create_dir_all(&film_dir).unwrap();
    fs::write(
        film_dir.join("Film.mkv"),
        include_bytes!("../../tests/fixtures/dual.mkv"),
    )
    .unwrap();
    let poster = film_dir.join("poster.png");
    image::RgbImage::new(4, 8).save(&poster).unwrap();

    let cold = library::scan(
        std::slice::from_ref(&movies),
        &[],
        &Default::default(),
        &Default::default(),
        &[],
        &Default::default(),
        "tag-key",
    );
    let movie = cold.items.iter().find(|i| i.kind() == "Movie").unwrap();
    assert!((movie.data()["PrimaryImageAspectRatio"].as_f64().unwrap() - 0.5).abs() < 1e-6);

    // Warm scan with previous catalog preserves exact aspect ratio with zero reprobes.
    let warm = library::scan(
        std::slice::from_ref(&movies),
        &[],
        &cold.probes,
        &cold.nfos,
        &cold.items,
        &Default::default(),
        "tag-key",
    );
    assert_eq!(warm.probed, 0);
    let movie = warm.items.iter().find(|i| i.kind() == "Movie").unwrap();
    assert!((movie.data()["PrimaryImageAspectRatio"].as_f64().unwrap() - 0.5).abs() < 1e-6);

    // Persist catalog, change artwork while stopped, reload via load_items (rebuilding tags),
    // and confirm the next warm scan does not preserve the stale aspect ratio.
    let state = dir.path().join("state.json");
    let cfg = Config {
        state: state.clone(),
        movies: vec![movies.clone()],
        ..Default::default()
    };
    library::save(&cfg, &warm).unwrap();
    image::RgbImage::new(16, 8).save(&poster).unwrap();
    let loaded = library::load_items(&cfg, "tag-key");
    let after_restart = library::scan(
        std::slice::from_ref(&movies),
        &[],
        &warm.probes,
        &warm.nfos,
        &loaded,
        &Default::default(),
        "tag-key",
    );
    let movie = after_restart
        .items
        .iter()
        .find(|i| i.kind() == "Movie")
        .unwrap();
    assert!((movie.data()["PrimaryImageAspectRatio"].as_f64().unwrap() - 2.0).abs() < 1e-6);
}

#[test]
fn parallel_walk_preserves_deterministic_dfs_order() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    let raw = include_bytes!("../../tests/fixtures/dual.mkv");
    for rel in [
        "B/c.mkv",
        "A.mkv",
        "A 2/b.mkv",
        "A/z.mkv",
        "A/a.mkv",
        ".hidden/skip.mkv",
    ] {
        let p = movies.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, raw).unwrap();
    }
    let scan = library::scan(
        std::slice::from_ref(&movies),
        &[],
        &Default::default(),
        &Default::default(),
        &[],
        &Default::default(),
        "",
    );
    let root = movies.canonicalize().unwrap();
    let paths: Vec<String> = scan
        .items
        .iter()
        .filter(|i| i.kind() == "Movie")
        .map(|i| {
            i.path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(
        paths,
        vec!["A/a.mkv", "A/z.mkv", "A 2/b.mkv", "A.mkv", "B/c.mkv"]
    );
}

#[tokio::test]
async fn progress_updates_session_lazily_and_respects_stopped_cap_and_removal() {
    let s = Site::new(json!({})).await;
    let movie = s.movie().await;
    let k = movie["Id"].as_str().unwrap().to_owned();

    expect(
        s.req("POST", "/Sessions/Playing/Progress")
            .json(&json!({"ItemId": k, "PositionTicks": 555})),
        204,
    )
    .await;
    let sessions = s.get("/Sessions").await;
    let arr = sessions.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["NowPlayingItem"]["Id"], k);
    assert_eq!(
        arr[0]["NowPlayingItem"]["UserData"]["PlaybackPositionTicks"],
        555
    );
    assert_eq!(arr[0]["PlayState"]["PositionTicks"], 555);

    // Lowering the user's parental cap below PG hides the newly restricted title from Sessions.
    auth::change(&s.app, |db| {
        db.users.get_mut(ADMIN).unwrap().cap = Some(0);
        Ok(())
    })
    .unwrap();
    assert_eq!(s.get("/Sessions").await.as_array().unwrap().len(), 0);

    // Restoring the cap makes the session visible again.
    auth::change(&s.app, |db| {
        db.users.get_mut(ADMIN).unwrap().cap = None;
        Ok(())
    })
    .unwrap();
    assert_eq!(s.get("/Sessions").await.as_array().unwrap().len(), 1);

    // Removing the item from the catalog suppresses stale NowPlayingItem: null entries.
    let saved_catalog = s.app.items.read().unwrap().clone();
    *s.app.items.write().unwrap() = Arc::new(library::Catalog::new(vec![]));
    assert_eq!(s.get("/Sessions").await.as_array().unwrap().len(), 0);
    *s.app.items.write().unwrap() = saved_catalog;

    expect(
        s.req("POST", "/Sessions/Playing/Stopped")
            .json(&json!({"ItemId": k, "PositionTicks": 777})),
        204,
    )
    .await;
    assert_eq!(s.get("/Sessions").await.as_array().unwrap().len(), 0);
    let db = auth::Db::load(&s.app.cfg.state);
    assert_eq!(db.users[ADMIN].watch[&k].position_ticks, 777);
}

#[tokio::test]
async fn watch_state_preserves_legacy_extra_fields_on_roundtrip() {
    let raw = json!({
        "Played": true,
        "PlaybackPositionTicks": 1234,
        "IsFavorite": false,
        "LastPlayedDate": "2026-01-01T00:00:00Z",
        "CustomLegacyField": "keep-me",
        "PlayCount": 99,
        "Key": "old-key"
    });
    let parsed: auth::WatchState = serde_json::from_value(raw).unwrap();
    assert!(parsed.played);
    assert_eq!(parsed.position_ticks, 1234);
    assert_eq!(
        parsed.extra.get("CustomLegacyField"),
        Some(&json!("keep-me"))
    );
    let roundtrip = serde_json::to_value(&parsed).unwrap();
    assert_eq!(roundtrip["CustomLegacyField"], "keep-me");
    assert_eq!(roundtrip["LastPlayedDate"], "2026-01-01T00:00:00Z");

    // Verify UserData in item API responses also preserves custom extra fields without
    // overriding or duplicating PlayCount/Key.
    let s = Site::new(json!({})).await;
    let movie = s.movie().await;
    let k = movie["Id"].as_str().unwrap().to_owned();
    auth::change(&s.app, |db| {
        db.users
            .get_mut(ADMIN)
            .unwrap()
            .watch
            .insert(k.clone(), parsed.clone());
        Ok(())
    })
    .unwrap();
    let item = s.get(&format!("/Items/{k}")).await;
    assert_eq!(item["UserData"]["CustomLegacyField"], "keep-me");
    assert_eq!(item["UserData"]["PlayCount"], 1);
    assert_eq!(item["UserData"]["Key"], k);
}

#[tokio::test]
async fn failed_state_write_preserves_flush_retry_and_touched_refresh() {
    let dir = tempfile::tempdir().unwrap();
    // Point state at a non-existent nested directory so write_state fails initially.
    let state = dir.path().join("missing/state.json");
    let app = Server::new(Config {
        state: state.clone(),
        api_key: id(),
        ..Default::default()
    });
    app.db.lock().unwrap().touched = 1;
    assert!(app.db.lock().unwrap().has_pending_touch());

    // Failed flush must NOT clear pending touch or suppress subsequent progress flush.
    assert!(auth::flush_touched_async(&app).await.is_err());
    assert!(app.db.lock().unwrap().has_pending_touch());
    assert!(
        auth::report_playback(
            &app,
            false,
            |db| {
                let s = db
                    .users
                    .get_mut(ADMIN)
                    .unwrap()
                    .watch
                    .entry("k".into())
                    .or_default();
                s.position_ticks = 99;
                Ok(s.clone())
            },
            auth::SessionAction::None,
        )
        .await
        .is_err()
    );

    // Once the parent directory exists, the very next progress call immediately persists.
    fs::create_dir_all(state.parent().unwrap()).unwrap();
    auth::report_playback(
        &app,
        false,
        |db| {
            let s = db
                .users
                .get_mut(ADMIN)
                .unwrap()
                .watch
                .entry("k".into())
                .or_default();
            s.position_ticks = 123;
            Ok(s.clone())
        },
        auth::SessionAction::None,
    )
    .await
    .unwrap();
    assert!(!app.db.lock().unwrap().has_pending_touch());
    let persisted = auth::Db::load(&state);
    assert_eq!(persisted.users[ADMIN].watch["k"].position_ticks, 123);

    // After shutdown_flush closes admission, late async writes are rejected without dirtying db.
    auth::shutdown_flush(&app).await.unwrap();
    assert!(
        auth::report_playback(
            &app,
            false,
            |db| {
                let s = db
                    .users
                    .get_mut(ADMIN)
                    .unwrap()
                    .watch
                    .entry("k".into())
                    .or_default();
                s.position_ticks = 999;
                Ok(s.clone())
            },
            auth::SessionAction::None,
        )
        .await
        .is_err()
    );
    assert_eq!(
        app.db.lock().unwrap().users[ADMIN].watch["k"].position_ticks,
        123
    );
}

#[test]
fn same_size_and_mtime_artwork_replacement_refreshes_tag_and_aspect() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    let film_dir = movies.join("Film");
    fs::create_dir_all(&film_dir).unwrap();
    fs::write(
        film_dir.join("Film.mkv"),
        include_bytes!("../../tests/fixtures/dual.mkv"),
    )
    .unwrap();
    let poster = film_dir.join("poster.png");
    let make_png = |w: u32, h: u32| {
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::new(w, h))
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        buf
    };
    // Pad both valid PNGs with an ignored trailing comment/padding? No, use same exact pixel count
    // (4x8 vs 8x4 solid black PNGs have identical compressed byte length).
    let mut a = make_png(4, 8);
    let mut b = make_png(8, 4);
    let target_len = a.len().max(b.len());
    a.resize(target_len, 0);
    b.resize(target_len, 0);
    fs::write(&poster, &a).unwrap();
    let mtime = fs::metadata(&poster).unwrap().modified().unwrap();

    let first = library::scan(
        std::slice::from_ref(&movies),
        &[],
        &Default::default(),
        &Default::default(),
        &[],
        &Default::default(),
        "tag-key",
    );
    let first_movie = first.items.iter().find(|i| i.kind() == "Movie").unwrap();
    let first_tag = first_movie.data()["ImageTags"]["Primary"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        (first_movie.data()["PrimaryImageAspectRatio"]
            .as_f64()
            .unwrap()
            - 0.5)
            .abs()
            < 1e-6
    );

    // Replace via a new inode with identical byte length and preserved mtime.
    let tmp = film_dir.join(".tmp-poster.png");
    fs::write(&tmp, &b).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&tmp)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    fs::rename(&tmp, &poster).unwrap();
    assert_eq!(fs::metadata(&poster).unwrap().len(), a.len() as u64);

    let second = library::scan(
        std::slice::from_ref(&movies),
        &[],
        &first.probes,
        &first.nfos,
        &first.items,
        &Default::default(),
        "tag-key",
    );
    let second_movie = second.items.iter().find(|i| i.kind() == "Movie").unwrap();
    let second_tag = second_movie.data()["ImageTags"]["Primary"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(first_tag, second_tag);
    assert!(
        (second_movie.data()["PrimaryImageAspectRatio"]
            .as_f64()
            .unwrap()
            - 2.0)
            .abs()
            < 1e-6
    );
}
