use super::*;
use axum::response::Html;
use futures_util::StreamExt;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::time::{sleep, timeout};
#[derive(Default)]
struct Mock {
    base: Mutex<String>,
    hits: Mutex<Map<String, usize>>,
    bad_agent: AtomicBool,
    // The tuner knows no sharper feed.
    bare: AtomicBool,
    broken: Mutex<Option<Vec<u8>>>,
    redirect: Mutex<String>,
}
fn media() -> Vec<u8> {
    include_bytes!("../../tests/fixtures/blue.ts")[188..].to_vec()
}
fn gz(v: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut e = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    e.write_all(v).unwrap();
    e.finish().unwrap()
}
const DOCTYPE: &str =
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE tv SYSTEM \"xmltv.dtd\">\n";
// Add `ticks` to every PES PTS and DTS, so repeated blobs advance in time.
fn shift(v: &mut [u8], ticks: u64) {
    for p in v.as_chunks_mut::<188>().0 {
        let i = if p[3] & 32 != 0 { 5 + p[4] as usize } else { 4 };
        if p[1] & 64 == 0 || i + 14 > 188 || p[i..i + 3] != [0, 0, 1] || p[i + 7] & 128 == 0 {
            continue;
        }
        let count = if p[i + 7] & 64 != 0 { 2 } else { 1 };
        for j in 0..count {
            let t = &mut p[i + 9 + j * 5..];
            let n = (((t[0] as u64 & 14) << 29)
                | ((t[1] as u64) << 22)
                | ((t[2] as u64 & 254) << 14)
                | ((t[3] as u64) << 7)
                | (t[4] as u64 >> 1))
                + ticks;
            t[0] = (t[0] & 0xf1) | ((n >> 29) as u8 & 14);
            t[1] = (n >> 22) as u8;
            t[2] = (n >> 14) as u8 | 1;
            t[3] = (n >> 7) as u8;
            t[4] = (n << 1) as u8 | 1;
        }
    }
}
async fn upstream(State(m): State<Arc<Mock>>, req: Request) -> Response {
    let path = req.uri().path();
    if !req
        .headers()
        .get("user-agent")
        .is_some_and(|v| v == "Test Tuner")
    {
        m.bad_agent.store(true, Ordering::SeqCst)
    }
    let hit = {
        let mut hits = m.hits.lock().unwrap();
        let count = hits.entry(path.to_string()).or_default();
        *count += 1;
        *count
    };
    match path {
        "/scale" | "/second" => {
            if path=="/second" && hit==2 {return Code::BAD_GATEWAY.into_response()}
            let base=m.base.lock().unwrap();
            let mut text=String::from("#EXTM3U\n");
            let count=if path=="/second"{2}else{200};
            for i in 0..count {
                text.push_str(&format!("#EXTINF:-1 tvg-id=\"{i}\",{path}-{i}-{hit}\n{base}/feed?channel={i}\n"));
            }
            text.into_response()
        }
        "/list" => {
            let mut text = "#EXTM3U\n".to_owned();
            for name in [
                "ts",
                "hls",
                "slow",
                "empty",
                "403",
                "404",
                "500",
                "html",
                "noise",
                "mid",
                "stall",
                "fake",
                "nokey",
                "frozen",
                "permanent",
                "rollback",
                "loop",
                "delayed",
                "counterfeit",
                "badsync",
                "dying",
                "paced",
                "jump",
                "intra",
                "skew12",
                "skew100",
                "nosync",
                "twofeeds",
            ] {
                text += &format!(
                    "#EXTINF:-1 tvg-id=\"{name}\",{name}\n{}/{name}?secret=private\n",
                    m.base.lock().unwrap()
                )
            }
            let redir = m.redirect.lock().unwrap().clone();
            for (name, url) in [
                ("moved", format!("{redir}/ts?secret=private")),
                ("movedhls", format!("{redir}/hls?secret=private")),
                ("fileredirect", format!("{redir}/file")),
                ("hops", format!("{redir}/hop/0")),
            ] {
                text += &format!("#EXTINF:-1 tvg-id=\"{name}\",{name}\n{url}\n")
            }
            text.into_response()
        }
        "/search" => concat!(
            "#EXTM3U\n",
            "#EXTINF:-1 tvg-id=\"espn.us\",US: ESPN\nhttp://127.0.0.1:9/espn\n",
            "#EXTINF:-1 tvg-id=\"espn2.us\",US: ESPN2\nhttp://127.0.0.1:9/espn2\n",
            "#EXTINF:-1 tvg-id=\"bbc1.uk\",UK: BBC One\nhttp://127.0.0.1:9/bbc1\n",
        )
        .into_response(),
        "/tolerant" => concat!(
            "\u{feff}#EXTM3U x-tvg-url=\"\"\n",
            "#EXTINF:-1 tvg-id=\"\" group-title=\"Local, News\",Alpha\nhttp://127.0.0.1:9/a\n",
            "#EXTINF:-1 tvg-id=\"\",Beta\nhttp://127.0.0.1:9/b\n",
            "#EXTINF:-1 tvg-id=\"sports.us\" tvg-chno=\"7\",Sports HD\nhttp://127.0.0.1:9/hd\n",
            "#EXTINF:-1 tvg-id=\"sports.us\",Sports SD\nhttp://127.0.0.1:9/sd\n",
            "#EXTINF:-1 tvg-id=\"news\" group-title=\"A, B\",News, Weather & Traffic\n",
            "#EXTVLCOPT:http-user-agent=Other\nhttp://127.0.0.1:9/n\n",
            "#EXTINF:-1 tvg-id=\"radio\",Radio\nrtmp://127.0.0.1/live\n",
            "#EXTINF:-1 tvg-id=\"broken\",Broken\nhttp://[bad\n",
            "http://127.0.0.1:9/no-extinf\n",
            "#EXTINF:-1 tvg-id=\"leak\",see http://x\nhttp://127.0.0.1:9/leak\n",
        )
        .into_response(),
        "/guide.xml.gz" => (
            [("content-type", "application/gzip")],
            gz(format!("{DOCTYPE}<tv><channel id='mapped'/><programme channel='mapped' start='20261219090000 +0000' stop='20261219100000 +0000'><title>Zipped</title></programme></tv>").as_bytes()),
        )
            .into_response(),
        "/encoded" => {
            if !req
                .headers()
                .get("accept-encoding")
                .is_some_and(|v| v.to_str().unwrap_or("").contains("gzip"))
            {
                return Code::NOT_ACCEPTABLE.into_response();
            }
            let xml = format!(concat!(
                "{}<tv>",
                "<programme channel='mapped' start='20261219100000' stop='20261219110000'><title>No zone &amp; fine</title></programme>",
                "<programme channel='mapped' start='20261219110000 +0000'><title>No stop</title></programme>",
                "<programme channel='mapped' start='bad' stop='bad'><title>Bad time</title></programme>",
                "<programme channel='mapped' start='20261219120000 +0000' stop='20261219120000 +0000'><title>Empty</title></programme>",
                "<programme channel='mapped' start='20261219130000 +0000' stop='20261219140000 +0000'/>",
                "<programme channel='mapped' start='20261219140000 +0000' stop='20261219150000 +0000'><title>see http://x</title></programme>",
                "<programme channel='nobody' start='20261219150000 +0000' stop='20261219160000 +0000'><title>Unmapped</title></programme>",
                "<extra/>",
                "<programme channel='mapped' start='20261219160000 +0000' stop='20261219170000 +0000'><title><![CDATA[Late]]></title></programme>",
                "</tv>"
            ), DOCTYPE);
            ([("content-encoding", "gzip")], gz(xml.as_bytes())).into_response()
        }
        "/cdn/master.m3u8" => concat!(
            "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1000\nlow.m3u8\n",
            "#EXT-X-STREAM-INF:BANDWIDTH=5000000,CODECS=\"avc1.4d401f,mp4a.40.2\"\nhigh.m3u8\n",
            "#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=9000000,BANDWIDTH=2000\nmid.m3u8\n"
        )
        .into_response(),
        "/cdn/low.m3u8" | "/cdn/mid.m3u8" | "/cdn/high.m3u8" => format!(
            "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:{hit}\n#EXTINF:1,\nseg.ts"
        )
        .into_response(),
        "/cdn/seg.ts" => media().into_response(),
        "/dying" if hit == 1 => media().into_response(),
        // A fast muxer that sends PAT and PMT only once, with keyframes every 0.6 s.
        "/paced" => paced(54_000, 0, true),
        // PTS jumps 15 s forward at the fourth keyframe, as at an ad splice.
        "/jump" => paced(54_000, 1_350_000, false),
        // A keyframe every 0.04 s, as in an all-intra feed.
        "/intra" => paced(3_600, 0, false),
        "/nobody" => "<tv><programme channel='nobody' start='20261219070000 +0000' stop='20261219080000 +0000'><title>Elsewhere</title></programme></tv>".into_response(),
        "/guide" | "/backup" => {
            if path == "/guide"
                && let Some(s) = m.broken.lock().unwrap().clone()
            {
                return s.into_response();
            }
            let extra = if path == "/guide" {
                "<programme channel='mapped' start='20261219080000 +0000' stop='20261219090000 +0000'><title>Second</title></programme><programme channel='nobody' start='20261219080000 +0000' stop='20261219090000 +0000'><title>Unmapped</title></programme>"
            } else {
                ""
            };
            format!("<tv><channel id='mapped'/><programme channel='mapped' start='20261219070000 +0000' stop='20261219080000 +0000'><title>{}</title></programme>{extra}</tv>",if path=="/guide"{"First"}else{"Backup"}).into_response()
        }
        "/slow" => {
            sleep(Duration::from_secs(4)).await;
            media().into_response()
        }
        "/empty" => Body::from_stream(futures_util::stream::pending::<std::io::Result<Bytes>>())
            .into_response(),
        "/403" | "/404" | "/500" => Code::from_u16(path[1..].parse().unwrap())
            .unwrap()
            .into_response(),
        "/html" => Html("<html>login</html>").into_response(),
        "/noise" => b"<html>login</html>".as_slice().into_response(),
        "/hls" => "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=300000\nchild".into_response(),
        "/child" => "#EXTM3U\n#EXTINF:2,\nchunk?secret=private".into_response(),
        "/fake" => {
            let mut v = media();
            // Retain real PAT and IDR PES but replace every PMT with null packets.
            for pkt in v.as_chunks_mut::<188>().0 {
                if pkt[1] & 31 == 16 {
                    pkt[1] = 31;
                    pkt[2] = 255
                }
            }
            v.into_response()
        }
        "/counterfeit" => {
            let mut v = media();
            for p in v.as_chunks_mut::<188>().0 {
                if p[1] & 31 == 0 {
                    p[12] ^= 1
                }
            }
            v.into_response()
        }
        "/badsync" => {
            let mut v = media();
            v[188 * 5] = 0;
            v.into_response()
        }
        // A tuner that offers a sharper feed, silent at first and padded with null packets.
        "/twofeeds/better" if req.method() == "HEAD" => {
            if m.bare.load(Ordering::SeqCst) {
                return Code::NOT_FOUND.into_response();
            }
            [("x-quality", "1080p60")].into_response()
        }
        "/twofeeds/better" => {
            let null = [&[0x47, 0x1f, 0xff, 0x10][..], &[0xff; 184]].concat().repeat(7);
            let pad = futures_util::stream::iter(0..4).then(move |_| {
                let null = null.clone();
                async move {
                    sleep(Duration::from_millis(130)).await;
                    Ok::<_, std::io::Error>(Bytes::from(null))
                }
            });
            let live = paced(54_000, 0, false).into_body().into_data_stream();
            Body::from_stream(pad.chain(live.map(|b| b.map_err(std::io::Error::other))))
                .into_response()
        }
        "/twofeeds" => {
            let mut res = paced(54_000, 0, false);
            let link = "<twofeeds/better>; rel=\"alternate\"".parse().unwrap();
            res.headers_mut().insert("link", link);
            res
        }
        "/nokey" | "/loop" | "/delayed" => {
            let nonkey = path == "/nokey";
            let delayed = path == "/delayed" && hit == 1;
            let stream = futures_util::stream::unfold(0, move |i| async move {
                sleep(Duration::from_millis(45)).await;
                let mut v = media();
                // Each blob holds one second of media.
                shift(&mut v, i * 90_000);
                if nonkey || (delayed && i >= 2) {
                    // Keep random_access_indicator set, replace IDR with a non-IDR slice.
                    for n in 0..v.len() - 4 {
                        if v[n..n + 4] == [0, 0, 1, 0x65] {
                            v[n + 3] = 0x41;
                        }
                    }
                }
                Some((Ok::<_, std::io::Error>(Bytes::from(v)), i + 1))
            });
            Body::from_stream(stream).into_response()
        }
        "/permanent" => {
            "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:42\n#EXTINF:0.1,\nunchanged.ts"
                .into_response()
        }
        "/unchanged.ts" => media().into_response(),
        "/rollback" => "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1000\nwindow".into_response(),
        "/window" => {
            // Restart in place, recycling names while changing the segment data.
            let (base, duration) = if hit == 1 {
                (90, 0.1)
            } else {
                (hit - 2, if hit == 2 { 1.8 } else { 0.1 })
            };
            format!("#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:{base}\n#EXTINF:{duration},\nseg0.ts\n#EXTINF:0.1,\nseg1.ts").into_response()
        }
        "/seg0.ts" | "/seg1.ts" => media()
            .repeat(2 * hit - usize::from(path == "/seg0.ts"))
            .into_response(),
        "/frozen" => if hit == 1 {
            "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1000\nfrozen-child"
        } else {
            "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1000\nrecovered"
        }
        .into_response(),
        "/frozen-child" => {
            "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:200\n#EXTINF:0.1,\nreused"
                .into_response()
        }
        "/recovered" => format!(
            "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:{}\n#EXTINF:0.1,\nreused\n#EXTINF:0.1,\nreused",
            100 + hit.min(6)
        )
        .into_response(),
        // A provider restart first replays an old segment before fresh media arrives.
        "/reused" => media().repeat(hit.saturating_sub(1).max(1)).into_response(),
        "/ts" | "/chunk" => media().into_response(),
        "/feed" => {
            let mut next=media();
            shift(&mut next,90_000);
            let first=[media(),next].concat();
            Body::from_stream(futures_util::stream::once(async move {Ok::<_,std::io::Error>(Bytes::from(first))}).chain(futures_util::stream::pending())).into_response()
        }
        "/stall" => Body::from_stream(
            futures_util::stream::once(async { Ok::<_, std::io::Error>(Bytes::from(media())) })
                .chain(futures_util::stream::pending()),
        )
        .into_response(),
        // Live providers join mid-packet. The 12-byte tail arrives in its own chunk.
        "/skew12" => Body::from_stream(futures_util::stream::iter([
            Ok::<_, std::io::Error>(Bytes::from(vec![0xff; 12])),
            Ok(Bytes::from(media())),
        ]))
        .into_response(),
        "/skew100" => [vec![0xff; 100], media()].concat().into_response(),
        // No packet sync within the sniff window.
        "/nosync" => [vec![0xff; 4096], media()].concat().into_response(),
        "/mid" => [vec![0x47, 0, 1, 16], vec![0; 184], media()]
            .concat()
            .into_response(),
        "/smooth" => {
            let base = m.base.lock().unwrap();
            format!(
                "#EXTM3U\n#EXTINF:-1 tvg-id=\"glitch\",glitch\n{base}/glitch\n#EXTINF:-1 tvg-id=\"burst\",burst\n{base}/burst\n#EXTINF:-1 tvg-id=\"jitter\",jitter\n{base}/jitter\n"
            )
            .into_response()
        }
        // HLS playlist that hits one transient 502 on poll 2, then resumes contiguously.
        "/glitch" => {
            if hit == 2 {
                return Code::BAD_GATEWAY.into_response();
            }
            let seq = if hit == 1 { 1 } else { hit - 1 };
            format!(
                "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:{seq}\n#EXTINF:0.5,\nglitch-{seq}.ts"
            )
            .into_response()
        }
        p if p.starts_with("/glitch-") => {
            let n: u64 = p
                .trim_start_matches("/glitch-")
                .trim_end_matches(".ts")
                .parse()
                .unwrap();
            let mut v = media();
            shift(&mut v, n * 45_000);
            // Fail segment 3 once on its first attempt to prove in-place segment retry.
            if n == 3 && hit == 1 {
                return Code::BAD_GATEWAY.into_response();
            }
            v.into_response()
        }
        // HLS playlist that publishes 1 segment on poll 1, then 5 unseen segments on poll 2.
        "/burst" => {
            if hit == 1 {
                "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:1\n#EXTINF:0.5,\nburst-1.ts"
                    .into_response()
            } else {
                let mut text = "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:1\n".to_owned();
                for n in 1..=6 {
                    text += &format!("#EXTINF:0.5,\nburst-{n}.ts\n");
                }
                text.into_response()
            }
        }
        p if p.starts_with("/burst-") => {
            let n: u64 = p
                .trim_start_matches("/burst-")
                .trim_end_matches(".ts")
                .parse()
                .unwrap();
            let mut v = media();
            shift(&mut v, n * 45_000);
            v.into_response()
        }
        // TS stream whose third keyframe arrives slightly past `deadline` (400 ms) while
        // non-IDR packets keep flowing, proving GOP jitter does not force a reconnect.
        "/jitter" => {
            let stream = futures_util::stream::unfold(0u64, move |i| async move {
                sleep(Duration::from_millis(90)).await;
                let mut v = media();
                shift(&mut v, i * 54_000);
                // Keep IDR on i == 0, 1, and every 6th blob after (~540 ms > 400 ms deadline).
                if i > 1 && !(i - 1).is_multiple_of(6) {
                    for n in 0..v.len() - 4 {
                        if v[n..n + 4] == [0, 0, 1, 0x65] {
                            v[n + 3] = 0x41;
                        }
                    }
                }
                Some((Ok::<_, std::io::Error>(Bytes::from(v)), i + 1))
            });
            Body::from_stream(stream).into_response()
        }
        _ => MISS.into_response(),
    }
}
// A second host that only redirects, to prove resolution against the final URL.
async fn redirector(State(m): State<Arc<Mock>>, req: Request) -> Response {
    let path = req.uri().path().to_owned();
    *m.hits
        .lock()
        .unwrap()
        .entry(format!("redirect:{path}"))
        .or_default() += 1;
    let base = m.base.lock().unwrap().clone();
    let redir = m.redirect.lock().unwrap().clone();
    let to = match path.as_str() {
        "/list" => format!("{base}/list"),
        "/guide.xml.gz" => format!("{base}/guide.xml.gz"),
        "/ts" => format!("{base}/ts"),
        "/hls" => format!("{base}/cdn/master.m3u8"),
        "/file" => "file:///etc/hosts".into(),
        p if p.starts_with("/hop/") => {
            let n: u32 = p[5..].parse().unwrap();
            format!("{redir}/hop/{}", n + 1)
        }
        _ => return MISS.into_response(),
    };
    (Code::FOUND, [("location", to)]).into_response()
}
// Blobs every 45 ms with keyframe PTS `step` apart; `jump` is added from the
// fourth blob on. `tables` keeps PAT and PMT only in the first blob.
fn paced(step: u64, jump: u64, tables: bool) -> Response {
    let stream = futures_util::stream::unfold(0u64, move |i| async move {
        sleep(Duration::from_millis(45)).await;
        let mut v = media();
        shift(&mut v, i * step + if i >= 3 { jump } else { 0 });
        if tables && i > 0 {
            for p in v.as_chunks_mut::<188>().0 {
                let pid = u16::from_be_bytes([p[1] & 31, p[2]]);
                if pid == 0 || pid == 4096 {
                    p[1] = 31;
                    p[2] = 255
                }
            }
        }
        Some((Ok::<_, std::io::Error>(Bytes::from(v)), i + 1))
    });
    Body::from_stream(stream).into_response()
}
async fn site_with(slots: u32, tuner: impl FnOnce(&str, &str) -> V) -> (Site, Arc<Mock>) {
    let m = Arc::new(Mock::default());
    let base = serve(Router::new().fallback(upstream).with_state(m.clone())).await;
    let redir = serve(Router::new().fallback(redirector).with_state(m.clone())).await;
    *m.base.lock().unwrap() = base.clone();
    *m.redirect.lock().unwrap() = redir.clone();
    let mut cfg = json!({"slots": slots,
        "deadline_ms": 400,
        "idle_ms": 800,
        "user_agent": "Test Tuner",
        "playlists": [format!("{base}/list")],
        "guides": [format!("{base}/guide"),format!("{base}/backup")],
        "mapping": {"ts": "mapped"}});
    for (k, v) in tuner(&base, &redir).as_object().unwrap() {
        cfg[k] = v.clone()
    }
    let s = Site::new(json!({ "tuner": cfg })).await;
    (s, m)
}
async fn site(slots: u32) -> (Site, Arc<Mock>) {
    let (s, m) = site_with(slots, |_, _| json!({})).await;
    s.app.live.refresh().await.unwrap();
    (s, m)
}
// Sign in a second device as another user; returns its access token.
async fn device(s: &Site) -> String {
    let user = s.post("/account/users", json!({"Username":"viewer"})).await;
    let pw = s
        .post("/account/passwords", json!({"UserId":user["Id"]}))
        .await;
    let login = value(
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":"viewer","Pw":pw["Password"]})),
    )
    .await;
    login["AccessToken"].as_str().unwrap().to_owned()
}
pub(super) async fn live_site() -> Site {
    site(1).await.0
}
fn tune(s: &Site, ch: &str) -> RequestBuilder {
    s.req("POST", &format!("/Items/{}/PlaybackInfo", &hash(ch)[..32]))
}
fn clean(text: &str) {
    assert!(!text.contains("private") && !text.contains("127.0.0.1") && !text.contains("://"))
}
async fn unused(s: &Site) {
    timeout(Duration::from_secs(2), async {
        while s.get("/LiveTv/Status").await["Used"] != 0 {
            sleep(Duration::from_millis(20)).await
        }
    })
    .await
    .unwrap()
}
#[tokio::test]
async fn mapped_prioritized_guide_survives_invalid_refresh() {
    let (s, m) = site(1).await;
    let channels = s.get("/LiveTv/Channels").await;
    clean(&channels.to_string());
    assert_eq!(channels["TotalRecordCount"], 32);
    assert_eq!(channels["Items"][0]["MediaSources"][0]["Container"], "ts");
    assert_eq!(s.get("/LiveTv/Status").await["Used"], 0);
    let programs = s.get("/LiveTv/Programs").await;
    let first = &programs["Items"][0];
    assert_eq!(first["Name"], "First");
    assert_eq!(first["ChannelId"], &hash("ts")[..32]);
    assert_eq!(s.get("/LiveTv/Programs/Recommended").await, programs);
    assert_eq!(
        &s.get(&format!(
            "/LiveTv/Programs/{}",
            first["Id"].as_str().unwrap()
        ))
        .await,
        first
    );
    s.get("/DisplayPreferences/livetv").await;
    for bad in [
        "",
        "<html>login</html>",
        "<tv>",
        "<tv/>",
        "<tv><programme channel='other' start='20261219070000 +0000' stop='20261219080000 +0000'><title>Elsewhere</title></programme></tv>",
        "<tv><programme/></tv>",
        "<tv><programme start='bad' stop='bad' channel='mapped'><title>X</title></programme></tv>",
    ] {
        *m.broken.lock().unwrap() = Some(bad.into());
        let res = expect(s.req("POST", "/LiveTv/Refresh"), 502).await;
        clean(&res.text().await.unwrap());
        assert_eq!(s.get("/LiveTv/Programs").await, programs);
        assert_eq!(
            s.get("/LiveTv/Status").await["Guides"],
            json!([false, true])
        );
    }
    assert!(!m.bad_agent.load(Ordering::SeqCst))
}
#[tokio::test]
async fn header_and_first_byte_deadlines_do_not_block_other_channels() {
    for ch in ["slow", "empty"] {
        let (s, m) = site(2).await;
        let stalled = tokio::spawn(expect(tune(&s, ch), 504));
        timeout(Duration::from_millis(200), async {
            while !m.hits.lock().unwrap().contains_key(&format!("/{ch}")) {
                sleep(Duration::from_millis(5)).await
            }
        })
        .await
        .unwrap();
        timeout(Duration::from_millis(200), value(tune(&s, "ts")))
            .await
            .unwrap();
        timeout(Duration::from_millis(800), stalled)
            .await
            .unwrap()
            .unwrap();
    }
}
#[tokio::test]
async fn reject_bad_opens_without_leaks() {
    let (s, _) = site(1).await;
    for ch in [
        "403",
        "404",
        "500",
        "html",
        "noise",
        "fake",
        "counterfeit",
        "badsync",
        "nosync",
    ] {
        let reply = timeout(Duration::from_millis(300), expect(tune(&s, ch), 502))
            .await
            .unwrap();
        clean(&reply.text().await.unwrap());
        unused(&s).await;
    }
}
#[tokio::test]
async fn mid_packet_start_syncs_to_aligned_packets() {
    for ch in ["skew12", "skew100"] {
        let (s, _) = site(1).await;
        let reply = timeout(Duration::from_millis(1000), value(tune(&s, ch)))
            .await
            .unwrap();
        let path = reply["MediaSources"][0]["Path"].as_str().unwrap();
        let manifest = expect(s.req("GET", path), 200).await.text().await.unwrap();
        let segment = manifest.lines().find(|l| l.starts_with('/')).unwrap();
        let bytes = expect(s.req("GET", segment), 200)
            .await
            .bytes()
            .await
            .unwrap();
        // The leading partial packet is dropped; the provider's packets follow unchanged.
        assert!(bytes == media(), "{ch}");
        assert!(bytes.chunks(188).all(|p| p.len() == 188 && p[0] == 0x47));
    }
}
#[tokio::test]
async fn concurrent_fanout_strict_limit_stale_close_and_expiry() {
    for (ch, other) in [("ts", "hls"), ("hls", "ts")] {
        let (s, m) = site(1).await;
        // Sign in first: password hashing is slow in debug builds.
        let token = device(&s).await;
        let (first, second) = tokio::join!(value(tune(&s, ch)), value(tune(&s, ch)));
        clean(&first.to_string());
        clean(&second.to_string());
        let key = |v: &V| v["PlaySessionId"].as_str().unwrap().to_owned();
        assert!(key(&first) != key(&second));
        assert_eq!(m.hits.lock().unwrap()[&format!("/{ch}")], 1);
        // The first segment is the provider's bytes, unchanged. Later
        // segments of the finite `ts` mock follow a reconnect and are rebased.
        let path = second["MediaSources"][0]["Path"].as_str().unwrap();
        let manifest = expect(s.req("GET", path), 200).await.text().await.unwrap();
        assert!(!manifest.contains("#EXT-X-PROGRAM-DATE-TIME"));
        let mut dates = vec![];
        for lease in [&first, &second] {
            let url = format!(
                "{}&LiveSync=1",
                lease["MediaSources"][0]["Path"].as_str().unwrap()
            );
            let synced = expect(s.public("GET", &url), 200).await;
            assert_eq!(synced.headers()["cache-control"], "no-store");
            let text = synced.text().await.unwrap();
            let date = text
                .lines()
                .find_map(|s| s.strip_prefix("#EXT-X-PROGRAM-DATE-TIME:"))
                .unwrap();
            dates.push(chrono::DateTime::parse_from_rfc3339(date).unwrap());
        }
        assert_eq!(dates[0], dates[1]);
        let segment = manifest.lines().find(|l| l.starts_with('/')).unwrap();
        let bytes = expect(s.req("GET", segment), 200)
            .await
            .bytes()
            .await
            .unwrap();
        assert!(bytes == media());
        // Another device cannot take the busy slot.
        expect(
            s.public(
                "POST",
                &format!("/Items/{}/PlaybackInfo", &hash(other)[..32]),
            )
            .header("x-emby-token", &token),
            429,
        )
        .await;
        for _ in 0..2 {
            expect(
                s.req(
                    "POST",
                    &format!("/LiveStreams/Close?LiveStreamId={}", key(&first)),
                ),
                204,
            )
            .await;
        }
        let sessions = s.get("/Sessions").await;
        assert_eq!(sessions.as_array().unwrap().len(), 1);
        assert_eq!(sessions[0]["NowPlayingItem"]["Name"], ch);
        let manifest = expect(s.req("GET", path), 200).await.text().await.unwrap();
        clean(&manifest);
        let segment = manifest.lines().last().unwrap();
        expect(s.public("GET", segment), 200).await;
        let bytes = expect(s.req("GET", segment), 200)
            .await
            .bytes()
            .await
            .unwrap();
        assert_eq!(bytes.len(), media().len());
        assert_eq!(s.get("/LiveTv/Status").await["Used"], 1);
        if ch == "ts" {
            expect(
                s.req(
                    "DELETE",
                    &format!("/Videos/ActiveEncodings?PlaySessionId={}", key(&second)),
                ),
                204,
            )
            .await;
        }
        unused(&s).await;
        expect(s.req("GET", segment), 404).await;
        assert!(!m.bad_agent.load(Ordering::SeqCst));
    }
}
#[tokio::test]
async fn direct_disconnect_releases_slot_and_reconnect_preserves_viewer() {
    let (s, m) = site(1).await;
    let res = value(tune(&s, "mid")).await;
    let mut stream = expect(
        s.req(
            "GET",
            res["MediaSources"][0]["DirectStreamUrl"].as_str().unwrap(),
        ),
        200,
    )
    .await;
    assert_continuous(&mut stream).await;
    assert!(m.hits.lock().unwrap()["/mid"] >= 2);
    drop(stream);
    timeout(Duration::from_millis(400), unused(&s))
        .await
        .unwrap();
}

