// Regressions for the adversarial security audit.
use super::*;
use std::{path::Path, sync::atomic::Ordering::SeqCst};

async fn web(s: &Site) -> String {
    super::identity::browser(s, &json!(ADMIN)).await
}
// A native session from a fresh app password for the named user.
async fn native(s: &Site, user: &V) -> String {
    let pw = s
        .post("/account/passwords", json!({"user_id":user["Id"]}))
        .await;
    let login = value(
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":user["Name"],"Pw":pw["Password"]})),
    )
    .await;
    login["AccessToken"].as_str().unwrap().to_owned()
}
fn proxied(b: RequestBuilder, ip: &str) -> RequestBuilder {
    b.header("x-corrosion-public", "1").header("x-real-ip", ip)
}

#[tokio::test]
async fn artwork_never_upscales_bounds_work_and_caches_repeats() {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let poster = s._dir.path().join("Movies/poster.png");
    let art = |query: &str| s.req("GET", &format!("/Items/{k}/Images/Primary?{query}"));
    let dims = |b: &[u8]| {
        let img = image::load_from_memory(b).unwrap();
        (img.width(), img.height())
    };
    // Same format, no shrink: the original bytes, never decoded.
    let big = "maxWidth=4096&maxHeight=4096";
    let res = expect(art(&format!("{big}&format=png")), 200).await;
    assert_eq!(res.headers()["content-type"], "image/png");
    assert!(res.bytes().await.unwrap() == fs::read(&poster).unwrap());
    let parallel = |query: String| {
        futures_util::future::join_all((0..16).map(|_| {
            let req = art(&query);
            async move { expect(req, 200).await.bytes().await.unwrap() }
        }))
    };
    for body in parallel(format!("{big}&format=png")).await {
        assert_eq!(dims(&body), (16, 8));
    }
    assert_eq!(s.app.art.decodes.load(SeqCst), 0);
    // A format change decodes at source size, at most once per permit, then from cache.
    for body in parallel(format!("{big}&format=jpg")).await {
        assert_eq!(dims(&body), (16, 8));
    }
    let decodes = s.app.art.decodes.load(SeqCst);
    assert!((1..=4).contains(&decodes));
    expect(art(&format!("{big}&format=jpg")), 200).await;
    assert_eq!(s.app.art.decodes.load(SeqCst), decodes);
    // Large sources are capped at 1920 on a side.
    image::RgbImage::new(2400, 1200).save(&poster).unwrap();
    let body = expect(art(&format!("{big}&format=png")), 200)
        .await
        .bytes()
        .await
        .unwrap();
    assert_eq!(dims(&body), (1920, 960));
    // A changed file is a new cache key.
    assert_eq!(s.app.art.decodes.load(SeqCst), decodes + 1);
}

