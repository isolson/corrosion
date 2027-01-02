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
            ("GET", "/Library/RequestFile/unavailable"),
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

#[cfg(feature = "jellyfin-import")]
#[tokio::test]
async fn jellyfin_passwords_become_revocable_app_passwords() {
    let s = Site::new(json!({})).await;
    for name in ["Viewer", "Open", "Old", "Off"] {
        s.post("/account/users", json!({"Username":name})).await;
    }
    let path = s._dir.path().join("passwords.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(
        "CREATE TABLE Users(Id,Username,Password);
         CREATE TABLE Permissions(Id INTEGER PRIMARY KEY,Kind INTEGER,Value INTEGER,UserId);
         INSERT INTO Permissions(Kind,Value,UserId) VALUES(2,1,'off');
         INSERT INTO Users VALUES('open','Open',NULL),('gone','Gone',NULL),
           ('old','Old','$PBKDF2$iterations=1000$AA$BB');",
    )
    .unwrap();
    // Python hashlib.pbkdf2_hmac('sha512', pw, bytes(range(16)), 1000) in Jellyfin's format.
    let first = "$PBKDF2-SHA512$iterations=1000$000102030405060708090A0B0C0D0E0F$3BC18D0C12F7496ED4CCC9FBC2AD0385F6D5D98B2E4D5BBF8BE7A981AC2AE2D21174B32051E2AD99ABBFA4EC8CF78E6791C383924E54DA61786D93F150495874";
    let second = "$PBKDF2-SHA512$iterations=1000$000102030405060708090A0B0C0D0E0F$1A9A4922BAD2DBCD70DAAD7E7F49CDD810271C5B7AD5F6A1529339E408F2B103AC544745DD13EC1A0C6DDAD8F95857EE6D1A9F7E78B3AEA44F1D16A7CF1C7F7B";
    for (id, name) in [("viewer", "viewer"), ("off", "Off")] {
        conn.execute("INSERT INTO Users VALUES(?1,?2,?3)", [id, name, first])
            .unwrap();
    }
    let path = path.to_str().unwrap();
    let report = import::PasswordReport {
        imported: 1,
        skipped_disabled: 1,
        no_user: 1,
        no_password: 1,
        unsupported: 1,
    };
    // It works after the one-shot import, and a repeat adds no second password.
    s.app.db.lock().unwrap().imported = true;
    assert_eq!(import::passwords(&s.app, path).unwrap(), report);
    assert_eq!(import::passwords(&s.app, path).unwrap(), report);

    let login = |name: &str, pw: &str| {
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":name,"Pw":pw}))
    };
    expect(login("Viewer", "Wrong horse"), 401).await;
    expect(login("Viewer", first), 401).await;
    expect(login("Off", "Old horse 1"), 401).await;
    expect(login("Open", ""), 401).await;
    let session = value(login("viewer", "Old horse 1")).await;
    let token = session["AccessToken"].as_str().unwrap();
    let items = || s.public("GET", "/Items").header("x-emby-token", token);
    expect(items(), 200).await;
    // The stored hash never leaves the server.
    let devices = s.get("/account/devices").await;
    assert!(!devices.to_string().contains("PBKDF2"));

    // A changed Jellyfin password replaces the old one.
    conn.execute("UPDATE Users SET Password=?1 WHERE Id='viewer'", [second])
        .unwrap();
    import::passwords(&s.app, path).unwrap();
    expect(login("Viewer", "Old horse 1"), 401).await;
    expect(login("Viewer", "New horse 2"), 200).await;

    let saved: V = serde_json::from_slice(&fs::read(&s.app.cfg.state).unwrap()).unwrap();
    let stored: Vec<_> = saved["devices"]
        .as_object()
        .unwrap()
        .values()
        .filter(|d| d["jellyfin_hash"].is_string())
        .collect();
    assert_eq!(stored.len(), 1);
    // Revoking it ends its sessions, like any app password.
    let key = stored[0]["id"].as_str().unwrap();
    expect(s.req("DELETE", &format!("/account/devices/{key}")), 204).await;
    expect(items(), 401).await;
    expect(login("Viewer", "New horse 2"), 401).await;
}

