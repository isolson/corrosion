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