// Resized artwork persists in a private, bounded thumb-cache that is read
// without following symlinks, so a restart serves it with no decode.
#[tokio::test]
async fn resized_artwork_survives_restart_on_disk_and_stays_bounded() {
    use std::os::unix::fs::PermissionsExt;
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let art = |query: &str| s.req("GET", &format!("/Items/{k}/Images/Primary?{query}"));
    let get = async |query: &str| {
        let res = expect(art(query), 200).await;
        assert_eq!(res.headers()["content-type"], "image/jpeg");
        res.bytes().await.unwrap()
    };
    let decodes = || s.app.art.decodes.load(SeqCst);
    let dir = s._dir.path().join("thumb-cache");
    let mode = |p: &Path| fs::symlink_metadata(p).unwrap().permissions().mode() & 0o777;
    let files = || {
        fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect::<Vec<_>>()
    };
    assert_eq!(mode(&dir), 0o700);
    let first = get("maxWidth=8&format=jpg").await;
    assert_eq!(decodes(), 1);
    let cached = files();
    assert_eq!(cached.len(), 1);
    assert_eq!(mode(&cached[0]), 0o600);
    assert_eq!(fs::read(&cached[0]).unwrap(), first);
    // An empty memory cache, as after a restart: served from disk, no decode.
    s.app.art.forget();
    assert_eq!(get("maxWidth=8&format=jpg").await, first);
    assert_eq!(decodes(), 1);

    // A symlink planted in the cache is never followed. The decode replaces it.
    let other = s._dir.path().join("Movies/fanart.png");
    let before = fs::read(&other).unwrap();
    fs::remove_file(&cached[0]).unwrap();
    std::os::unix::fs::symlink(&other, &cached[0]).unwrap();
    s.app.art.forget();
    assert_eq!(get("maxWidth=8&format=jpg").await, first);
    assert_eq!(decodes(), 2);
    assert!(fs::symlink_metadata(&cached[0]).unwrap().is_file());
    assert_eq!(fs::read(&other).unwrap(), before);

    // The byte cap holds: the oldest files go first.
    let cap = 3 * first.len() as u64;
    s.app.art.disk().cap.store(cap, SeqCst);
    for w in 2..8 {
        get(&format!("maxWidth={w}&format=jpg")).await;
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(decodes(), 8);
    let total = files()
        .iter()
        .map(|f| fs::metadata(f).unwrap().len())
        .sum::<u64>();
    assert!(total <= cap, "{total} > {cap}");
    assert!(files().len() < 7);
    // The newest file stays and serves without a decode.
    s.app.art.forget();
    get("maxWidth=7&format=jpg").await;
    assert_eq!(decodes(), 8);
    // The oldest was evicted and decodes again.
    get("maxWidth=8&format=jpg").await;
    assert_eq!(decodes(), 9);
}

// Requests that must give the same output share one cache entry.
#[tokio::test]
async fn equivalent_artwork_requests_share_one_disk_entry() {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let dir = s._dir.path().join("thumb-cache");
    for query in [
        "maxWidth=5000&format=jpg",
        "maxWidth=5001&format=jpeg",
        "maxWidth=1920&format=bogus1",
        "format=bogus2",
        "maxWidth=99999&maxHeight=1921&format=JPG",
    ] {
        let path = format!("/Items/{k}/Images/Primary?{query}");
        let res = expect(s.req("GET", &path), 200).await;
        assert_eq!(res.headers()["content-type"], "image/jpeg", "{query}");
        s.app.art.forget();
    }
    assert_eq!(s.app.art.decodes.load(SeqCst), 1);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
}

#[tokio::test]
async fn tagged_artwork_is_cacheable_and_resized_jpeg_uses_quality_82() {
    let s = Site::new(json!({})).await;
    let movie = s.movie().await;
    let k = movie["Id"].as_str().unwrap();
    let tag = movie["ImageTags"]["Primary"].as_str().unwrap();
    let art = |query: &str| s.req("GET", &format!("/Items/{k}/Images/Primary?{query}"));
    // Original bytes and resized output take the same rule.
    for query in ["", "maxWidth=4", "maxWidth=4&format=jpg"] {
        let res = expect(art(query), 200).await;
        assert_eq!(res.headers()["cache-control"], "private, no-store");
        let res = expect(art(&format!("{query}&tag={tag}")), 200).await;
        assert_eq!(
            res.headers()["cache-control"],
            "private, max-age=86400, immutable"
        );
    }
    let cache = |query: String| async move {
        let res = expect(art(&query), 200).await;
        res.headers()["cache-control"].to_str().unwrap().to_owned()
    };
    assert_eq!(cache("tag=".into()).await, "private, no-store");
    assert_eq!(cache("tag=stale".into()).await, "private, no-store");
    // Replacing the file in place gives a new tag on rescan. The old tag is no longer immutable.
    let poster = s._dir.path().join("Movies/poster.png");
    image::RgbImage::new(20, 10).save(&poster).unwrap();
    expect(s.req("POST", "/Library/Refresh"), 204).await;
    let fresh = s.movie().await["ImageTags"]["Primary"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(fresh, tag);
    assert_eq!(cache(format!("tag={tag}")).await, "private, no-store");
    assert_eq!(
        cache(format!("tag={fresh}")).await,
        "private, max-age=86400, immutable"
    );
    // A detailed source, so the JPEG quality shows in the bytes.
    let source = image::RgbImage::from_fn(64, 48, |x, y| {
        image::Rgb([
            ((x * 37) ^ (y * 91)) as u8,
            (x * y) as u8,
            (x + y * 7) as u8,
        ])
    });
    source.save(&poster).unwrap();
    let encode = |quality| {
        let small = image::DynamicImage::ImageRgb8(source.clone()).resize(
            32,
            32,
            image::imageops::FilterType::Triangle,
        );
        let mut buf = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality)
            .encode_image(&small.to_rgb8())
            .unwrap();
        buf
    };
    for query in ["maxWidth=32&format=jpg", "maxWidth=32&format=jpeg"] {
        let res = expect(art(query), 200).await;
        assert_eq!(res.headers()["content-type"], "image/jpeg");
        let body = res.bytes().await.unwrap();
        assert_eq!(body, encode(78));
        assert!(body.len() < encode(82).len());
    }
    // Larger hero artwork (> 600px wide) keeps quality 82.
    let hero = image::RgbImage::from_fn(800, 450, |x, y| {
        image::Rgb([
            ((x * 37) ^ (y * 91)) as u8,
            (x * y) as u8,
            (x + y * 7) as u8,
        ])
    });
    hero.save(&poster).unwrap();
    let res = expect(art("maxWidth=700&format=jpg"), 200).await;
    assert_eq!(res.headers()["content-type"], "image/jpeg");
    let hero_body = res.bytes().await.unwrap();
    let resized_hero = image::DynamicImage::ImageRgb8(hero).resize(
        700,
        700,
        image::imageops::FilterType::Triangle,
    );
    let mut hero_expected = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut hero_expected, 82)
        .encode_image(&resized_hero.to_rgb8())
        .unwrap();
    assert_eq!(hero_body, hero_expected);
    // Restore small source for the PNG check below.
    source.save(&poster).unwrap();
    // Without a format, a PNG source stays PNG.
    let res = expect(art("maxWidth=32"), 200).await;
    assert_eq!(res.headers()["content-type"], "image/png");
    let img = image::load_from_memory(&res.bytes().await.unwrap()).unwrap();
    assert_eq!((img.width(), img.height()), (32, 24));
}