#[cfg(feature = "jellyfin-import")]
#[tokio::test]
async fn jellyfin_devices_stay_signed_in_with_their_old_user_id() {
    const OLD: &str = "A05FAE00-0000-4000-8000-00000000000A";
    const OTHER: &str = "933CBB00-0000-4000-8000-00000000000B";
    let s = Site::new(json!({})).await;
    let mut ids = vec![];
    for name in ["Viewer", "Other", "Off", "Open"] {
        let user = s.post("/account/users", json!({"Username":name})).await;
        ids.push(user["Id"].as_str().unwrap().to_owned());
    }
    s.app
        .db
        .lock()
        .unwrap()
        .users
        .get_mut(&ids[0])
        .unwrap()
        .admin = true;
    let path = s._dir.path().join("devices.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    let pw = format!("$PBKDF2-SHA512$iterations=1000$00${}", "AB".repeat(64));
    let token = |c: &str| c.repeat(32);
    conn.execute_batch(&format!(
        "CREATE TABLE Users(Id,Username,Password);
         CREATE TABLE Permissions(Id INTEGER PRIMARY KEY,Kind INTEGER,Value INTEGER,UserId);
         CREATE TABLE Devices(UserId,AccessToken,AppName,AppVersion,DeviceName);
         INSERT INTO Users VALUES('{OLD}','viewer','{pw}'),('{OTHER}','Other','{pw}'),
           ('off','Off','{pw}'),('open','Open',NULL),('gone','Gone','{pw}');
         INSERT INTO Permissions(Kind,Value,UserId) VALUES(2,1,'off');
         INSERT INTO Devices VALUES('{OLD}','{}','TV App','1.2','Den'),
           ('{OTHER}','{}','TV App','1.2','Loft'),('off','{}','TV App','1.2','Off'),
           ('{OLD}','{}','Jellyfin Web','1','Firefox'),('open','{}','TV App','1','Open'),
           ('gone','{}','TV App','1','Gone'),('{OLD}','','TV App','1','Empty');",
        token("a"),
        token("b"),
        token("c"),
        token("d"),
        token("e"),
        token("f"),
    ))
    .unwrap();
    let path = path.to_str().unwrap();
    import::passwords(&s.app, path).unwrap();
    let report = import::DeviceReport {
        imported: 2,
        skipped_disabled: 1,
        skipped_web: 1,
        no_user: 2,
    };
    assert_eq!(import::devices(&s.app, path).unwrap(), report);

    let get = |path: String, c: &str| s.public("GET", &path).header("x-emby-token", token(c));
    let simple = OLD.replace('-', "").to_lowercase();
    for id in [OLD, &simple, &ids[0]] {
        expect(get(format!("/Users/{id}/Items"), "a"), 200).await;
        expect(get(format!("/Items?userId={id}"), "a"), 200).await;
        // Another user's old ID, or the same old ID on another session, is refused.
        expect(get(format!("/Users/{id}/Items"), "b"), 403).await;
        expect(get(format!("/Items?userId={id}"), "b"), 403).await;
    }
    expect(get(format!("/Users/{OTHER}/Items"), "a"), 403).await;
    assert_eq!(value(get(format!("/Users/{OLD}"), "a")).await["Id"], ids[0]);
    for c in ["c", "d", "e", "f"] {
        expect(get("/Items".into(), c), 401).await;
    }
    // It never gives admin rights, even to an administrator.
    expect(get("/Sessions".into(), "a"), 403).await;

    // Only a digest is stored, and the sessions survive a restart.
    let raw = fs::read_to_string(&s.app.cfg.state).unwrap();
    assert!(!raw.contains(&token("a")));
    let owner = hash(&token("a"));
    let db = auth::Db::load(&s.app.cfg.state);
    assert_eq!(db.session_user(&s.app, &owner), Some(ids[0].as_str()));

    // A repeat, also after a restart, does not restore a revoked session.
    let saved: V = serde_json::from_str(&raw).unwrap();
    let revoke = async |id: &V| {
        let path = format!("/account/devices/{}", id.as_str().unwrap());
        expect(s.req("DELETE", &path), 204).await
    };
    revoke(&saved["devices"][hash(&token("b"))]["id"]).await;
    assert!(import::devices(&s.app, path).is_err());
    assert!(auth::Db::load(&s.app.cfg.state).devices_imported);
    expect(get("/Items".into(), "b"), 401).await;
    expect(get("/Items".into(), "a"), 200).await;

    // Revoking the imported password ends that user's imported sessions.
    let mut devices = saved["devices"].as_object().unwrap().values();
    let password = devices.find(|d| d["uid"] == ids[0] && d["jellyfin_hash"].is_string());
    revoke(&password.unwrap()["id"]).await;
    expect(get("/Items".into(), "a"), 401).await;
}

#[tokio::test]
async fn abandoned_jellyfin_password_login_keeps_hashing_lock() {
    let s = Site::new(json!({})).await;
    let uid = s.post("/account/users", json!({"Username":"Viewer"})).await["Id"]
        .as_str()
        .unwrap()
        .to_owned();
    let hash = "$PBKDF2-SHA512$iterations=1000$000102030405060708090A0B0C0D0E0F$3BC18D0C12F7496ED4CCC9FBC2AD0385F6D5D98B2E4D5BBF8BE7A981AC2AE2D21174B32051E2AD99ABBFA4EC8CF78E6791C383924E54DA61786D93F150495874";
    s.app
        .db
        .lock()
        .unwrap()
        .set_jellyfin_password(&uid, hash.into());

    let gate = s.app.auth.hash_gate.clone().lock_owned().await;
    let client = tokio::spawn(
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":"Viewer","Pw":"Old horse 1"}))
            .send(),
    );
    tokio::time::timeout(Duration::from_secs(5), async {
        while s.app.auth.hashing.try_lock().is_ok() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    // The client leaves mid-hash. Hyper drops the handler; the blocking task keeps the lock.
    client.abort();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.app.auth.hashing.try_lock().is_err());
    drop(gate);
    tokio::time::timeout(Duration::from_secs(5), async {
        let _ = s.app.auth.hashing.lock().await;
    })
    .await
    .unwrap();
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

// List routes keep MediaSources, MediaStreams and Chapters even when clients
// pass a narrow `Fields` query (such as installed Apple builds' catalogFields).
#[tokio::test]
async fn list_routes_preserve_media_streams_and_chapters_with_fields_query() {
    let s = Site::new(json!({})).await;
    let movie_path = s._dir.path().join("Movies/chaptered.mp4");
    fs::copy("tests/fixtures/h264-aac-chapters.mp4", &movie_path).unwrap();
    fs::write(
        s._dir.path().join("Movies/chaptered.en.srt"),
        "1\n00:00:01,000 --> 00:00:02,000\nHello\n",
    )
    .unwrap();
    let ep_dir = s._dir.path().join("Shows/Test Show/Season 01");
    fs::create_dir_all(&ep_dir).unwrap();
    fs::copy(
        "tests/fixtures/h264-aac-chapters.mp4",
        ep_dir.join("Test Show S01E01.mp4"),
    )
    .unwrap();
    s.app.scan_now();

    let fields = "Fields=Overview,Genres,DateCreated";
    let list = s
        .get(&format!(
            "/Items?IncludeItemTypes=Movie&Recursive=true&searchTerm=chaptered&{fields}"
        ))
        .await;
    let movie = &list["Items"][0];
    assert!(movie["MediaSources"].is_array());
    assert!(
        movie["MediaStreams"]
            .as_array()
            .unwrap()
            .iter()
            .any(|st| st["Type"] == "Subtitle" && st["Language"] == "en")
    );
    assert!(movie["Chapters"].as_array().unwrap().len() >= 2);

    let latest = s
        .get(&format!("/Items/Latest?IncludeItemTypes=Movie&{fields}"))
        .await;
    let latest_movie = latest
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["Id"] == movie["Id"])
        .unwrap();
    assert!(latest_movie["Chapters"].as_array().unwrap().len() >= 2);
    assert!(!latest_movie["MediaStreams"].as_array().unwrap().is_empty());

    let series_id = s
        .get(&format!(
            "/Items?IncludeItemTypes=Series&Recursive=true&searchTerm=Test%20Show&{fields}"
        ))
        .await["Items"][0]["Id"]
        .as_str()
        .unwrap()
        .to_owned();
    let eps = s
        .get(&format!("/Shows/{series_id}/Episodes?{fields}"))
        .await;
    let ep = &eps["Items"][0];
    assert!(ep["Chapters"].as_array().unwrap().len() >= 2);
    assert!(!ep["MediaStreams"].as_array().unwrap().is_empty());

    let next_up = s
        .get(&format!("/Shows/NextUp?SeriesId={series_id}&{fields}"))
        .await;
    let next_ep = &next_up["Items"][0];
    assert!(next_ep["Chapters"].as_array().unwrap().len() >= 2);
    assert!(!next_ep["MediaStreams"].as_array().unwrap().is_empty());
}

// Large item pages stream valid JSON in bounded chunks instead of one giant buffer.
#[tokio::test]
async fn large_item_pages_stream_exact_json_in_bounded_chunks() {
    use futures_util::StreamExt;
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let mut items = s.app.items.read().unwrap().to_vec();
    let film = items.iter().find(|i| i.key == k).unwrap().clone();
    for n in 0..240 {
        let mut it = film.clone();
        it.key = format!("{n:032x}");
        it.set_name(format!("Movie {n:03}"));
        items.push(it);
    }
    *s.app.items.write().unwrap() = Arc::new(library::Catalog::new(items));
    // Mark one item played so custom UserData streams alongside unwatched defaults.
    expect(s.req("POST", &format!("/PlayedItems/{k}")), 200).await;

    let req = Request::builder()
        .uri("/Items?IncludeItemTypes=Movie&Recursive=true&SortBy=SortName&Fields=PrimaryImageAspectRatio,Overview")
        .header("x-emby-token", &s.app.cfg.api_key)
        .body(Body::empty())
        .unwrap();
    let res = handle(State(s.app.clone()), req).await;
    assert_eq!(res.status(), 200);
    let chunks: Vec<Bytes> = res
        .into_body()
        .into_data_stream()
        .map(|c| c.unwrap())
        .collect()
        .await;
    assert!(
        chunks.len() >= 2,
        "expected chunked JSON, got {}",
        chunks.len()
    );
    for chunk in &chunks {
        assert!(chunk.len() < 128 << 10, "oversized chunk: {}", chunk.len());
    }
    let parsed: V = serde_json::from_slice(&chunks.concat()).unwrap();
    let list = parsed["Items"].as_array().unwrap();
    assert_eq!(list.len(), 242);
    assert_eq!(parsed["TotalRecordCount"], 242);
    assert_eq!(parsed["StartIndex"], 0);
    let played = list.iter().find(|i| i["Id"] == k).unwrap();
    assert_eq!(played["UserData"]["Played"], true);
    assert!(played["MediaSources"].is_array());
}

// Large pages (>64 items) preserve exact item identity even when duplicate keys
// exist with different parental ratings, matching smaller pages at Limit=64 vs 65.
#[tokio::test]
async fn large_pages_preserve_parental_identity_with_duplicate_keys() {
    let s = Site::new(json!({})).await;
    let base_item = s.movie().await;
    let dup_key = "d0000000000000000000000000000001".to_owned();
    let root = s._dir.path().join("Movies");
    let blocked = library::Item::from_synthetic(
        &root,
        &root.join("blocked.mp4"),
        dup_key.clone(),
        json!({
            "Id": dup_key, "Name": "Blocked Duplicate", "Type": "Movie", "IsFolder": false,
            "ParentId": base_item["ParentId"], "OfficialRating": "R", "Genres": [],
            "Overview": "", "ImageTags": {}, "MediaStreams": [], "MediaSources": []
        }),
        Map::new(),
        17,
        10,
    );
    let allowed = library::Item::from_synthetic(
        &root,
        &root.join("allowed.mp4"),
        dup_key.clone(),
        json!({
            "Id": dup_key, "Name": "Allowed Duplicate", "Type": "Movie", "IsFolder": false,
            "ParentId": base_item["ParentId"], "OfficialRating": "G", "Genres": [],
            "Overview": "", "ImageTags": {}, "MediaStreams": [], "MediaSources": []
        }),
        Map::new(),
        0,
        20,
    );
    let mut items = vec![blocked];
    for n in 0..64 {
        let key = format!("{n:032x}");
        items.push(library::Item::from_synthetic(
            &root,
            &root.join(format!("m{n:02}.mp4")),
            key.clone(),
            json!({
                "Id": key, "Name": format!("Kid Movie {n:02}"), "Type": "Movie", "IsFolder": false,
                "ParentId": base_item["ParentId"], "OfficialRating": "G", "Genres": [],
                "Overview": "", "ImageTags": {}, "MediaStreams": [], "MediaSources": []
            }),
            Map::new(),
            0,
            100 + n as u64,
        ));
    }
    items.push(allowed);
    *s.app.items.write().unwrap() = Arc::new(library::Catalog::new(items));

    let kid = super::clients::capped(&s, "Kid", 7).await;
    let fetch = |limit: usize| {
        let req = s
            .public(
                "GET",
                &format!(
                    "/Items?IncludeItemTypes=Movie&Recursive=true&SortBy=SortName&Limit={limit}"
                ),
            )
            .header("x-emby-token", &kid);
        value(req)
    };
    let page64 = fetch(64).await;
    let page65 = fetch(65).await;
    assert_eq!(page64["TotalRecordCount"], 65);
    assert_eq!(page65["TotalRecordCount"], 65);
    let names64: Vec<&str> = page64["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["Name"].as_str().unwrap())
        .collect();
    let names65: Vec<&str> = page65["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["Name"].as_str().unwrap())
        .collect();
    assert_eq!(names64[0], "Allowed Duplicate");
    assert_eq!(names65[0], "Allowed Duplicate");
    assert!(!names65.contains(&"Blocked Duplicate"));
    assert_eq!(&names65[..64], &names64[..]);
}

#[tokio::test]
async fn parent_backdrop_sort_orders_episodes_with_missing_backdrops_first() {
    let s = Site::new(json!({})).await;
    let root = s._dir.path().join("Shows");
    let episode = |id: &str, series: &str, backdrop: Option<&str>| {
        library::Item::from_synthetic(
            &root,
            &root.join(format!("{id}.mkv")),
            id.into(),
            json!({
                "Id": id, "Name": id, "Type": "Episode", "SeriesId": series,
                "ParentId": series, "ParentBackdropItemId": backdrop,
                "ParentBackdropImageTags": backdrop.map(|_| ["tag"])
            }),
            Map::new(),
            0,
            10,
        )
    };
    *s.app.items.write().unwrap() = Arc::new(library::Catalog::new(vec![
        episode("one", "series-b", Some("series-b")),
        episode("two", "series-a", Some("series-a")),
        episode("three", "series-b", None),
    ]));

    let page = s
        .get("/Items?IncludeItemTypes=Episode&Recursive=true&SortBy=ParentBackdropItemId")
        .await;
    let ids: Vec<_> = page["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["Id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["three", "two", "one"]);
}

// Secondary scalar sort fields (Container, Id) work and numeric sorting with
// missing values at the start, middle and end maintains a strict total order.
#[tokio::test]
async fn scalar_sort_fields_and_missing_numeric_sort_keys_stay_consistent() {
    let s = Site::new(json!({})).await;
    let parent = s.movie().await["ParentId"].clone();
    let root = s._dir.path().join("Movies");
    let mk = |id: &str, name: &str, container: &str, year: Option<u32>| {
        library::Item::from_synthetic(
            &root,
            &root.join(format!("{id}.{container}")),
            id.into(),
            json!({
                "Id": id, "Name": name, "Type": "Movie", "IsFolder": false,
                "ParentId": parent, "ProductionYear": year, "Genres": [],
                "Overview": "", "OfficialRating": "", "ImageTags": {},
                "MediaStreams": [],
                "MediaSources": [{
                    "Id": id, "Container": container, "Size": 100, "RunTimeTicks": 1000,
                    "MediaStreams": []
                }]
            }),
            Map::new(),
            0,
            10,
        )
    };
    *s.app.items.write().unwrap() = Arc::new(library::Catalog::new(vec![
        mk("id-c", "C", "webm", None),
        mk("id-a", "A", "mp4", Some(2024)),
        mk("id-d", "D", "mkv", None),
        mk("id-b", "B", "mp4", Some(1990)),
        mk("id-e", "E", "avi", None),
    ]));

    let by_container = s
        .get("/Items?IncludeItemTypes=Movie&Recursive=true&SortBy=Container,SortName&SortOrder=Ascending")
        .await;
    let names: Vec<&str> = by_container["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["Name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["E", "D", "A", "B", "C"]);

    let by_year = s
        .get("/Items?IncludeItemTypes=Movie&Recursive=true&SortBy=ProductionYear&SortOrder=Ascending")
        .await;
    let years: Vec<Option<u64>> = by_year["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["ProductionYear"].as_u64())
        .collect();
    assert_eq!(years, [None, None, None, Some(1990), Some(2024)]);

    let by_id = s
        .get("/Items?IncludeItemTypes=Movie&Recursive=true&SortBy=Id&SortOrder=Descending")
        .await;
    let ids: Vec<&str> = by_id["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["Id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["id-e", "id-d", "id-c", "id-b", "id-a"]);
}

// Streamed large pages frame cleanly over HTTP/1.1 keep-alive with StartIndex,
// Unicode/escaped titles and follow-up requests on the same connection.
#[tokio::test]
async fn streamed_pages_work_over_http11_keep_alive() {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let mut items = s.app.items.read().unwrap().to_vec();
    let film = items.iter().find(|i| i.key == k).unwrap().clone();
    for n in 0..160 {
        let mut it = film.clone();
        it.key = format!("{n:032x}");
        it.set_name(format!("Fïlm \"{n:03}\" \\ café"));
        items.push(it);
    }
    *s.app.items.write().unwrap() = Arc::new(library::Catalog::new(items));

    let page = s
        .get("/Items?IncludeItemTypes=Movie&Recursive=true&SortBy=SortName&StartIndex=10&Limit=120")
        .await;
    assert_eq!(page["TotalRecordCount"], 162);
    assert_eq!(page["StartIndex"], 10);
    assert_eq!(page["Items"].as_array().unwrap().len(), 120);
    // Reuse the same keep-alive HTTP client for a follow-up request.
    let health = s.get("/health").await;
    assert_eq!(health["scanning"], false);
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

#[tokio::test]
async fn artwork_tags_are_keyed_per_installation_and_persisted() {
    let s = Site::new(json!({})).await;
    assert_eq!(s.app.tag_key.len(), 64);
    let film = s.movie().await;
    let k = film["Id"].as_str().unwrap();
    let tag = film["ImageTags"]["Primary"].as_str().unwrap();
    assert_eq!(tag.len(), 32);

    // Unkeyed SHA-256 guesses and truncated tags are rejected for anonymous artwork fetches.
    let poster = s._dir.path().join("Movies/poster.png");
    let meta = fs::metadata(&poster).unwrap();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let unkeyed = hash(&format!("{}:{}:{}", poster.display(), meta.len(), mtime));
    assert_ne!(tag, &unkeyed[..32]);
    for guess in [&unkeyed[..16], &unkeyed[..32], &tag[..16]] {
        expect(
            s.public("GET", &format!("/Items/{k}/Images/Primary?tag={guess}")),
            401,
        )
        .await;
    }
    expect(
        s.public("GET", &format!("/Items/{k}/Images/Primary?tag={tag}")),
        200,
    )
    .await;

    // Restart with a predictable tag in the persisted catalog, before any scan.
    let cache = library::cache_path(&s.app.cfg.state);
    let saved = fs::read_to_string(&cache).unwrap();
    let old = &unkeyed[..32];
    assert!(saved.contains(tag));
    fs::write(&cache, saved.replace(tag, old)).unwrap();
    fs::write(
        &s.app.cfg.state,
        serde_json::to_vec(&*s.app.db.lock().unwrap()).unwrap(),
    )
    .unwrap();
    let cfg = json!({
        "movies": s.app.cfg.movies,
        "state": s.app.cfg.state,
        "api_key": s.app.cfg.api_key,
    });
    let restarted = Server::new(serde_json::from_value(cfg).unwrap());
    let base = serve(restarted.router()).await;
    for (candidate, status) in [(old, 401), (tag, 200)] {
        expect(
            s.http
                .get(format!("{base}/Items/{k}/Images/Primary?tag={candidate}")),
            status,
        )
        .await;
    }

    // A different installation key yields a different tag for the exact same file.
    let movies = s._dir.path().join("Movies");
    let scan_a = library::scan(
        std::slice::from_ref(&movies),
        &[],
        &Default::default(),
        &Default::default(),
        &[],
        &Default::default(),
        "key-alpha",
    );
    let scan_b = library::scan(
        std::slice::from_ref(&movies),
        &[],
        &Default::default(),
        &Default::default(),
        &[],
        &Default::default(),
        "key-beta",
    );
    let primary = |scan: &library::Scan| {
        scan.items
            .iter()
            .find(|i| i.kind() == "Movie" && i.data()["Name"] == "The Film")
            .unwrap()
            .data()["ImageTags"]["Primary"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_ne!(primary(&scan_a), primary(&scan_b));

    // Upgrading an older state file without tag_key generates and persists one on flush.
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state.json");
    fs::write(&state, br#"{"users":{},"devices":{},"imported":false}"#).unwrap();
    let upgraded =
        Server::new(serde_json::from_value(json!({"state": state, "api_key": id()})).unwrap());
    assert_eq!(upgraded.tag_key.len(), 64);
    auth::flush(&upgraded).unwrap();
    let reloaded = auth::Db::load(&upgraded.cfg.state);
    assert_eq!(reloaded.tag_key, upgraded.tag_key);
}

#[tokio::test]
async fn artwork_decode_cache_misses_are_rate_limited_per_client_ip() {
    let s = Site::new(json!({})).await;
    let film = s.movie().await;
    let k = film["Id"].as_str().unwrap();
    let tag = film["ImageTags"]["Primary"].as_str().unwrap();
    image::RgbImage::new(200, 100)
        .save(s._dir.path().join("Movies/poster.png"))
        .unwrap();
    let fetch = |ip: &str, w: usize| {
        s.public(
            "GET",
            &format!("/Items/{k}/Images/Primary?tag={tag}&maxWidth={w}"),
        )
        .header("x-corrosion-public", "1")
        .header("x-real-ip", ip)
    };
    for w in 1..=library::ART_MISSES {
        expect(fetch("198.51.100.30", w), 200).await;
    }
    // Next uncached resize from the same IP is rate-limited.
    expect(fetch("198.51.100.30", library::ART_MISSES + 1), 429).await;
    // Cached variants stay available to that IP, and another IP can decode misses.
    expect(fetch("198.51.100.30", 1), 200).await;
    expect(fetch("198.51.100.31", library::ART_MISSES + 1), 200).await;
}

#[tokio::test]
async fn public_header_origin_and_config_validation_fail_closed() {
    // Config rejects trailing slash on origin.
    assert!(parse_config(br#"{"origin":"https://tv.example.com/"}"#).is_err());

    let s = Site::new(json!({"origin": "https://tv.example.com"})).await;
    // Non-UTF-8 X-Corrosion-Public header still marks the request public, rejecting api_key.
    let req = Request::builder()
        .uri("/Users/Me")
        .header("x-emby-token", &s.app.cfg.api_key)
        .header(
            "x-corrosion-public",
            axum::http::HeaderValue::from_bytes(&[0xff]).unwrap(),
        )
        .body(Body::empty())
        .unwrap();
    let res = handle(State(s.app.clone()), req).await;
    assert_eq!(res.status(), 401);

    // Repeated Origin headers with any non-matching value are rejected with 403.
    let req = Request::builder()
        .method("POST")
        .uri("/auth/bootstrap")
        .header("origin", "https://tv.example.com")
        .header("origin", "https://other.example.com")
        .body(Body::empty())
        .unwrap();
    let res = handle(State(s.app.clone()), req).await;
    assert_eq!(res.status(), 403);
}

#[tokio::test]
async fn sort_by_bounds_and_deduplicates_keys() {
    let s = Site::new(json!({})).await;
    let mut keys = vec![
        "ProductionYear",
        "SortName",
        "ProductionYear",
        "Id",
        "DateCreated",
    ];
    keys.extend(std::iter::repeat_n("SortName", 64));
    keys.extend(["DatePlayed", "Random", "CommunityRating"]);
    let query = format!(
        "/Items?IncludeItemTypes=Movie&Recursive=true&SortBy={}",
        keys.join(",")
    );
    let res = s.get(&query).await;
    assert_eq!(res["TotalRecordCount"], 2);
    let names: Vec<&str> = res["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["Name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Restricted", "The Film"]);
}
