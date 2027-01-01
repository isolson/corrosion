use super::*;
use reqwest::{Client, RequestBuilder, Response as Reply};
use tempfile::TempDir;
mod clients;
mod hardening;
mod identity;
#[cfg(feature = "live-tv")]
mod logos;
#[cfg(feature = "jellyfin-import")]
mod metadata;
mod perf;
mod playback;
mod scan;
mod search;
mod setup;
mod subtitles;
#[cfg(feature = "live-tv")]
mod tuner;
mod users_scale;
async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap()
    });
    base
}
pub(crate) struct Site {
    _dir: TempDir,
    pub(crate) app: App,
    http: Client,
    base: String,
}
impl Site {
    pub(crate) async fn new(mut cfg: V) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let movies = dir.path().join("Movies");
        let series = dir.path().join("Shows/Drama/Season 1");
        fs::create_dir_all(&movies).unwrap();
        fs::create_dir_all(&series).unwrap();
        for (p, title, rating) in [
            (movies.join("film"), "The Film", "PG"),
            (movies.join("adult"), "Restricted", "R"),
            (series.join("episode"), "Pilot", "G"),
        ] {
            fs::write(
                p.with_extension("mkv"),
                include_bytes!("../tests/fixtures/dual.mkv"),
            )
            .unwrap();
            fs::write(p.with_extension("nfo"),format!("<movie><title>{title}</title><mpaa>{rating}</mpaa><runtime>90</runtime><season>1</season><episode>1</episode><genre>Drama</genre></movie>")).unwrap();
        }
        for name in ["poster", "fanart", "thumb", "logo"] {
            image::RgbImage::new(16, 8)
                .save(movies.join(format!("{name}.png")))
                .unwrap()
        }
        fs::write(
            movies.join("film.en.srt"),
            "1\n00:00:01,000 --> 00:00:02,000\nTest",
        )
        .unwrap();
        if cfg.get("movies").is_none() {
            cfg["movies"] = json!([movies]);
        }
        if cfg.get("shows").is_none() {
            cfg["shows"] = json!([dir.path().join("Shows")]);
        }
        cfg["state"] = json!(dir.path().join("store"));
        cfg["api_key"] = json!(id());
        let app = Server::new(serde_json::from_value(cfg).unwrap());
        if !app.cfg.live_only() {
            app.scan_now();
        }
        let base = serve(app.clone().router()).await;
        Self {
            _dir: dir,
            app,
            base,
            http: Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(5))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap(),
        }
    }
    pub(crate) fn public(&self, method: &str, path: &str) -> RequestBuilder {
        self.http
            .request(method.parse().unwrap(), format!("{}{path}", self.base))
    }
    pub(crate) fn req(&self, method: &str, path: &str) -> RequestBuilder {
        self.public(method, path).header(
            "authorization",
            format!(
                "MediaBrowser Client=\"Roku\", Device=\"Roku\", Version=\"1.2\", Token=\"{}\"",
                self.app.cfg.api_key
            ),
        )
    }
    async fn get(&self, path: &str) -> V {
        value(self.req("GET", path)).await
    }
    async fn post(&self, path: &str, b: V) -> V {
        value(self.req("POST", path).json(&b)).await
    }
    async fn movie(&self) -> V {
        self.get("/Items?searchTerm=The%20Film").await["Items"][0].clone()
    }
}
// Count a running scan and record the most running at once.
pub(crate) struct Count<'a>(&'a [std::sync::atomic::AtomicUsize; 2]);
impl<'a> Count<'a> {
    pub(crate) fn new(c: &'a [std::sync::atomic::AtomicUsize; 2]) -> Self {
        use std::sync::atomic::Ordering::SeqCst;
        let now = c[0].fetch_add(1, SeqCst) + 1;
        c[1].fetch_max(now, SeqCst);
        Self(c)
    }
}
impl Drop for Count<'_> {
    fn drop(&mut self) {
        self.0[0].fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}