#[tokio::test]
async fn abandoned_artwork_requests_keep_their_decode_permit() {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let jobs = library::ART_JOBS;
    let until = |want: usize| {
        let art = &s.app.art;
        tokio::time::timeout(Duration::from_secs(5), async move {
            while art.free() != want {
                tokio::time::sleep(Duration::from_millis(10)).await
            }
        })
    };
    let gate = s.app.art.gate.clone().lock_owned().await;
    let client = tokio::spawn(
        s.req(
            "GET",
            &format!("/Items/{k}/Images/Primary?maxWidth=4&format=jpg"),
        )
        .send(),
    );
    until(jobs - 1).await.unwrap();
    // The client leaves mid-decode. Hyper drops the handler; the decode runs on.
    client.abort();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(s.app.art.free(), jobs - 1);
    drop(gate);
    until(jobs).await.unwrap();
}

#[tokio::test]
async fn master_key_needs_a_loopback_peer() {
    let s = Site::new(json!({})).await;
    let call = |ip: &str| {
        let mut h = HeaderMap::new();
        h.insert("x-emby-token", s.app.cfg.api_key.parse().unwrap());
        Call {
            fields: Map::new(),
            method: "GET".into(),
            path: "/Users/Me".into(),
            q: Map::new(),
            body: V::Null,
            h,
            ip: ip.parse().unwrap(),
            sess: "__Host-session",
        }
    };
    let mut db = s.app.db.lock().unwrap();
    for (ip, allowed) in [
        ("127.0.0.1", true),
        ("::1", true),
        ("192.0.2.1", false),
        ("2001:db8::1", false),
    ] {
        assert_eq!(db.identify(&s.app, &call(ip)).is_some(), allowed, "{ip}");
    }
}

#[cfg(feature = "live-tv")]
#[tokio::test]
async fn capped_and_denied_users_cannot_reach_live_tv() {
    let s = super::tuner::live_site().await;
    let ch = &hash("ts")[..32];
    let kid = s
        .post(
            "/account/users",
            json!({"Username":"kid","MaxParentalRatingScore":7}),
        )
        .await;
    let adult = s.post("/account/users", json!({"Username":"adult"})).await;
    let denied = s.post("/account/users", json!({"Username":"denied"})).await;
    {
        let mut db = s.app.db.lock().unwrap();
        let user = db.users.get_mut(denied["Id"].as_str().unwrap()).unwrap();
        user.deny_live_tv = true;
    }
    for (user, allowed) in [(&kid, false), (&denied, false), (&adult, true)] {
        let token = native(&s, user).await;
        let call = |method, path: &str| s.public(method, path).bearer_auth(&token);
        assert_eq!(
            value(call("GET", "/Users/Me")).await["Policy"]["EnableLiveTvAccess"],
            allowed
        );
        let status = if allowed { 200 } else { 403 };
        expect(call("GET", "/LiveTv/Channels"), status).await;
        expect(call("GET", "/LiveTv/Programs"), status).await;
        expect(call("GET", &format!("/Items/{ch}")), status).await;
        if !allowed {
            expect(call("GET", &format!("/Videos/{ch}/stream")), 403).await;
            expect(
                call("POST", "/LiveStreams/Open")
                    .json(&json!({"OpenToken":format!("channel.{ch}")})),
                403,
            )
            .await;
            expect(call("POST", &format!("/Items/{ch}/PlaybackInfo")), 403).await;
        }
    }
    assert_eq!(s.get("/LiveTv/Status").await["Used"], 0);
}