#[tokio::test]
async fn stalled_media_reconnects_without_a_new_lease() {
    let (s, m) = site(1).await;
    let res = value(tune(&s, "stall")).await;
    let mut viewer = expect(
        s.req(
            "GET",
            res["MediaSources"][0]["DirectStreamUrl"].as_str().unwrap(),
        ),
        200,
    )
    .await;
    assert_continuous(&mut viewer).await;
    assert!(m.hits.lock().unwrap()["/stall"] >= 2);
    drop(viewer);
    unused(&s).await;
}

#[tokio::test]
async fn leases_require_current_device_and_die_on_revocation_or_user_delete() {
    let (s, _) = site(1).await;
    let user = s.post("/account/users", json!({"Username":"viewer"})).await;
    let pw = s
        .post("/account/passwords", json!({"UserId":user["Id"]}))
        .await;
    let login = || {
        value(
            s.public("POST", "/Users/AuthenticateByName")
                .json(&json!({"Username":"viewer","Pw":pw["Password"]})),
        )
    };
    for delete in [false, true] {
        let owner = login().await;
        let other = login().await;
        let req = |who: &V, method: &str, path: &str| {
            s.public(method, path)
                .header("x-emby-token", who["AccessToken"].as_str().unwrap())
        };
        let tuned = value(req(
            &owner,
            "POST",
            &format!("/Items/{}/PlaybackInfo", &hash("ts")[..32]),
        ))
        .await;
        let path = tuned["MediaSources"][0]["Path"].as_str().unwrap();
        let manifest = expect(req(&owner, "GET", path), 200)
            .await
            .text()
            .await
            .unwrap();
        let seg = manifest.lines().last().unwrap();
        for url in [path, seg] {
            expect(req(&other, "GET", url), 404).await;
            expect(s.public("GET", url), 200).await;
            expect(s.public("HEAD", url), 200).await;
            expect(s.public("GET", url.split('?').next().unwrap()), 401).await;
            expect(s.public("GET", url).header("x-emby-token", id()), 401).await;
            expect(req(&owner, "GET", url), 200).await;
        }
        if delete {
            expect(
                s.req(
                    "DELETE",
                    &format!("/account/users/{}", user["Id"].as_str().unwrap()),
                ),
                204,
            )
            .await;
        } else {
            let device = owner["SessionInfo"]["Id"].as_str().unwrap();
            expect(s.req("DELETE", &format!("/account/devices/{device}")), 204).await;
            expect(req(&other, "GET", "/Users/Me"), 200).await;
        }
        for url in [seg, path] {
            expect(req(&owner, "GET", url), 401).await;
            expect(s.public("GET", url), 401).await;
            expect(s.public("HEAD", url), 401).await;
        }
        timeout(Duration::from_millis(350), unused(&s))
            .await
            .unwrap();
    }
}

