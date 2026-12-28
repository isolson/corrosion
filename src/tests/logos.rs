use super::*;
use axum::response::Html;
use std::sync::atomic::Ordering::SeqCst;
#[derive(Default)]
struct Mock {
    base: Mutex<String>,
    hits: Mutex<Map<String, usize>>,
}
impl Mock {
    fn hits(&self, path: &str) -> usize {
        self.hits.lock().unwrap().get(path).copied().unwrap_or(0)
    }
}
// A transparent logo with an opaque centre.
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut img = image::RgbaImage::new(w, h);
    for x in w / 4..w * 3 / 4 {
        for y in h / 4..h * 3 / 4 {
            img.put_pixel(x, y, image::Rgba([200, 0, 0, 255]))
        }
    }
    let mut buf = std::io::Cursor::new(vec![]);
    img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
    buf.into_inner()
}
// A valid PNG padded past the 2 MiB cap. Decoders ignore bytes after IEND.
fn padded() -> Vec<u8> {
    let mut v = png(8, 8);
    v.resize((2 << 20) + 1, 0);
    v
}
async fn upstream(State(m): State<Arc<Mock>>, req: Request) -> Response {
    let path = req.uri().path().to_owned();
    *m.hits.lock().unwrap().entry(path.clone()).or_default() += 1;
    let base = m.base.lock().unwrap().clone();
    let elsewhere = base.replace("127.0.0.1", "localhost");
    match path.as_str() {
        "/list" => {
            let mut text = "#EXTM3U\n".to_owned();
            for (id, logo) in [
                ("both", format!(" tvg-logo=\"{base}/logo.png\"")),
                ("fallback", String::new()),
                ("none", " tvg-logo=\"javascript:alert(1)\"".into()),
                ("html", format!(" tvg-logo=\"{base}/page.html\"")),
                ("huge", format!(" tvg-logo=\"{base}/huge.png\"")),
                ("chunked", format!(" tvg-logo=\"{base}/chunked.png\"")),
                ("hop", format!(" tvg-logo=\"{base}/hop\"")),
                ("other", format!(" tvg-logo=\"{elsewhere}/secret.png\"")),
                ("metadata", " tvg-logo=\"http://169.254.169.254/x.png\"".into()),
                ("ipv6", " tvg-logo=\"http://[::1]:9/x.png\"".into()),
                ("redirect", format!(" tvg-logo=\"{base}/redirect\"")),
            ] {
                text += &format!("#EXTINF:-1 tvg-id=\"{id}\"{logo},{id}\nhttp://127.0.0.1:9/{id}\n")
            }
            text.into_response()
        }
        "/guide" => format!(
            "<tv><channel id='both'><icon src='{base}/other.png'/></channel><channel id='fallback'><icon src='{base}/fallback.png'/></channel></tv>"
        )
        .into_response(),
        "/logo.png" | "/other.png" | "/fallback.png" | "/hopped.png" | "/secret.png" => {
            ([("content-type", "image/png")], png(600, 300)).into_response()
        }
        "/page.html" => Html("<script>alert(1)</script>").into_response(),
        "/huge.png" => padded().into_response(),
        "/chunked.png" => {
            let chunks = padded()
                .chunks(256 << 10)
                .map(|c| Ok::<_, std::io::Error>(Bytes::copy_from_slice(c)))
                .collect::<Vec<_>>();
            Body::from_stream(futures_util::stream::iter(chunks)).into_response()
        }
        "/hop" => (Code::FOUND, [("location", "/hopped.png")]).into_response(),
        "/redirect" => {
            (Code::FOUND, [("location", format!("{elsewhere}/secret.png"))]).into_response()
        }
        _ => MISS.into_response(),
    }
}
async fn site() -> (Site, Arc<Mock>) {
    let m = Arc::new(Mock::default());
    let base = serve(Router::new().fallback(upstream).with_state(m.clone())).await;
    *m.base.lock().unwrap() = base.clone();
    let s = Site::new(json!({"tuner": {
        "deadline_ms": 2000,
        "playlists": [format!("{base}/list")],
        "guides": [format!("{base}/guide")]
    }}))
    .await;
    s.app.live.refresh().await.unwrap();
    (s, m)
}
fn ch(id: &str) -> String {
    hash(id)[..32].to_owned()
}
fn logo(s: &Site, id: &str, q: &str) -> RequestBuilder {
    s.req("GET", &format!("/Items/{}/Images/Primary{q}", ch(id)))
}
async fn login(s: &Site, name: &str, cap: V, deny: bool) -> String {
    let user = s
        .post(
            "/account/users",
            json!({"Username":name,"MaxParentalRatingScore":cap}),
        )
        .await;
    if deny {
        let mut db = s.app.db.lock().unwrap();
        let u = db.users.get_mut(user["Id"].as_str().unwrap()).unwrap();
        u.deny_live_tv = true;
    }
    let pw = s
        .post("/account/passwords", json!({"UserId":user["Id"]}))
        .await;
    value(
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":name,"Pw":pw["Password"]})),
    )
    .await["AccessToken"]
        .as_str()
        .unwrap()
        .to_owned()
}
fn decoded(body: &[u8], format: image::ImageFormat) -> image::DynamicImage {
    assert_eq!(image::guess_format(body).unwrap(), format);
    image::load_from_memory(body).unwrap()
}
#[tokio::test]
async fn playlist_logo_wins_and_guide_icon_fills_in() {
    let (s, m) = site().await;
    let base = m.base.lock().unwrap().clone();
    let tags = |id: &str| {
        let s = &s;
        let id = id.to_owned();
        async move { s.get(&format!("/Items/{}", ch(&id))).await["ImageTags"].clone() }
    };
    let tag = |url: String| json!({"Primary": keyed_tag(&s.app.tag_key, &url)});
    assert_eq!(tags("both").await, tag(format!("{base}/logo.png")));
    assert_eq!(tags("fallback").await, tag(format!("{base}/fallback.png")));
    assert_eq!(tags("none").await, json!({}));
    // Listings carry the keyed tag, never the provider URL or unkeyed URL hash.
    let channels = s.get("/LiveTv/Channels").await.to_string();
    assert!(!channels.contains("://") && !channels.contains("127.0.0.1"));
    assert!(channels.contains(&keyed_tag(&s.app.tag_key, &format!("{base}/logo.png"))));
    assert!(!channels.contains(&hash(&format!("{base}/logo.png"))[..16]));
    // The M3U logo is served; the guide icon of that channel is never fetched.
    expect(logo(&s, "both", ""), 200).await;
    expect(logo(&s, "fallback", ""), 200).await;
    expect(logo(&s, "none", ""), 404).await;
    assert_eq!((m.hits("/logo.png"), m.hits("/fallback.png")), (1, 1));
    assert_eq!(m.hits("/other.png"), 0);
}
#[tokio::test]
async fn logos_are_resized_keep_alpha_and_are_cached() {
    let (s, m) = site().await;
    let base = m.base.lock().unwrap().clone();
    let tag = keyed_tag(&s.app.tag_key, &format!("{base}/logo.png"));
    let res = expect(logo(&s, "both", ""), 200).await;
    assert_eq!(res.headers()["content-type"], "image/png");
    assert_eq!(res.headers()["cache-control"], "private, no-store");
    let img = decoded(&res.bytes().await.unwrap(), image::ImageFormat::Png);
    assert_eq!((img.width(), img.height()), (256, 128));
    assert!(img.color().has_alpha());
    let rgba = img.to_rgba8();
    assert_eq!(rgba.get_pixel(0, 0)[3], 0);
    assert_eq!(rgba.get_pixel(128, 64)[3], 255);
    // The current tag may be kept; a stale one never is. Both come from cache.
    for (q, cache) in [
        (format!("?tag={tag}"), "private, max-age=86400, immutable"),
        ("?tag=0123456789abcdef".into(), "private, no-store"),
    ] {
        let res = expect(logo(&s, "both", &q), 200).await;
        assert_eq!(res.headers()["cache-control"], cache);
    }
    assert_eq!(m.hits("/logo.png"), 1);
    // After a restart the disk cache answers.
    s.app.art.forget();
    let decodes = s.app.art.decodes.load(SeqCst);
    expect(logo(&s, "both", ""), 200).await;
    assert_eq!(m.hits("/logo.png"), 1);
    assert_eq!(s.app.art.decodes.load(SeqCst), decodes);
    // Sizes cap at 512 px; WebP keeps alpha; a JPEG request stays PNG to keep it.
    let big = expect(logo(&s, "both", "?maxWidth=4000&maxHeight=4000"), 200).await;
    let img = decoded(&big.bytes().await.unwrap(), image::ImageFormat::Png);
    assert_eq!((img.width(), img.height()), (512, 256));
    let webp = expect(logo(&s, "both", "?format=webp&maxWidth=100"), 200).await;
    assert_eq!(webp.headers()["content-type"], "image/webp");
    let img = decoded(&webp.bytes().await.unwrap(), image::ImageFormat::WebP);
    assert_eq!(img.width(), 100);
    assert_eq!(img.to_rgba8().get_pixel(0, 0)[3], 0);
    let jpeg = expect(logo(&s, "both", "?format=jpg"), 200).await;
    assert_eq!(jpeg.headers()["content-type"], "image/png");
    let img = decoded(&jpeg.bytes().await.unwrap(), image::ImageFormat::Png);
    assert_eq!(img.to_rgba8().get_pixel(0, 0)[3], 0);
    // Redirects on the provider host are followed.
    expect(logo(&s, "hop", ""), 200).await;
    assert_eq!(m.hits("/hopped.png"), 1);
}
#[tokio::test]
async fn bad_or_oversized_logos_fail_and_are_not_refetched() {
    let (s, m) = site().await;
    for (id, path) in [
        ("html", "/page.html"),
        ("huge", "/huge.png"),
        ("chunked", "/chunked.png"),
    ] {
        for _ in 0..2 {
            expect(logo(&s, id, ""), 404).await;
        }
        assert_eq!(m.hits(path), 1, "{path}");
    }
}
#[tokio::test]
async fn logos_never_reach_private_addresses_on_other_hosts() {
    let (s, m) = site().await;
    for id in ["other", "metadata", "ipv6", "redirect"] {
        let start = Instant::now();
        expect(logo(&s, id, ""), 404).await;
        assert!(start.elapsed() < Duration::from_secs(2), "{id}");
    }
    assert_eq!(m.hits("/redirect"), 1);
    assert_eq!(m.hits("/secret.png"), 0);
}
#[tokio::test]
async fn logos_need_live_tv_access() {
    let (s, m) = site().await;
    for token in [
        login(&s, "kid", json!(17), false).await,
        login(&s, "denied", V::Null, true).await,
    ] {
        let path = format!("/Items/{}/Images/Primary", ch("both"));
        expect(s.public("GET", &path).bearer_auth(&token), 403).await;
        expect(s.public("GET", &path), 401).await;
    }
    assert_eq!(m.hits("/logo.png"), 0);
    let adult = login(&s, "adult", V::Null, false).await;
    let path = format!("/Items/{}/Images/Primary", ch("both"));
    expect(s.public("GET", &path).bearer_auth(&adult), 200).await;
    assert_eq!(m.hits("/logo.png"), 1);
}
#[tokio::test]
async fn logos_are_missing_without_live_tv() {
    let s = Site::new(json!({})).await;
    expect(logo(&s, "both", ""), 404).await;
}
#[tokio::test]
async fn untokened_logos_need_the_current_tag() {
    let (s, m) = site().await;
    let channels = s.get("/LiveTv/Channels").await;
    let both = channels["Items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["Id"] == ch("both"))
        .unwrap()
        .clone();
    let tag = both["ImageTags"]["Primary"].as_str().unwrap();
    assert_eq!(tag.len(), 32);
    let base = m.base.lock().unwrap().clone();
    let unkeyed = hash(&format!("{base}/logo.png"));
    assert_ne!(tag, &unkeyed[..32]);
    let k = ch("both");
    for path in [
        format!("/Items/{k}/Images/Primary"),
        format!("/Items/{k}/Images/Primary?tag=bogus"),
        format!("/Items/{k}/Images/Primary?tag={}", &tag[..8]),
        format!("/Items/{k}/Images/Primary?tag={}", &unkeyed[..16]),
        format!("/Items/{k}/Images/Primary?tag={}", &unkeyed[..32]),
        format!("/Items/{k}/Images/Backdrop?tag={tag}"),
        format!("/Items/{}/Images/Primary?tag={tag}", ch("missing")),
    ] {
        expect(s.public("GET", &path), 401).await;
    }
    assert_eq!(m.hits("/logo.png"), 0);
    for path in [
        format!("/Items/{k}/Images/Primary?tag={tag}"),
        format!("/Items/{k}/Images/Primary/0?tag={tag}"),
    ] {
        let res = expect(s.public("GET", &path), 200).await;
        assert_eq!(
            res.headers()["cache-control"],
            "private, max-age=86400, immutable"
        );
        expect(s.public("HEAD", &path), 200).await;
    }
    // A token keeps the Live TV access check, even with a valid tag.
    let path = format!("/Items/{k}/Images/Primary?tag={tag}");
    for token in [
        login(&s, "kid", json!(17), false).await,
        login(&s, "denied", V::Null, true).await,
    ] {
        expect(s.public("GET", &path).bearer_auth(&token), 403).await;
    }
}
#[tokio::test]
async fn untokened_logos_are_missing_without_live_tv() {
    let s = Site::new(json!({})).await;
    let path = format!("/Items/{}/Images/Primary?tag=abc", ch("both"));
    expect(s.public("GET", &path), 401).await;
}