#[tokio::test]
async fn account_writes_need_a_browser_session_and_omitted_caps_persist() {
    let s = Site::new(json!({})).await;
    let admin = native(&s, &json!({"Id":ADMIN,"Name":"admin"})).await;
    let viewer = s.post("/account/users", json!({"Username":"viewer"})).await;
    let tv = native(&s, &viewer).await;
    for token in [&admin, &tv] {
        for (method, path) in [
            ("GET", "/account/users"),
            ("POST", "/account/users"),
            ("POST", "/account/users/x/admin"),
            ("POST", "/account/passwords"),
            ("POST", "/account/invites"),
            ("DELETE", "/account/devices/x"),
            ("DELETE", "/account/users/x"),
            ("POST", "/QuickConnect/Authorize"),
            ("GET", "/Sessions"),
            ("POST", "/Library/Refresh"),
        ] {
            expect(
                s.public(method, path)
                    .bearer_auth(token)
                    .json(&json!({"Username":"intruder","admin":true})),
                403,
            )
            .await;
        }
        // Reads still work for native apps, scoped only to the caller's own account and devices.
        let own = value(s.public("GET", "/account").bearer_auth(token)).await;
        assert_eq!(own["UsersTotal"], 1);
        assert_eq!(own["Users"].as_array().unwrap().len(), 1);
        let own_devices = value(s.public("GET", "/account/devices?all=1").bearer_auth(token)).await;
        assert!(
            own_devices
                .as_array()
                .unwrap()
                .iter()
                .all(|d| d["UserId"] == own["User"]["Id"])
        );
    }
    assert!(
        !fs::read_to_string(&s.app.cfg.state)
            .unwrap()
            .contains("intruder")
    );
    let cookie = web(&s).await;
    let save = |body: V| {
        value(
            s.public("POST", "/account/users")
                .header("cookie", &cookie)
                .json(&body),
        )
    };
    let cap = |user: V| user["Policy"]["MaxParentalRatingScore"].clone();
    assert_eq!(
        cap(save(json!({"Username":"kid","MaxParentalRatingScore":7})).await),
        7
    );
    assert_eq!(cap(save(json!({"Username":"kid"})).await), 7);
    assert_eq!(
        cap(save(json!({"Username":"kid","MaxParentalRatingScore":null})).await),
        V::Null
    );
    // Logout still accepts the native session that it ends.
    expect(s.public("POST", "/account/logout").bearer_auth(&tv), 204).await;
}

#[tokio::test]
async fn master_key_is_loopback_only_and_bootstrap_closes_after_a_passkey() {
    let s = Site::new(json!({})).await;
    let public = |method, path: &str| s.req(method, path).header("x-corrosion-public", "1");
    for (method, path) in [
        ("GET", "/Users/Me"),
        ("GET", &format!("/Users/{ADMIN}")),
        ("POST", "/Library/Refresh"),
        ("POST", "/auth/bootstrap"),
    ] {
        expect(public(method, path), 401).await;
    }
    let query = format!("/Users/Me?api_key={}", s.app.cfg.api_key);
    expect(
        s.public("GET", &query).header("x-corrosion-public", "1"),
        401,
    )
    .await;
    expect(s.public("GET", &query), 200).await;
    expect(s.req("GET", &format!("/Users/{ADMIN}")), 200).await;
    expect(s.req("POST", "/Library/Refresh"), 204).await;
    web(&s).await;
    let flow = s.post("/auth/passkey/register", json!({})).await;
    let (registration, _) = super::identity::registration(&flow);
    expect(
        s.req("POST", "/auth/passkey/finish").json(&registration),
        204,
    )
    .await;
    expect(s.req("POST", "/auth/bootstrap"), 403).await;
    // The key still drives loopback automation.
    expect(s.req("GET", "/Users/Me"), 200).await;
}

#[tokio::test]
async fn passkey_sign_in_floods_are_per_client_and_spare_registrations() {
    let s = Site::new(json!({})).await;
    let flow = s.post("/auth/passkey/register", json!({})).await;
    let (registration, _) = super::identity::registration(&flow);
    expect(
        s.req("POST", "/auth/passkey/finish").json(&registration),
        204,
    )
    .await;
    let pending = s.post("/auth/passkey/register", json!({})).await;
    let login = |ip: String| {
        proxied(s.public("POST", "/auth/passkey/login"), &ip).json(&json!({"Username":"admin"}))
    };
    // 70 clients at their limit queue more sign-in challenges than the queue holds.
    for n in 0..70 {
        let batch = (0..15).map(|_| expect(login(format!("10.0.{n}.1")), 200));
        futures_util::future::join_all(batch).await;
    }
    expect(login("10.0.0.1".into()), 429).await;
    expect(login("192.0.2.7".into()), 200).await;
    let (registration, _) = super::identity::registration(&pending);
    expect(
        s.req("POST", "/auth/passkey/finish").json(&registration),
        204,
    )
    .await;
}

