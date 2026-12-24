use super::*;
// Replace the film's streams with H.264 video, E-AC-3 5.1 and AAC stereo in MP4.
async fn dual_audio(audio: V) -> (Site, String) {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let mut items = s.app.items.read().unwrap().to_vec();
    for it in items.iter_mut().filter(|it| it.key == k) {
        let mut streams =
            vec![json!({"Type":"Video","Index":0,"Codec":"h264","Width":1920,"Height":1080})];
        streams.extend(audio.as_array().unwrap().iter().cloned());
        it.set_test_media("mp4", &streams);
    }
    *s.app.items.write().unwrap() = Arc::new(library::Catalog::new(items));
    (s, format!("/Items/{k}/PlaybackInfo"))
}
fn profile(audio: &str) -> V {
    json!({"DeviceProfile":{"DirectPlayProfiles":[
        {"Type":"Video","Container":"mp4,m4v,mov","VideoCodec":"h264,hevc","AudioCodec":audio}
    ]}})
}
#[tokio::test]
async fn first_playable_audio_track_is_chosen_unless_one_is_requested() {
    let (s, path) = dual_audio(json!([
        {"Type":"Audio","Index":1,"Codec":"eac3","Channels":6},
        {"Type":"Audio","Index":2,"Codec":"aac","Channels":2}
    ]))
    .await;
    let incompatible = json!({"ErrorCode":"NoCompatibleStream","MediaSources":[]});
    for (q, body, want) in [
        // Apple TV and unconstrained clients keep track 0.
        ("", profile("eac3,ac3,aac"), json!(1)),
        ("", json!({}), json!(1)),
        ("?AudioStreamIndex=-1", json!({}), json!(1)),
        // A browser that cannot play E-AC-3 gets the AAC track.
        ("", profile("aac,mp3,opus"), json!(2)),
        ("?AudioCodec=aac,mp3", json!({}), json!(2)),
        ("?MaxAudioChannels=2", json!({}), json!(2)),
        ("?AudioStreamIndex=2", profile("aac"), json!(2)),
        // A requested track must fit by itself.
        ("?AudioStreamIndex=1", profile("aac"), V::Null),
        (
            "",
            json!({"AudioStreamIndex":1,"DeviceProfile":profile("aac")["DeviceProfile"]}),
            V::Null,
        ),
        ("?AudioStreamIndex=9", json!({}), V::Null),
        ("?AudioStreamIndex=x", json!({}), V::Null),
        // No track fits.
        ("", profile("opus"), V::Null),
        ("?MaxAudioChannels=1", json!({}), V::Null),
        ("?MaxAudioChannels=x", json!({}), V::Null),
        ("?AudioCodec=aac", profile("eac3"), V::Null),
    ] {
        let got = s.post(&format!("{path}{q}"), body).await;
        if want.is_null() {
            assert_eq!(got, incompatible, "{q}");
        } else {
            assert_eq!(
                got["MediaSources"][0]["DefaultAudioStreamIndex"], want,
                "{q}"
            );
        }
    }
}
#[tokio::test]
async fn silent_video_keeps_no_audio_track() {
    let (s, path) = dual_audio(json!([])).await;
    let got = s.post(&path, profile("aac")).await;
    assert_eq!(got["ErrorCode"], "NoCompatibleStream");
    let mut open = profile("");
    open["DeviceProfile"]["DirectPlayProfiles"][0]
        .as_object_mut()
        .unwrap()
        .remove("AudioCodec");
    for body in [json!({}), open] {
        let got = s.post(&format!("{path}?MaxAudioChannels=2"), body).await;
        assert!(got["MediaSources"][0]["DefaultAudioStreamIndex"].is_null());
        assert_eq!(
            got["MediaSources"][0]["Id"].as_str().map(str::len),
            Some(32)
        );
    }
}
#[tokio::test]
async fn eac3_only_mp4_plays_when_the_web_profile_lists_eac3() {
    // The web player profile: probed codecs plus an empty codec for silent video.
    let web = |audio: &str| {
        json!({"DeviceProfile":{"DirectPlayProfiles":[{"Type":"Video",
            "Container":"mp4,m4v,webm,mkv","VideoCodec":"h264,hevc","AudioCodec":audio}]}})
    };
    for channels in [6, 8] {
        let (s, path) =
            dual_audio(json!([{"Type":"Audio","Index":1,"Codec":"eac3","Channels":channels}]))
                .await;
        let got = s.post(&path, web("aac,mp3,ac3,eac3,")).await;
        assert_eq!(got["MediaSources"][0]["DefaultAudioStreamIndex"], 1);
        let got = s.post(&path, web("aac,mp3,ac3,")).await;
        assert_eq!(got["ErrorCode"], "NoCompatibleStream");
    }
}
// Replace the film's streams with Dolby Vision `range` HEVC video and E-AC-3 5.1 in MP4.
async fn dolby_vision(range: &str) -> (Site, String) {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let mut items = s.app.items.read().unwrap().to_vec();
    for it in items.iter_mut().filter(|it| it.key == k) {
        it.set_test_media(
            "mp4",
            &[
                json!({"Type":"Video","Index":0,"Codec":"hevc","CodecTag":"dvh1","Width":3840,"Height":1600,
                 "VideoRange":"HDR","VideoRangeType":range}),
                json!({"Type":"Audio","Index":1,"Codec":"eac3","Channels":6}),
            ],
        );
    }
    *s.app.items.write().unwrap() = Arc::new(library::Catalog::new(items));
    (s, format!("/Items/{k}/PlaybackInfo"))
}
#[tokio::test]
async fn dolby_vision_without_a_base_layer_needs_explicit_support() {
    let video = |codecs: &str| {
        json!({"DeviceProfile":{"DirectPlayProfiles":[{"Type":"Video",
            "Container":"mp4","VideoCodec":codecs,"AudioCodec":"aac,eac3,"}]}})
    };
    let mut dovi_condition = video("hevc");
    dovi_condition["DeviceProfile"]["CodecProfiles"] = json!([{"Type":"Video","Codec":"hevc",
        "Conditions":[{"Condition":"EqualsAny","Property":"VideoRangeType","Value":"SDR|HDR10|DOVI"}]}]);
    let apple = video("h264,hevc");
    for (range, q, body, plays) in [
        // A compatible base layer plays on any HEVC client.
        ("DOVIWithHDR10", "", apple.clone(), true),
        ("DOVIWithHDR10", "", video("h264,hevc,dvh1"), true),
        ("DOVIWithHDR10", "", video("h264"), false),
        // Profile 5 needs a Dolby Vision codec or a DOVI range condition.
        ("DOVI", "", apple.clone(), false),
        ("DOVI", "?VideoCodec=hevc", json!({}), false),
        ("DOVI", "", video("h264,hevc,dvh1"), true),
        ("DOVI", "", video("dvhe"), true),
        ("DOVI", "?VideoCodec=hevc,dvh1", json!({}), true),
        ("DOVI", "", dovi_condition, true),
        // An unconstrained client keeps direct play.
        ("DOVI", "", json!({}), true),
    ] {
        let (s, path) = dolby_vision(range).await;
        let got = s.post(&format!("{path}{q}"), body).await;
        assert_eq!(
            got["MediaSources"][0]["DefaultAudioStreamIndex"] == 1,
            plays,
            "{range} {q} {got}"
        );
    }
}
#[tokio::test]
async fn commentary_never_replaces_an_unplayable_film_track() {
    let (s, path) = dual_audio(json!([
        {"Type":"Audio","Index":1,"Codec":"dts","Channels":6},
        {"Type":"Audio","Index":2,"Codec":"ac3","Channels":2,"Title":"Commentary"},
        {"Type":"Audio","Index":3,"Codec":"aac","Channels":2,"IsCommentary":true}
    ]))
    .await;
    for (q, audio, want) in [
        ("", "aac,ac3", V::Null),
        ("", "aac,ac3,dts", json!(1)),
        // A person can still ask for commentary.
        ("?AudioStreamIndex=2", "aac,ac3", json!(2)),
    ] {
        let got = s.post(&format!("{path}{q}"), profile(audio)).await;
        if want.is_null() {
            assert_eq!(got["ErrorCode"], "NoCompatibleStream", "{q} {audio}");
        } else {
            assert_eq!(
                got["MediaSources"][0]["DefaultAudioStreamIndex"], want,
                "{q} {audio}"
            );
        }
    }
    // A film with only commentary tracks still plays.
    let (s, path) =
        dual_audio(json!([{"Type":"Audio","Index":1,"Codec":"aac","Title":"Commentary"}])).await;
    let got = s.post(&path, profile("aac")).await;
    assert_eq!(got["MediaSources"][0]["DefaultAudioStreamIndex"], 1);
}

