use super::*;
// Replace the film's streams with H.264 video, E-AC-3 5.1 and AAC stereo in MP4.
async fn dual_audio(audio: V) -> (Site, String) {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let mut items = s.app.items.read().unwrap().to_vec();
    for it in items.iter_mut().filter(|it| it.data()["Id"] == k.as_str()) {
        let source = &mut it.data_mut()["MediaSources"][0];
        source["Container"] = json!("mp4");
        let mut streams =
            vec![json!({"Type":"Video","Index":0,"Codec":"h264","Width":1920,"Height":1080})];
        streams.extend(audio.as_array().unwrap().iter().cloned());
        source["MediaStreams"] = json!(streams);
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
    for it in items.iter_mut().filter(|it| it.data()["Id"] == k.as_str()) {
        let source = &mut it.data_mut()["MediaSources"][0];
        source["Container"] = json!("mp4");
        source["MediaStreams"] = json!([
            {"Type":"Video","Index":0,"Codec":"hevc","CodecTag":"dvh1","Width":3840,"Height":1600,
             "VideoRange":"HDR","VideoRangeType":range},
            {"Type":"Audio","Index":1,"Codec":"eac3","Channels":6}
        ]);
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