#[tokio::test]
async fn https_sessions_use_host_cookies_and_expire_when_idle() {
    let s = Site::new(json!({})).await;
    let res = expect(s.req("POST", "/auth/bootstrap"), 204).await;
    let set = res.headers()["set-cookie"].to_str().unwrap().to_owned();
    let (pair, attrs) = set.split_once(';').unwrap();
    assert!(pair.starts_with("__Host-session="));
    assert_eq!(
        attrs,
        " Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age=2592000"
    );
    let token = pair.split_once('=').unwrap().1.to_owned();
    let me = |cookie: String| s.public("GET", "/Users/Me").header("cookie", cookie);
    expect(me(pair.into()), 200).await;
    // A sibling subdomain can set a plain cookie. It is never read over HTTPS.
    expect(me(format!("session={token}")), 401).await;
    let owner = hash(&token);
    let age = |days: i64, hours: i64| {
        let mut db = s.app.db.lock().unwrap();
        let mut state = serde_json::to_value(&*db).unwrap();
        state["devices"][&owner]["last_used_at"] = json!(
            chrono::Utc::now() - chrono::Duration::days(days) - chrono::Duration::hours(hours)
        );
        *db = serde_json::from_value(state).unwrap();
    };
    let stored = || {
        let state: V = serde_json::from_slice(&fs::read(&s.app.cfg.state).unwrap()).unwrap();
        let t = state["devices"][&owner]["last_used_at"]
            .as_str()
            .unwrap()
            .to_owned();
        chrono::DateTime::parse_from_rfc3339(&t).unwrap().to_utc()
    };
    // An hour-old session refreshes once and persists. Later requests do not write.
    age(0, 2);
    expect(me(pair.into()), 200).await;
    assert!((chrono::Utc::now() - stored()).num_seconds() < 60);
    let before = fs::read(&s.app.cfg.state).unwrap();
    expect(me(pair.into()), 200).await;
    assert!(fs::read(&s.app.cfg.state).unwrap() == before);
    age(30, 0);
    expect(me(pair.into()), 401).await;
    // Expired sessions are dropped on load.
    *s.app.db.lock().unwrap() = auth::Db::load(&s.app.cfg.state);
    expect(me(pair.into()), 200).await;
    let mut state: V = serde_json::from_slice(&fs::read(&s.app.cfg.state).unwrap()).unwrap();
    state["devices"][&owner]["last_used_at"] =
        json!(chrono::Utc::now() - chrono::Duration::days(31));
    fs::write(&s.app.cfg.state, serde_json::to_vec(&state).unwrap()).unwrap();
    *s.app.db.lock().unwrap() = auth::Db::load(&s.app.cfg.state);
    expect(me(pair.into()), 401).await;
}

#[tokio::test]
async fn http_origin_keeps_a_plain_session_cookie() {
    let s = Site::new(json!({"origin":"http://localhost:8096"})).await;
    let res = expect(s.req("POST", "/auth/bootstrap"), 204).await;
    let set = res.headers()["set-cookie"].to_str().unwrap();
    assert!(set.starts_with("session="));
    assert!(set.ends_with("; Path=/; HttpOnly; SameSite=Lax; Max-Age=2592000"));
    let pair = set.split(';').next().unwrap();
    expect(s.public("GET", "/Users/Me").header("cookie", pair), 200).await;
}

#[tokio::test]
async fn csp_blocks_base_and_foreign_form_targets() {
    let s = Site::new(json!({})).await;
    let res = expect(s.public("GET", "/health"), 200).await;
    let csp = res.headers()["content-security-policy"].to_str().unwrap();
    assert!(csp.contains("base-uri 'none'") && csp.contains("form-action 'self'"));
}

#[tokio::test]
async fn progress_writes_are_throttled_until_stop() {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let report = |path: &str, ticks: u64| {
        expect(
            s.req("POST", &format!("/Sessions/Playing/{path}"))
                .json(&json!({"ItemId":k,"PositionTicks":ticks})),
            204,
        )
    };
    let stored = || {
        let state: V = serde_json::from_slice(&fs::read(&s.app.cfg.state).unwrap()).unwrap();
        state["users"][ADMIN]["watch"][&k]["PlaybackPositionTicks"].clone()
    };
    report("Progress", 100).await;
    assert_eq!(stored(), 100);
    report("Progress", 200).await;
    assert_eq!(stored(), 100);
    assert_eq!(
        s.get("/UserItems/Resume").await["Items"][0]["UserData"]["PlaybackPositionTicks"],
        200
    );
    report("Stopped", 300).await;
    assert_eq!(stored(), 300);
}