pub(crate) async fn expect(b: RequestBuilder, status: u16) -> Reply {
    let r = b.send().await.unwrap_or_else(|_| panic!("request failed"));
    assert_eq!(r.status().as_u16(), status);
    r
}
pub(crate) async fn value(b: RequestBuilder) -> V {
    expect(b, 200)
        .await
        .json()
        .await
        .unwrap_or_else(|_| panic!("invalid JSON response"))
}
#[tokio::test]
async fn discovery_and_episode_hierarchy() {
    let s = Site::new(json!({})).await;
    let film = s.movie().await;
    let k = film["Id"].as_str().unwrap();
    assert_eq!(film["MediaStreams"][0]["Codec"], "hevc");
    for prefix in ["", "/Users/admin"] {
        assert_eq!(
            s.get(&format!("{prefix}/Items/{k}")).await["Name"],
            "The Film"
        );
        assert_eq!(
            s.get(&format!("{prefix}/Items?IncludeItemTypes=Movie"))
                .await["TotalRecordCount"],
            2
        );
        assert_eq!(
            s.get(&format!("{prefix}/Items/Latest"))
                .await
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }
    for path in ["/UserViews", "/Users/admin/Views"] {
        assert_eq!(s.get(path).await["TotalRecordCount"], 2)
    }
    let series = s.get("/Items?IncludeItemTypes=Series").await["Items"][0]["Id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        s.get(&format!("/Shows/{series}/Seasons")).await["TotalRecordCount"],
        1
    );
    assert_eq!(
        s.get(&format!("/Shows/{series}/Episodes")).await["Items"][0]["Name"],
        "Pilot"
    );
    assert_eq!(s.get("/Shows/NextUp").await["Items"][0]["Name"], "Pilot");
    assert_eq!(
        s.get(&format!("/Items/{k}/Similar")).await["TotalRecordCount"],
        1
    );
    assert_eq!(
        s.get("/Search/Hints?SearchTerm=Pilot").await["TotalRecordCount"],
        1
    );
    assert_eq!(s.get("/Genres").await["Items"][0]["Name"], "Drama");
    assert_eq!(s.get("/Items/Counts").await["MovieCount"], 2);
    assert_eq!(s.get("/Items/Filters").await["Genres"][0], "Drama");
    assert_eq!(
        s.get("/Movies/Recommendations").await[0]["Items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    for path in [
        "/SyncPlay/List",
        "/MediaSegments/1",
        "/SpecialFeatures",
        "/LocalTrailers",
        "/ThemeSongs",
        "/ThemeMedia",
        "/AdditionalParts",
        "/System/Info",
        "/health",
    ] {
        s.get(path).await;
    }
    for path in [
        "/Library/Refresh",
        &format!("/Items/{k}/Refresh"),
        "/Sessions/Capabilities/Full",
    ] {
        expect(s.req("POST", path), 204).await;
    }
}
#[tokio::test]
async fn artwork_subtitles_and_seek() {
    let s = Site::new(json!({})).await;
    let f = s.movie().await;
    let k = f["Id"].as_str().unwrap();
    for art in ["Primary", "Logo", "Thumb", "Backdrop"] {
        let res = expect(
            s.req(
                "GET",
                &format!("/Items/{k}/Images/{art}?width=8&format=png"),
            ),
            200,
        )
        .await;
        assert_eq!(res.headers()["content-type"], "image/png");
        assert_eq!(
            image::load_from_memory(&res.bytes().await.unwrap())
                .unwrap()
                .width(),
            8
        )
    }
    let sub = f["MediaStreams"][3]["DeliveryUrl"].as_str().unwrap();
    assert!(
        expect(s.req("GET", sub), 200)
            .await
            .text()
            .await
            .unwrap()
            .starts_with("WEBVTT\n\n1\n00:00:01.000")
    );
    assert!(
        expect(s.req("GET", &sub.replace("vtt", "srt")), 200)
            .await
            .text()
            .await
            .unwrap()
            .contains("01,000")
    );
    let path = format!("/Videos/{k}/stream");
    let data = include_bytes!("../tests/fixtures/dual.mkv");
    let len = data.len();
    for (range, want) in [
        ("2-4", &data[2..5]),
        ("-3", &data[len - 3..]),
        ("8-", &data[8..]),
        ("9-20", &data[9..21]),
    ] {
        let res = expect(
            s.req("GET", &path)
                .header("range", format!("bytes={range}")),
            206,
        )
        .await;
        assert_eq!(res.content_length(), Some(want.len() as u64));
        assert!(res.bytes().await.unwrap() == want);
    }
    let res = expect(s.req("HEAD", &path).header("range", "bytes=1-2"), 206).await;
    assert_eq!(res.headers()["content-range"], format!("bytes 1-2/{len}"));
    let tag = res.headers()["etag"].clone();
    assert!(res.bytes().await.unwrap().is_empty());
    for range in [
        "0-2,5-8",
        "18446744073709551616-",
        "0-18446744073709551616",
        "-0",
        "5-1",
    ] {
        expect(
            s.req("GET", &path)
                .header("range", format!("bytes={range}")),
            416,
        )
        .await;
    }
    expect(
        s.req("GET", &path)
            .header("range", "bytes=0-1")
            .header("if-range", tag),
        206,
    )
    .await;
    expect(
        s.req("GET", &path)
            .header("range", "bytes=0-1")
            .header("if-range", "stale"),
        200,
    )
    .await;
    fs::write(s._dir.path().join("Movies/film.mkv"), []).unwrap();
    expect(s.req("GET", &path).header("range", "bytes=0-"), 416).await;
    assert!(
        expect(s.req("GET", &path), 200)
            .await
            .bytes()
            .await
            .unwrap()
            .is_empty()
    );
}
#[tokio::test]
async fn no_vod_transcoding() {
    let s = Site::new(json!({})).await;
    let f = s.movie().await;
    let k = f["Id"].as_str().unwrap();
    // Track 1 is AAC and track 2 is AC-3: an AC-3-only client gets track 2.
    for (c, v, a, allowed) in [
        ("mkv", "h264,HEVC", "aac", Some(1)),
        ("mp4", "hevc", "aac", None),
        ("mkv", "h264", "aac", None),
        ("mkv", "hevc", "ac3", Some(2)),
        ("mkv", "hevc", "opus", None),
    ] {
        let result = s
            .post(
                &format!("/Items/{k}/PlaybackInfo"),
                json!({
                    "DeviceProfile": {"DirectPlayProfiles": [{"Type": "Video",
                    "Container": c,
                    "VideoCodec": v,
                    "AudioCodec": a}]}
                }),
            )
            .await;
        if let Some(track) = allowed {
            assert_eq!(result["MediaSources"][0]["SupportsTranscoding"], false);
            assert_eq!(result["MediaSources"][0]["DefaultAudioStreamIndex"], track)
        } else {
            assert_eq!(
                result,
                json!({"MediaSources":[],"ErrorCode":"NoCompatibleStream"})
            )
        }
    }
    for suffix in ["master.m3u8", "main.m3u8", "hls1/a.ts"] {
        expect(s.req("GET", &format!("/Videos/{k}/{suffix}")), 415).await;
    }
}
#[tokio::test]
async fn persistent_user_state_and_parental_cap() {
    let s = Site::new(json!({})).await;
    let f = s.movie().await;
    let k = f["Id"].as_str().unwrap();
    for path in ["Playing", "Playing/Progress", "Playing/Stopped"] {
        expect(
            s.req("POST", &format!("/Sessions/{path}"))
                .json(&json!({"ItemId":k,"PositionTicks":123})),
            204,
        )
        .await;
        let active = s.get("/Sessions").await;
        if path != "Playing/Stopped" {
            assert_eq!(active[0]["UserId"], ADMIN);
            assert_eq!(active[0]["kind"], "api_key");
            assert_eq!(active[0]["username"], "admin");
            assert_eq!(active[0]["now_playing"], "The Film");
            assert_eq!(
                s.get("/account/devices").await[0]["now_playing"],
                "The Film"
            );
            assert_eq!(active[0]["NowPlayingItem"]["Id"], k);
            for field in ["Id", "Client", "DeviceId", "DeviceName", "PlayState"] {
                assert!(!active[0][field].is_null())
            }
        }
        assert_eq!(
            active.as_array().unwrap().len(),
            usize::from(path != "Playing/Stopped")
        )
    }
    for path in ["/Users/admin/Items/Resume", "/UserItems/Resume"] {
        assert_eq!(
            s.get(path).await["Items"][0]["UserData"]["PlaybackPositionTicks"],
            123
        )
    }
    for field in ["PlayedItems", "FavoriteItems"] {
        s.post(&format!("/Users/admin/{field}/{k}"), json!({}))
            .await;
    }
    let db = auth::Db::load(&s.app.cfg.state);
    assert!(db.users[ADMIN].watch[k].played);
    assert!(db.users[ADMIN].watch[k].is_favorite);
    let child = s
        .post(
            "/account/users",
            json!({"Username":"Child","MaxParentalRatingScore":10}),
        )
        .await;
    let pw = s
        .post("/account/passwords", json!({"UserId":child["Id"]}))
        .await;
    let login = value(
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":"Child","Pw":pw["Password"]})),
    )
    .await;
    let get = |path: &str| {
        s.public("GET", path)
            .header("x-emby-token", login["AccessToken"].as_str().unwrap())
    };
    let items = value(get("/Items?IncludeItemTypes=Movie")).await;
    assert_eq!(items["TotalRecordCount"], 1);
    assert_eq!(items["Items"][0]["UserData"]["Played"], false);
    let blocked = s.get("/Items?SearchTerm=Restricted").await["Items"][0]["Id"]
        .as_str()
        .unwrap()
        .to_owned();
    expect(get(&format!("/Videos/{blocked}/stream")), 404).await;
    expect(get("/Users/admin/Items"), 403).await;
}
#[cfg(feature = "jellyfin-import")]
fn report(users: usize, matched: usize, skipped: usize) -> import::Report {
    import::Report {
        users,
        matched,
        skipped,
        ..Default::default()
    }
}
#[cfg(feature = "jellyfin-import")]
#[tokio::test]
async fn readonly_one_shot_import() {
    let mut s = Site::new(json!({})).await;
    let db = s._dir.path().join("jellyfin.db");
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch("CREATE TABLE Users(Id TEXT PRIMARY KEY,Username TEXT,MaxParentalRatingScore INTEGER);
    CREATE TABLE BaseItems(Id TEXT PRIMARY KEY,Path TEXT,Type TEXT NOT NULL);
    CREATE TABLE UserData(UserId TEXT,ItemId TEXT,CustomDataKey TEXT,Played INTEGER,PlaybackPositionTicks INTEGER,IsFavorite INTEGER,PRIMARY KEY(UserId,ItemId,CustomDataKey));
    INSERT INTO Users VALUES('one','Viewer',9);
    INSERT INTO UserData VALUES('one','1','',1,0,0),('one','1','edition',0,42,1),('one','1','other',0,0,0),('one','2','',0,999,0);").unwrap();
    conn.execute("INSERT INTO BaseItems VALUES('1',?1,'MediaBrowser.Controller.Entities.Movies.Movie'),('2',?1,'Folder')",
      [s._dir.path().join("Movies/film.mkv").canonicalize().unwrap().to_str().unwrap()]).unwrap();
    drop(conn);
    let before = fs::read(&db).unwrap();
    let path = db.to_str().unwrap();
    assert_eq!(import::run(&s.app, path, None).unwrap(), report(1, 1, 1));
    assert_eq!(import::run(&s.app, path, None), Err(Code::CONFLICT));
    assert_eq!(before, fs::read(&db).unwrap());
    let f = s.movie().await;

    {
        let store = s.app.db.lock().unwrap();
        let user = store.users.values().find(|u| u.name == "Viewer").unwrap();
        assert_eq!(
            user.watch[f["Id"].as_str().unwrap()],
            auth::WatchState {
                played: true,
                is_favorite: true,
                position_ticks: 42,
                last_played: None,
                ..Default::default()
            }
        );
    }

    // Reopen the saved state and library index before signing in as the imported viewer.
    let cfg = &s.app.cfg;
    s.app = Server::new(Config {
        movies: cfg.movies.clone(),
        shows: cfg.shows.clone(),
        state: cfg.state.clone(),
        api_key: cfg.api_key.clone(),
        ..Default::default()
    });
    s.base = serve(s.app.clone().router()).await;
    assert_eq!(s.movie().await["Id"], f["Id"]);
    let viewer = s.get("/account").await["Users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["Name"] == "Viewer")
        .unwrap()
        .clone();
    assert_eq!(viewer["Policy"]["MaxParentalRatingScore"], 9);
    let pw = s
        .post("/account/passwords", json!({"UserId":viewer["Id"]}))
        .await;
    let logged = value(
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":"Viewer","Pw":pw["Password"]})),
    )
    .await;
    expect(
        s.public(
            "GET",
            &format!("/Videos/{}/stream", f["Id"].as_str().unwrap()),
        )
        .header("x-emby-token", logged["AccessToken"].as_str().unwrap()),
        404,
    )
    .await;
    // A real rating change makes only this movie visible after the rescan.
    fs::write(
        s._dir.path().join("Movies/film.nfo"),
        "<movie><title>The Film</title><mpaa>G</mpaa></movie>",
    )
    .unwrap();
    s.app.scan_now();
    let movies = value(
        s.public("GET", "/Items?IncludeItemTypes=Movie")
            .header("x-emby-token", logged["AccessToken"].as_str().unwrap()),
    )
    .await;
    assert_eq!(movies["TotalRecordCount"], 1);
    let movie = &movies["Items"][0];
    assert_eq!(movie["Id"], f["Id"]);
    assert_eq!(movie["UserData"]["Played"], true);
    assert_eq!(movie["UserData"]["IsFavorite"], true);
    assert_eq!(movie["UserData"]["PlaybackPositionTicks"], 42);
}
#[tokio::test]
async fn utf8_device_name_keeps_the_token() {
    let s = Site::new(json!({})).await;
    let raw = format!(
        "MediaBrowser Client=\"Corrosion macOS\", Device=\"Isaac’s Mac mini\", DeviceId=\"d1\", Version=\"1\", Token=\"{}\"",
        s.app.cfg.api_key
    );
    let header = reqwest::header::HeaderValue::from_bytes(raw.as_bytes()).unwrap();
    expect(
        s.public("GET", "/Items")
            .header("authorization", header.clone()),
        200,
    )
    .await;
    let mut h = HeaderMap::new();
    h.insert("authorization", header);
    let fields = browser_fields(&h);
    assert_eq!(fields["device"], "Isaac’s Mac mini");
    assert_eq!(fields["token"], s.app.cfg.api_key);
}

#[tokio::test]
async fn assets_api_and_telemetry_allowlist() {
    let s = Site::new(json!({})).await;
    for path in [
        "/",
        "/app.css",
        "/app.js",
        "/ui.js",
        "/detail.js",
        "/System/Info/Public",
        "/System/Ping",
        "/Branding/Configuration",
        "/Users/Public",
    ] {
        expect(s.public("GET", path), 200).await;
    }
    expect(s.public("GET", "/Items"), 401).await;
    let mut h = HeaderMap::new();
    let secret = id();
    h.insert("authorization",format!("MediaBrowser Client=\"Roku\",Device=\"https://invalid/{secret}\",Version=\"1.1\",Token=\"{secret}\"").parse().unwrap());
    let log = telemetry(&Call {
        fields: browser_fields(&h),
        method: "GET".into(),
        path: format!("/Items/{secret}/PlaybackInfo"),
        h,
        body: json!({"Password":secret}),
        ip: Ipv4Addr::LOCALHOST.into(),
        sess: "session",
        q: Map::from([("api_key".into(), secret.clone())]),
    });
    assert_eq!(log["route"], "/Items/{id}/PlaybackInfo");
    assert_eq!(log["client"], "Roku");
    assert!(!log.to_string().contains(&secret));
    let invite = id() + &id();
    for action in ["inspect", "start", "finish"] {
        let event = telemetry(&Call {
            method: "POST".into(),
            path: format!("/auth/invite/{action}"),
            fields: Map::new(),
            h: HeaderMap::new(),
            body: json!({"token":invite}),
            ip: Ipv4Addr::LOCALHOST.into(),
            sess: "session",
            q: Map::new(),
        });
        assert!(!event.to_string().contains(&invite));
        assert_eq!(event["route"], format!("/auth/invite/{action}"));
    }
}

#[tokio::test]
async fn brand_assets_and_manifest_are_served() {
    let s = Site::new(json!({})).await;
    for (path, mime) in [
        ("/icon.svg", "image/svg+xml"),
        ("/mark.svg", "image/svg+xml"),
        ("/favicon.png", "image/png"),
        ("/favicon-32.png", "image/png"),
        ("/apple-touch-icon.png", "image/png"),
        ("/icon-192.png", "image/png"),
        ("/icon-512.png", "image/png"),
    ] {
        let r = expect(s.public("GET", path), 200).await;
        let ct = r.headers()["content-type"].to_str().unwrap().to_owned();
        assert!(ct.starts_with(mime), "{path}: {ct}");
    }
    let touch = expect(s.public("GET", "/apple-touch-icon.png"), 200)
        .await
        .bytes()
        .await
        .unwrap();
    // PNG IHDR: width and height are 180 for the iOS home screen icon.
    assert_eq!(&touch[16..24], &[0, 0, 0, 180, 0, 0, 0, 180]);
    let manifest = s.public("GET", "/manifest.webmanifest");
    let manifest: V = expect(manifest, 200).await.json().await.unwrap();
    assert_eq!(manifest["name"], "Corrosion");
    assert_eq!(manifest["theme_color"], "#050506");
    assert!(
        manifest["icons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["sizes"] == "512x512")
    );
    let page = expect(s.public("GET", "/"), 200)
        .await
        .text()
        .await
        .unwrap();
    for hook in [
        "rel=\"manifest\"",
        "rel=\"apple-touch-icon\"",
        "viewport-fit=cover",
        "name=\"theme-color\"",
    ] {
        assert!(page.contains(hook), "{hook}");
    }
}

#[tokio::test]
async fn mp4_streams_without_sidecar() {
    let s = Site::new(json!({})).await;
    let f = fs::File::create(s._dir.path().join("Movies/container.mp4")).unwrap();
    let mut writer = mp4::Mp4Writer::write_start(
        f,
        &mp4::Mp4Config {
            major_brand: "isom".parse().unwrap(),
            minor_version: 0,
            compatible_brands: vec![],
            timescale: 1000,
        },
    )
    .unwrap();
    writer
        .add_track(
            &mp4::HevcConfig {
                width: 1280,
                height: 720,
            }
            .into(),
        )
        .unwrap();
    writer.add_track(&mp4::AacConfig::default().into()).unwrap();
    writer.write_end().unwrap();
    drop(writer);
    expect(s.req("POST", "/Library/Refresh"), 204).await;
    let movie = s.get("/Items?SearchTerm=container").await;
    let streams = &movie["Items"][0]["MediaStreams"];
    assert_eq!(streams[0]["Codec"], "hevc");
    assert_eq!(streams[0]["Width"], 1280);
    assert_eq!(streams[1]["Codec"], "aac");
    let k = movie["Items"][0]["Id"].as_str().unwrap();
    for (profile, video, audio) in [
        ("deviceProfile", "h264", "aac"),
        ("DeviceProfile", "hevc", "ac3"),
    ] {
        let res = s
            .post(
                &format!("/Items/{k}/PlaybackInfo"),
                json!({(profile):{"DirectPlayProfiles":[{"VideoCodec":video,"AudioCodec":audio}]}}),
            )
            .await;
        assert_eq!(res["ErrorCode"], "NoCompatibleStream");
    }
}

#[test]
fn us_rating_scores() {
    for (name, score) in [
        ("TV-Y", 0),
        ("TV-Y7", 7),
        ("TV-G", 0),
        ("TV-PG", 10),
        ("TV-14", 14),
        ("TV-MA", 17),
        ("G", 0),
        ("PG", 10),
        ("PG-13", 13),
        ("R", 17),
        ("NC-17", 17),
        ("Rated G", 0),
        ("Rated PG-13", 13),
        ("US:PG-13", 13),
        ("US:TV-Y7", 7),
        ("USA:TV-14-DLV", 14),
    ] {
        assert_eq!(library::rating_score(name), Some(score), "{name}");
    }
    for invalid in ["", "NR", "Unrated", "Rated NR", "US:Unrated", "TV-PG-BOGUS"] {
        assert_eq!(library::rating_score(invalid), None, "{invalid}");
    }
}
#[cfg(feature = "jellyfin-import")]
#[tokio::test]
async fn import_fails_closed_without_cap_column() {
    let s = Site::new(json!({})).await;
    let path = s._dir.path().join("bad.db");
    rusqlite::Connection::open(&path).unwrap().execute_batch("CREATE TABLE Users(Id,Username);CREATE TABLE BaseItems(Id,Path,Type);CREATE TABLE UserData(UserId,ItemId,CustomDataKey,Played,PlaybackPositionTicks,IsFavorite);INSERT INTO Users VALUES(1,'Kid');").unwrap();
    assert_eq!(import::run(&s.app, path.to_str().unwrap(), None), Err(BAD));
    assert!(!s.app.cfg.state.exists());
}
#[tokio::test]
async fn symlinks_are_rejected_before_and_after_refresh() {
    use std::os::unix::fs::symlink;
    let s = Site::new(json!({})).await;
    let dir = s._dir.path().join("Movies");
    let outside = s._dir.path().join("outside");
    fs::write(&outside, "private").unwrap();
    let f = s.movie().await;
    let k = f["Id"].as_str().unwrap();
    for file in ["film.mkv", "film.en.srt", "poster.png", "thumb.png"] {
        fs::remove_file(dir.join(file)).unwrap();
        symlink(&outside, dir.join(file)).unwrap();
    }
    for path in [
        format!("/Videos/{k}/stream"),
        format!("/Items/{k}/Images/Primary"),
        format!("/Items/{k}/Images/Primary?Width=8"),
        f["MediaStreams"][3]["DeliveryUrl"]
            .as_str()
            .unwrap()
            .to_owned(),
    ] {
        expect(s.req("GET", &path), 404).await;
    }
    expect(s.req("POST", "/Library/Refresh"), 204).await;
    assert_eq!(
        s.get("/Items?SearchTerm=The%20Film").await["TotalRecordCount"],
        0
    );
    let other = s.get("/Items?SearchTerm=Restricted").await;
    assert!(other["Items"][0]["ImageTags"]["Primary"].is_null());
    let episode = s.get("/Shows/NextUp").await["Items"][0].clone();
    let season = s._dir.path().join("Shows/Drama/Season 1");
    let moved = s._dir.path().join("moved");
    fs::rename(&season, &moved).unwrap();
    symlink(moved, season).unwrap();
    expect(
        s.req(
            "GET",
            &format!("/Videos/{}/stream", episode["Id"].as_str().unwrap()),
        ),
        404,
    )
    .await;
}
#[tokio::test]
async fn camel_case_selected_audio_and_query_constraints() {
    let s = Site::new(json!({})).await;
    let f = s.movie().await;
    let path = format!("/Items/{}/PlaybackInfo", f["Id"].as_str().unwrap());
    assert_eq!(f["MediaStreams"][2]["Codec"], "ac3");
    for (video, audio, q, allowed) in [
        ("h264", "aac", "", false),
        ("hevc", "aac", "?AudioStreamIndex=2", false),
        ("hevc", "ac3", "?AudioStreamIndex=2", true),
        ("hevc", "aac", "?AudioStreamIndex=80", false),
        ("hevc", "aac", "?EnableDirectPlay=false", false),
        ("hevc", "aac", "?VideoCodec=h264", false),
        ("hevc", "aac", "?MaxStreamingBitrate=1", false),
        ("hevc", "aac", "?MaxAudioChannels=1", false),
        (
            "hevc",
            "aac",
            "?DeviceProfile=%7B%22DirectPlayProfiles%22%3A%5B%5D%7D",
            false,
        ),
    ] {
        let result=s.post(&format!("{path}{q}"),json!({"deviceProfile":{"directPlayProfiles":[{"type":"Video","container":"mkv","videoCodec":video,"audioCodec":audio}]}})).await;
        if allowed {
            assert_eq!(result["MediaSources"][0]["DefaultAudioStreamIndex"], 2)
        } else {
            assert_eq!(
                result,
                json!({"ErrorCode":"NoCompatibleStream","MediaSources":[]})
            )
        }
    }
    let rejected=s.post(&path,json!({"audioStreamIndex":2,"DeviceProfile":{"DirectPlayProfiles":[{"AudioCodec":"aac"}]}})).await;
    assert_eq!(rejected["ErrorCode"], "NoCompatibleStream");
}
#[tokio::test]
async fn filters_dtos_modern_playstate_and_chronological_next_up() {
    let s = Site::new(json!({})).await;
    let f = s.movie().await;
    let k = f["Id"].as_str().unwrap();
    for field in [
        "UserData",
        "MediaStreams",
        "MediaSources",
        "ImageTags",
        "PrimaryImageAspectRatio",
        "RunTimeTicks",
    ] {
        assert!(!f[field].is_null())
    }
    for (route, key) in [
        ("UserPlayedItems", "Played"),
        ("UserFavoriteItems", "IsFavorite"),
    ] {
        let path = format!("/{route}/{k}");
        assert_eq!(s.post(&path, json!({})).await[key], true);
        if key == "Played" {
            assert_eq!(s.get("/Items?IsPlayed=true").await["TotalRecordCount"], 1)
        }
        assert_eq!(value(s.req("DELETE", &path)).await[key], false);
    }
    assert_eq!(
        s.get(&format!("/Items?Ids={k}")).await["TotalRecordCount"],
        1
    );
    assert_eq!(
        s.get("/Items?GenreIds=unknown").await["TotalRecordCount"],
        0
    );
    let genre = f["GenreItems"][0]["Id"].as_str().unwrap();
    let sorted = s
        .get(&format!(
            "/Items?GenreIds={genre}&SortBy=SortName&SortOrder=Descending"
        ))
        .await;
    assert_eq!(sorted["Items"][0]["Id"], k);
    for series in ["Zeta", "Beta"] {
        let dir = s._dir.path().join("Shows").join(series);
        fs::create_dir_all(&dir).unwrap();
        for n in [1, 2, 3] {
            let p = dir.join(format!("{}", 4 - n));
            fs::copy("tests/fixtures/blue.webm", p.with_extension("webm")).unwrap();
            fs::write(p.with_extension("nfo"),format!("<episodedetails><episode>{n}</episode><title>{series}{n}</title></episodedetails>")).unwrap();
        }
    }
    expect(s.req("POST", "/Library/Refresh"), 204).await;
    for name in ["Beta2", "Zeta2"] {
        let e = s.get(&format!("/Items?SearchTerm={name}")).await;
        s.post(
            &format!("/UserPlayedItems/{}", e["Items"][0]["Id"].as_str().unwrap()),
            json!({}),
        )
        .await;
    }
    let next = s.get("/Shows/NextUp").await;
    assert_eq!(next["Items"][0]["Name"], "Zeta3");
    assert_eq!(next["Items"][1]["Name"], "Beta3");
}

#[tokio::test]
async fn unrated_items_require_an_uncapped_user_even_at_the_largest_cap() {
    let s = Site::new(json!({})).await;
    let root = s._dir.path().join("Movies");
    let ratings = [
        "",
        "NR",
        "Unrated",
        "Not Rated",
        "TV-PG-BOGUS",
        "TV-14-XYZ",
        "TV-MA-D",
    ];
    for (i, rating) in ratings.iter().enumerate() {
        let path = root.join(format!("Unknown{i}"));
        fs::copy("tests/fixtures/blue.webm", path.with_extension("webm")).unwrap();
        if i != 0 {
            fs::write(
                path.with_extension("nfo"),
                format!("<movie><mpaa>{rating}</mpaa><ratingscore>0</ratingscore></movie>"),
            )
            .unwrap()
        }
    }
    expect(s.req("POST", "/Library/Refresh"), 204).await;
    let all = s.get("/Items?SearchTerm=Unknown").await;
    assert_eq!(all["TotalRecordCount"], ratings.len());
    for cap in [None, Some(0), Some(10), Some(u32::MAX)] {
        let user = s
            .post(
                "/account/users",
                json!({"Username":"viewer","MaxParentalRatingScore":cap}),
            )
            .await;
        let pw = s
            .post("/account/passwords", json!({"UserId":user["Id"]}))
            .await;
        let login = value(
            s.public("POST", "/Users/AuthenticateByName")
                .json(&json!({"Username":"viewer","Pw":pw["Password"]})),
        )
        .await;
        let req = |method, path: &str| {
            s.public(method, path)
                .header("x-emby-token", login["AccessToken"].as_str().unwrap())
        };
        let browse = value(req("GET", "/Items?SearchTerm=Unknown")).await;
        assert_eq!(
            browse["TotalRecordCount"],
            if cap.is_none() { ratings.len() } else { 0 }
        );
        let expected = if cap.is_none() { 200 } else { 404 };
        for item in all["Items"].as_array().unwrap() {
            let k = item["Id"].as_str().unwrap();
            expect(req("GET", &format!("/Items/{k}")), expected).await;
            expect(req("POST", &format!("/Items/{k}/PlaybackInfo")), expected).await;
            expect(req("GET", &format!("/Videos/{k}/stream")), expected).await;
        }
        // A recognized zero score remains available.
        assert_eq!(
            value(req("GET", "/Items?SearchTerm=Pilot")).await["TotalRecordCount"],
            1
        );
    }
}

#[tokio::test]
async fn bitrate_ceiling_is_enforced_for_both_body_casings_and_query() {
    let s = Site::new(json!({})).await;
    let item = s.movie().await;
    let path = format!("/Items/{}/PlaybackInfo", item["Id"].as_str().unwrap());
    let bitrate = item["MediaSources"][0]["Bitrate"].as_u64().unwrap();
    assert!(bitrate > 1);
    for (suffix, body) in [
        ("", json!({"MaxStreamingBitrate":1})),
        ("", json!({"maxStreamingBitrate":1})),
        (
            "?MaxStreamingBitrate=1",
            json!({"MaxStreamingBitrate":bitrate}),
        ),
        (
            "?MaxStreamingBitrate=999999999",
            json!({"maxStreamingBitrate":1}),
        ),
    ] {
        assert_eq!(
            s.post(&format!("{path}{suffix}"), body).await,
            json!({"MediaSources":[],"ErrorCode":"NoCompatibleStream"})
        );
    }
    assert_eq!(
        s.post(&path, json!({"maxStreamingBitrate":bitrate})).await["MediaSources"][0]["Bitrate"],
        bitrate
    );
}
fn dashed(v: &V) -> String {
    Uuid::parse_str(v.as_str().unwrap())
        .unwrap()
        .hyphenated()
        .to_string()
        .to_uppercase()
}
#[tokio::test]
async fn native_guid_forms_in_paths_queries_and_reports() {
    let s = Site::new(json!({})).await;
    let movie = s.movie().await;
    let k = dashed(&movie["Id"]);
    let u = dashed(&json!(ADMIN));
    let parent = dashed(&movie["ParentId"]);
    let found = s
        .get(&format!(
            "/Users/{u}/Items?Ids={k}&ParentId={parent}&UserId={u}"
        ))
        .await;
    assert_eq!(found["Items"][0]["Id"], movie["Id"]);
    assert_eq!(s.get(&format!("/Items/{k}")).await["Id"], movie["Id"]);
    let playback = s
        .post(
            &format!("/Items/{k}/PlaybackInfo?MediaSourceId={k}"),
            json!({"mediaSourceId":k}),
        )
        .await;
    assert_eq!(playback["MediaSources"][0]["Id"], movie["Id"]);
    expect(s.req("GET", &format!("/Videos/{k}/stream")), 200).await;
    assert_eq!(
        s.post(&format!("/Users/{u}/PlayedItems/{k}"), json!({}))
            .await["Played"],
        true
    );
    expect(
        s.req("POST", "/Sessions/Playing")
            .json(&json!({"ItemId":k})),
        204,
    )
    .await;
    assert_eq!(
        s.get("/Sessions").await[0]["NowPlayingItem"]["Id"],
        movie["Id"]
    );
    expect(
        s.req("POST", "/Sessions/Playing/Progress")
            .json(&json!({"itemId":k,"PositionTicks":1})),
        204,
    )
    .await;
    assert_eq!(
        s.get(&format!("/Items/{k}")).await["UserData"]["PlaybackPositionTicks"],
        1
    );
    expect(
        s.req("POST", &format!("/Sessions/Playing/Stopped?ItemId={k}")),
        204,
    )
    .await;
    assert_eq!(s.get("/Sessions").await, json!([]));
    let pilot = s.get("/Shows/NextUp").await["Items"][0].clone();
    let series = dashed(&pilot["SeriesId"]);
    let season = dashed(&pilot["SeasonId"]);
    assert_eq!(
        s.get(&format!("/Shows/{series}/Episodes?SeasonId={season}"))
            .await["Items"][0]["Id"],
        pilot["Id"]
    );
    assert_eq!(
        s.get(&format!(
            "/Items?SeriesId={series}&ItemId={}",
            dashed(&pilot["Id"])
        ))
        .await["TotalRecordCount"],
        1
    );
}
#[cfg(feature = "jellyfin-import")]
#[tokio::test]
async fn import_preserves_series_and_season_favorites_and_counts_unmatched_entities() {
    let s = Site::new(json!({})).await;
    let db = s._dir.path().join("series.db");
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute_batch("CREATE TABLE Users(Id,Username,MaxParentalRatingScore);
 CREATE TABLE BaseItems(Id,Path,Type);
 CREATE TABLE UserData(UserId,ItemId,CustomDataKey,Played,PlaybackPositionTicks,IsFavorite);
 INSERT INTO Users VALUES(1,'Viewer',NULL);
 INSERT INTO UserData VALUES(1,1,'',0,0,1),(1,2,'',1,42,1),(1,3,'',1,888,0),(1,4,'',0,0,1),(1,5,'',0,0,1);").unwrap();
    let series = s._dir.path().join("Shows/Drama").canonicalize().unwrap();
    c.execute("INSERT INTO BaseItems VALUES(1,?1,'MediaBrowser.Controller.Entities.TV.Series'),(2,?2,'Season'),(3,?1,'Movie'),(4,'missing','Series')",
 [series.to_str().unwrap(),series.join("Season 1").to_str().unwrap()]).unwrap();
    drop(c);
    assert_eq!(
        import::run(&s.app, db.to_str().unwrap(), None).unwrap(),
        report(1, 2, 3)
    );
    let pilot = s.get("/Shows/NextUp").await["Items"][0].clone();
    let db = auth::Db::load(&s.app.cfg.state);
    let viewer = db.users.values().find(|u| u.name == "Viewer").unwrap();
    for field in ["SeriesId", "SeasonId"] {
        let state = &viewer.watch[pilot[field].as_str().unwrap()];
        assert!(state.is_favorite);
        assert_eq!(state.played, field == "SeasonId");
        assert_eq!(
            state.position_ticks,
            if field == "SeasonId" { 42 } else { 0 }
        );
    }
}

#[tokio::test]
async fn regression_capped_views_and_seasons_preserve_media_restrictions() {
    let s = Site::new(json!({})).await;
    let root = s._dir.path();
    let shows = root.join("Shows");
    let family = shows.join("Drama");
    fs::write(
        family.join("tvshow.nfo"),
        "<tvshow><title>Family</title><mpaa>TV-Y</mpaa></tvshow>",
    )
    .unwrap();
    let add = |path: PathBuf, rating: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::copy("tests/fixtures/blue.webm", path.with_extension("webm")).unwrap();
        if !rating.is_empty() {
            fs::write(
                path.with_extension("nfo"),
                format!("<movie><mpaa>{rating}</mpaa></movie>"),
            )
            .unwrap();
        }
    };
    add(root.join("Movies/Safe"), "G");
    // Episode without an <mpaa> tag under a TV-Y series inherits the series rating.
    fs::copy(
        "tests/fixtures/blue.webm",
        family.join("Season 1/Inherited.webm"),
    )
    .unwrap();
    fs::write(
        family.join("Season 1/Inherited.nfo"),
        "<episodedetails><title>Inherited</title></episodedetails>",
    )
    .unwrap();
    for (index, rating) in [
        "",
        "NR",
        "Unrated",
        "Not Rated",
        "TV-PG-BOGUS",
        "PG-13",
        "R",
    ]
    .into_iter()
    .enumerate()
    {
        add(root.join(format!("Movies/Blocked{index}")), rating);
        if rating.is_empty() {
            // An explicit empty <mpaa></mpaa> on an episode stays unrated and blocked.
            let ep = family.join(format!("Season 1/Blocked{index}"));
            fs::copy("tests/fixtures/blue.webm", ep.with_extension("webm")).unwrap();
            fs::write(
                ep.with_extension("nfo"),
                "<episodedetails><mpaa></mpaa></episodedetails>",
            )
            .unwrap();
        } else {
            add(family.join(format!("Season 1/Blocked{index}")), rating);
        }
        let show = shows.join(format!("Blocked{index}"));
        add(show.join("Season 1/Blocked"), rating);
        if !rating.is_empty() {
            fs::write(
                show.join("tvshow.nfo"),
                format!("<tvshow><mpaa>{rating}</mpaa></tvshow>"),
            )
            .unwrap();
        }
        fs::write(
            show.join("Season 1/season.nfo"),
            "<season><mpaa>G</mpaa></season>",
        )
        .unwrap();
    }
    expect(s.req("POST", "/Library/Refresh"), 204).await;
    let user = s
        .post(
            "/account/users",
            json!({"Username":"child","MaxParentalRatingScore":7}),
        )
        .await;
    let pw = s
        .post("/account/passwords", json!({"UserId":user["Id"]}))
        .await;
    let login = value(
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":"child","Pw":pw["Password"]})),
    )
    .await;
    let req = |method, path: &str| {
        s.public(method, path)
            .header("x-emby-token", login["AccessToken"].as_str().unwrap())
    };
    let views = value(req("GET", "/UserViews")).await;
    assert_eq!(views["TotalRecordCount"], 2);
    assert_eq!(
        value(req("GET", &format!("/Users/{}/Views", dashed(&user["Id"])))).await,
        views
    );
    for folder in views["Items"].as_array().unwrap() {
        assert_eq!(folder["Type"], "CollectionFolder");
        let contents = value(req(
            "GET",
            &format!("/Items?ParentId={}", dashed(&folder["Id"])),
        ))
        .await;
        assert_eq!(contents["TotalRecordCount"], 1);
    }
    let allowed = value(req("GET", "/Items")).await;
    assert_eq!(allowed["TotalRecordCount"], 5);
    let permitted = allowed["Items"].as_array().unwrap();
    for (kind, name) in [
        ("Movie", "Safe"),
        ("Series", "Family"),
        ("Season", "Season 1"),
        ("Episode", "Pilot"),
        ("Episode", "Inherited"),
    ] {
        let item = permitted
            .iter()
            .find(|v| v["Type"] == kind && v["Name"] == name)
            .unwrap();
        let k = dashed(&item["Id"]);
        if kind == "Series" {
            let seasons = value(req("GET", &format!("/Shows/{k}/Seasons"))).await;
            assert_eq!(seasons["TotalRecordCount"], 1);
            assert_eq!(seasons["Items"][0]["SeriesId"], item["Id"]);
        }
        if !item["IsFolder"].as_bool().unwrap() {
            expect(req("POST", &format!("/Items/{k}/PlaybackInfo")), 200).await;
            expect(req("GET", &format!("/Videos/{k}/stream")), 200).await;
        }
    }
    let all = s.get("/Items").await;
    assert_eq!(all["TotalRecordCount"], 5 + 2 + 7 * 5);
    for item in all["Items"].as_array().unwrap() {
        if permitted.iter().any(|p| p["Id"] == item["Id"]) {
            continue;
        }
        let k = dashed(&item["Id"]);
        expect(req("GET", &format!("/Items/{k}")), 404).await;
        expect(req("POST", &format!("/Items/{k}/PlaybackInfo")), 404).await;
        expect(req("GET", &format!("/Videos/{k}/stream")), 404).await;
    }
}

#[tokio::test]
async fn season_ratings_only_inherit_when_absent_and_cannot_weaken_episode_restrictions() {
    let s = Site::new(json!({})).await;
    let show = s._dir.path().join("Shows/Drama");
    fs::write(show.join("tvshow.nfo"), "<tvshow><mpaa>G</mpaa></tvshow>").unwrap();
    // Season 1 has no season.nfo and contains the G-rated Pilot.
    for (n, season, episode) in [
        (2, Some("R"), Some("G")),
        (3, Some("NR"), Some("G")),
        (4, Some("TV-PG-BOGUS"), Some("G")),
        (5, Some("G"), Some("R")),
        (6, None, Some("G")),
        (7, Some(""), Some("G")),
        (8, Some("G"), Some("NR")),
        (9, None, None),
        (10, Some("NR"), None),
        (11, Some("G"), Some("")),
    ] {
        let dir = show.join(format!("Season {n}"));
        fs::create_dir_all(&dir).unwrap();
        let tag = season
            .map(|r| format!("<mpaa>{r}</mpaa>"))
            .unwrap_or_default();
        fs::write(dir.join("season.nfo"), format!("<season>{tag}</season>")).unwrap();
        fs::copy("tests/fixtures/blue.webm", dir.join("episode.webm")).unwrap();
        let ep_tag = episode
            .map(|r| format!("<mpaa>{r}</mpaa>"))
            .unwrap_or_default();
        fs::write(
            dir.join("episode.nfo"),
            format!("<episodedetails><season>{n}</season>{ep_tag}</episodedetails>"),
        )
        .unwrap();
    }
    expect(s.req("POST", "/Library/Refresh"), 204).await;
    let series = dashed(&s.get("/Items?IncludeItemTypes=Series").await["Items"][0]["Id"]);
    let seasons = format!("/Shows/{series}/Seasons");
    let episodes = format!("/Shows/{series}/Episodes");
    let all = s.get(&episodes).await;
    assert_eq!(all["TotalRecordCount"], 11);
    for cap in [0, u32::MAX] {
        let user = s
            .post(
                "/account/users",
                json!({"Username":format!("child{cap}"),"MaxParentalRatingScore":cap}),
            )
            .await;
        let pw = s
            .post("/account/passwords", json!({"UserId":user["Id"]}))
            .await;
        let login = value(
            s.public("POST", "/Users/AuthenticateByName")
                .json(&json!({"Username":user["Name"],"Pw":pw["Password"]})),
        )
        .await;
        let req = |method, path: &str| {
            s.public(method, path)
                .header("x-emby-token", login["AccessToken"].as_str().unwrap())
        };
        let folders = value(req("GET", &seasons)).await;
        let visible = value(req("GET", &episodes)).await;
        for ep in all["Items"].as_array().unwrap() {
            let n = ep["ParentIndexNumber"].as_u64().unwrap();
            let folder_ok = matches!(n, 1 | 5 | 6 | 8 | 9 | 11) || (n == 2 && cap >= 17);
            let playable = folder_ok && !matches!(n, 8 | 11) && (n != 5 || cap >= 17);
            assert_eq!(
                folders["Items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|i| i["Id"] == ep["SeasonId"]),
                folder_ok,
                "season {n}, cap {cap}"
            );
            assert_eq!(
                visible["Items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|i| i["Id"] == ep["Id"]),
                playable,
                "episode in season {n}, cap {cap}"
            );
            let k = dashed(&ep["Id"]);
            let expected = if playable { 200 } else { 404 };
            expect(
                req("GET", &format!("/Items/{}", dashed(&ep["SeasonId"]))),
                if folder_ok { 200 } else { 404 },
            )
            .await;
            expect(req("POST", &format!("/Items/{k}/PlaybackInfo")), expected).await;
            expect(req("GET", &format!("/Videos/{k}/stream")), expected).await;
        }
    }
}

#[tokio::test]
async fn inactive_islands_do_not_advertise_or_serve_routes() {
    let s = Site::new(json!({"tuner":{"playlists":[],"guides":[]}, "oidc":null})).await;
    for path in [
        "/auth/oidc",
        "/auth/oidc/callback",
        "/LiveTv/Channels",
        "/LiveTv/Status",
        "/LiveStreams/Open",
        "/DisplayPreferences/livetv",
        "/live.js",
        "/hls.js",
    ] {
        expect(s.public("GET", path), 404).await;
        expect(s.req("GET", path), 404).await;
    }
    assert_eq!(
        s.get("/Users/Me").await["Policy"]["EnableLiveTvAccess"],
        false
    );
    let page = expect(s.public("GET", "/"), 200)
        .await
        .text()
        .await
        .unwrap();
    assert!(!page.contains("/hls.js"));
    assert!(page.contains(r#"data-tab="Live" hidden"#));
    assert!(page.contains(r#"data-ui="sso" hidden"#));
}

#[test]
fn active_configuration_requires_the_corresponding_feature() {
    let accepts = |v| serde_json::from_value::<Config>(v).is_ok();
    assert_eq!(
        accepts(json!({"tuner":{"playlists":["fixture"]}})),
        cfg!(feature = "live-tv")
    );
    assert_eq!(
        accepts(json!({"oidc":{"issuer":"fixture","client_id":"test","subjects":{}}})),
        cfg!(feature = "oidc")
    ); // Inactive in every build: no sources.
    assert!(accepts(
        json!({"tuner":{"allow_http_stream_redirects":true}})
    ));
}

#[test]
fn disabled_feature_errors_name_the_feature_without_leaking_values() {
    let err = |v: V| parse_config(v.to_string().as_bytes()).err();
    let tuner = err(json!({"tuner":{"playlists":["http://secret.example/list?token=hunter2"]}}));
    let oidc = err(
        json!({"oidc":{"issuer":"https://secret.example","client_id":"hunter2","subjects":{}}}),
    );
    assert_eq!(tuner.is_some(), !cfg!(feature = "live-tv"));
    assert_eq!(oidc.is_some(), !cfg!(feature = "oidc"));
    if let Some(e) = tuner {
        assert_eq!(
            e,
            "configuration enables live-tv, which requires the 'live-tv' Cargo feature"
        );
    }
    if let Some(e) = oidc {
        assert_eq!(
            e,
            "configuration enables oidc, which requires the 'oidc' Cargo feature"
        );
    }
    let junk = err(json!({"bogus":"hunter2"})).unwrap();
    assert_eq!(junk, "invalid configuration");
    assert!(parse_config(br#"{"tuner":{"playlists":[]},"oidc":null}"#).is_ok());
}

#[cfg(feature = "live-tv")]
#[tokio::test]
async fn configured_tuner_enables_assets_and_policy() {
    let s = tuner::live_site().await;
    for path in ["/live.js", "/hls.js"] {
        expect(s.public("GET", path), 200).await;
    }
    assert_eq!(
        s.get("/Users/Me").await["Policy"]["EnableLiveTvAccess"],
        true
    );
}

#[tokio::test]
async fn latest_orders_by_scanned_mtime_without_stat_per_request() {
    let s = Site::new(json!({})).await;
    let path = |end: &str| {
        s.app
            .items
            .read()
            .unwrap()
            .iter()
            .find(|i| i.path.ends_with(end))
            .unwrap()
            .path
            .clone()
    };
    let files = ["film.mkv", "adult.mkv", "episode.mkv"].map(path);
    let touch = |years: [u64; 3]| {
        for (p, y) in files.iter().zip(years) {
            let t = std::time::UNIX_EPOCH + Duration::from_secs((y - 1970) * 365 * 86400);
            fs::File::options()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(t)
                .unwrap();
        }
    };
    let latest = || async {
        s.get("/Items/Latest")
            .await
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["Name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    touch([2020, 2022, 2024]);
    s.app.scan_now();
    assert_eq!(latest().await, ["Pilot", "Restricted", "The Film"]);
    // Requests use the mtime cached by the scan, not a fresh stat().
    touch([2026, 2022, 2019]);
    assert_eq!(latest().await, ["Pilot", "Restricted", "The Film"]);
    s.app.scan_now();
    assert_eq!(latest().await, ["The Film", "Restricted", "Pilot"]);
    // Recently added: newest first by default, oldest first on request.
    let sorted = async |order: &str| {
        let path = format!("/Items?IncludeItemTypes=Movie,Episode&SortBy=DateCreated{order}");
        let v = s.get(&path).await;
        let names = v["Items"].as_array().unwrap().iter();
        names
            .map(|i| i["Name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(sorted("").await, ["The Film", "Restricted", "Pilot"]);
    assert_eq!(
        sorted("&SortOrder=Ascending").await,
        ["Pilot", "Restricted", "The Film"]
    );
}
#[tokio::test]
async fn similar_lists_the_whole_movie_set_in_release_order_first() {
    let s = Site::new(json!({})).await;
    let movies = s._dir.path().join("Movies");
    // Kodi/Radarr <set><name>, the legacy <set> text, and a different set.
    for (file, title, rating, date, genre, set) in [
        (
            "third",
            "Third",
            "R",
            "2003-05-01",
            "Comedy",
            "<set>Saga</set>",
        ),
        (
            "second",
            "Second",
            "PG",
            "2002-05-01",
            "Drama",
            "<set><name>Saga</name><overview/></set>",
        ),
        (
            "first",
            "First",
            "R",
            "2001-05-01",
            "Comedy",
            "<set><name>Saga</name></set>",
        ),
        (
            "spinoff",
            "Spinoff",
            "PG",
            "2004-05-01",
            "Drama",
            "<set><name>Other</name></set>",
        ),
    ] {
        fs::copy(
            "tests/fixtures/blue.webm",
            movies.join(format!("{file}.webm")),
        )
        .unwrap();
        fs::write(
            movies.join(format!("{file}.nfo")),
            format!("<movie><title>{title}</title><mpaa>{rating}</mpaa><premiered>{date}</premiered><genre>{genre}</genre>{set}</movie>"),
        )
        .unwrap();
    }
    expect(s.req("POST", "/Library/Refresh"), 204).await;
    let all = s.get("/Items?Recursive=true&IncludeItemTypes=Movie").await;
    let key = |name: &str| {
        let items = all["Items"].as_array().unwrap();
        let found = items.iter().find(|i| i["Name"] == name).unwrap();
        found["Id"].as_str().unwrap().to_owned()
    };
    let names = |v: V| {
        let items = v["Items"].as_array().unwrap().iter();
        items
            .map(|i| i["Name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let similar = async |name: &str| names(s.get(&format!("/Items/{}/Similar", key(name))).await);
    // The whole set leads in release order, the item in its place, ahead of genre matches.
    let second = similar("Second").await;
    assert_eq!(second[..3], ["First", "Second", "Third"]);
    assert_eq!(second.len(), 6, "{second:?}");
    assert_eq!(similar("Third").await[..3], ["First", "Second", "Third"]);
    // With every other movie of its set hidden by a rating cap, the item leaves the list.
    let user = s
        .post(
            "/account/users",
            json!({"Username":"viewer","MaxParentalRatingScore":10}),
        )
        .await;
    let pw = s
        .post("/account/passwords", json!({"UserId":user["Id"]}))
        .await;
    let login = value(
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":"viewer","Pw":pw["Password"]})),
    )
    .await;
    let capped = names(
        value(
            s.public("GET", &format!("/Items/{}/Similar", key("Second")))
                .header("x-emby-token", login["AccessToken"].as_str().unwrap()),
        )
        .await,
    );
    let mut sorted = capped.clone();
    sorted.sort();
    assert_eq!(sorted, ["Spinoff", "The Film"], "{capped:?}");
    // A movie alone in its set, or in no set, ranks by genre only.
    let mut spinoff = similar("Spinoff").await[..3].to_vec();
    spinoff.sort();
    assert_eq!(spinoff, ["Restricted", "Second", "The Film"]);
}
#[tokio::test]
async fn large_lists_are_capped_and_show_routes_read_only_their_series() {
    let s = Site::new(json!({})).await;
    let root = s._dir.path();
    for n in 0..120 {
        fs::copy(
            "tests/fixtures/blue.webm",
            root.join(format!("Movies/Extra{n}.webm")),
        )
        .unwrap();
    }
    for (show, seasons) in [("Long", 3), ("Other", 1)] {
        for season in 1..=seasons {
            let dir = root.join(format!("Shows/{show}/Season {season}"));
            fs::create_dir_all(&dir).unwrap();
            for e in 1..=4 {
                fs::copy(
                    "tests/fixtures/blue.webm",
                    dir.join(format!("{show}.S0{season}E0{e}.720p.webm")),
                )
                .unwrap();
            }
        }
    }
    expect(s.req("POST", "/Library/Refresh"), 204).await;
    let len = |v: &V, field: &str| v[field].as_array().unwrap().len();
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    for (query, count) in [("", 12), ("?Limit=5", 5), ("?Limit=500", 50)] {
        let similar = s.get(&format!("/Items/{k}/Similar{query}")).await;
        assert_eq!(len(&similar, "Items"), count, "{query}");
    }
    for (query, count) in [("", 24), ("&Limit=3", 3), ("&Limit=1000", 100)] {
        let hints = s.get(&format!("/Search/Hints?SearchTerm={query}")).await;
        assert_eq!(len(&hints, "SearchHints"), count, "{query}");
        // The total counts every match: 2 views, 122 movies, 3 + 16 + 6 show items.
        assert_eq!(hints["TotalRecordCount"], 149);
    }
    let id = |v: &V| v["Items"][0]["Id"].as_str().unwrap().to_owned();
    let long = id(&s
        .get("/Items?IncludeItemTypes=Series&SearchTerm=Long")
        .await);
    let seasons = s.get(&format!("/Shows/{long}/Seasons")).await;
    assert_eq!(seasons["TotalRecordCount"], 3);
    assert!(
        seasons["Items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["Type"] == "Season" && x["SeriesId"] == long)
    );
    let episodes = s.get(&format!("/Shows/{long}/Episodes")).await;
    assert_eq!(episodes["TotalRecordCount"], 12);
    let second = id(&json!({"Items":[seasons["Items"][1]]}));
    let in_season = s
        .get(&format!("/Shows/{long}/Episodes?SeasonId={second}"))
        .await;
    assert_eq!(in_season["TotalRecordCount"], 4);
    assert!(
        in_season["Items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["ParentIndexNumber"] == 2)
    );
    assert_eq!(
        s.get("/Shows/unknown/Episodes").await["TotalRecordCount"],
        0
    );

    // Next up: the episode after the last played one, and the first episode of
    // every series the user has not started.
    let s = &s;
    let episode = async |name: &str| {
        id(&s
            .get(&format!(
                "/Items?SearchTerm={name}&IncludeItemTypes=Episode"
            ))
            .await)
    };
    for name in ["Long S01E01", "Long S01E02", "Long S01E03"] {
        s.post(
            &format!("/UserPlayedItems/{}", episode(name).await),
            json!({}),
        )
        .await;
    }
    let next = s.get("/Shows/NextUp").await;
    let names = next["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["Name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names[0], "Long S01E04");
    let mut rest = names[1..].to_vec();
    rest.sort();
    assert_eq!(rest, ["Other S01E01", "Pilot"]);
    let one = s.get(&format!("/Shows/NextUp?SeriesId={long}")).await;
    assert_eq!(one["TotalRecordCount"], 1);
    assert_eq!(one["Items"][0]["Name"], "Long S01E04");

    // Resume lists only items with a position.
    assert_eq!(s.get("/UserItems/Resume").await["TotalRecordCount"], 0);
    let mid = episode("Long S02E03").await;
    expect(
        s.req("POST", "/Sessions/Playing/Progress")
            .json(&json!({"ItemId":mid,"PositionTicks":5})),
        204,
    )
    .await;
    let resume = s.get("/UserItems/Resume").await;
    assert_eq!(resume["TotalRecordCount"], 1);
    assert_eq!(resume["Items"][0]["Id"], mid);

    // The most recently played item leads, whatever the library order.
    let other = episode("Other S01E01").await;
    let progress = |id: String| {
        s.req("POST", "/Sessions/Playing/Progress")
            .json(&json!({"ItemId":id,"PositionTicks":5}))
    };
    expect(progress(other.clone()), 204).await;
    let order = |r: V| {
        r["Items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["Id"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        order(s.get("/UserItems/Resume").await),
        [json!(other), json!(mid)]
    );
    expect(progress(mid.clone()), 204).await;
    assert_eq!(
        order(s.get("/UserItems/Resume").await),
        [json!(mid), json!(other)]
    );
}

#[test]
fn sha256_ids_preserve_lowercase_hex_and_leading_zeroes() {
    assert_eq!(
        hash("abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[tokio::test]
async fn graceful_shutdown_flushes_buffered_progress() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    fs::create_dir_all(&movies).unwrap();
    fs::write(
        movies.join("film.mkv"),
        include_bytes!("../tests/fixtures/dual.mkv"),
    )
    .unwrap();
    fs::write(
        movies.join("film.nfo"),
        "<movie><title>Film</title></movie>",
    )
    .unwrap();
    let state = dir.path().join("state.json");
    let api_key = id();
    let cfg: Config = serde_json::from_value(json!({
        "movies": [movies],
        "shows": [],
        "state": state,
        "api_key": api_key,
    }))
    .unwrap();
    let app = Server::new(cfg);
    app.scan_now();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(crate::serve(
        app.clone(),
        listener,
        async move {
            let _ = stop_rx.await;
        },
        Duration::from_secs(2),
    ));

    let http = Client::builder().no_proxy().build().unwrap();
    let auth_header = format!(
        "MediaBrowser Client=\"Roku\", Device=\"Roku\", Version=\"1.2\", Token=\"{api_key}\""
    );
    let items: V = http
        .get(format!("{base}/Items"))
        .header("authorization", &auth_header)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let item_id = items["Items"][0]["Id"].as_str().unwrap().to_owned();
    let report = |ticks: u64| {
        http.post(format!("{base}/Sessions/Playing/Progress"))
            .header("authorization", &auth_header)
            .json(&json!({"ItemId": item_id, "PositionTicks": ticks}))
    };

    // First progress write flushes immediately; the second stays buffered in memory (< 30 s).
    assert_eq!(report(1_000).send().await.unwrap().status(), 204);
    assert_eq!(report(987_654).send().await.unwrap().status(), 204);
    let before = auth::Db::load(&state);
    assert_eq!(before.users[ADMIN].watch[&item_id].position_ticks, 1_000);

    let _ = stop_tx.send(());
    tokio::time::timeout(Duration::from_secs(2), server)
        .await
        .unwrap()
        .unwrap();

    let after = auth::Db::load(&state);
    assert_eq!(after.users[ADMIN].watch[&item_id].position_ticks, 987_654);
}

#[test]
fn runtime_shutdown_does_not_wait_for_blocked_scan() {
    use std::sync::atomic::Ordering::SeqCst;

    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    fs::create_dir_all(&movies).unwrap();
    let cfg: Config = serde_json::from_value(json!({
        "movies": [movies],
        "shows": [],
        "state": dir.path().join("state.json"),
        "api_key": id(),
        "listen": "127.0.0.1:0",
    }))
    .unwrap();
    let app = Server::new(cfg);
    // Keep the startup spawn_blocking scan parked for the entire shutdown.
    let block = app.scan_gate.lock().unwrap();

    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let app_for_run = app.clone();
    let handle = std::thread::spawn(move || {
        crate::run_runtime(async move {
            let listener = tokio::net::TcpListener::bind(app_for_run.listen_addr())
                .await
                .unwrap();
            let _ = ready_tx.send(());
            crate::serve(
                app_for_run,
                listener,
                async move {
                    let _ = stop_rx.await;
                },
                Duration::from_secs(1),
            )
            .await;
        });
        let _ = done_tx.send(());
    });

    ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let scan_deadline = Instant::now() + Duration::from_secs(5);
    while app.scans[0].load(SeqCst) == 0 {
        assert!(Instant::now() < scan_deadline, "startup scan did not start");
        std::thread::sleep(Duration::from_millis(10));
    }

    let _ = stop_tx.send(());
    done_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("runtime shutdown blocked on in-flight spawn_blocking scan");
    assert!(
        app.scans[0].load(SeqCst) > 0,
        "scan should still be blocked when runtime shutdown returns"
    );

    drop(block);
    handle.join().unwrap();
    let finish_deadline = Instant::now() + Duration::from_secs(5);
    while app.scans[0].load(SeqCst) > 0 && Instant::now() < finish_deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
}
