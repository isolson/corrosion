use super::*;
use std::io::Write;
use std::path::Path;

// Matroska element with an 8-byte size.
fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    let size = (body.len() as u64 | 1 << 56).to_be_bytes();
    [id, &size[..], body].concat()
}
fn block(track: u8, rel: i16, payload: &[u8]) -> Vec<u8> {
    [&[0x80 | track][..], &rel.to_be_bytes(), &[0x80], payload].concat()
}
fn group(track: u8, rel: i16, payload: &[u8], ms: u16) -> Vec<u8> {
    el(
        &[0xA0],
        &[
            el(&[0xA1], &block(track, rel, payload)),
            el(&[0x9B], &ms.to_be_bytes()),
        ]
        .concat(),
    )
}
fn zlib(data: &[u8]) -> Vec<u8> {
    let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
    z.write_all(data).unwrap();
    z.finish().unwrap()
}
// Streams: 0 video, 1 SubRip (French, forced), 2 zlib ASS, 3 PGS,
// 4 header-stripped SubRip with no language, 5 encrypted SubRip.
// The second cluster has an unknown size and a block before its timestamp.
fn mkv(first: &str) -> Vec<u8> {
    let track = |n: u8, kind: u8, codec: &str, extra: &[Vec<u8>]| {
        let head = [
            el(&[0xD7], &[n]),
            el(&[0x83], &[kind]),
            el(&[0x86], codec.as_bytes()),
        ];
        el(&[0xAE], &[&head[..], extra].concat().concat())
    };
    let encoding = |body: Vec<u8>| el(&[0x6D, 0x80], &el(&[0x62, 0x40], &body));
    let tracks = [
        track(
            1,
            1,
            "V_VP9",
            &[el(
                &[0xE0],
                &[el(&[0xB0], &[64]), el(&[0xBA], &[36])].concat(),
            )],
        ),
        track(
            2,
            0x11,
            "S_TEXT/UTF8",
            &[
                el(&[0x22, 0xB5, 0x9C], b"fre"),
                el(&[0x53, 0x6E], b"French SDH"),
                el(&[0x88], &[0]),
                el(&[0x55, 0xAA], &[1]),
            ],
        ),
        track(
            3,
            0x11,
            "S_TEXT/ASS",
            &[
                el(&[0x22, 0xB5, 0x9C], b"jpn"),
                encoding(el(&[0x50, 0x34], &el(&[0x42, 0x54], &[0]))),
            ],
        ),
        track(4, 0x11, "S_HDMV/PGS", &[el(&[0x22, 0xB5, 0x9C], b"eng")]),
        track(
            5,
            0x11,
            "S_TEXT/UTF8",
            &[encoding(el(
                &[0x50, 0x34],
                &[el(&[0x42, 0x54], &[3]), el(&[0x42, 0x55], b"Strip")].concat(),
            ))],
        ),
        track(
            6,
            0x11,
            "S_TEXT/UTF8",
            &[encoding(
                [el(&[0x50, 0x33], &[1]), el(&[0x50, 0x35], &[])].concat(),
            )],
        ),
    ]
    .concat();
    let cluster = [
        el(&[0xE7], &[0]),
        el(&[0xA3], &block(1, 0, &[0x55; 4096])),
        group(2, 500, first.as_bytes(), 1000),
        group(
            3,
            1000,
            &zlib(b"0,0,Default,,0,0,0,,{\\i1}Hi{\\i0}, there\\NNext{\\p1}m 0 0 l 9 9"),
            1500,
        ),
        el(&[0xA3], &block(4, 1000, &[0x16; 64])),
        group(5, 2000, b" me", 500),
        group(6, 2000, b"secret", 500),
    ]
    .concat();
    // Unknown size, so the cluster runs to the end of the segment.
    let open = [
        &[
            0x1F, 0x43, 0xB6, 0x75, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        ][..],
        &el(&[0xE7], &10_000u16.to_be_bytes()),
        &el(&[0xA3], &block(2, -500, b"Second\r\n\r\nline <b>bold</b>")),
    ]
    .concat();
    let segment = [
        el(
            &[0x15, 0x49, 0xA9, 0x66],
            &el(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()),
        ),
        el(&[0x16, 0x54, 0xAE, 0x6B], &tracks),
        el(&[0x1F, 0x43, 0xB6, 0x75], &cluster),
        open,
    ]
    .concat();
    [
        el(&[0x1A, 0x45, 0xDF, 0xA3], &[]),
        el(&[0x18, 0x53, 0x80, 0x67], &segment),
    ]
    .concat()
}
fn mp4() -> Vec<u8> {
    mp4_with(lang("spa"), false)
}
fn lang(code: &str) -> u16 {
    code.bytes().fold(0, |n, c| n << 5 | u16::from(c - 0x60))
}
// Streams: 0 H.264 video, 1 tx3g text behind a 500 ms empty edit. With
// `last`, the text track's mdhd is the final box of the file.
fn mp4_with(language: u16, last: bool) -> Vec<u8> {
    let atom = |kind: &[u8], body: &[u8]| {
        [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
    };
    let full =
        |kind: &[u8], flags: u8, body: &[u8]| atom(kind, &[&[0, 0, 0, flags][..], body].concat());
    let u32s = |v: &[u32]| v.iter().flat_map(|n| n.to_be_bytes()).collect::<Vec<_>>();
    let tx3g = |text: &[u8]| [&(text.len() as u16).to_be_bytes()[..], text].concat();
    let samples = [
        tx3g("Hola & adiós".as_bytes()),
        tx3g(b""),
        tx3g(&[0xFE, 0xFF, 0, b'F', 0, b'i', 0, b'n']),
    ];
    let ftyp = atom(b"ftyp", b"isom\0\0\0\0");
    let mdat = atom(b"mdat", &samples.concat());
    let data = ftyp.len() as u32 + 8;
    let mdhd = |l: u16| {
        full(
            b"mdhd",
            0,
            &[
                u32s(&[0, 0, 1000, 4000]),
                l.to_be_bytes().to_vec(),
                vec![0, 0],
            ]
            .concat(),
        )
    };
    let hdlr = |kind: &[u8]| full(b"hdlr", 0, &[&[0; 4][..], kind, &[0; 13]].concat());
    let stsd = |entry: Vec<u8>| full(b"stsd", 0, &[u32s(&[1]), entry].concat());
    let mut avc1 = vec![0; 78];
    avc1[24..28].copy_from_slice(&[0, 160, 0, 90]);
    let video = atom(
        b"trak",
        &[
            full(b"tkhd", 1, &[0; 80]),
            atom(
                b"mdia",
                &[
                    mdhd(lang("und")),
                    hdlr(b"vide"),
                    atom(b"minf", &atom(b"stbl", &stsd(atom(b"avc1", &avc1)))),
                ]
                .concat(),
            ),
        ]
        .concat(),
    );
    let sizes = samples.iter().map(|s| s.len() as u32).collect::<Vec<_>>();
    let stbl = [
        stsd(atom(b"tx3g", &[0; 38])),
        full(b"stts", 0, &u32s(&[2, 2, 1000, 1, 1500])),
        full(b"stsc", 0, &u32s(&[1, 1, 3, 1])),
        full(b"stsz", 0, &u32s(&[&[0, 3][..], &sizes].concat())),
        full(b"stco", 0, &u32s(&[1, data])),
    ]
    .concat();
    let elst = full(
        b"elst",
        0,
        &u32s(&[2, 500, u32::MAX, 1 << 16, 3500, 0, 1 << 16]),
    );
    let mut mdia = vec![hdlr(b"sbtl"), atom(b"minf", &atom(b"stbl", &stbl))];
    mdia.insert(if last { 2 } else { 0 }, mdhd(language));
    let text = atom(
        b"trak",
        &[
            full(b"tkhd", 1, &[0; 80]),
            atom(b"edts", &elst),
            atom(b"mdia", &mdia.concat()),
        ]
        .concat(),
    );
    let mvhd = full(
        b"mvhd",
        0,
        &[u32s(&[0, 0, 1000, 4000]), vec![0; 80]].concat(),
    );
    let moov = atom(b"moov", &[mvhd, video, text].concat());
    [ftyp, mdat, moov].concat()
}
const SRT: &str = "WEBVTT\n\n00:00:00.500 --> 00:00:01.500\n<i>Bonjour</i> &amp; salut\n\n00:00:09.500 --> 00:00:14.500\nSecond\nline <b>bold</b>\n";

fn movies(s: &Site) -> PathBuf {
    s.app.cfg.movies[0].clone()
}
async fn item(s: &Site, name: &str) -> V {
    s.get(&format!("/Items?searchTerm={name}")).await["Items"][0].clone()
}
async fn setup() -> Site {
    let s = Site::new(json!({})).await;
    let dir = movies(&s);
    fs::write(
        dir.join("embedded.mkv"),
        mkv("<i>Bonjour</i> & <font color=\"red\">salut</font>"),
    )
    .unwrap();
    fs::write(dir.join("timed.mp4"), mp4()).unwrap();
    s.app.scan_now();
    s
}
async fn get(s: &Site, url: &V) -> String {
    let res = expect(s.req("GET", url.as_str().unwrap()), 200).await;
    assert_eq!(res.headers()["content-type"], "text/vtt; charset=utf-8");
    res.text().await.unwrap()
}
fn passes(s: &Site) -> usize {
    s.app.subs.passes.load(std::sync::atomic::Ordering::SeqCst)
}
fn listing(dir: &Path) -> Vec<String> {
    let mut names = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    names.sort();
    names
}

#[tokio::test]
async fn embedded_text_subtitles_carry_a_delivery_url_and_container_flags() {
    let s = setup().await;
    let film = item(&s, "embedded").await;
    let k = film["Id"].as_str().unwrap();
    let streams = film["MediaStreams"].as_array().unwrap();
    assert_eq!(
        film["MediaSources"][0]["MediaStreams"],
        film["MediaStreams"]
    );
    let url = |i: usize| json!(format!("/Videos/{k}/{k}/Subtitles/{i}/Stream.vtt"));
    let srt = &streams[1];
    for (field, want) in [
        ("Type", json!("Subtitle")),
        ("Index", json!(1)),
        ("Codec", json!("subrip")),
        ("Language", json!("fre")),
        ("Title", json!("French SDH")),
        ("DisplayTitle", json!("French SDH - Forced - SUBRIP")),
        ("IsDefault", json!(false)),
        ("IsForced", json!(true)),
        ("IsExternal", json!(false)),
        ("IsTextSubtitleStream", json!(true)),
        ("DeliveryMethod", json!("External")),
        ("DeliveryUrl", url(1)),
    ] {
        assert_eq!(srt[field], want, "{field}");
    }
    // Zlib and header stripping are undone. Matroska defaults apply.
    for (i, codec, lang) in [(2, "ass", "jpn"), (4, "subrip", "eng")] {
        assert_eq!(streams[i]["Codec"], codec);
        assert_eq!(streams[i]["Language"], lang);
        assert_eq!(streams[i]["IsDefault"], true);
        assert_eq!(streams[i]["IsForced"], false);
        assert_eq!(streams[i]["DeliveryUrl"], url(i));
    }
    // Image and encrypted subtitles are listed but not deliverable.
    for i in [3, 5] {
        let s = &streams[i];
        assert_eq!(
            (&s["Type"], &s["IsExternal"]),
            (&json!("Subtitle"), &json!(false))
        );
        assert_eq!(s["IsTextSubtitleStream"], false, "{i}");
        assert!(
            s.get("DeliveryUrl").is_none() && s.get("DeliveryMethod").is_none(),
            "{i}"
        );
    }
    assert_eq!(streams[3]["Codec"], "pgssub");
    // Video and audio streams gain no subtitle fields.
    assert!(streams[0].get("DeliveryUrl").is_none() && streams[0].get("Language").is_none());

    let clip = item(&s, "timed").await;
    let k = clip["Id"].as_str().unwrap();
    let text = &clip["MediaStreams"][1];
    assert_eq!(clip["MediaStreams"][0]["Codec"], "h264");
    for (field, want) in [
        ("Codec", json!("mov_text")),
        ("Language", json!("spa")),
        ("DisplayTitle", json!("spa - MOV_TEXT")),
        ("IsDefault", json!(true)),
        ("IsForced", json!(false)),
        ("IsExternal", json!(false)),
        ("DeliveryMethod", json!("External")),
        (
            "DeliveryUrl",
            json!(format!("/Videos/{k}/{k}/Subtitles/1/Stream.vtt")),
        ),
    ] {
        assert_eq!(text[field], want, "{field}");
    }
}

#[tokio::test]
async fn embedded_text_subtitles_convert_to_webvtt() {
    let s = setup().await;
    let film = item(&s, "embedded").await;
    let streams = &film["MediaStreams"];
    assert_eq!(get(&s, &streams[1]["DeliveryUrl"]).await, SRT);
    // ASS overrides become tags; drawings are dropped.
    assert_eq!(
        get(&s, &streams[2]["DeliveryUrl"]).await,
        "WEBVTT\n\n00:00:01.000 --> 00:00:02.500\n<i>Hi</i>, there\nNext\n"
    );
    assert_eq!(
        get(&s, &streams[4]["DeliveryUrl"]).await,
        "WEBVTT\n\n00:00:02.000 --> 00:00:02.500\nStrip me\n"
    );
    // The edit list delays the track; the empty sample is a gap.
    let clip = item(&s, "timed").await;
    assert_eq!(
        get(&s, &clip["MediaStreams"][1]["DeliveryUrl"]).await,
        "WEBVTT\n\n00:00:00.500 --> 00:00:01.500\nHola &amp; adiós\n\n00:00:02.500 --> 00:00:04.000\nFin\n"
    );
    // Any extension gets WebVTT for an embedded stream.
    let k = film["Id"].as_str().unwrap();
    let srt = format!("/Videos/{k}/{k}/Subtitles/1/0/Stream.srt");
    assert_eq!(
        expect(s.req("GET", &srt), 200).await.text().await.unwrap(),
        SRT
    );
    // The query-string token works as for other routes.
    let token = format!(
        "/Videos/{k}/{k}/Subtitles/1/Stream.vtt?api_key={}",
        s.app.cfg.api_key
    );
    assert_eq!(
        expect(s.public("GET", &token), 200)
            .await
            .text()
            .await
            .unwrap(),
        SRT
    );
    expect(
        s.public("GET", &format!("/Videos/{k}/{k}/Subtitles/1/Stream.vtt")),
        401,
    )
    .await;
}

#[tokio::test]
async fn image_and_unknown_subtitle_streams_are_not_found() {
    let s = setup().await;
    let k = item(&s, "embedded").await["Id"]
        .as_str()
        .unwrap()
        .to_owned();
    for i in ["0", "3", "5", "6", "99"] {
        expect(
            s.req("GET", &format!("/Videos/{k}/{k}/Subtitles/{i}/Stream.vtt")),
            404,
        )
        .await;
    }
    expect(
        s.req("GET", &format!("/Videos/{k}/{k}/Subtitles/x/Stream.vtt")),
        400,
    )
    .await;
    // Nothing was read for a request without a DeliveryUrl.
    assert_eq!(passes(&s), 0);
}

#[tokio::test]
async fn one_pass_caches_every_text_stream_outside_the_media_folder() {
    let s = setup().await;
    let dir = movies(&s);
    let before = listing(&dir);
    let film = item(&s, "embedded").await;
    let urls = [1, 2, 4].map(|i| {
        film["MediaStreams"][i]["DeliveryUrl"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    // Concurrent requests for one file share a single pass.
    let texts = futures_util::future::join_all(
        urls.iter()
            .map(|u| async { expect(s.req("GET", u), 200).await.text().await.unwrap() }),
    )
    .await;
    assert_eq!(texts[0], SRT);
    assert_eq!(passes(&s), 1);
    for u in &urls {
        expect(s.req("GET", u), 200).await;
    }
    assert_eq!(passes(&s), 1);
    // Media folders are untouched; results live under the state directory.
    assert_eq!(listing(&dir), before);
    let cache = library::subtitle_dir(&s.app.cfg.state);
    let cached = listing(&cache);
    assert_eq!(cached.len(), 3, "{cached:?}");
    assert!(cached.iter().all(|n| n.ends_with(".vtt")));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        fs::metadata(&cache).unwrap().permissions().mode() & 0o777,
        0o700
    );

    // A restarted server reads the disk cache without a pass.
    let cfg = json!({
        "movies": s.app.cfg.movies, "shows": s.app.cfg.shows,
        "state": s.app.cfg.state, "api_key": s.app.cfg.api_key,
    });
    let again = Server::new(serde_json::from_value(cfg).unwrap());
    let base = serve(again.clone().router()).await;
    let body = s
        .http
        .get(format!("{base}{}", urls[0]))
        .header("x-emby-token", &s.app.cfg.api_key)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(body, SRT);
    assert_eq!(
        again.subs.passes.load(std::sync::atomic::Ordering::SeqCst),
        0
    );

    // A replaced file is a new version and is read again.
    fs::write(dir.join("embedded.mkv"), mkv("Changed")).unwrap();
    let text = expect(s.req("GET", &urls[0]), 200)
        .await
        .text()
        .await
        .unwrap();
    assert!(text.contains("\nChanged\n"), "{text}");
    assert_eq!(passes(&s), 2);
}

#[tokio::test]
async fn extraction_passes_are_bounded() {
    use std::sync::atomic::Ordering::SeqCst;
    let s = Site::new(json!({})).await;
    let dir = movies(&s);
    let names = ["alpha", "bravo", "charlie", "delta"];
    for n in names {
        fs::write(dir.join(format!("{n}.mkv")), mkv(n)).unwrap();
    }
    s.app.scan_now();
    let mut urls = vec![];
    for n in names {
        let it = item(&s, n).await;
        urls.push(
            it["MediaStreams"][1]["DeliveryUrl"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
    }
    let gate = s.app.subs.gate.clone().lock_owned().await;
    let total = s.app.subs.free();
    assert!(total < names.len());
    let requests = futures_util::future::join_all(urls.iter().map(|u| s.req("GET", u).send()));
    let watch = async {
        while s.app.subs.passes.load(SeqCst) < total {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        // Every permit is taken; the other files wait.
        assert_eq!(s.app.subs.passes.load(SeqCst), total);
        assert_eq!(s.app.subs.free(), 0);
        drop(gate);
    };
    let (replies, ()) = tokio::join!(requests, watch);
    for (r, n) in replies.into_iter().zip(names) {
        let text = r.unwrap().text().await.unwrap();
        assert!(
            text.ends_with(&format!(
                "\n{n}\n\n00:00:09.500 --> 00:00:14.500\nSecond\nline <b>bold</b>\n"
            )),
            "{text}"
        );
    }
    assert_eq!(s.app.subs.passes.load(SeqCst), names.len());
    assert_eq!(s.app.subs.free(), total);
}

// An index saved before probes were versioned keeps serving at start, and the
// next scan probes again so embedded tracks gain their delivery fields.
#[tokio::test]
async fn an_older_index_serves_at_once_and_the_scan_adds_delivery_urls() {
    let s = setup().await;
    let path = library::cache_path(&s.app.cfg.state);
    let mut saved: V = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    // Older probes and items lack every field this change adds.
    let strip = |streams: &mut V| {
        for s in streams.as_array_mut().into_iter().flatten() {
            if let Some(extra) = s.get_mut("extra").and_then(V::as_object_mut)
                && extra.get("is_external") == Some(&json!(false))
            {
                extra.remove("is_external");
                extra.remove("is_text_subtitle");
            }
        }
    };
    for probe in saved["probes"].as_object_mut().unwrap().values_mut() {
        probe.as_object_mut().unwrap().remove("version");
        strip(&mut probe["streams"]);
    }
    for item in saved["items"].as_array_mut().unwrap() {
        if let Some(media) = item.get_mut("media").and_then(V::as_object_mut)
            && let Some(streams) = media.get_mut("streams")
        {
            strip(streams);
        }
    }
    fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let cfg = json!({
        "movies": s.app.cfg.movies, "shows": s.app.cfg.shows,
        "state": s.app.cfg.state, "api_key": s.app.cfg.api_key,
    });
    let again = Server::new(serde_json::from_value(cfg).unwrap());
    let base = serve(again.clone().router()).await;
    let film = || async {
        let url = format!("{base}/Items?searchTerm=embedded");
        let res = s.http.get(url).header("x-emby-token", &s.app.cfg.api_key);
        res.send().await.unwrap().json::<V>().await.unwrap()["Items"][0]["MediaStreams"][1].clone()
    };
    let before = film().await;
    assert_eq!(before["Codec"], "subrip");
    assert!(before.get("DeliveryUrl").is_none());
    again.scan_now();
    assert!(film().await["DeliveryUrl"].is_string());
}

// A trailing mdhd is read within its box. Unspecified and Macintosh codes
// become "und" or "eng", never control characters.
#[test]
fn mp4_language_codes_and_a_trailing_mdhd() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.mp4");
    for (code, want) in [
        (lang("spa"), "spa"),
        (0x7FFF, "und"),
        (0, "eng"),
        (0x0123, "und"),
        (lang("und"), "und"),
    ] {
        let data = mp4_with(code, true);
        assert!(data.ends_with(&[(code >> 8) as u8, code as u8, 0, 0]));
        fs::write(&path, &data).unwrap();
        let f = fs::File::open(&path).unwrap();
        let streams = container::mp4(&f, data.len() as u64).unwrap().streams;
        assert_eq!(streams[1]["Language"], want, "{code:#x}");
        assert_eq!(streams[1]["IsTextSubtitleStream"], true);
        let tracks = subtitle::extract(&f, data.len() as u64, false).unwrap();
        assert_eq!(tracks.len(), 1);
        assert!(tracks[0].1.contains("\nFin\n"));
    }
}

#[tokio::test]
async fn a_parental_cap_hides_embedded_subtitles() {
    let s = setup().await;
    let film = item(&s, "embedded").await;
    let url = film["MediaStreams"][1]["DeliveryUrl"].as_str().unwrap();
    let token = super::clients::capped(&s, "Kid", 10).await;
    expect(s.public("GET", url).header("x-emby-token", token), 404).await;
    assert_eq!(passes(&s), 0);
}

// Non-AV Matroska tracks (such as Metadata) stay in MediaStreams so subtitle
// delivery indices keep matching the container's real track order.
#[tokio::test]
async fn matroska_metadata_track_preserves_embedded_subtitle_indices() {
    let track = |n: u8, kind: u8, codec: &str, extra: &[Vec<u8>]| {
        let head = [
            el(&[0xD7], &[n]),
            el(&[0x83], &[kind]),
            el(&[0x86], codec.as_bytes()),
        ];
        el(&[0xAE], &[&head[..], extra].concat().concat())
    };
    let tracks = [
        track(
            1,
            1,
            "V_VP9",
            &[el(
                &[0xE0],
                &[el(&[0xB0], &[64]), el(&[0xBA], &[36])].concat(),
            )],
        ),
        track(2, 0x21, "M_CUSTOM", &[]),
        track(3, 0x11, "S_TEXT/UTF8", &[el(&[0x22, 0xB5, 0x9C], b"eng")]),
        track(4, 0x11, "S_TEXT/UTF8", &[el(&[0x22, 0xB5, 0x9C], b"fre")]),
    ]
    .concat();
    let cluster = [
        el(&[0xE7], &[0]),
        el(&[0xA3], &block(1, 0, &[0x55; 64])),
        group(3, 500, b"English line", 1000),
        group(4, 500, b"Ligne francaise", 1000),
    ]
    .concat();
    let segment = [
        el(
            &[0x15, 0x49, 0xA9, 0x66],
            &el(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()),
        ),
        el(&[0x16, 0x54, 0xAE, 0x6B], &tracks),
        el(&[0x1F, 0x43, 0xB6, 0x75], &cluster),
    ]
    .concat();
    let bytes = [
        el(&[0x1A, 0x45, 0xDF, 0xA3], &[]),
        el(&[0x18, 0x53, 0x80, 0x67], &segment),
    ]
    .concat();

    let s = Site::new(json!({})).await;
    fs::write(s._dir.path().join("Movies/meta-tracks.mkv"), bytes).unwrap();
    s.app.scan_now();
    let film = item(&s, "meta-tracks").await;
    let streams = film["MediaStreams"].as_array().unwrap();
    assert_eq!(streams.len(), 4);
    assert_eq!(streams[1]["Type"], "Metadata");
    assert_eq!(streams[2]["Index"], 2);
    assert_eq!(streams[2]["Language"], "eng");
    assert_eq!(streams[3]["Index"], 3);
    assert_eq!(streams[3]["Language"], "fre");
    let eng = get(&s, &streams[2]["DeliveryUrl"]).await;
    let fre = get(&s, &streams[3]["DeliveryUrl"]).await;
    assert!(eng.contains("English line"), "{eng}");
    assert!(fre.contains("Ligne francaise"), "{fre}");
}