#[test]
fn client_address_trusts_only_the_local_proxy() {
    let mut h = HeaderMap::new();
    let ip = |s: &str| s.parse::<IpAddr>().unwrap();
    h.insert("x-real-ip", "203.0.113.5".parse().unwrap());
    assert_eq!(client_ip(Some(ip("127.0.0.1")), &h), ip("127.0.0.1"));
    h.insert("x-corrosion-public", "1".parse().unwrap());
    for local in ["127.0.0.1", "::1", "::ffff:127.0.0.1"] {
        assert_eq!(client_ip(Some(ip(local)), &h), ip("203.0.113.5"));
    }
    assert_eq!(client_ip(None, &h), ip("203.0.113.5"));
    assert_eq!(client_ip(Some(ip("192.0.2.1")), &h), ip("192.0.2.1"));
    h.insert("x-real-ip", "not an address".parse().unwrap());
    assert_eq!(client_ip(Some(ip("::1")), &h), ip("::1"));
    assert_eq!(client_ip(None, &HeaderMap::new()), ip("127.0.0.1"));
}

#[test]
fn tuner_tuning_settings_alone_do_not_name_live_tv() {
    let err =
        parse_config(br#"{"tuner":{"slots":2,"user_agent":"x","mapping":{"a":"b"}},"bogus":1}"#);
    assert_eq!(err.err().unwrap(), "invalid configuration");
}

#[cfg(feature = "jellyfin-import")]
#[tokio::test]
async fn import_carries_jellyfin_access_restrictions() {
    let s = Site::new(json!({})).await;
    let path = s._dir.path().join("permissions.db");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TABLE Users(Id,Username,MaxParentalRatingScore);
             CREATE TABLE BaseItems(Id,Path,Type);
             CREATE TABLE UserData(UserId,ItemId,CustomDataKey,Played,PlaybackPositionTicks,IsFavorite);
             CREATE TABLE Permissions(Id INTEGER PRIMARY KEY,Kind INTEGER,Value INTEGER,RowVersion INTEGER,UserId);
             CREATE TABLE Preferences(Id INTEGER PRIMARY KEY,UserId,Kind INTEGER,Value TEXT,RowVersion INTEGER);
             INSERT INTO Users VALUES('off','Off',NULL),('nolive','NoLive',NULL),('nochan','NoChannels',NULL),
               ('nofold','NoFolders',NULL),('tags','Tagged',NULL),('full','Full',NULL);
             -- IsDisabled=2, EnableLiveTvAccess=6, EnableAllChannels=15, EnableAllFolders=16.
             INSERT INTO Permissions(Kind,Value,UserId) VALUES(2,1,'off'),(6,0,'nolive'),(15,0,'nochan'),
               (16,0,'nofold'),(2,0,'full'),(6,1,'full'),(15,1,'full'),(16,1,'full'),
               (3,1,'full'),(7,1,'full'),(10,0,'full'),(11,0,'full');
             -- BlockedTags=0, BlockUnratedItems=10. Empty values restrict nothing.
             INSERT INTO Preferences(UserId,Kind,Value) VALUES('tags',0,'horror'),('full',0,''),('full',10,NULL);",
        )
        .unwrap();
    assert_eq!(
        import::run(&s.app, path.to_str().unwrap(), None).unwrap(),
        import::Report {
            users: 5,
            skipped_disabled: 1,
            live_tv_restricted: 2,
            folder_restricted: 1,
            preference_restricted: 1,
            ..Default::default()
        }
    );
    let db = s.app.db.lock().unwrap();
    let user = |name: &str| db.users.values().find(|u| u.name == name);
    assert!(user("Off").is_none());
    for (name, live) in [
        ("NoLive", false),
        ("NoChannels", false),
        ("NoFolders", false),
        ("Tagged", true),
        ("Full", true),
    ] {
        assert_eq!(user(name).unwrap().live_access(), live, "{name}");
    }
}

#[tokio::test]
async fn public_info_logout_cookie_favicon_and_robots() {
    let s = Site::new(json!({})).await;
    let available = |b: RequestBuilder| async move { value(b).await["BootstrapAvailable"].clone() };
    assert_eq!(
        available(s.public("GET", "/System/Info/Public")).await,
        true
    );
    assert_eq!(
        available(proxied(
            s.public("GET", "/System/Info/Public"),
            "203.0.113.9"
        ))
        .await,
        false
    );
    // Logout clears the cookie, including when the session is already gone.
    let cookie = web(&s).await;
    let cleared = "__Host-session=; Path=/; Max-Age=0; HttpOnly; Secure; SameSite=Lax";
    for status in [204, 401] {
        let res = expect(
            s.public("POST", "/account/logout")
                .header("cookie", &cookie),
            status,
        )
        .await;
        assert_eq!(res.headers()["set-cookie"], cleared);
    }
    let flow = s.post("/auth/passkey/register", json!({})).await;
    let (registration, _) = super::identity::registration(&flow);
    expect(
        s.req("POST", "/auth/passkey/finish").json(&registration),
        204,
    )
    .await;
    assert_eq!(
        available(s.public("GET", "/System/Info/Public")).await,
        false
    );
    // Plain HTTP origins use the plain cookie name without Secure.
    let plain = Site::new(json!({"origin":"http://tv.example.com"})).await;
    let res = expect(plain.public("POST", "/account/logout"), 401).await;
    assert_eq!(
        res.headers()["set-cookie"],
        "session=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax"
    );
    // Browsers and crawlers fetch these without credentials.
    let icon = expect(s.public("GET", "/favicon.ico"), 200).await;
    assert_eq!(icon.headers()["content-type"], "image/png");
    assert!(icon.bytes().await.unwrap() == include_bytes!("../../web/favicon-32.png")[..]);
    let robots = expect(s.public("GET", "/robots.txt"), 200).await;
    assert!(
        robots.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/plain")
    );
    assert_eq!(robots.text().await.unwrap(), "User-agent: *\nDisallow: /\n");
}