async fn assert_continuous(stream: &mut Reply) {
    let mut v = vec![];
    while v.len() < 2 * media().len() {
        v.extend(stream.chunk().await.unwrap().unwrap())
    }
    let mut counters = Map::new();
    let mut pts = vec![];
    for p in v.as_chunks::<188>().0 {
        assert_eq!(p[0], 0x47);
        let pid = u16::from_be_bytes([p[1] & 31, p[2]]);
        let cc = p[3] & 15;
        if let Some(previous) = counters.insert(pid, cc) {
            assert_eq!(cc, (previous + 1) & 15)
        }
        if pid == 256 && p[1] & 64 != 0 {
            let offset = if p[3] & 32 != 0 { 5 + p[4] as usize } else { 4 };
            let t = &p[offset + 9..];
            pts.push(
                ((t[0] as u64 & 14) << 29)
                    | ((t[1] as u64) << 22)
                    | ((t[2] as u64 & 254) << 14)
                    | ((t[3] as u64) << 7)
                    | (t[4] as u64 >> 1),
            );
        }
    }
    assert!(pts.len() >= 24 && pts.windows(2).all(|p| p[0] < p[1]));
}
#[tokio::test]
async fn sustained_mixed_viewers_share_one_connection() {
    let (s, m) = site(1).await;
    let (a, b) = tokio::join!(value(tune(&s, "loop")), value(tune(&s, "loop")));
    assert_eq!(a["MediaSources"][0]["MediaStreams"][0]["Codec"], "h264");
    let mut stream = expect(
        s.req(
            "GET",
            a["MediaSources"][0]["DirectStreamUrl"].as_str().unwrap(),
        ),
        200,
    )
    .await;
    let hls = b["MediaSources"][0]["Path"].as_str().unwrap();
    let mut seen = std::collections::HashSet::new();
    let mut received = vec![];
    for _ in 0..8 {
        // HTTP chunk boundaries are arbitrary. Check alignment of the bytes.
        received.extend(stream.chunk().await.unwrap().unwrap());
        let list = expect(s.req("GET", hls), 200).await.text().await.unwrap();
        let seg = list.lines().last().unwrap();
        seen.insert(seg.to_owned());
        assert!(
            expect(s.req("GET", seg), 200)
                .await
                .bytes()
                .await
                .unwrap()
                .len()
                >= media().len()
        );
    }
    assert!(seen.len() >= 5);
    assert!(received.len() >= 188);
    for p in received.as_chunks::<188>().0 {
        assert_eq!(p[0], 0x47);
    }
    assert_eq!(m.hits.lock().unwrap()["/loop"], 1);
}
#[tokio::test]
async fn playable_deadline_rejects_false_random_access_and_recovers_stalled_ts() {
    let (s, m) = site(1).await;
    timeout(Duration::from_secs(1), expect(tune(&s, "nokey"), 504))
        .await
        .unwrap();
    unused(&s).await;
    let t = value(tune(&s, "delayed")).await;
    let path = t["MediaSources"][0]["Path"].as_str().unwrap();
    timeout(Duration::from_secs(3), async {
        loop {
            let manifest = expect(s.req("GET", path), 200).await.text().await.unwrap();
            if manifest.contains("#EXT-X-DISCONTINUITY\n") {
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert!(m.hits.lock().unwrap()["/delayed"] >= 2);
}
#[tokio::test]
async fn frozen_playlist_recovers_reused_urls_and_sequence_jumps() {
    let (s, m) = site(1).await;
    let info = value(tune(&s, "frozen")).await;
    let path = info["MediaSources"][0]["Path"].as_str().unwrap();
    let mut sequence = 0;
    let mut cut = false;
    timeout(Duration::from_secs(4), async {
        loop {
            let list = expect(s.req("GET", path), 200).await.text().await.unwrap();
            let field = |key: &str| {
                list.lines()
                    .find_map(|line| line.strip_prefix(key))
                    .unwrap()
                    .parse::<u64>()
                    .unwrap()
            };
            let seq = field("#EXT-X-MEDIA-SEQUENCE:");
            assert!(seq >= sequence);
            sequence = seq;
            assert_eq!(field("#EXT-X-TARGETDURATION:"), 1);
            if !cut && list.contains("#EXT-X-DISCONTINUITY\n") {
                let new = list
                    .split_once("#EXT-X-DISCONTINUITY\n")
                    .unwrap()
                    .1
                    .lines()
                    .find(|l| l.starts_with('/'))
                    .unwrap();
                assert!(new.contains("/segments/1.ts?"));
                let bytes = expect(s.public("GET", new), 200)
                    .await
                    .bytes()
                    .await
                    .unwrap();
                assert_eq!(bytes.len(), 2 * media().len());
                cut = true;
            }
            if cut {
                break;
            }
            sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .unwrap();
    assert!(cut);
    let hits = m.hits.lock().unwrap();
    assert_eq!(hits["/frozen"], 2);
    assert!(hits["/frozen-child"] >= 2);
    // Hit 2 replayed hit 1's bytes and was not published; segment 1 is hit 3.
    assert!(hits["/reused"] >= 3);
}

#[tokio::test]
async fn native_live_open_play_and_close_with_and_without_auto_open() {
    let (s, m) = site(1).await;
    let channel = &hash("loop")[..32];
    let guid = Uuid::parse_str(channel)
        .unwrap()
        .hyphenated()
        .to_string()
        .to_uppercase();
    let dto = s.get(&format!("/LiveTv/Channels/{guid}")).await;
    for auto in [false, true] {
        let info = s
            .post(
                &format!("/Items/{guid}/PlaybackInfo"),
                json!({"AutoOpenLiveStream":auto}),
            )
            .await;
        let advertised = &info["MediaSources"][0];
        assert_eq!(advertised["RequiresOpening"], !auto);
        if !auto {
            assert!(dto["MediaSources"][0]["OpenToken"].is_string());
            assert_eq!(s.get("/LiveTv/Status").await["Used"], 0);
        }
        let request = json!({"OpenToken":advertised["OpenToken"]});
        expect(s.public("POST", "/LiveStreams/Open").json(&request), 401).await;
        let opened = s.post("/LiveStreams/Open", request).await;
        clean(&opened.to_string());
        let source = &opened["MediaSource"];
        if auto {
            assert!(source["LiveStreamId"] == advertised["LiveStreamId"]);
        }
        assert_eq!(source["RequiresOpening"], false);
        assert_eq!(source["RequiresClosing"], true);
        assert_eq!(source["MediaStreams"][0]["Codec"], "h264");
        assert_eq!(source["MediaStreams"][0]["Type"], "Video");
        assert_eq!(
            s.get("/LiveTv/Status").await["Viewers"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let path = source["TranscodingUrl"].as_str().unwrap();
        assert!(source["Path"] == path);
        let manifest = expect(s.public("GET", path), 200)
            .await
            .text()
            .await
            .unwrap();
        let segment = manifest.lines().last().unwrap();
        let bytes = expect(s.public("GET", segment), 200)
            .await
            .bytes()
            .await
            .unwrap();
        assert_eq!(bytes[0], 0x47);
        let key = source["LiveStreamId"].as_str().unwrap();
        expect(s.public("GET", &path.replace(key, &id())), 401).await;
        expect(
            s.public("GET", &path.replace(channel, &hash("ts")[..32])),
            404,
        )
        .await;
        expect(
            s.public("GET", source["DirectStreamUrl"].as_str().unwrap()),
            401,
        )
        .await;
        let uuid = Uuid::parse_str(key).unwrap().hyphenated().to_string();
        expect(
            s.req("POST", "/LiveStreams/Close")
                .json(&json!({"LiveStreamId":uuid})),
            204,
        )
        .await;
        for url in [path, segment] {
            expect(s.public("GET", url), 401).await;
            expect(s.public("HEAD", url), 401).await;
        }
        expect(
            s.req("POST", "/LiveStreams/Open")
                .json(&json!({"OpenToken":source["OpenToken"]})),
            401,
        )
        .await;
        unused(&s).await;
    }
    assert_eq!(m.hits.lock().unwrap()["/loop"], 2);
}

#[tokio::test]
async fn upstream_sequence_rollback_reuses_uris_with_fixed_target_and_local_sequence() {
    let (s, m) = site(1).await;
    let info = value(tune(&s, "rollback")).await;
    let path = info["MediaSources"][0]["Path"].as_str().unwrap();
    let mut verified = false;
    let mut sequence = 0;
    timeout(Duration::from_secs(3), async {
        loop {
            let text = expect(s.public("GET", path), 200)
                .await
                .text()
                .await
                .unwrap();
            assert!(text.lines().any(|l| l == "#EXT-X-TARGETDURATION:2"));
            let base = text
                .lines()
                .find_map(|l| l.strip_prefix("#EXT-X-MEDIA-SEQUENCE:"))
                .unwrap()
                .parse::<u64>()
                .unwrap();
            assert!(base >= sequence);
            sequence = base;
            let urls = text
                .lines()
                .filter(|l| l.starts_with('/'))
                .collect::<Vec<_>>();
            for (i, url) in urls.iter().enumerate() {
                assert!(url.contains(&format!("/segments/{}.ts?", base + i as u64)));
            }
            if !verified && text.contains("#EXT-X-DISCONTINUITY\n#EXTINF:1.800,") && urls.len() >= 4
            {
                for index in [2, 3] {
                    let bytes = expect(s.public("GET", urls[index]), 200)
                        .await
                        .bytes()
                        .await
                        .unwrap();
                    assert_eq!(bytes.len(), (index + 1) * media().len());
                }
                verified = true;
            }
            // The window holds three target durations, so the cut stays listed.
            if verified {
                assert!(text.contains("#EXT-X-DISCONTINUITY-SEQUENCE:0\n"));
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    let hits = m.hits.lock().unwrap();
    assert_eq!(hits["/rollback"], 1);
    assert_eq!(hits["/seg0.ts"], 2);
}

#[tokio::test]
async fn regression_permanent_freeze_never_republishes_stale_bytes_and_releases_slot() {
    let (s, m) = site(1).await;
    let info = value(tune(&s, "permanent")).await;
    let path = info["MediaSources"][0]["Path"].as_str().unwrap();
    let first = expect(s.public("GET", path), 200)
        .await
        .text()
        .await
        .unwrap();
    assert_eq!(first.matches("#EXTINF:").count(), 1);
    let segment = first.lines().last().unwrap();
    expect(s.public("GET", segment), 200).await;
    timeout(Duration::from_secs(4), async {
        loop {
            sleep(Duration::from_millis(40)).await;
            let res = s.public("GET", path).send().await.unwrap();
            if matches!(res.status().as_u16(), 401 | 504) {
                break;
            }
            assert_eq!(res.status(), 200);
            let text = res.text().await.unwrap();
            assert_eq!(text.matches("#EXTINF:").count(), 1);
            assert!(text == first);
        }
    })
    .await
    .unwrap();
    assert!(m.hits.lock().unwrap()["/unchanged.ts"] >= 3);
    unused(&s).await;
    assert_eq!(s.get("/LiveTv/Status").await["Viewers"], json!([]));
    expect(s.public("GET", segment), 401).await;
    value(tune(&s, "ts")).await;
}

#[tokio::test]
async fn regression_deferred_open_closes_by_original_play_session() {
    let (s, _) = site(1).await;
    for send_session in [true, false] {
        let info = value(tune(&s, "loop").json(&json!({"AutoOpenLiveStream":false}))).await;
        assert_eq!(s.get("/LiveTv/Status").await["Used"], 0);
        let mut body = json!({"OpenToken":info["MediaSources"][0]["OpenToken"]});
        if send_session {
            body["PlaySessionId"] = info["PlaySessionId"].clone();
        }
        let opened = s.post("/LiveStreams/Open", body).await;
        let path = opened["MediaSource"]["Path"].as_str().unwrap();
        let manifest = expect(s.public("GET", path), 200)
            .await
            .text()
            .await
            .unwrap();
        let segment = manifest.lines().last().unwrap();
        expect(s.public("GET", segment), 200).await;
        assert_eq!(s.get("/LiveTv/Status").await["Used"], 1);
        let close = format!(
            "/Videos/ActiveEncodings?PlaySessionId={}",
            dashed(&info["PlaySessionId"])
        );
        expect(s.req("DELETE", &close), 204).await;
        assert_eq!(
            s.get("/LiveTv/Status").await["Viewers"]
                .as_array()
                .unwrap()
                .len(),
            0
        );
        for url in [path, segment] {
            expect(s.public("GET", url), 401).await;
        }
        timeout(Duration::from_millis(350), unused(&s))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn closing_one_play_session_preserves_another_on_the_same_device() {
    let (s, m) = site(1).await;
    let k = &hash("loop")[..32];
    let dto = s.get(&format!("/LiveTv/Channels/{k}")).await;
    let open = || async {
        let info = value(tune(&s, "loop").json(&json!({"AutoOpenLiveStream":false}))).await;
        let session = dashed(&info["PlaySessionId"]);
        // A client can reuse the channel listing token with an explicit session.
        let opened = s
            .post(
                "/LiveStreams/Open",
                json!({
                    "OpenToken":dto["MediaSources"][0]["OpenToken"],
                    "PlaySessionId":session
                }),
            )
            .await;
        (
            format!("/Videos/ActiveEncodings?PlaySessionId={session}"),
            opened["MediaSource"]["Path"].as_str().unwrap().to_owned(),
        )
    };
    let (close_first, first) = open().await;
    let (close_second, second) = open().await;
    assert!(first != second);
    for _ in 0..2 {
        expect(s.req("DELETE", &close_first), 204).await;
        expect(s.public("GET", &first), 401).await;
        expect(s.public("GET", &second), 200).await;
        assert_eq!(
            s.get("/LiveTv/Status").await["Viewers"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
    assert_eq!(m.hits.lock().unwrap()["/loop"], 1);
    expect(s.req("DELETE", &close_second), 204).await;
    timeout(Duration::from_millis(350), unused(&s))
        .await
        .unwrap();
}

#[tokio::test]
async fn xmltv_doctype_gzip_bad_programmes_and_unmapped_channels() {
    let (s, m) = site_with(1, |base, redir| {
        json!({
            "playlists": [format!("{redir}/list")],
            "guides": [format!("{redir}/guide.xml.gz"), format!("{base}/encoded")]
        })
    })
    .await;
    s.app.live.refresh().await.unwrap();
    assert_eq!(s.get("/LiveTv/Status").await["Guides"], json!([true, true]));
    assert_eq!(s.get("/LiveTv/Channels").await["TotalRecordCount"], 32);
    let names = s.get("/LiveTv/Programs").await["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["Name"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    // One bad programme never rejects the guide; programmes for unknown
    // channels are dropped while parsing.
    assert_eq!(names, ["Zipped", "No zone & fine", "Late"]);
    assert_eq!(s.app.live.stored_programmes(), 3);
    assert_eq!(m.hits.lock().unwrap()["redirect:/guide.xml.gz"], 1);
    // The default guide keeps two mapped programmes and drops the unmapped one.
    let (s, _) = site(1).await;
    assert_eq!(s.app.live.stored_programmes(), 3);
}

#[tokio::test]
async fn bounded_redirects_reach_streams_and_resolve_hls_against_the_final_url() {
    let (s, m) = site(1).await;
    for ch in ["moved", "movedhls"] {
        let info = value(tune(&s, ch)).await;
        clean(&info.to_string());
        let path = info["MediaSources"][0]["Path"].as_str().unwrap();
        let manifest = expect(s.req("GET", path), 200).await.text().await.unwrap();
        clean(&manifest);
        let segment = manifest.lines().last().unwrap();
        let bytes = expect(s.req("GET", segment), 200)
            .await
            .bytes()
            .await
            .unwrap();
        assert_eq!(bytes[0], 0x47);
        expect(
            s.req(
                "POST",
                &format!(
                    "/LiveStreams/Close?LiveStreamId={}",
                    info["PlaySessionId"].as_str().unwrap()
                ),
            ),
            204,
        )
        .await;
        unused(&s).await;
    }
    {
        let hits = m.hits.lock().unwrap();
        assert!(hits["/ts"] >= 1 && hits["/cdn/seg.ts"] >= 1);
        // The highest-bandwidth variant wins, resolved on the CDN host.
        assert!(hits["/cdn/high.m3u8"] >= 1);
        assert!(!hits.contains_key("/cdn/low.m3u8") && !hits.contains_key("/cdn/mid.m3u8"));
        assert!(
            !hits.contains_key("redirect:/seg.ts") && !hits.contains_key("redirect:/high.m3u8")
        );
    }
    // Non-HTTP targets and long chains fail cleanly.
    for ch in ["fileredirect", "hops"] {
        let reply = expect(tune(&s, ch), 502).await;
        clean(&reply.text().await.unwrap());
        unused(&s).await;
    }
    let hops = m
        .hits
        .lock()
        .unwrap()
        .keys()
        .filter(|k| k.starts_with("redirect:/hop/"))
        .count();
    assert_eq!(hops, 6);
    assert!(!m.bad_agent.load(Ordering::SeqCst));
}

#[tokio::test]
async fn dead_ts_channel_backs_off_ends_and_releases_its_slot() {
    let (s, m) = site(1).await;
    let info = value(tune(&s, "dying")).await;
    let path = info["MediaSources"][0]["Path"].as_str().unwrap();
    // Keep the viewer alive; the pump must end on its own.
    timeout(Duration::from_secs(4), async {
        loop {
            let res = s.public("GET", path).send().await.unwrap();
            if res.status() == 401 {
                break;
            }
            assert_eq!(res.status(), 200);
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    unused(&s).await;
    // A fixed 200 ms retry would reconnect about ten times in this window.
    let hits = m.hits.lock().unwrap()["/dying"];
    assert!((3..=6).contains(&hits), "{hits} attempts");
}

#[tokio::test]
async fn zap_releases_the_same_devices_slot_but_not_another_devices() {
    let (s, _) = site(1).await;
    let first = value(tune(&s, "loop")).await;
    let old = first["MediaSources"][0]["Path"].as_str().unwrap();
    expect(s.public("GET", old), 200).await;
    // Same device, new channel, no Close: the tune succeeds at once.
    let started = Instant::now();
    let second = value(tune(&s, "ts")).await;
    assert!(started.elapsed() < Duration::from_millis(900));
    expect(s.public("GET", old), 401).await;
    let status = s.get("/LiveTv/Status").await;
    assert_eq!(status["Used"], 1);
    assert_eq!(status["Viewers"].as_array().unwrap().len(), 1);
    assert_eq!(status["Viewers"][0]["ChannelId"], &hash("ts")[..32]);
    // Another device still sees the slot as busy.
    let token = device(&s).await;
    expect(
        s.public(
            "POST",
            &format!("/Items/{}/PlaybackInfo", &hash("loop")[..32]),
        )
        .header("x-emby-token", &token),
        429,
    )
    .await;
    let path = second["MediaSources"][0]["Path"].as_str().unwrap();
    expect(s.public("GET", path), 200).await;
}

#[tokio::test]
async fn better_picture_opens_beside_the_channel_and_never_ends_it() {
    let (s, m) = site(2).await;
    let ask = async |source: &V| {
        let key = source["LiveStreamId"].as_str().unwrap();
        s.get(&format!("/LiveStreams/Better?LiveStreamId={key}"))
            .await
    };
    let first = value(tune(&s, "twofeeds")).await["MediaSources"][0].clone();
    let path = first["Path"].as_str().unwrap();
    let offer = ask(&first).await;
    assert_eq!(offer["Name"], "1080p60");
    clean(&offer.to_string());
    assert_eq!(
        s.get("/LiveTv/Status").await["Used"],
        1,
        "asking tunes nothing"
    );

    // The first frame comes after the 400 ms deadline of an ordinary tune.
    let open = json!({"OpenToken": offer["OpenToken"]});
    let better = s.post("/LiveStreams/Open", open.clone()).await["MediaSource"].clone();
    assert_eq!(better["Id"], first["Id"]);
    assert_ne!(better["LiveStreamId"], first["LiveStreamId"]);
    let sharp = better["Path"].as_str().unwrap();
    for url in [path, sharp] {
        expect(s.public("GET", url), 200).await;
    }
    assert_eq!(s.get("/LiveTv/Status").await["Used"], 2);
    assert_eq!(ask(&better).await["Name"], V::Null, "nothing beyond it");

    // Closing the first stream leaves the better one playing.
    let key = first["LiveStreamId"].as_str().unwrap();
    expect(
        s.req("POST", &format!("/LiveStreams/Close?LiveStreamId={key}")),
        204,
    )
    .await;
    expect(s.public("GET", path), 401).await;
    expect(s.public("GET", sharp), 200).await;
    // Going back opens the ordinary feed beside it.
    let lease = better["LiveStreamId"].as_str().unwrap();
    let standard = json!({"OpenToken": format!("standard.{lease}")});
    let back = s.post("/LiveStreams/Open", standard.clone()).await["MediaSource"].clone();
    expect(s.public("GET", sharp), 200).await;
    // Both leases are in use now, so another request ends neither.
    expect(s.req("POST", "/LiveStreams/Open").json(&standard), 429).await;
    for url in [sharp, back["Path"].as_str().unwrap()] {
        expect(s.public("GET", url), 200).await;
    }
    // A late request to go back, after a channel change, opens nothing.
    let close = format!("/LiveStreams/Close?LiveStreamId={lease}");
    expect(s.req("POST", &close), 204).await;
    expect(s.req("POST", "/LiveStreams/Open").json(&standard), 401).await;
    m.bare.store(true, Ordering::SeqCst);
    assert_eq!(ask(&back).await["Name"], V::Null);
    let token = json!({"OpenToken": format!("better.{}", back["LiveStreamId"].as_str().unwrap())});
    expect(s.req("POST", "/LiveStreams/Open").json(&token), 404).await;
}

#[tokio::test]
async fn better_picture_respects_the_source_limit_without_ending_playback() {
    let (s, _) = site_with(0, |_, _| json!({"playlist_slots": [1]})).await;
    s.app.live.refresh().await.unwrap();
    let first = value(tune(&s, "twofeeds")).await["MediaSources"][0].clone();
    let key = first["LiveStreamId"].as_str().unwrap();
    let open = json!({"OpenToken": format!("better.{key}")});
    expect(s.req("POST", "/LiveStreams/Open").json(&open), 429).await;
    expect(s.public("GET", first["Path"].as_str().unwrap()), 200).await;
    assert_eq!(
        s.get("/LiveTv/Status").await["Playlists"],
        json!([{"Used":1,"Limit":1}])
    );
}

#[tokio::test]
async fn better_picture_needs_a_spare_slot_and_its_own_device() {
    let (s, _) = site(1).await;
    let first = value(tune(&s, "twofeeds")).await["MediaSources"][0].clone();
    let key = first["LiveStreamId"].as_str().unwrap();
    let open = json!({"OpenToken": format!("better.{key}")});
    expect(s.req("POST", "/LiveStreams/Open").json(&open), 429).await;
    expect(s.public("GET", first["Path"].as_str().unwrap()), 200).await;
    // A device at its lease limit keeps both streams, free slots or not.
    let (busy, _) = site(4).await;
    let first = value(tune(&busy, "twofeeds")).await["MediaSources"][0].clone();
    let other = value(tune(&busy, "loop")).await["MediaSources"][0].clone();
    let key4 = first["LiveStreamId"].as_str().unwrap();
    let open4 = json!({"OpenToken": format!("better.{key4}")});
    expect(busy.req("POST", "/LiveStreams/Open").json(&open4), 429).await;
    for kept in [&first, &other] {
        expect(busy.public("GET", kept["Path"].as_str().unwrap()), 200).await;
    }
    let token = device(&s).await;
    for req in [
        s.public("POST", "/LiveStreams/Open").json(&open),
        s.public("GET", &format!("/LiveStreams/Better?LiveStreamId={key}")),
    ] {
        expect(req.header("x-emby-token", &token), 401).await;
    }
    // An ordinary channel has nothing to offer.
    let plain = value(tune(&s, "loop")).await["MediaSources"][0].clone();
    let key = plain["LiveStreamId"].as_str().unwrap();
    let offer = s
        .get(&format!("/LiveStreams/Better?LiveStreamId={key}"))
        .await;
    assert_eq!(offer["Name"], V::Null);
}

#[tokio::test]
async fn admin_changes_slots_at_run_time_without_ending_streams() {
    let (s, _) = site(2).await;
    let (viewer, third) = (device(&s).await, device(&s).await);
    let set = |n: V| s.req("POST", "/account/tuner").json(&json!({ "slots": n }));
    for bad in [json!(-1), json!(1.5), json!("2"), json!(null)] {
        expect(set(bad), 400).await;
    }
    // Native sessions, even the admin's, and other users may not change it.
    let pw = s.post("/account/passwords", json!({})).await;
    let login = value(
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":"admin","Pw":pw["Password"]})),
    )
    .await;
    for token in [login["AccessToken"].as_str().unwrap(), &viewer] {
        expect(
            s.public("POST", "/account/tuner")
                .header("x-emby-token", token)
                .json(&json!({"slots": 4})),
            403,
        )
        .await;
    }
    let tune_as = |token: &str, ch: &str| {
        s.public("POST", &format!("/Items/{}/PlaybackInfo", &hash(ch)[..32]))
            .header("x-emby-token", token)
    };
    let a = value(tune(&s, "ts")).await;
    let b = value(tune_as(&viewer, "hls")).await;
    let status = s.get("/LiveTv/Status").await;
    assert_eq!((&status["Used"], &status["Limit"]), (&json!(2), &json!(2)));
    // Lowering the limit blocks new tunes and keeps both streams.
    assert_eq!(value(set(json!(1))).await["Limit"], 1);
    let status = s.get("/LiveTv/Status").await;
    assert_eq!((&status["Used"], &status["Limit"]), (&json!(2), &json!(1)));
    expect(tune_as(&third, "loop"), 429).await;
    for v in [&a, &b] {
        let path = v["MediaSources"][0]["Path"].as_str().unwrap();
        expect(s.public("GET", path), 200).await;
    }
    // Raising it takes effect at once.
    value(set(json!(3))).await;
    value(tune_as(&third, "loop")).await;
    let status = s.get("/LiveTv/Status").await;
    assert_eq!((&status["Used"], &status["Limit"]), (&json!(3), &json!(3)));
    // The value survives a restart and overrides the configured slots.
    assert_eq!(auth::Db::load(&s.app.cfg.state).tuner_slots, Some(3));
    let restarted = Server::new(
        serde_json::from_value(json!({
            "state": s.app.cfg.state,
            "api_key": id(),
            "tuner": {"slots": 2, "playlists": ["http://127.0.0.1:9/list"]}
        }))
        .unwrap(),
    );
    assert_eq!(restarted.live.slot_limit(), 3);
    drop(restarted);
    value(set(json!(200))).await;
    assert_eq!(s.app.live.slot_limit(), 200);
    value(set(json!(0))).await;
    let restarted = Server::new(
        serde_json::from_value(json!({
            "state": s.app.cfg.state,
            "api_key": id(),
            "tuner": {"slots": 2, "playlists": ["http://127.0.0.1:9/list"]}
        }))
        .unwrap(),
    );
    assert_eq!(restarted.live.slot_limit(), 0);
}

#[tokio::test]
async fn tolerant_playlist_keeps_good_entries_and_variants() {
    let (s, _) = site_with(
        1,
        |base, _| json!({"playlists": [format!("{base}/tolerant")], "guides": []}),
    )
    .await;
    s.app.live.refresh().await.unwrap();
    let channels = s.get("/LiveTv/Channels").await;
    clean(&channels.to_string());
    let mut names = channels["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["Name"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(
        names,
        [
            "Alpha",
            "Beta",
            "News, Weather & Traffic",
            "Sports HD",
            "Sports SD"
        ]
    );
    // The first channel of a guide ID keeps its key; variants get their own.
    let ids = channels["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["Id"].as_str().unwrap().to_owned())
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(ids.len(), 5);
    assert!(ids.contains(&hash("sports.us")[..32]));
    assert!(ids.contains(&hash("Alpha")[..32]) && ids.contains(&hash("Beta")[..32]));
}

#[tokio::test]
async fn playlist_group_title_becomes_channel_tags() {
    let (s, _) = site_with(
        1,
        |base, _| json!({"playlists": [format!("{base}/tolerant")], "guides": []}),
    )
    .await;
    s.app.live.refresh().await.unwrap();
    let channels = s.get("/LiveTv/Channels").await;
    let tags = |name: &str| {
        channels["Items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["Name"] == name)
            .unwrap()["Tags"]
            .clone()
    };
    // A quoted comma stays inside the group; a channel without `group-title` has no tags.
    assert_eq!(tags("Alpha"), json!(["Local, News"]));
    assert_eq!(tags("News, Weather & Traffic"), json!(["A, B"]));
    assert_eq!(tags("Beta"), json!([]));
    assert_eq!(tags("Sports HD"), json!([]));
}

#[tokio::test]
async fn unaligned_tables_join_every_keyframe_with_pts_durations() {
    let (s, _) = site(1).await;
    let info = value(tune(&s, "paced")).await;
    let path = info["MediaSources"][0]["Path"].as_str().unwrap();
    let list = timeout(Duration::from_secs(3), async {
        loop {
            let list = expect(s.req("GET", path), 200).await.text().await.unwrap();
            if list.matches("#EXTINF:").count() >= 4 {
                return list;
            }
            sleep(Duration::from_millis(50)).await
        }
    })
    .await
    .unwrap();
    // Blobs arrive every 45 ms; the PTS says 0.6 s, the wall clock would say 1 s.
    assert!(list.contains("#EXTINF:0.600,"), "{list}");
    assert!(list.contains("#EXT-X-TARGETDURATION:1\n"));
    // A later segment, from a blob without tables, starts with PAT and PMT.
    let segment = list.lines().last().unwrap();
    let bytes = expect(s.req("GET", segment), 200)
        .await
        .bytes()
        .await
        .unwrap();
    let pid = |p: &[u8]| u16::from_be_bytes([p[1] & 31, p[2]]);
    assert_eq!((pid(&bytes[..]), pid(&bytes[188..])), (0, 4096));
    assert_eq!(pid(&bytes[376..]), 256);
}

#[tokio::test]
async fn programme_filters_use_dates_and_channel_ids() {
    let (s, _) = site(1).await;
    let all = s.get("/LiveTv/Programs").await;
    assert_eq!(all["TotalRecordCount"], 2);
    let names = |v: &V| {
        v["Items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["Name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let later = s
        .get("/LiveTv/Programs?MinStartDate=2026-12-19T08:00:00.000Z")
        .await;
    assert_eq!(names(&later), ["Second"]);
    let early = s
        .get("/LiveTv/Programs?MaxEndDate=2026-12-19T08:00:00Z")
        .await;
    assert_eq!(names(&early), ["First"]);
    let guid = Uuid::parse_str(&hash("ts")[..32])
        .unwrap()
        .hyphenated()
        .to_string()
        .to_uppercase();
    let mine = s
        .get(&format!(
            "/LiveTv/Programs?ChannelIds={guid}&MinEndDate=2026-12-19T08:30:00Z"
        ))
        .await;
    assert_eq!(names(&mine), ["Second"]);
    let other = s
        .get(&format!(
            "/LiveTv/Programs?ChannelIds={}",
            &hash("loop")[..32]
        ))
        .await;
    assert_eq!(other["TotalRecordCount"], 0);
    let page = s.get("/LiveTv/Programs?StartIndex=1&Limit=1").await;
    assert_eq!(names(&page), ["Second"]);
    assert_eq!(page["TotalRecordCount"], 2);
    let id = all["Items"][1]["Id"].as_str().unwrap();
    assert_eq!(
        s.get(&format!("/LiveTv/Programs/{id}")).await["Name"],
        "Second"
    );
}

#[tokio::test]
async fn guide_window_filters_min_end_max_start_and_pages() {
    let (s, m) = site(1).await;
    *m.broken.lock().unwrap() = Some(
        concat!(
            "<tv><channel id='mapped'/><channel id='loop'/>",
            "<programme channel='mapped' start='20261219053000 +0000' stop='20261219063000 +0000'><title>Before</title></programme>",
            "<programme channel='loop' start='20261219060000 +0000' stop='20261219070000 +0000'><title>EdgeStart</title></programme>",
            "<programme channel='mapped' start='20261219063000 +0000' stop='20261219073000 +0000'><title>OverlapStart</title></programme>",
            "<programme channel='mapped' start='20261219073000 +0000' stop='20261219083000 +0000'><title>Inside</title></programme>",
            "<programme channel='mapped' start='20261219083000 +0000' stop='20261219093000 +0000'><title>OverlapEnd</title></programme>",
            "<programme channel='loop' start='20261219090000 +0000' stop='20261219100000 +0000'><title>EdgeEnd</title></programme>",
            "<programme channel='mapped' start='20261219093000 +0000' stop='20261219103000 +0000'><title>After</title></programme>",
            "</tv>",
        )
        .into(),
    );
    s.app.live.refresh().await.unwrap();
    let mut got = Vec::new();
    let mut start = 0usize;
    loop {
        let page = s
            .get(&format!(
                "/LiveTv/Programs?MinEndDate=2026-12-19T07:00:00Z&MaxStartDate=2026-12-19T09:00:00Z&StartIndex={start}&Limit=2"
            ))
            .await;
        assert_eq!(page["StartIndex"], start);
        assert_eq!(page["TotalRecordCount"], 5);
        let items = page["Items"].as_array().unwrap();
        if items.is_empty() {
            break;
        }
        got.extend(items.iter().map(|p| p["Name"].as_str().unwrap().to_owned()));
        start = got.len();
        if got.len() >= page["TotalRecordCount"].as_u64().unwrap() as usize {
            break;
        }
    }
    assert_eq!(
        got,
        [
            "EdgeStart",
            "OverlapStart",
            "Inside",
            "OverlapEnd",
            "EdgeEnd"
        ]
    );
    let past = s
        .get("/LiveTv/Programs?MinEndDate=2026-12-19T07:00:00Z&MaxStartDate=2026-12-19T09:00:00Z&StartIndex=5&Limit=2")
        .await;
    assert_eq!(past["Items"], json!([]));
    assert_eq!(past["TotalRecordCount"], 5);
    assert_eq!(past["StartIndex"], 5);
}

#[tokio::test]
async fn oversized_xml_events_fail_and_keep_the_stored_guide() {
    let (s, m) = site(1).await;
    let programs = s.get("/LiveTv/Programs").await;
    let big = "A".repeat(2 << 20);
    for doc in [
        format!(
            "<tv><programme channel='mapped' start='20261219070000 +0000' stop='20261219080000 +0000' junk='{big}'><title>Big tag</title></programme></tv>"
        ),
        format!(
            "<tv><programme channel='mapped' start='20261219070000 +0000' stop='20261219080000 +0000'><title>{big}</title></programme></tv>"
        ),
    ] {
        // About 2 KiB gzipped, 2 MiB in one XML event.
        let packed = gz(doc.as_bytes());
        assert!(packed.len() < 64 << 10);
        *m.broken.lock().unwrap() = Some(packed);
        expect(s.req("POST", "/LiveTv/Refresh"), 502).await;
        assert_eq!(
            s.get("/LiveTv/Status").await["Guides"],
            json!([false, true])
        );
        assert_eq!(s.get("/LiveTv/Programs").await, programs);
    }
}

#[tokio::test]
async fn guide_without_our_channels_is_healthy_and_not_retried() {
    let (s, _) = site_with(
        1,
        |base, _| json!({"guides": [format!("{base}/guide"), format!("{base}/nobody")]}),
    )
    .await;
    s.app.live.refresh().await.unwrap();
    assert_eq!(s.get("/LiveTv/Status").await["Guides"], json!([true, true]));
    assert_eq!(s.app.live.stored_programmes(), 2);
}

#[tokio::test]
async fn forward_pts_jump_keeps_the_stream_and_intra_feeds_stay_bounded() {
    let (s, m) = site(2).await;
    let jump = value(tune(&s, "jump")).await;
    let intra = value(tune(&s, "intra")).await;
    let list = |v: &V| v["MediaSources"][0]["Path"].as_str().unwrap().to_owned();
    let (jump, intra) = (list(&jump), list(&intra));
    timeout(Duration::from_secs(3), async {
        loop {
            let text = expect(s.req("GET", &jump), 200).await.text().await.unwrap();
            if text.matches("#EXTINF:0.600,").count() >= 5 {
                assert!(!text.contains("#EXT-X-DISCONTINUITY\n"));
                break;
            }
            sleep(Duration::from_millis(50)).await
        }
    })
    .await
    .unwrap();
    // The jump fell back to arrival time instead of dropping the connection.
    assert_eq!(m.hits.lock().unwrap()["/jump"], 1);
    let text = expect(s.req("GET", &intra), 200)
        .await
        .text()
        .await
        .unwrap();
    let lengths = text
        .lines()
        .filter_map(|l| l.strip_prefix("#EXTINF:"))
        .map(|l| l.trim_end_matches(',').parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    // Keyframes every 0.04 s are merged into cuts of at least 0.2 s here.
    assert!(!lengths.is_empty() && lengths.len() <= 32);
    assert!(lengths.iter().all(|d| *d >= 0.199), "{lengths:?}");
}

// Search hints include matching channels only for users allowed Live TV.
#[tokio::test]
async fn search_hints_match_channels_only_for_live_tv_users() {
    let (s, _) = site_with(
        1,
        |base, _| json!({"playlists": [format!("{base}/search")], "guides": []}),
    )
    .await;
    s.app.live.refresh().await.unwrap();
    let login = async |name: &str, cap: V, deny: bool| {
        let user = s
            .post(
                "/account/users",
                json!({"Username":name,"MaxParentalRatingScore":cap}),
            )
            .await;
        if deny {
            let mut db = s.app.db.lock().unwrap();
            db.users
                .get_mut(user["Id"].as_str().unwrap())
                .unwrap()
                .deny_live_tv = true;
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
    };
    let hints = async |token: Option<&str>, query: &str| {
        let req = match token {
            Some(t) => s
                .public("GET", &format!("/Search/Hints?{query}"))
                .bearer_auth(t),
            None => s.req("GET", &format!("/Search/Hints?{query}")),
        };
        value(req).await["SearchHints"].as_array().unwrap().clone()
    };
    let names = |hints: &[V]| {
        hints
            .iter()
            .map(|h| h["Name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let found = hints(None, "SearchTerm=espn").await;
    assert_eq!(names(&found), ["US: ESPN", "US: ESPN2"]);
    let espn = &hash("espn.us")[..32];
    assert_eq!(found[0]["Type"], "TvChannel");
    assert_eq!(found[0]["ChannelId"], espn);
    assert_eq!(found[0]["ItemId"], espn);
    clean(&V::Array(found).to_string());
    // A typo still finds the channel; library items and channels merge by score.
    assert_eq!(
        names(&hints(None, "SearchTerm=bbc%20onee").await),
        ["UK: BBC One"]
    );
    assert_eq!(names(&hints(None, "SearchTerm=film").await), ["The Film"]);
    assert!(
        hints(None, "SearchTerm=espn&IncludeItemTypes=Movie")
            .await
            .is_empty()
    );
    let adult = login("adult", V::Null, false).await;
    assert_eq!(
        names(&hints(Some(&adult), "SearchTerm=espn").await).len(),
        2
    );
    for token in [
        login("kid", json!(17), false).await,
        login("denied", V::Null, true).await,
    ] {
        assert!(hints(Some(&token), "SearchTerm=espn").await.is_empty());
        assert!(hints(Some(&token), "SearchTerm=us").await.is_empty());
    }
}

// A client that zaps without Close, or opens tagged sessions, or repeats
// PlaybackInfo, never holds more than two leases and never starves others.
#[tokio::test]
async fn bad_client_surfing_without_close_cannot_hog_all_slots() {
    let (s, _) = site(4).await;
    let surfer = device(&s).await;
    let held = || async {
        let status = s.get("/LiveTv/Status").await;
        let viewers = status["Viewers"].as_array().unwrap().clone();
        let mut mine = viewers
            .iter()
            .filter(|v| v["UserId"] != ADMIN)
            .map(|v| v["ChannelId"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        mine.sort();
        mine
    };
    let sorted = |a: &str, b: &str| {
        let mut v = vec![hash(a)[..32].to_owned(), hash(b)[..32].to_owned()];
        v.sort();
        v
    };
    let info = |ch: &str| {
        s.public("POST", &format!("/Items/{}/PlaybackInfo", &hash(ch)[..32]))
            .header("x-emby-token", &surfer)
    };
    let open = |channel: String| {
        let body = json!({
            "OpenToken": format!("channel.{channel}"),
            "PlaySessionId": Uuid::new_v4().to_string()
        });
        s.public("POST", "/LiveStreams/Open")
            .header("x-emby-token", &surfer)
            .json(&body)
    };
    let channels = ["loop", "paced", "jump", "intra"];
    // Two tabs keep two channels; a third tune drops the least recently used.
    for (i, ch) in channels.iter().enumerate() {
        let v = value(info(ch)).await;
        assert!(v["MediaSources"][0]["LiveStreamId"].is_string());
        assert_eq!(held().await.len(), (i + 1).min(2), "{ch}");
    }
    assert_eq!(held().await, sorted("jump", "intra"));
    // An unknown channel evicts nothing.
    expect(open(id()), 404).await;
    assert_eq!(held().await, sorted("jump", "intra"));
    // Distinct play sessions, as for picture-in-picture: two at most.
    for ch in channels {
        value(open(hash(ch)[..32].to_owned())).await;
        assert_eq!(held().await.len(), 2, "{ch}");
    }
    assert_eq!(held().await, sorted("jump", "intra"));
    // PlaybackInfo again and again on one channel, never fetching media.
    for _ in 0..5 {
        value(info("loop")).await;
        assert_eq!(held().await.len(), 2);
    }
    assert_eq!(held().await, sorted("loop", "loop"));
    // Evicted pumps release their slots.
    timeout(Duration::from_secs(2), async {
        while s.get("/LiveTv/Status").await["Used"].as_u64().unwrap() > 2 {
            sleep(Duration::from_millis(20)).await
        }
    })
    .await
    .unwrap();
    // Another household member tunes at once.
    let started = Instant::now();
    let other = value(tune(&s, "ts")).await;
    assert!(other["MediaSources"][0]["LiveStreamId"].is_string());
    assert!(started.elapsed() < Duration::from_millis(900));
}

// A direct-TS client that stops reading, as a paused app or a half-open
// socket, frees its slot after the idle time.
#[tokio::test]
async fn stalled_direct_ts_reader_releases_slot() {
    let (s, _) = site(1).await;
    let info = value(tune(&s, "loop")).await;
    let url = info["MediaSources"][0]["DirectStreamUrl"].as_str().unwrap();
    // Call the handler in process, so no socket buffer reads for the client.
    let req = Request::builder()
        .uri(url)
        .header("x-emby-token", &s.app.cfg.api_key)
        .body(Body::empty())
        .unwrap();
    let res = handle(State(s.app.clone()), req).await;
    assert_eq!(res.status(), 200);
    let mut body = res.into_body().into_data_stream();
    assert_eq!(body.next().await.unwrap().unwrap()[0], 0x47);
    let stalled = Instant::now();
    unused(&s).await;
    assert!(stalled.elapsed() >= Duration::from_millis(600));
    // The held response ends; it never resumes on a reaped lease.
    let end = timeout(Duration::from_secs(1), body.next()).await.unwrap();
    assert!(end.is_none());
    let token = device(&s).await;
    let request = s
        .public(
            "POST",
            &format!("/Items/{}/PlaybackInfo", &hash("ts")[..32]),
        )
        .header("x-emby-token", &token);
    value(request).await;
}

#[tokio::test]
async fn hls_transient_glitches_and_bursts_avoid_discontinuities_and_keep_evicted_segments() {
    let (s, m) = site_with(
        1,
        |base, _| json!({"playlists": [format!("{base}/smooth")], "guides": []}),
    )
    .await;
    s.app.live.refresh().await.unwrap();

    // Transient playlist 502 and segment 502 recover without emitting EXT-X-DISCONTINUITY.
    let info = value(tune(&s, "glitch")).await;
    let path = info["MediaSources"][0]["Path"].as_str().unwrap();
    let list = timeout(Duration::from_secs(4), async {
        loop {
            let list = expect(s.public("GET", path), 200)
                .await
                .text()
                .await
                .unwrap();
            if list.matches("#EXTINF:").count() >= 4 {
                return list;
            }
            sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .unwrap();
    assert!(list.contains("#EXT-X-INDEPENDENT-SEGMENTS\n"), "{list}");
    assert!(!list.contains("#EXT-X-DISCONTINUITY\n"), "{list}");
    assert_eq!(m.hits.lock().unwrap()["/glitch-3.ts"], 2);
    expect(
        s.req(
            "POST",
            &format!(
                "/LiveStreams/Close?LiveStreamId={}",
                info["PlaySessionId"].as_str().unwrap()
            ),
        ),
        204,
    )
    .await;
    unused(&s).await;

    // 5 unseen segments arriving in one poll are all published contiguously with no skip.
    let info = value(tune(&s, "burst")).await;
    let path = info["MediaSources"][0]["Path"].as_str().unwrap();
    let list = timeout(Duration::from_secs(3), async {
        loop {
            let list = expect(s.public("GET", path), 200)
                .await
                .text()
                .await
                .unwrap();
            if list.matches("#EXTINF:").count() >= 6 {
                return list;
            }
            sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .unwrap();
    assert!(!list.contains("#EXT-X-DISCONTINUITY\n"), "{list}");
    assert_eq!(list.matches("#EXTINF:").count(), 6);
    expect(
        s.req(
            "POST",
            &format!(
                "/LiveStreams/Close?LiveStreamId={}",
                info["PlaySessionId"].as_str().unwrap()
            ),
        ),
        204,
    )
    .await;
    unused(&s).await;

    // TS GOP arriving slightly past deadline (540 ms vs 400 ms) stays on one connection.
    let info = value(tune(&s, "jitter")).await;
    let path = info["MediaSources"][0]["Path"].as_str().unwrap();
    let list = timeout(Duration::from_secs(3), async {
        loop {
            let list = expect(s.public("GET", path), 200)
                .await
                .text()
                .await
                .unwrap();
            if list.matches("#EXTINF:").count() >= 3 {
                return list;
            }
            sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .unwrap();
    assert!(!list.contains("#EXT-X-DISCONTINUITY\n"), "{list}");
    assert_eq!(m.hits.lock().unwrap()["/jitter"], 1);
    expect(
        s.req(
            "POST",
            &format!(
                "/LiveStreams/Close?LiveStreamId={}",
                info["PlaySessionId"].as_str().unwrap()
            ),
        ),
        204,
    )
    .await;
    unused(&s).await;
}

#[tokio::test]
async fn recently_evicted_hls_segment_remains_fetchable_after_leaving_playlist() {
    let (s, _) = site(1).await;
    let info = value(tune(&s, "paced")).await;
    let path = info["MediaSources"][0]["Path"].as_str().unwrap();
    let first = expect(s.public("GET", path), 200)
        .await
        .text()
        .await
        .unwrap();
    let seg0 = first
        .lines()
        .find(|l| l.starts_with('/'))
        .unwrap()
        .to_owned();
    assert!(seg0.contains("/segments/0.ts?"));
    // Wait until segment 0 has just aged out of the playlist window.
    timeout(Duration::from_secs(3), async {
        loop {
            let list = expect(s.public("GET", path), 200)
                .await
                .text()
                .await
                .unwrap();
            if !list.contains("/segments/0.ts?") {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    // A clock probe reuses this native lease, without a second tune.
    let probe = expect(s.public("HEAD", &format!("{path}&LiveSync=1")), 200).await;
    assert!(
        probe.headers()["x-corrosion-playout-ms"]
            .to_str()
            .unwrap()
            .parse::<i64>()
            .is_ok()
    );
    // Segment 0 is still fetchable from the retention tail, preventing race-condition 404s.
    let bytes = expect(s.public("GET", &seg0), 200)
        .await
        .bytes()
        .await
        .unwrap();
    assert_eq!(bytes[0], 0x47);
}

#[tokio::test]
async fn graceful_shutdown_closes_live_direct_stream_promptly() {
    let m = Arc::new(Mock::default());
    let up = serve(Router::new().fallback(upstream).with_state(m.clone())).await;
    *m.base.lock().unwrap() = up.clone();

    let dir = tempfile::tempdir().unwrap();
    let api_key = id();
    let cfg: Config = serde_json::from_value(json!({
        "movies": [],
        "shows": [],
        "state": dir.path().join("state.json"),
        "api_key": api_key,
        "tuner": {
            "playlists": [format!("{up}/list")],
            "guides": [],
            "slots": 1,
            "user_agent": "Test Tuner",
            "deadline_ms": 1500,
            "idle_ms": 5000,
        }
    }))
    .unwrap();
    let app = Server::new(cfg);
    app.live.refresh().await.unwrap();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(crate::serve(
        app.clone(),
        listener,
        async move {
            let _ = stop_rx.await;
        },
        Duration::from_secs(5),
    ));

    let http = Client::builder().no_proxy().build().unwrap();
    let auth_header = format!(
        "MediaBrowser Client=\"Roku\", Device=\"Roku\", Version=\"1.2\", Token=\"{api_key}\""
    );
    let list: V = http
        .get(format!("{base}/LiveTv/Channels"))
        .header("authorization", &auth_header)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ch = list["Items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["Name"] == "paced")
        .unwrap()["Id"]
        .as_str()
        .unwrap()
        .to_owned();

    let mut res = http
        .get(format!("{base}/Videos/{ch}/stream.ts"))
        .header("authorization", &auth_header)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let first = res.chunk().await.unwrap().unwrap();
    assert_eq!(first[0], 0x47);
    assert_eq!(app.live.sessions().len(), 1);

    let started = Instant::now();
    let _ = stop_tx.send(());
    timeout(Duration::from_secs(2), server)
        .await
        .unwrap()
        .unwrap();
    // Shutdown closes the live lease immediately instead of waiting for the 5 s drain timeout.
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(app.live.sessions().is_empty());
    // The direct stream body ends cleanly without hanging.
    timeout(Duration::from_secs(1), async {
        while let Ok(Some(_)) = res.chunk().await {}
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn live_only_jellyfin_discovery_and_200_uncapped_channels() {
    let m = Arc::new(Mock::default());
    let base = serve(Router::new().fallback(upstream).with_state(m.clone())).await;
    *m.base.lock().unwrap() = base.clone();
    let s=Site::new(json!({"movies":[],"shows":[],"tuner":{"playlists":[format!("{base}/scale")],"idle_ms":30000,"deadline_ms":15000}})).await;
    s.app.live.refresh().await.unwrap();
    assert_eq!(s.get("/Users/Me").await["Policy"]["LiveOnly"], true);
    let views = s.get("/UserViews").await;
    assert_eq!(views["TotalRecordCount"], 1);
    assert_eq!(views["Items"][0]["CollectionType"], "livetv");
    let folder = views["Items"][0]["Id"].as_str().unwrap();
    assert_eq!(s.get("/Users/admin/Views").await, views);
    assert_eq!(
        s.get(&format!("/Items?ParentId={folder}")).await["TotalRecordCount"],
        200
    );
    let leases = futures_util::stream::iter(0..200)
        .map(|i| value(tune(&s, &i.to_string())))
        .buffer_unordered(16)
        .collect::<Vec<_>>()
        .await;
    let status = s.get("/LiveTv/Status").await;
    assert_eq!(status["Used"], 200);
    assert_eq!(status["Limit"], 0);
    assert_eq!(m.hits.lock().unwrap()["/feed"], 200);
    // The TS segmenter repeats PAT/PMT at cuts. Compare every video packet
    // (PID 256 in blue.ts) byte-for-byte, excluding those transport tables.
    fn video(bytes: &[u8]) -> Vec<[u8; 188]> {
        let (packets, tail) = bytes.as_chunks::<188>();
        assert!(tail.is_empty());
        packets
            .iter()
            .filter(|p| p[0] == 0x47 && (p[1] & 31) == 1 && p[2] == 0)
            .copied()
            .collect()
    }
    let expected = video(&media());
    assert_eq!(expected.len(), 16);
    for lease in leases {
        let path = lease["MediaSources"][0]["Path"].as_str().unwrap();
        let manifest = expect(s.req("GET", path), 200).await.text().await.unwrap();
        let segment = manifest.lines().find(|l| l.starts_with('/')).unwrap();
        let bytes = expect(s.req("GET", segment), 200)
            .await
            .bytes()
            .await
            .unwrap();
        assert!(video(&bytes) == expected);
    }
}
#[tokio::test]
async fn independent_playlist_limits_and_last_good_refresh() {
    let (s,_)=site_with(0,|base,_|json!({"playlists":[format!("{base}/scale"),format!("{base}/second")],"playlist_slots":[1,1],"guides":[],"idle_ms":8000,"deadline_ms":5000})).await;
    s.app.live.refresh().await.unwrap();
    assert!(s.app.live.refresh().await.is_err());
    let channels = s.get("/LiveTv/Channels").await;
    let find = |name: &str| {
        channels["Items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["Name"] == name)
            .unwrap()["Id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let second = find("/second-0-1");
    assert_ne!(find("/scale-0-2"), second);
    value(tune(&s, "0")).await;
    value(tune(&s, "0")).await;
    value(s.req("POST", &format!("/Items/{second}/PlaybackInfo"))).await;
    expect(tune(&s, "1"), 429).await;
    let status = s.get("/LiveTv/Status").await;
    assert_eq!(
        status["Playlists"],
        json!([{"Used":1,"Limit":1},{"Used":1,"Limit":1}])
    );
    assert_eq!(status["Viewers"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn live_permission_revocation_closes_existing_streams() {
    let (s, _) = site(1).await;
    let token = device(&s).await;
    let req = |method: &str, path: &str| s.public(method, path).header("x-emby-token", &token);
    let me = value(req("GET", "/Users/Me")).await;
    assert_eq!(me["Policy"]["LiveOnly"], false);
    let channel = &hash("loop")[..32];
    value(req("POST", &format!("/Items/{channel}/PlaybackInfo"))).await;
    s.post(
        "/account/users",
        json!({"Username":"viewer","EnableLiveTvAccess":false}),
    )
    .await;
    unused(&s).await;
    expect(req("GET", "/LiveTv/Channels"), 403).await;
    expect(req("POST", &format!("/Items/{channel}/PlaybackInfo")), 403).await;
    s.post(
        "/account/users",
        json!({"Username":"viewer","EnableLiveTvAccess":true}),
    )
    .await;
    expect(req("GET", "/LiveTv/Channels"), 200).await;
}

#[test]
fn playlist_limits_must_match_source_count() {
    assert!(parse_config(br#"{"tuner":{"playlists":[],"playlist_slots":[1]}}"#).is_err());
}

#[tokio::test]
async fn user_device_sessions_stay_within_per_owner_cap_without_global_slot_limit() {
    for tuner_cfg in [
        // Live-only / uncapped global slots (slots == 0)
        |base: &str| {
            json!({
                "movies": [],
                "shows": [],
                "tuner": {
                    "playlists": [format!("{base}/scale")],
                    "idle_ms": 30000,
                    "deadline_ms": 5000
                }
            })
        },
        // Per-playlist slot limits without a global slot limit
        |base: &str| {
            json!({
                "tuner": {
                    "slots": 0,
                    "playlists": [format!("{base}/scale")],
                    "playlist_slots": [6],
                    "guides": [],
                    "idle_ms": 30000,
                    "deadline_ms": 5000
                }
            })
        },
    ] {
        let m = Arc::new(Mock::default());
        let base = serve(Router::new().fallback(upstream).with_state(m.clone())).await;
        *m.base.lock().unwrap() = base.clone();
        let s = Site::new(tuner_cfg(&base)).await;
        s.app.live.refresh().await.unwrap();
        let token = device(&s).await;
        for i in 0..4 {
            let k = &hash(&i.to_string())[..32];
            value(
                s.public("POST", &format!("/Items/{k}/PlaybackInfo"))
                    .header("x-emby-token", &token),
            )
            .await;
        }
        let status = s.get("/LiveTv/Status").await;
        assert!(
            status["Viewers"].as_array().unwrap().len() <= 2,
            "regular device owner must stay within per-owner lease cap: {status}"
        );
        assert!(status["Used"].as_u64().unwrap() <= 2);
    }
}

#[tokio::test]
async fn programs_channel_ids_filter_handles_large_lists() {
    let (s, _) = site(1).await;
    let first = hash("ts")[..32].to_owned();
    let mut ids: Vec<String> = (0..300).map(|i| format!("{i:032x}")).collect();
    ids[0] = first.clone();
    let q = ids.join(",");
    let res = s.get(&format!("/LiveTv/Programs?ChannelIds={q}")).await;
    assert!(res["Items"].is_array());
    for item in res["Items"].as_array().unwrap() {
        assert_eq!(item["ChannelId"], first);
    }
}