#[tokio::test]
async fn fallbacks_root_negotiates_streams_and_enforces_rating_caps() {
    let dir = tempfile::tempdir().unwrap();
    let movies = dir.path().join("Movies");
    let shows = dir.path().join("Shows/Drama/Season 1");
    let fallbacks = dir.path().join("Fallbacks");
    let fb_movies = fallbacks.join("Movies");
    let fb_shows = fallbacks.join("Shows/Drama/Season 1");
    fs::create_dir_all(&movies).unwrap();
    fs::create_dir_all(&shows).unwrap();
    fs::create_dir_all(&fb_movies).unwrap();
    fs::create_dir_all(&fb_shows).unwrap();

    // Primary files: HEVC + AC-3 in MP4 (high-tier fixture) plus an R-rated title.
    let primary_bytes = include_bytes!("../../tests/fixtures/hevc-ac3.mp4");
    let fallback_bytes = include_bytes!("../../tests/fixtures/h264-aac.mp4");
    fs::write(movies.join("film.mp4"), primary_bytes).unwrap();
    fs::write(
        movies.join("film.nfo"),
        "<movie><title>The Film</title><mpaa>PG</mpaa><runtime>90</runtime></movie>",
    )
    .unwrap();
    fs::write(
        movies.join("film.en.srt"),
        "1\n00:00:01,000 --> 00:00:02,000\nHello",
    )
    .unwrap();
    fs::write(movies.join("film - Extended.mp4"), primary_bytes).unwrap();
    fs::write(
        movies.join("film - Extended.nfo"),
        "<movie><title>Adult Film</title><mpaa>R</mpaa><runtime>90</runtime></movie>",
    )
    .unwrap();
    fs::write(shows.join("S01E01.mp4"), primary_bytes).unwrap();
    fs::write(
        shows.join("S01E01.nfo"),
        "<episodedetails><title>Pilot</title><mpaa>G</mpaa><runtime>45</runtime><season>1</season><episode>1</episode></episodedetails>",
    )
    .unwrap();

    // Fallbacks: labeled movie fallback, exact-stem R-rated fallback, and episode fallback.
    fs::write(fb_movies.join("film - 720p.mp4"), fallback_bytes).unwrap();
    fs::write(fb_movies.join("film - Extended.mp4"), fallback_bytes).unwrap();
    fs::write(fb_shows.join("S01E01.mp4"), fallback_bytes).unwrap();

    // A symlink inside the fallbacks tree must never be indexed.
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        fb_movies.join("film - 720p.mp4"),
        fb_movies.join("film - evil.mp4"),
    )
    .unwrap();

    let cfg = json!({
        "movies": [movies],
        "shows": [dir.path().join("Shows")],
        "fallbacks": [fallbacks],
        "state": dir.path().join("state.json"),
        "api_key": id(),
    });
    let app = Server::new(serde_json::from_value(cfg).unwrap());
    app.scan_now();
    let base = serve(app.clone().router()).await;
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let req = |method: &str, path: &str, token: &str| {
        http.request(method.parse().unwrap(), format!("{base}{path}"))
            .header(
                "authorization",
                format!("MediaBrowser Client=\"Roku\", Device=\"Roku\", Version=\"1.0\", Token=\"{token}\""),
            )
    };
    let key = app.cfg.api_key.clone();
    let items: V = req(
        "GET",
        "/Items?IncludeItemTypes=Movie,Episode&Recursive=true",
        &key,
    )
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
    let list = items["Items"].as_array().unwrap();
    let film = list.iter().find(|i| i["Name"] == "The Film").unwrap();
    let adult = list.iter().find(|i| i["Name"] == "Adult Film").unwrap();
    let ep = list.iter().find(|i| i["Name"] == "Pilot").unwrap();

    // Primary + 1 fallback (symlink ignored), subtitles inherited by fallback.
    assert_eq!(film["MediaSourceCount"], 2);
    assert_eq!(film["MediaSources"].as_array().unwrap().len(), 2);
    assert_eq!(ep["MediaSources"].as_array().unwrap().len(), 2);
    let film_id = film["Id"].as_str().unwrap();
    let fb_src = film["MediaSources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["Id"] != film_id)
        .unwrap();
    let fb_id = fb_src["Id"].as_str().unwrap();
    assert_eq!(fb_src["Name"], "720p");
    assert_eq!(
        fb_src["DirectStreamUrl"],
        format!("/Videos/{film_id}/stream?Static=true&MediaSourceId={fb_id}")
    );
    let fb_sub = fb_src["MediaStreams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["Type"] == "Subtitle")
        .unwrap();
    let sub_url = fb_sub["DeliveryUrl"].as_str().unwrap();
    assert!(sub_url.starts_with(&format!("/Videos/{film_id}/{fb_id}/Subtitles/")));
    let sub_body = req("GET", sub_url, &key)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(sub_body.contains("WEBVTT") && sub_body.contains("Hello"));

    // 1. Capable client gets both sources; browser (H.264 + AAC only) gets fallback automatically.
    let all_ok: V = req("POST", &format!("/Items/{film_id}/PlaybackInfo"), &key)
        .json(&json!({"DeviceProfile":{"DirectPlayProfiles":[
            {"Type":"Video","Container":"mp4","VideoCodec":"hevc,h264","AudioCodec":"ac3,aac"}
        ]}}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(all_ok["MediaSources"].as_array().unwrap().len(), 2);

    let browser: V = req("POST", &format!("/Items/{film_id}/PlaybackInfo"), &key)
        .json(&json!({"DeviceProfile":{"DirectPlayProfiles":[
            {"Type":"Video","Container":"mp4","VideoCodec":"h264","AudioCodec":"aac"}
        ]}}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(browser["MediaSources"].as_array().unwrap().len(), 1);
    assert_eq!(browser["MediaSources"][0]["Id"], fb_id);

    // 2. Explicit MediaSourceId selects that exact variant.
    let explicit: V = req(
        "POST",
        &format!("/Items/{film_id}/PlaybackInfo?MediaSourceId={fb_id}"),
        &key,
    )
    .json(&json!({}))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
    assert_eq!(explicit["MediaSources"].as_array().unwrap().len(), 1);
    assert_eq!(explicit["MediaSources"][0]["Id"], fb_id);

    // 3. Streaming serves exact primary vs fallback bytes via both ?MediaSourceId and legacy /Videos/{source_id}/stream, preserving api_key query auth.
    let got_primary = http
        .get(format!(
            "{base}/Videos/{film_id}/stream?Static=true&api_key={key}"
        ))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(got_primary.as_ref(), primary_bytes);

    let got_fb_query = http
        .get(format!(
            "{base}/Videos/{film_id}/stream?Static=true&MediaSourceId={fb_id}&api_key={key}"
        ))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(got_fb_query.as_ref(), fallback_bytes);

    let got_fb_path = http
        .get(format!(
            "{base}/Videos/{fb_id}/stream?Static=true&api_key={key}"
        ))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(got_fb_path.as_ref(), fallback_bytes);

    // 4. Legacy client reporting progress with source_id updates parent Item watch state.
    let status = req("POST", "/Sessions/Playing/Progress", &key)
        .json(&json!({"ItemId": fb_id, "PositionTicks": 2_000_000u64}))
        .send()
        .await
        .unwrap()
        .status();
    assert_eq!(status, 204);
    let refreshed: V = req("GET", &format!("/Items/{film_id}"), &key)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(refreshed["UserData"]["PlaybackPositionTicks"], 2_000_000u64);

    // 5. Parental rating cap blocks the R-rated item's fallback on EVERY stream route.
    let kid: V = req("POST", "/account/users", &key)
        .json(&json!({"Username": "kid", "MaxParentalRatingScore": 10}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let pw: V = req("POST", "/account/passwords", &key)
        .json(&json!({"user_id": kid["Id"], "device_label": "Kid TV"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let login: V = http
        .post(format!("{base}/Users/AuthenticateByName"))
        .json(&json!({"Username": "kid", "Pw": pw["Password"]}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let kid_token = login["AccessToken"].as_str().unwrap();
    let adult_id = adult["Id"].as_str().unwrap();
    let adult_fb_id = adult["MediaSources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["Id"] != adult_id)
        .unwrap()["Id"]
        .as_str()
        .unwrap();
    for blocked in [
        format!("/Videos/{film_id}/stream?Static=true&MediaSourceId={adult_fb_id}"),
        format!("/Videos/{adult_id}/stream?Static=true&MediaSourceId={adult_fb_id}"),
        format!("/Videos/{adult_fb_id}/stream?Static=true"),
        format!("/Videos/{adult_fb_id}/original"),
        format!("/Items/{adult_id}/Download?MediaSourceId={adult_fb_id}"),
    ] {
        let code = req("GET", &blocked, kid_token)
            .send()
            .await
            .unwrap()
            .status()
            .as_u16();
        assert_eq!(code, 404, "{blocked} must be blocked for capped user");
    }

    // 6. CodecProfiles (e.g. Width <= 1280) and per-device compatibility overrides select fallback.
    let mut patched = app.items.read().unwrap().to_vec();
    for it in patched.iter_mut().filter(|i| i.data()["Id"] == film_id) {
        it.set_test_source_limits(None, 12_000_000, 3840, 2160);
        it.set_test_source_limits(Some(fb_id), 1_800_000, 1280, 720);
    }
    *app.items.write().unwrap() = Arc::new(library::Catalog::new(patched));

    let capped_res: V = req("POST", &format!("/Items/{film_id}/PlaybackInfo"), &key)
        .json(&json!({"DeviceProfile":{
            "DirectPlayProfiles":[{"Type":"Video","Container":"mp4","VideoCodec":"hevc,h264","AudioCodec":"ac3,aac"}],
            "CodecProfiles":[{"Type":"Video","Codec":"hevc","Conditions":[
                {"Condition":"LessThanEqual","Property":"Width","Value":"1920","IsRequired":true}
            ]}]
        }}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(capped_res["MediaSources"].as_array().unwrap().len(), 1);
    assert_eq!(capped_res["MediaSources"][0]["Id"], fb_id);

    // Native token cannot mutate device compat (403); admin/web session can.
    let pw_id = pw["id"].as_str().unwrap();
    let denied = req("POST", &format!("/account/devices/{pw_id}"), kid_token)
        .json(&json!({"h264_only": true}))
        .send()
        .await
        .unwrap()
        .status()
        .as_u16();
    assert_eq!(denied, 403);

    // Admin enables h264_only on the app password -> propagates to kid's live session!
    let updated: V = req("POST", &format!("/account/devices/{pw_id}"), &key)
        .json(&json!({"h264_only": true}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(updated["compat"]["h264_only"], true);

    // Even if kid's device sends an overly broad DeviceProfile claiming HEVC, server hands it H.264 fallback only!
    let forced: V = req("POST", &format!("/Items/{film_id}/PlaybackInfo"), kid_token)
        .json(&json!({"DeviceProfile":{"DirectPlayProfiles":[
            {"Type":"Video","Container":"mp4","VideoCodec":"hevc,h264","AudioCodec":"ac3,aac"}
        ]}}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(forced["MediaSources"].as_array().unwrap().len(), 1);
    assert_eq!(forced["MediaSources"][0]["Id"], fb_id);

    // Setting max_bitrate below even the fallback rejects cleanly; clearing restores it.
    let _: V = req("POST", &format!("/account/devices/{pw_id}"), &key)
        .json(&json!({"max_bitrate": 500_000u64}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let too_tight: V = req("POST", &format!("/Items/{film_id}/PlaybackInfo"), kid_token)
        .json(&json!({}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(too_tight["ErrorCode"], "NoCompatibleStream");

    let _: V = req("POST", &format!("/account/devices/{pw_id}"), &key)
        .json(&json!({"h264_only": false, "max_bitrate": null}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let restored: V = req("POST", &format!("/Items/{film_id}/PlaybackInfo"), kid_token)
        .json(&json!({}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(restored["MediaSources"].as_array().unwrap().len(), 2);
}