// Sloppy clients send no body, an empty object, junk or an empty profile.
#[tokio::test]
async fn minimal_playback_info_works_for_vod_and_live() {
    let minimal = |s: &Site, path: &str| {
        let json = |b: RequestBuilder| b.header("content-type", "application/json");
        vec![
            s.req("GET", path),
            s.req("POST", path),
            s.req("POST", path).json(&json!({})),
            json(s.req("POST", path)).body("{not json"),
            s.req("POST", path)
                .json(&json!({"DeviceProfile":{},"PlaySessionId":null})),
            s.req("POST", &format!("{path}?DeviceProfile=junk")),
        ]
    };
    let s = Site::new(json!({})).await;
    let movie = s.movie().await["Id"].as_str().unwrap().to_owned();
    for b in minimal(&s, &format!("/Items/{movie}/PlaybackInfo")) {
        let v = value(b).await;
        assert_eq!(v["MediaSources"][0]["SupportsDirectPlay"], true);
        assert!(v["PlaySessionId"].is_string());
    }
    #[cfg(feature = "live-tv")]
    {
        let s = super::tuner::live_site().await;
        let path = format!("/Items/{}/PlaybackInfo", &hash("loop")[..32]);
        for b in minimal(&s, &path) {
            let v = value(b).await;
            let source = &v["MediaSources"][0];
            assert_eq!(source["SupportsDirectPlay"], true);
            assert!(source["LiveStreamId"].is_string());
            assert!(v["PlaySessionId"].is_string());
        }
        // Six tunes and no Close leave at most two leases on one slot.
        let status = s.get("/LiveTv/Status").await;
        assert!(status["Viewers"].as_array().unwrap().len() <= 2);
        assert_eq!(status["Used"], 1);
    }
}

#[tokio::test]
async fn static_assets_send_etag_and_return_304() {
    #[cfg(feature = "live-tv")]
    let s = super::tuner::live_site().await;
    #[cfg(not(feature = "live-tv"))]
    let s = Site::new(json!({})).await;
    let mut assets = vec![
        ("/app.js", "public, no-cache"),
        ("/app.css", "public, no-cache"),
        ("/ui.js", "public, no-cache"),
        ("/manifest.webmanifest", "public, no-cache"),
        ("/icon.svg", "public, max-age=86400"),
        ("/icon-192.png", "public, max-age=86400"),
        ("/favicon.ico", "public, max-age=86400"),
    ];
    if cfg!(feature = "live-tv") {
        assets.push(("/hls.js", "public, no-cache"));
    }
    for (path, cache) in assets {
        let r = expect(s.public("GET", path), 200).await;
        let header = |r: &Reply, k: &str| r.headers()[k].to_str().unwrap().to_owned();
        let tag = header(&r, "etag");
        assert_eq!(header(&r, "cache-control"), cache, "{path}");
        assert!(tag.len() == 18 && tag.starts_with('"') && tag.ends_with('"'));
        assert!(!r.bytes().await.unwrap().is_empty());
        for sent in [tag.clone(), format!("\"0\", W/{tag}"), "*".into()] {
            let r = expect(s.public("GET", path).header("if-none-match", sent), 304).await;
            assert_eq!(header(&r, "etag"), tag);
            assert_eq!(header(&r, "cache-control"), cache);
            assert!(r.bytes().await.unwrap().is_empty());
        }
        let stale = s
            .public("GET", path)
            .header("if-none-match", "\"0000000000000000\"");
        assert!(!expect(stale, 200).await.bytes().await.unwrap().is_empty());
    }
    // Without Live TV its scripts stay absent, whatever the validator.
    let vod = Site::new(json!({})).await;
    for path in ["/live.js", "/hls.js"] {
        expect(vod.public("GET", path).header("if-none-match", "*"), 404).await;
    }
    // The page and the API are never stored.
    for r in [
        expect(s.public("GET", "/"), 200).await,
        expect(s.req("GET", "/Users/Me"), 200).await,
        expect(s.public("GET", "/Items"), 401).await,
    ] {
        assert_eq!(r.headers()["cache-control"], "private, no-store");
        assert!(r.headers().get("etag").is_none());
    }
}

// Transparent art keeps its alpha through every resize and format. A JPEG
// request returns PNG; opaque art still becomes JPEG.
#[tokio::test]
async fn transparent_artwork_keeps_alpha_in_every_format() {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    // White on the left half, transparent on the right, like a clear logo.
    let logo = image::RgbaImage::from_fn(64, 32, |x, _| match x < 32 {
        true => image::Rgba([255, 255, 255, 255]),
        false => image::Rgba([255, 255, 255, 0]),
    });
    logo.save(s._dir.path().join("Movies/logo.png")).unwrap();
    for (query, mime) in [
        ("maxWidth=640&format=jpg", "image/png"),
        ("maxWidth=16&format=jpg", "image/png"),
        ("maxHeight=16&format=png", "image/png"),
        ("maxHeight=16&format=webp", "image/webp"),
        ("maxHeight=16", "image/png"),
    ] {
        let res = expect(
            s.req("GET", &format!("/Items/{k}/Images/Logo?{query}")),
            200,
        )
        .await;
        assert_eq!(res.headers()["content-type"], mime, "{query}");
        let out = image::load_from_memory(&res.bytes().await.unwrap())
            .unwrap()
            .to_rgba8();
        let (w, h) = out.dimensions();
        assert_eq!(out.get_pixel(0, h / 2)[3], 255, "{query}");
        assert_eq!(out.get_pixel(w - 1, h / 2)[3], 0, "{query}");
    }
    // A PNG promoted from a JPEG request comes from memory, then from disk
    // after a restart, as PNG and with no new decode.
    let decodes = s.app.art.decodes.load(SeqCst);
    for restart in [false, true] {
        if restart {
            s.app.art.forget();
        }
        let res = expect(
            s.req(
                "GET",
                &format!("/Items/{k}/Images/Logo?maxWidth=16&format=jpg"),
            ),
            200,
        )
        .await;
        assert_eq!(res.headers()["content-type"], "image/png");
    }
    assert_eq!(s.app.art.decodes.load(SeqCst), decodes);
    // Opaque posters asked for as JPEG stay JPEG, even with an alpha channel.
    let poster = s._dir.path().join("Movies/poster.png");
    for opaque in [
        image::DynamicImage::ImageRgb8(image::RgbImage::new(16, 8)),
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            16,
            8,
            image::Rgba([9, 9, 9, 255]),
        )),
    ] {
        opaque.save(&poster).unwrap();
        let res = expect(
            s.req(
                "GET",
                &format!("/Items/{k}/Images/Primary?maxWidth=8&format=jpg"),
            ),
            200,
        )
        .await;
        assert_eq!(res.headers()["content-type"], "image/jpeg");
    }
}

// Small reads cost a thread hop each and capped a stream near 3 Gbps.
#[tokio::test]
async fn files_stream_in_large_chunks_with_exact_ranges() {
    use futures_util::StreamExt;
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let data: Vec<u8> = (0..700_000u32).map(|n| (n % 251) as u8).collect();
    fs::write(s._dir.path().join("Movies/film.mkv"), &data).unwrap();
    let path = format!("/Videos/{k}/stream");
    let req = Request::builder()
        .uri(&path)
        .header("x-emby-token", &s.app.cfg.api_key)
        .body(Body::empty())
        .unwrap();
    let res = handle(State(s.app.clone()), req).await;
    assert_eq!(res.status(), 200);
    let chunks = res.into_body().into_data_stream();
    let chunks: Vec<_> = chunks.map(|c| c.unwrap()).collect().await;
    assert!(chunks[0].len() >= 128 << 10, "{}", chunks[0].len());
    assert!(chunks.concat() == data);
    // A range across a chunk boundary.
    let res = s.req("GET", &path).header("range", "bytes=262000-530000");
    let body = expect(res, 206).await.bytes().await.unwrap();
    assert!(body == data[262_000..=530_000]);
}

// Jellyfin clients size posters with fillWidth and fillHeight.
#[tokio::test]
async fn fill_size_resizes_artwork() {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    // The source is 16 x 8.
    for (query, want) in [
        ("fillWidth=8", (8, 4)),
        ("fillHeight=2", (4, 2)),
        ("fillWidth=8&fillHeight=2", (8, 4)),
        ("fillWidth=99&fillHeight=99", (16, 8)),
    ] {
        let path = format!("/Items/{k}/Images/Primary?{query}");
        let body = expect(s.req("GET", &path), 200)
            .await
            .bytes()
            .await
            .unwrap();
        let img = image::load_from_memory(&body).unwrap();
        assert_eq!((img.width(), img.height()), want, "{query}");
    }
}
