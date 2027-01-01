// Native Jellyfin clients: Apple TV, iOS, Android TV and Roku.
use super::*;

#[test]
fn telemetry_only_names_known_clients() {
    for client in [
        "Swiftfin",
        "Infuse",
        "Jellyfin Media Player",
        "Jellyfin Web",
        "Jellyfin for Android TV",
        "Moonfin for Android TV",
        "Findroid",
        "Streamyfin",
        "Swiftfin private label",
        "arbitrary",
    ] {
        let event = telemetry(&Call {
            fields: Map::from([
                ("client".into(), client.into()),
                ("device".into(), client.into()),
            ]),
            method: "GET".into(),
            path: "/Items".into(),
            h: HeaderMap::new(),
            body: V::Null,
            ip: Ipv4Addr::LOCALHOST.into(),
            sess: "session",
            q: Map::new(),
        });
        let expected = match client {
            "Swiftfin private label" | "arbitrary" => "other",
            _ => client,
        };
        assert_eq!(event["client"], expected);
        assert_eq!(event["device"], "other");
    }
}

#[tokio::test]
async fn android_tv_020_connect_quick_connect_and_auth_dtos() {
    let s = Site::new(json!({})).await;
    let auth_header = r#"MediaBrowser Client="Jellyfin for Android TV", Device="Google TV", DeviceId="gtv-123", Version="0.20.3""#;

    // Fresh server setup: GET /System/Info/Public followed by unauthenticated GET /Branding/Configuration.
    let public_info = value(
        s.public("GET", "/System/Info/Public")
            .header("x-emby-authorization", auth_header),
    )
    .await;
    assert_eq!(public_info["StartupWizardCompleted"], true);
    let branding = value(
        s.public("GET", "/Branding/Configuration")
            .header("x-emby-authorization", auth_header),
    )
    .await;
    assert_eq!(
        branding,
        json!({
            "LoginDisclaimer": null,
            "CustomCss": null,
            "SplashscreenEnabled": false
        })
    );

    // Telemetry records Jellyfin for Android TV and the unredacted routes.
    let mut h = HeaderMap::new();
    h.insert("x-emby-authorization", auth_header.parse().unwrap());
    let fields = browser_fields(&h);
    for route in ["/Branding/Configuration", "/ClientLog/Document", "/socket"] {
        let log = telemetry(&Call {
            fields: fields.clone(),
            method: "GET".into(),
            path: route.into(),
            h: h.clone(),
            body: V::Null,
            ip: Ipv4Addr::LOCALHOST.into(),
            sess: "session",
            q: Map::new(),
        });
        assert_eq!(log["route"], route);
        assert_eq!(log["client"], "Jellyfin for Android TV");
        assert_eq!(log["device"], "other");
        assert_eq!(log["version"], "0.20.3");
    }

    // QuickConnectResult required non-nullable fields (jellyfin-sdk-kotlin 1.8.12).
    let check_qc = |v: &V, authenticated: bool| {
        assert_eq!(v["Authenticated"], authenticated);
        for key in [
            "Secret",
            "Code",
            "DeviceId",
            "DeviceName",
            "AppName",
            "AppVersion",
            "DateAdded",
        ] {
            assert!(
                v[key].is_string(),
                "QuickConnectResult missing string {key}: {v}"
            );
        }
        assert_eq!(v["DeviceId"], "gtv-123");
        assert_eq!(v["DeviceName"], "Google TV");
        assert_eq!(v["AppName"], "Jellyfin for Android TV");
        assert_eq!(v["AppVersion"], "0.20.3");
        chrono::DateTime::parse_from_rfc3339(v["DateAdded"].as_str().unwrap()).unwrap();
    };
    let initiated = value(
        s.public("POST", "/QuickConnect/Initiate")
            .header("x-emby-authorization", auth_header),
    )
    .await;
    check_qc(&initiated, false);
    let polled = value(
        s.public(
            "GET",
            &format!(
                "/QuickConnect/Connect?Secret={}",
                initiated["Secret"].as_str().unwrap()
            ),
        )
        .header("x-emby-authorization", auth_header),
    )
    .await;
    check_qc(&polled, false);
    assert_eq!(polled["DateAdded"], initiated["DateAdded"]);

    // Verify all required non-nullable fields of UserDto, UserConfiguration, UserPolicy,
    // SessionInfoDto, and PlayerStateInfo across AuthenticateByName, QuickConnect, and /Users/Me.
    let check_user = |u: &V| {
        assert!(u["Id"].is_string());
        for b in [
            "HasPassword",
            "HasConfiguredPassword",
            "HasConfiguredEasyPassword",
        ] {
            assert!(u[b].is_boolean(), "UserDto missing bool {b}");
        }
        let cfg = &u["Configuration"];
        for b in [
            "PlayDefaultAudioTrack",
            "DisplayMissingEpisodes",
            "DisplayCollectionsView",
            "EnableLocalPassword",
            "HidePlayedInLatest",
            "RememberAudioSelections",
            "RememberSubtitleSelections",
            "EnableNextEpisodeAutoPlay",
        ] {
            assert!(cfg[b].is_boolean(), "UserConfiguration missing bool {b}");
        }
        for arr in [
            "GroupedFolders",
            "OrderedViews",
            "LatestItemsExcludes",
            "MyMediaExcludes",
        ] {
            assert!(cfg[arr].is_array(), "UserConfiguration missing array {arr}");
        }
        assert_eq!(cfg["SubtitleMode"], "Default");

        let pol = &u["Policy"];
        for b in [
            "IsAdministrator",
            "IsHidden",
            "IsDisabled",
            "EnableUserPreferenceAccess",
            "EnableRemoteControlOfOtherUsers",
            "EnableSharedDeviceControl",
            "EnableRemoteAccess",
            "EnableLiveTvManagement",
            "EnableLiveTvAccess",
            "EnableMediaPlayback",
            "EnableAudioPlaybackTranscoding",
            "EnableVideoPlaybackTranscoding",
            "EnablePlaybackRemuxing",
            "ForceRemoteSourceTranscoding",
            "EnableContentDeletion",
            "EnableContentDownloading",
            "EnableSyncTranscoding",
            "EnableMediaConversion",
            "EnableAllDevices",
            "EnableAllChannels",
            "EnableAllFolders",
            "EnablePublicSharing",
        ] {
            assert!(pol[b].is_boolean(), "UserPolicy missing bool {b}");
        }
        for n in [
            "InvalidLoginAttemptCount",
            "LoginAttemptsBeforeLockout",
            "MaxActiveSessions",
            "RemoteClientBitrateLimit",
        ] {
            assert!(pol[n].is_i64(), "UserPolicy missing int {n}");
        }
        for s_key in [
            "AuthenticationProviderId",
            "PasswordResetProviderId",
            "SyncPlayAccess",
        ] {
            assert!(pol[s_key].is_string(), "UserPolicy missing string {s_key}");
        }
    };
    let check_session = |sess: &V| {
        assert!(sess["UserId"].is_string());
        for arr in ["PlayableMediaTypes", "SupportedCommands"] {
            assert!(sess[arr].is_array(), "SessionInfoDto missing array {arr}");
        }
        for dt in ["LastActivityDate", "LastPlaybackCheckIn"] {
            chrono::DateTime::parse_from_rfc3339(sess[dt].as_str().unwrap()).unwrap();
        }
        for b in [
            "IsActive",
            "SupportsMediaControl",
            "SupportsRemoteControl",
            "HasCustomDeviceName",
        ] {
            assert!(sess[b].is_boolean(), "SessionInfoDto missing bool {b}");
        }
        let ps = &sess["PlayState"];
        for b in ["CanSeek", "IsPaused", "IsMuted"] {
            assert!(ps[b].is_boolean(), "PlayerStateInfo missing bool {b}");
        }
        assert_eq!(ps["RepeatMode"], "RepeatNone");
        assert_eq!(ps["PlaybackOrder"], "Default");
    };

    let pw = s
        .post("/account/passwords", json!({"Label":"Google TV"}))
        .await;
    let by_name = value(
        s.public("POST", "/Users/AuthenticateByName")
            .header("x-emby-authorization", auth_header)
            .json(&json!({"Username":"admin","Pw":pw["Password"]})),
    )
    .await;
    check_user(&by_name["User"]);
    check_session(&by_name["SessionInfo"]);

    let token = by_name["AccessToken"].as_str().unwrap();
    let me = value(
        s.public("GET", "/Users/Me")
            .header("x-emby-token", token)
            .header("x-emby-authorization", auth_header),
    )
    .await;
    check_user(&me);

    let sys = value(
        s.public("GET", "/System/Info")
            .header("x-emby-token", token)
            .header("x-emby-authorization", auth_header),
    )
    .await;
    for b in [
        "HasPendingRestart",
        "IsShuttingDown",
        "SupportsLibraryMonitor",
    ] {
        assert!(sys[b].is_boolean(), "SystemInfo missing bool {b}");
    }
    assert!(sys["WebSocketPortNumber"].is_u64());

    // Moonfin 3.2.0 connectivity probe: GET and POST /System/Ping (unauthenticated and authenticated).
    let moonfin_header = r#"MediaBrowser Client="Moonfin for Android TV", Device="Google TV", DeviceId="gtv-123", Version="3.2.0""#;
    for method in ["GET", "POST"] {
        assert_eq!(
            value(
                s.public(method, "/System/Ping")
                    .header("x-emby-authorization", moonfin_header),
            )
            .await,
            json!("Jellyfin Server")
        );
    }
    assert_eq!(
        value(
            s.public("GET", "/System/Ping")
                .header("x-emby-token", token)
                .header("x-emby-authorization", moonfin_header),
        )
        .await,
        json!("Jellyfin Server")
    );
    let mut mh = HeaderMap::new();
    mh.insert("x-emby-authorization", moonfin_header.parse().unwrap());
    let ping_log = telemetry(&Call {
        fields: browser_fields(&mh),
        method: "GET".into(),
        path: "/System/Ping".into(),
        h: mh,
        body: V::Null,
        ip: Ipv4Addr::LOCALHOST.into(),
        sess: "session",
        q: Map::new(),
    });
    assert_eq!(ping_log["route"], "/System/Ping");
    assert_eq!(ping_log["client"], "Moonfin for Android TV");
    assert_eq!(ping_log["device"], "other");
    assert_eq!(ping_log["version"], "3.2.0");
}

#[tokio::test]
async fn android_tv_020_home_display_prefs_capabilities_and_percent_encoded_headers() {
    let s = Site::new(json!({})).await;
    // jellyfin-sdk-kotlin percent-encodes parameter values inside MediaBrowser headers.
    let encoded_header = r#"MediaBrowser Client="Jellyfin%20for%20Android%20TV", Version="0.20.3", DeviceId="gtv-enc", Device="Google%20TV""#;
    let mut h = HeaderMap::new();
    h.insert("authorization", encoded_header.parse().unwrap());
    let fields = browser_fields(&h);
    assert_eq!(fields["client"], "Jellyfin for Android TV");
    assert_eq!(fields["device"], "Google TV");
    let log = telemetry(&Call {
        fields,
        method: "GET".into(),
        path: "/DisplayPreferences/usersettings".into(),
        h,
        body: V::Null,
        ip: Ipv4Addr::LOCALHOST.into(),
        sess: "session",
        q: Map::new(),
    });
    assert_eq!(log["route"], "/DisplayPreferences/usersettings");
    assert_eq!(log["client"], "Jellyfin for Android TV");
    assert_eq!(log["device"], "other");
    assert_eq!(log["version"], "0.20.3");

    // Sign in with percent-encoded header and confirm device metadata decodes cleanly.
    let pw = s
        .post("/account/passwords", json!({"Label":"Google TV"}))
        .await;
    let signed_in = value(
        s.public("POST", "/Users/AuthenticateByName")
            .header("authorization", encoded_header)
            .json(&json!({"Username":"admin","Pw":pw["Password"]})),
    )
    .await;
    assert_eq!(
        signed_in["SessionInfo"]["Client"],
        "Jellyfin for Android TV"
    );
    assert_eq!(signed_in["SessionInfo"]["DeviceName"], "Google TV");
    let token = signed_in["AccessToken"].as_str().unwrap();
    let authed = |method: &str, path: &str| {
        s.public(method, path)
            .header("x-emby-token", token)
            .header("authorization", encoded_header)
    };

    // POST /Sessions/Capabilities and /Sessions/Capabilities/Full both succeed.
    for path in ["/Sessions/Capabilities", "/Sessions/Capabilities/Full"] {
        expect(authed("POST", path).json(&json!({})), 204).await;
    }

    // GET/POST /DisplayPreferences/{id} returns all required DisplayPreferencesDto fields.
    let check_prefs = |prefs: &V, id: &str| {
        assert_eq!(prefs["Id"], id);
        assert!(prefs["CustomPrefs"].is_object());
        for b in [
            "RememberIndexing",
            "ShowBackdrop",
            "RememberSorting",
            "ShowSidebar",
        ] {
            assert!(
                prefs[b].is_boolean(),
                "DisplayPreferencesDto missing bool {b}"
            );
        }
        for n in ["PrimaryImageHeight", "PrimaryImageWidth"] {
            assert!(prefs[n].is_i64(), "DisplayPreferencesDto missing int {n}");
        }
        assert_eq!(prefs["ScrollDirection"], "Horizontal");
        assert_eq!(prefs["SortOrder"], "Ascending");
    };
    let user_prefs = value(authed(
        "GET",
        "/DisplayPreferences/usersettings?client=jellyfin-androidtv",
    ))
    .await;
    check_prefs(&user_prefs, "usersettings");
    assert_eq!(user_prefs["Client"], "jellyfin-androidtv");
    expect(
        authed(
            "POST",
            "/DisplayPreferences/usersettings?client=jellyfin-androidtv",
        )
        .json(&user_prefs),
        204,
    )
    .await;
    let lib_prefs = value(authed(
        "GET",
        "/DisplayPreferences/abc123?client=jellyfin-androidtv",
    ))
    .await;
    check_prefs(&lib_prefs, "abc123");

    // GET /UserViews must never emit an empty-string ParentId (UUIDSerializer rejects "").
    let views = value(authed("GET", "/UserViews")).await;
    let view_items = views["Items"].as_array().unwrap();
    assert!(!view_items.is_empty());
    for v in view_items {
        assert!(
            v.get("ParentId").is_none(),
            "CollectionFolder must omit empty ParentId: {v}"
        );
        assert!(Uuid::parse_str(v["Id"].as_str().unwrap()).is_ok());
    }

    // Create a resume state so /UserItems/Resume, /Items/{id}, /PlaybackInfo, and /Search/Hints
    // all return items and verify every required non-nullable jellyfin-sdk-kotlin 1.8.12 field.
    let movie = s.movie().await;
    let mid = movie["Id"].as_str().unwrap();
    expect(
        authed("POST", "/Sessions/Playing/Progress")
            .json(&json!({"ItemId":mid,"PositionTicks":123_456})),
        204,
    )
    .await;

    let check_user_data = |ud: &V, expected_id: &str| {
        assert_eq!(ud["ItemId"], expected_id);
        assert_eq!(ud["Key"], expected_id);
        assert!(ud["PlaybackPositionTicks"].is_u64());
        assert!(ud["PlayCount"].is_u64());
        assert!(ud["IsFavorite"].is_boolean());
        assert!(ud["Played"].is_boolean());
    };
    let check_media_source = |src: &V| {
        for s_key in ["Protocol", "Type", "TranscodingSubProtocol"] {
            assert!(src[s_key].is_string(), "MediaSourceInfo missing {s_key}");
        }
        for b in [
            "IsRemote",
            "ReadAtNativeFramerate",
            "IgnoreDts",
            "IgnoreIndex",
            "GenPtsInput",
            "SupportsTranscoding",
            "SupportsDirectStream",
            "SupportsDirectPlay",
            "IsInfiniteStream",
            "RequiresOpening",
            "RequiresClosing",
            "RequiresLooping",
            "SupportsProbing",
            "HasSegments",
        ] {
            assert!(src[b].is_boolean(), "MediaSourceInfo missing bool {b}");
        }
        for stream in src["MediaStreams"].as_array().unwrap() {
            assert!(stream["Type"].is_string());
            assert!(stream["Index"].is_u64());
            for b in [
                "IsInterlaced",
                "IsDefault",
                "IsForced",
                "IsHearingImpaired",
                "IsExternal",
                "IsTextSubtitleStream",
                "SupportsExternalStream",
            ] {
                assert!(
                    stream[b].is_boolean(),
                    "MediaStream missing bool {b}: {stream}"
                );
            }
        }
    };

    let resume = value(authed("GET", "/UserItems/Resume")).await;
    let first = &resume["Items"][0];
    assert_eq!(first["Id"], mid);
    check_user_data(&first["UserData"], mid);
    check_media_source(&first["MediaSources"][0]);

    let playback =
        value(authed("POST", &format!("/Items/{mid}/PlaybackInfo")).json(&json!({}))).await;
    check_media_source(&playback["MediaSources"][0]);

    let hints = value(authed("GET", "/Search/Hints?SearchTerm=A")).await;
    for hint in hints["SearchHints"].as_array().unwrap() {
        assert!(hint["Artists"].is_array());
        assert!(Uuid::parse_str(hint["ItemId"].as_str().unwrap()).is_ok());
    }
}

async fn view(s: &Site, kind: &str) -> String {
    let views = s.get("/UserViews").await;
    let items = views["Items"].as_array().unwrap();
    let v = items.iter().find(|v| v["CollectionType"] == kind).unwrap();
    v["Id"].as_str().unwrap().to_owned()
}
fn names(v: &V) -> Vec<String> {
    let items = v.as_array().or(v["Items"].as_array()).unwrap();
    items
        .iter()
        .map(|i| i["Name"].as_str().unwrap().to_owned())
        .collect()
}
async fn kid(s: &Site) -> String {
    capped(s, "Kid", 10).await
}
// A token for a new user with a parental cap.
pub(super) async fn capped(s: &Site, name: &str, cap: u32) -> String {
    let user = s
        .post(
            "/account/users",
            json!({"Username":name,"MaxParentalRatingScore":cap}),
        )
        .await;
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

#[tokio::test]
async fn untokened_artwork_needs_the_current_tag() {
    let s = Site::new(json!({})).await;
    let film = s.movie().await;
    let k = film["Id"].as_str().unwrap();
    let primary = film["ImageTags"]["Primary"].as_str().unwrap();
    let backdrop = film["BackdropImageTags"][0].as_str().unwrap();
    assert_eq!(film["ImageTags"]["Backdrop"], backdrop);
    let art = |method: &str, path: String| s.public(method, &path);
    for path in [
        format!("/Items/{k}/Images/Primary?tag={primary}"),
        format!("/Items/{k}/Images/Primary/0?tag={primary}&maxWidth=4&format=jpg"),
        format!("/Items/{k}/Images/Backdrop?tag={backdrop}"),
        format!("/Items/{k}/Images/Backdrop/0?tag={backdrop}"),
    ] {
        let res = expect(art("GET", path.clone()), 200).await;
        assert!(
            res.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with("image/")
        );
        assert_eq!(
            res.headers()["cache-control"],
            "private, max-age=86400, immutable"
        );
        assert!(!res.bytes().await.unwrap().is_empty());
        expect(art("HEAD", path), 200).await;
    }
    let unknown = "0".repeat(32);
    for path in [
        format!("/Items/{k}/Images/Primary"),
        format!("/Items/{k}/Images/Primary?tag="),
        format!("/Items/{k}/Images/Primary?tag=bogus"),
        format!("/Items/{k}/Images/Primary?tag={}", &primary[..16]),
        format!("/Items/{k}/Images/Primary?tag={primary}0"),
        format!("/Items/{k}/Images/Logo?tag={primary}"),
        format!("/Items/{k}/Images/Missing?tag={primary}"),
        format!("/Items/{unknown}/Images/Primary?tag={primary}"),
        format!("/Items/{unknown}/Images/Primary"),
    ] {
        expect(art("GET", path.clone()), 401).await;
        expect(art("HEAD", path), 401).await;
    }
    // A bad token is no token: only the tag can open the image.
    expect(
        art("GET", format!("/Items/{k}/Images/Primary?tag=bogus")).header("x-emby-token", "bad"),
        401,
    )
    .await;
    // The tag opens only images, never other item routes.
    for path in [
        format!("/Items/{k}?tag={primary}"),
        format!("/Videos/{k}/stream?tag={primary}"),
        format!("/Items/{k}/PlaybackInfo?tag={primary}"),
    ] {
        expect(art("GET", path), 401).await;
    }
    // A capped user's token keeps the parental check, even with a valid tag.
    let restricted = s.get("/Items?SearchTerm=Restricted").await["Items"][0].clone();
    let rk = restricted["Id"].as_str().unwrap();
    let rtag = restricted["ImageTags"]["Primary"].as_str().unwrap();
    let token = kid(&s).await;
    let path = format!("/Items/{rk}/Images/Primary?tag={rtag}");
    expect(art("GET", path.clone()).header("x-emby-token", &token), 404).await;
    expect(art("HEAD", path).header("x-emby-token", &token), 404).await;
    let path = format!("/Items/{k}/Images/Primary?tag={primary}");
    expect(art("GET", path).header("x-emby-token", &token), 200).await;
    // HEAD works with a token too.
    expect(s.req("HEAD", &format!("/Items/{k}/Images/Primary")), 200).await;
    // Library views carry artwork from the library root.
    let views = s.get("/UserViews").await;
    let movies = views["Items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["CollectionType"] == "movies")
        .unwrap();
    let (vk, vtag) = (
        movies["Id"].as_str().unwrap(),
        movies["ImageTags"]["Primary"].as_str().unwrap(),
    );
    expect(
        art("GET", format!("/Items/{vk}/Images/Primary?tag={vtag}")),
        200,
    )
    .await;
    expect(art("GET", format!("/Items/{vk}/Images/Primary")), 401).await;
}

#[tokio::test]
async fn latest_in_a_library_groups_episodes_under_series() {
    let site = Site::new(json!({})).await;
    let s = &site;
    let season = s._dir.path().join("Shows/Drama/Season 1");
    let newest = season.join("Drama S01E02.mkv");
    fs::copy(season.join("episode.mkv"), &newest).unwrap();
    fs::File::open(newest)
        .unwrap()
        .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))
        .unwrap();
    s.app.scan_now();
    let shows = view(s, "tvshows").await;
    let movies = view(s, "movies").await;
    for prefix in ["", "/Users/admin"] {
        let latest = |q: String| async move { s.get(&format!("{prefix}/Items/Latest?{q}")).await };
        let mixed = latest("IncludeItemTypes=Movie,Series&GroupItems=true".into()).await;
        assert_eq!(mixed.as_array().unwrap().len(), 3);
        assert_eq!(mixed[0]["Name"], "Drama");
        assert_eq!(mixed[0]["Type"], "Series");
        assert_eq!(mixed[1]["Type"], "Movie");
        assert_eq!(mixed[2]["Type"], "Movie");
        let grouped = latest(format!("ParentId={shows}")).await;
        assert_eq!(names(&grouped), ["Drama"]);
        assert_eq!(grouped[0]["Type"], "Series");
        assert!(!grouped[0]["UserData"].is_null());
        for q in [
            format!("ParentId={shows}&GroupItems=true"),
            format!("ParentId={shows}&GroupItems=TRUE&IncludeItemTypes=Episode"),
            format!("ParentId={shows}&IncludeItemTypes=Series"),
        ] {
            assert_eq!(names(&latest(q).await), ["Drama"]);
        }
        for q in ["false", "False", "FALSE"] {
            let flat = latest(format!("ParentId={shows}&GroupItems={q}")).await;
            let items = flat.as_array().unwrap();
            assert_eq!(items.len(), 2);
            assert!(items.iter().all(|e| e["Type"] == "Episode"));
        }
        let one = latest(format!("ParentId={shows}&GroupItems=false&Limit=1")).await;
        assert_eq!(one.as_array().unwrap().len(), 1);
        let films = latest(format!("ParentId={movies}")).await;
        let mut films = names(&films);
        films.sort();
        assert_eq!(films, ["Restricted", "The Film"]);
        let typed = latest(format!("ParentId={movies}&IncludeItemTypes=Episode")).await;
        assert!(typed.as_array().unwrap().is_empty());
    }
    // Unscoped Latest still lists episodes, and typed Latest narrows without dropping grouped series.
    let all = s.get("/Items/Latest").await;
    assert_eq!(all.as_array().unwrap().len(), 4);
    let mut only_movies = names(&s.get("/Items/Latest?IncludeItemTypes=Movie").await);
    only_movies.sort();
    assert_eq!(only_movies, ["Restricted", "The Film"]);
    assert_eq!(
        names(
            &s.get(&format!(
                "/Items/Latest?ParentId={shows}&IncludeItemTypes=Series"
            ))
            .await
        ),
        ["Drama"]
    );
    assert!(
        s.get(&format!(
            "/Items/Latest?ParentId={shows}&IncludeItemTypes=Series&GroupItems=false"
        ))
        .await
        .as_array()
        .unwrap()
        .is_empty()
    );
    // Parental caps still apply.
    let token = kid(s).await;
    let get = |path: String| value(s.public("GET", &path).header("x-emby-token", &token));
    let films = get(format!("/Items/Latest?ParentId={movies}")).await;
    assert_eq!(names(&films), ["The Film"]);
    let hero = get("/Items/Latest?IncludeItemTypes=Movie,Series&GroupItems=true".into()).await;
    assert_eq!(names(&hero), ["The Film"]);
    // The series has no rating, so a capped user gets the episode it may see.
    assert_eq!(
        names(&get(format!("/Items/Latest?ParentId={shows}")).await),
        ["Pilot"]
    );
}

#[tokio::test]
async fn next_up_searches_the_library_without_recursive() {
    let s = Site::new(json!({})).await;
    let shows = view(&s, "tvshows").await;
    let movies = view(&s, "movies").await;
    let series = s.get("/Items?IncludeItemTypes=Series").await["Items"][0]["Id"]
        .as_str()
        .unwrap()
        .to_owned();
    for q in [
        format!("ParentId={shows}"),
        format!("ParentId={shows}&Recursive=True"),
        format!("ParentId={series}"),
        format!("SeriesId={series}"),
    ] {
        let next = s.get(&format!("/Shows/NextUp?{q}")).await;
        assert_eq!(names(&next), ["Pilot"], "{q}");
    }
    let none = s.get(&format!("/Shows/NextUp?ParentId={movies}")).await;
    assert_eq!(none["TotalRecordCount"], 0);
}

#[tokio::test]
async fn recommendations_are_small_and_match_the_jellyfin_dto() {
    let s = Site::new(json!({})).await;
    let movies = s._dir.path().join("Movies");
    for n in 0..12 {
        fs::copy(
            movies.join("film.mkv"),
            movies.join(format!("extra{n}.mkv")),
        )
        .unwrap();
    }
    s.app.scan_now();
    let recs = s.get("/Movies/Recommendations").await;
    let cats = recs.as_array().unwrap();
    assert_eq!(cats.len(), 1);
    let cat = &cats[0];
    let id = cat["CategoryId"].as_str().unwrap();
    assert!(id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(cat["BaselineItemName"], "");
    assert_eq!(cat["RecommendationType"], "SimilarToRecentlyPlayed");
    assert_eq!(cat["Items"].as_array().unwrap().len(), 8);
    for (q, n) in [
        ("ItemLimit=3", 3),
        ("ItemLimit=0", 1),
        ("ItemLimit=500", 14),
    ] {
        let recs = s
            .get(&format!("/Movies/Recommendations?{q}&CategoryLimit=2"))
            .await;
        assert_eq!(recs[0]["Items"].as_array().unwrap().len(), n, "{q}");
    }
    // The last played movie is the baseline and is never recommended.
    let film = s.movie().await;
    let k = film["Id"].as_str().unwrap();
    s.post(&format!("/Users/admin/PlayedItems/{k}"), json!({}))
        .await;
    let recs = s.get("/Movies/Recommendations?ItemLimit=20").await;
    assert_eq!(recs[0]["BaselineItemName"], "The Film");
    assert_ne!(recs[0]["CategoryId"], cat["CategoryId"]);
    let items = recs[0]["Items"].as_array().unwrap();
    assert_eq!(items.len(), 13);
    assert!(items.iter().all(|i| i["Id"] != k && i["Type"] == "Movie"));
    // No unwatched movie: no category.
    for i in s.get("/Items?IncludeItemTypes=Movie").await["Items"]
        .as_array()
        .unwrap()
    {
        let k = i["Id"].as_str().unwrap();
        s.post(&format!("/Users/admin/PlayedItems/{k}"), json!({}))
            .await;
    }
    assert_eq!(s.get("/Movies/Recommendations").await, json!([]));
    // A shows library has no movie recommendations.
    let shows = view(&s, "tvshows").await;
    let recs = s
        .get(&format!("/Movies/Recommendations?ParentId={shows}"))
        .await;
    assert_eq!(recs, json!([]));
}

#[tokio::test]
async fn views_counts_and_case_insensitive_filters() {
    let site = Site::new(json!({})).await;
    let s = &site;
    for path in ["/UserViews", "/Users/admin/Views"] {
        let views = s.get(path).await;
        let mut kinds = views["Items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                assert_eq!(v["Type"], "CollectionFolder");
                v["CollectionType"].as_str().unwrap().to_owned()
            })
            .collect::<Vec<_>>();
        kinds.sort();
        assert_eq!(kinds, ["movies", "tvshows"]);
    }
    let counts = s.get("/Items/Counts").await;
    for (field, n) in [
        ("MovieCount", 2),
        ("SeriesCount", 1),
        ("EpisodeCount", 1),
        ("ItemCount", 4),
        ("TrailerCount", 0),
        ("SongCount", 0),
        ("AlbumCount", 0),
        ("MusicVideoCount", 0),
        ("BoxSetCount", 0),
        ("BookCount", 0),
    ] {
        assert_eq!(counts[field], n, "{field}");
    }
    let token = kid(s).await;
    let counts = value(
        s.public("GET", "/Items/Counts")
            .header("x-emby-token", &token),
    )
    .await;
    assert_eq!(counts["MovieCount"], 1);
    let total = |q: &str| {
        let q = q.to_owned();
        async move { s.get(&format!("/Items?{q}")).await["TotalRecordCount"].clone() }
    };
    let shows = view(s, "tvshows").await;
    assert_eq!(total(&format!("ParentId={shows}")).await, 1);
    for r in ["true", "True", "TRUE"] {
        let q = format!("ParentId={shows}&Recursive={r}&IncludeItemTypes=Episode");
        assert_eq!(total(&q).await, 1, "{r}");
    }
    let film = s.movie().await;
    let k = film["Id"].as_str().unwrap();
    s.post(&format!("/Users/admin/PlayedItems/{k}"), json!({}))
        .await;
    let movies = "IncludeItemTypes=Movie";
    for (q, n) in [
        ("IsPlayed=False", 1),
        ("IsPlayed=false", 1),
        ("IsPlayed=TRUE", 1),
        ("Filters=IsUnplayed", 1),
        ("Filters=isplayed", 1),
        ("Filters=IsPlayed,IsUnplayed", 0),
        ("Filters=IsResumable", 0),
        ("IsFavorite=True", 0),
        ("Filters=IsFavorite", 0),
    ] {
        assert_eq!(total(&format!("{movies}&{q}")).await, n, "{q}");
    }
    let restricted = s.get("/Items?SearchTerm=Restricted").await["Items"][0]["Id"]
        .as_str()
        .unwrap()
        .to_owned();
    expect(
        s.req("POST", "/Sessions/Playing/Progress")
            .json(&json!({"ItemId":restricted,"PositionTicks":123})),
        204,
    )
    .await;
    s.post(&format!("/Users/admin/FavoriteItems/{k}"), json!({}))
        .await;
    for (q, n) in [
        ("Filters=IsResumable", 1),
        ("Filters=isresumable,IsUnplayed", 1),
        ("IsFavorite=TRUE", 1),
        ("IsFavorite=false", 1),
        ("Filters=IsFavorite", 1),
        ("Filters=IsUnplayed,IsFavorite", 0),
        ("Filters=IsPlayed,IsFavorite", 1),
    ] {
        assert_eq!(total(&format!("{movies}&{q}")).await, n, "{q}");
    }
    // Only movies and episodes are videos.
    assert_eq!(total("MediaTypes=Video").await, 3);
    assert_eq!(total("MediaTypes=video&IncludeItemTypes=Series").await, 0);
    assert_eq!(total("MediaTypes=Audio").await, 0);
}

#[tokio::test]
async fn playable_items_carry_jellyfin_dto_fields() {
    let s = Site::new(json!({})).await;
    let film = s.movie().await;
    let k = film["Id"].as_str().unwrap();
    for (field, want) in [
        ("LocationType", "FileSystem"),
        ("VideoType", "VideoFile"),
        ("PlayAccess", "Full"),
        ("MediaType", "Video"),
    ] {
        assert_eq!(film[field], want, "{field}");
    }
    let series = s.get("/Items?IncludeItemTypes=Series").await["Items"][0].clone();
    assert_eq!(series["LocationType"], "FileSystem");
    assert_eq!(series["PlayAccess"], "Full");
    assert!(series["VideoType"].is_null());
    let source = &film["MediaSources"][0];
    assert_eq!(source["Name"], "film");
    for (field, want) in [
        ("IsInfiniteStream", json!(false)),
        ("RequiresOpening", json!(false)),
        ("RequiresClosing", json!(false)),
        ("SupportsProbing", json!(true)),
        ("DefaultSubtitleStreamIndex", json!(-1)),
    ] {
        assert_eq!(source[field], want, "{field}");
    }
    let audio = source["MediaStreams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["Type"] == "Audio")
        .unwrap();
    assert_eq!(source["DefaultAudioStreamIndex"], audio["Index"]);
    assert_eq!(film["UserData"]["PlayCount"], 0);
    assert_eq!(film["UserData"]["Key"], k);
    let state = s
        .post(&format!("/Users/admin/PlayedItems/{k}"), json!({}))
        .await;
    assert_eq!(state["PlayCount"], 1);
    assert_eq!(state["Key"], k);
    let film = s.movie().await;
    assert_eq!(film["UserData"]["PlayCount"], 1);
    assert_eq!(film["UserData"]["Played"], true);
    // Stored state keeps no derived fields.
    let raw: V = serde_json::from_slice(&fs::read(&s.app.cfg.state).unwrap()).unwrap();
    assert!(raw["users"][ADMIN]["watch"][k].get("PlayCount").is_none());
}

#[tokio::test]
async fn original_file_aliases_keep_the_parental_check() {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let body = fs::read(s._dir.path().join("Movies/film.mkv")).unwrap();
    let aliases = |k: &str| {
        [
            format!("/Videos/{k}/stream"),
            format!("/Videos/{k}/stream.mkv"),
            format!("/Videos/{k}/original"),
            format!("/Videos/{k}/original.mkv"),
            format!("/Items/{k}/Download"),
        ]
    };
    for path in aliases(&k) {
        let res = expect(s.req("GET", &path), 200).await;
        assert!(res.bytes().await.unwrap() == body, "{path}");
        expect(s.req("HEAD", &path), 200).await;
        expect(s.public("GET", &path), 401).await;
    }
    for path in [
        format!("/Videos/{k}/originals"),
        format!("/Videos/{k}/streamer"),
        format!("/Videos/{k}/Download"),
    ] {
        expect(s.req("GET", &path), 404).await;
    }
    let series = s.get("/Items?IncludeItemTypes=Series").await["Items"][0]["Id"]
        .as_str()
        .unwrap()
        .to_owned();
    expect(s.req("GET", &format!("/Items/{series}/Download")), 404).await;
    let restricted = s.get("/Items?SearchTerm=Restricted").await["Items"][0]["Id"]
        .as_str()
        .unwrap()
        .to_owned();
    let token = kid(&s).await;
    for path in aliases(&restricted) {
        expect(s.public("GET", &path).header("x-emby-token", &token), 404).await;
    }
    let path = format!("/Items/{k}/Download");
    expect(s.public("GET", &path).header("x-emby-token", &token), 200).await;
}

#[tokio::test]
async fn untokened_parent_backdrop_uses_the_series_tag() {
    let s = Site::new(json!({})).await;
    image::RgbImage::new(16, 8)
        .save(s._dir.path().join("Shows/Drama/fanart.png"))
        .unwrap();
    // A rated series may lend its backdrop to its episodes.
    fs::write(
        s._dir.path().join("Shows/Drama/tvshow.nfo"),
        "<tvshow><title>Drama</title><mpaa>G</mpaa></tvshow>",
    )
    .unwrap();
    s.app.scan_now();
    let episode = s.get("/Items?IncludeItemTypes=Episode").await["Items"][0].clone();
    let sid = episode["ParentBackdropItemId"].as_str().unwrap();
    let tag = episode["ParentBackdropImageTags"][0].as_str().unwrap();
    assert_eq!(sid, episode["SeriesId"]);
    for label in ["Backdrop", "Backdrop/0"] {
        let path = format!("/Items/{sid}/Images/{label}?tag={tag}");
        expect(s.public("GET", &path), 200).await;
        // The series tag opens only the series image.
        let ek = episode["Id"].as_str().unwrap();
        let path = format!("/Items/{ek}/Images/{label}?tag={tag}");
        expect(s.public("GET", &path), 401).await;
    }
    expect(s.public("GET", "/Users/admin/Images/Primary"), 401).await;
}

// Four dated movies beside the fixture's undated ones.
async fn eras() -> Site {
    let s = Site::new(json!({})).await;
    let movies = s._dir.path().join("Movies");
    for (name, year, premiered, rating, genre) in [
        ("eighties", 1985, "", "PG", "Comedy"),
        ("ninety", 1990, "", "PG-13", "Action"),
        ("ninetyone", 1991, "1991-06-15", "G", "Comedy"),
        ("recent", 2020, "", "R", "Action"),
    ] {
        fs::copy(movies.join("film.mkv"), movies.join(format!("{name}.mkv"))).unwrap();
        fs::write(
            movies.join(format!("{name}.nfo")),
            format!("<movie><title>{name}</title><year>{year}</year><premiered>{premiered}</premiered><mpaa>{rating}</mpaa><genre>{genre}</genre></movie>"),
        )
        .unwrap();
    }
    s.app.scan_now();
    s
}
fn sorted(v: &V) -> Vec<String> {
    let mut n = names(v);
    n.sort();
    n
}

#[tokio::test]
async fn eras_filter_by_year_premiere_genre_and_rating() {
    let site = eras().await;
    let s = &site;
    let movies = |q: &str| {
        let q = q.to_owned();
        async move {
            s.get(&format!(
                "/Users/admin/Items?IncludeItemTypes=Movie&Recursive=true&{q}"
            ))
            .await
        }
    };
    for (q, want) in [
        ("Years=1990,1991", &["ninety", "ninetyone"][..]),
        ("Years=1990%7C1991", &["ninety", "ninetyone"]),
        ("Years=1985", &["eighties"]),
        (
            "Years=1980,1981,1982,1983,1984,1985,1986,1987,1988,1989",
            &["eighties"],
        ),
        ("Years=abc", &[]),
        ("Years=1999", &[]),
        (
            "MinPremiereDate=1990-01-01T00:00:00.000Z&MaxPremiereDate=1999-12-31T23:59:59.999Z",
            &["ninety", "ninetyone"],
        ),
        ("MaxPremiereDate=1991-06-14", &["eighties", "ninety"]),
        ("MinPremiereDate=1991-06-15", &["ninetyone", "recent"]),
        ("MinPremiereDate=bogus", &[]),
        ("Genres=comedy", &["eighties", "ninetyone"]),
        (
            "Genres=Comedy%7CAction&Years=1990,1985",
            &["eighties", "ninety"],
        ),
        ("OfficialRatings=pg", &["The Film", "eighties"]),
        (
            "OfficialRatings=PG,PG-13",
            &["The Film", "eighties", "ninety"],
        ),
        ("OfficialRatings=PG%7CR&Years=2020", &["recent"]),
    ] {
        assert_eq!(sorted(&movies(q).await), want, "{q}");
    }
    // Each era is a different list.
    let eighties = movies("MinPremiereDate=1980-01-01&MaxPremiereDate=1989-12-31").await;
    let nineties = movies("MinPremiereDate=1990-01-01&MaxPremiereDate=1999-12-31").await;
    assert_ne!(names(&eighties), names(&nineties));
    // PremiereDate comes from <premiered>, else 1 January of the year.
    let all = movies("").await;
    let date = |name: &str| {
        let items = all["Items"].as_array().unwrap();
        items.iter().find(|i| i["Name"] == name).unwrap()["PremiereDate"].clone()
    };
    assert_eq!(date("ninetyone"), "1991-06-15T00:00:00.0000000Z");
    assert_eq!(date("ninety"), "1990-01-01T00:00:00.0000000Z");
    assert_eq!(date("The Film"), V::Null);
    // Random keeps the set and changes the order.
    let orders = futures_util::future::join_all((0..20).map(|_| movies("SortBy=Random&Limit=100")))
        .await
        .iter()
        .map(|v| {
            assert_eq!(sorted(v), sorted(&all));
            names(v)
        })
        .collect::<std::collections::HashSet<_>>();
    assert!(orders.len() > 1);
    let limited = movies("SortBy=random&Limit=2").await;
    assert_eq!(limited["Items"].as_array().unwrap().len(), 2);
    assert_eq!(limited["TotalRecordCount"], 6);
}

#[tokio::test]
async fn filters_and_years_list_only_allowed_items() {
    let site = eras().await;
    let s = &site;
    let token = kid(s).await;
    let as_kid = |path: &str| value(s.public("GET", path).header("x-emby-token", &token));
    for path in ["/Items/Filters", "/Items/Filters2"] {
        let f = s
            .get(&format!("/Users/admin{path}?IncludeItemTypes=Movie"))
            .await;
        assert_eq!(f, s.get(&format!("{path}?IncludeItemTypes=Movie")).await);
        assert_eq!(f["Years"], json!([2020, 1991, 1990, 1985]), "{path}");
        assert_eq!(
            f["OfficialRatings"],
            json!(["G", "PG", "PG-13", "R"]),
            "{path}"
        );
        let f = as_kid(&format!("{path}?IncludeItemTypes=Movie")).await;
        assert_eq!(f["Years"], json!([1991, 1985]), "{path}");
        assert_eq!(f["OfficialRatings"], json!(["G", "PG"]), "{path}");
    }
    assert_eq!(
        s.get("/Items/Filters").await["Genres"],
        json!(["Action", "Comedy", "Drama"])
    );
    // Only PG-13 and R titles have Action.
    let kid_genres = as_kid("/Items/Filters2").await["Genres"].clone();
    assert_eq!(names(&kid_genres), ["Comedy", "Drama"]);
    let drama = s.get("/Genres").await["Items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["Name"] == "Drama")
        .unwrap()["Id"]
        .clone();
    assert_eq!(kid_genres[1]["Id"], drama);
    // Scoped to a library and type.
    let shows = view(s, "tvshows").await;
    let f = s.get(&format!("/Items/Filters?ParentId={shows}")).await;
    assert_eq!(
        (f["Years"].clone(), f["OfficialRatings"].clone()),
        (json!([]), json!([]))
    );
    // Years is a paged list of Year items.
    let years = s.get("/Users/admin/Years").await;
    assert_eq!(names(&years), ["2020", "1991", "1990", "1985"]);
    assert_eq!(years["TotalRecordCount"], 4);
    for y in years["Items"].as_array().unwrap() {
        assert_eq!(y["Type"], "Year");
        let id = y["Id"].as_str().unwrap();
        assert!(id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    let years = as_kid("/Years?StartIndex=1&Limit=1").await;
    assert_eq!(names(&years), ["1985"]);
    assert_eq!(
        (
            years["TotalRecordCount"].clone(),
            years["StartIndex"].clone()
        ),
        (json!(2), json!(1))
    );
}

#[tokio::test]
async fn library_tiles_borrow_only_kid_safe_artwork() {
    let s = Site::new(json!({})).await;
    let root = s._dir.path();
    let movies = root.join("Movies");
    for name in ["poster", "fanart", "thumb", "logo"] {
        fs::remove_file(movies.join(format!("{name}.png"))).unwrap();
    }
    let png = |path: PathBuf, w: u32| image::RgbImage::new(w, 8).save(path).unwrap();
    // The R and PG titles sort before the G title.
    png(movies.join("adult-poster.png"), 40);
    png(movies.join("adult-fanart.png"), 48);
    png(movies.join("film-poster.png"), 16);
    png(movies.join("film-fanart.png"), 24);
    fs::copy(movies.join("film.mkv"), movies.join("gentle.mkv")).unwrap();
    let gentle = |rating: &str| {
        let nfo = format!("<movie><title>Gentle</title><mpaa>{rating}</mpaa></movie>");
        fs::write(movies.join("gentle.nfo"), nfo).unwrap()
    };
    gentle("G");
    png(movies.join("gentle-poster.png"), 12);
    png(movies.join("gentle-fanart.png"), 28);
    // A TV-MA series that sorts first, and the TV-G series of the fixture.
    let mature = root.join("Shows/Aaa/Season 1");
    fs::create_dir_all(&mature).unwrap();
    fs::copy(movies.join("film.mkv"), mature.join("Aaa S01E01.mkv")).unwrap();
    for (dir, rating, w) in [("Aaa", "TV-MA", 64), ("Drama", "TV-G", 20)] {
        let dir = root.join("Shows").join(dir);
        fs::write(
            dir.join("tvshow.nfo"),
            format!("<tvshow><mpaa>{rating}</mpaa></tvshow>"),
        )
        .unwrap();
        png(dir.join("fanart.png"), w);
    }
    s.app.scan_now();
    // A cap-0 user sees every library view, so only G-level art may appear.
    let token = capped(&s, "Toddler", 0).await;
    let tile = |kind: &'static str| {
        let token = token.clone();
        let s = &s;
        async move {
            let views = value(s.public("GET", "/UserViews").header("x-emby-token", &token)).await;
            let items = views["Items"].as_array().unwrap();
            items
                .iter()
                .find(|v| v["CollectionType"] == kind)
                .unwrap()
                .clone()
        }
    };
    let width = |path: String| {
        let s = &s;
        async move {
            let res = expect(s.public("GET", &path), 200).await;
            image::load_from_memory(&res.bytes().await.unwrap())
                .unwrap()
                .width()
        }
    };
    for (kind, title, w) in [("movies", "Gentle", 28), ("tvshows", "Drama", 20)] {
        let v = tile(kind).await;
        let item = s.get(&format!("/Items?SearchTerm={title}")).await["Items"][0].clone();
        let backdrop = item["BackdropImageTags"][0].as_str().unwrap();
        assert_eq!(v["ImageTags"]["Primary"], backdrop, "{kind}");
        assert_eq!(v["ImageTags"]["Backdrop"], backdrop, "{kind}");
        assert_eq!(v["BackdropImageTags"], json!([backdrop]), "{kind}");
        assert_eq!(
            v["PrimaryImageAspectRatio"],
            json!(f64::from(w) / 8.),
            "{kind}"
        );
        let k = v["Id"].as_str().unwrap();
        for label in ["Primary", "Backdrop"] {
            let path = format!("/Items/{k}/Images/{label}?tag={backdrop}");
            assert_eq!(width(path).await, w, "{kind} {label}");
        }
        expect(s.public("GET", &format!("/Items/{k}/Images/Primary")), 401).await;
    }
    // A library whose only art above G is PG or R gets no borrowed artwork.
    gentle("PG");
    fs::write(
        root.join("Shows/Drama/tvshow.nfo"),
        "<tvshow><mpaa>TV-MA</mpaa></tvshow>",
    )
    .unwrap();
    s.app.scan_now();
    for kind in ["movies", "tvshows"] {
        let v = tile(kind).await;
        assert!(v["ImageTags"].get("Primary").is_none(), "{kind}");
        assert_eq!(v["BackdropImageTags"], json!([]), "{kind}");
    }
}

#[tokio::test]
async fn stubs_and_unknown_routes_skip_the_catalog() {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    // A large catalog. Copying it takes about 400 ms in a debug build, far past the bound.
    let mut items = s.app.items.read().unwrap().to_vec();
    let film = items.iter().find(|i| i.key == k).unwrap().clone();
    for n in 0..20_000 {
        let mut it = film.clone();
        it.key = format!("{n:032x}");
        items.push(it);
    }
    *s.app.items.write().unwrap() = Arc::new(library::Catalog::new(items));
    let empty = json!({"Items":[],"TotalRecordCount":0,"StartIndex":0});
    for prefix in ["", "/Users/admin"] {
        for (path, want) in [
            ("/SyncPlay/List".to_owned(), json!([])),
            (format!("/Items/{k}/SpecialFeatures"), json!([])),
            (format!("/Items/{k}/LocalTrailers"), json!([])),
            (format!("/Items/{k}/ThemeMedia"), empty.clone()),
            (format!("/Items/{k}/ThemeSongs"), empty.clone()),
            (format!("/Items/{k}/AdditionalParts"), empty.clone()),
            (format!("/MediaSegments/{k}"), empty.clone()),
        ] {
            let path = format!("{prefix}{path}");
            let start = Instant::now();
            assert_eq!(s.get(&path).await, want, "{path}");
            assert!(
                start.elapsed() < Duration::from_millis(50),
                "{path} {:?}",
                start.elapsed()
            );
        }
        for path in [
            "/Neptune/Ping".to_owned(),
            format!("/Items/{k}/Nope"),
            format!("/Shows/{k}/Nope"),
            "/Items/Nope/Deeper/Still".to_owned(),
        ] {
            let path = format!("{prefix}{path}");
            let start = Instant::now();
            expect(s.req("GET", &path), 404).await;
            assert!(
                start.elapsed() < Duration::from_millis(50),
                "{path} {:?}",
                start.elapsed()
            );
        }
    }
    expect(s.req("HEAD", "/SyncPlay/List"), 404).await;
    expect(s.public("GET", "/Neptune/Ping"), 401).await;
    // Listings still read the whole catalog.
    assert_eq!(s.get("/Items/Counts").await["MovieCount"], 20_002);
}

#[tokio::test]
async fn invalid_nfo_year_falls_back_to_the_imported_year() {
    let s = Site::new(json!({})).await;
    let movies = s._dir.path().join("Movies");
    fs::write(
        movies.join("film.nfo"),
        "<movie><title>The Film</title><year>0</year><mpaa>PG</mpaa></movie>",
    )
    .unwrap();
    let film = fs::canonicalize(movies.join("film.mkv")).unwrap();
    let meta = json!({film.to_str().unwrap(): {"kind":"Movie","year":1999}});
    fs::write(library::meta_path(&s.app.cfg.state), meta.to_string()).unwrap();
    s.app.scan_now();
    let film = s.movie().await;
    assert_eq!(film["ProductionYear"], 1999);
    assert_eq!(film["PremiereDate"], "1999-01-01T00:00:00.0000000Z");
}

#[tokio::test]
async fn per_type_similar_routes_match_items_similar() {
    let s = Site::new(json!({})).await;
    let film = s.movie().await["Id"].as_str().unwrap().to_owned();
    let series = s.get("/Items?IncludeItemTypes=Series").await["Items"][0]["Id"]
        .as_str()
        .unwrap()
        .to_owned();
    for (kind, k) in [("Movies", &film), ("Shows", &series)] {
        let want = s.get(&format!("/Items/{k}/Similar")).await;
        for prefix in ["", "/Users/admin"] {
            let got = s.get(&format!("{prefix}/{kind}/{k}/Similar")).await;
            assert_eq!(got, want, "{prefix}/{kind}");
        }
    }
    assert_eq!(
        names(&s.get(&format!("/Movies/{film}/Similar")).await),
        ["Restricted"]
    );
    // The parental cap still applies.
    let token = kid(&s).await;
    let path = format!("/Movies/{film}/Similar");
    let similar = value(s.public("GET", &path).header("x-emby-token", &token)).await;
    assert_eq!(similar["TotalRecordCount"], 0);
}

#[tokio::test]
async fn items_random_limit_300_is_not_capped_at_100() {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let mut items = s.app.items.read().unwrap().to_vec();
    let film = items.iter().find(|i| i.key == k).unwrap().clone();
    for n in 0..320 {
        let mut it = film.clone();
        it.key = format!("{n:032x}");
        it.set_name(format!("Title {n:03}"));
        items.push(it);
    }
    *s.app.items.write().unwrap() = Arc::new(library::Catalog::new(items));
    let page = s
        .get("/Items?Recursive=true&IncludeItemTypes=Movie&SortBy=Random&Limit=300")
        .await;
    assert_eq!(page["Items"].as_array().unwrap().len(), 300);
    assert_eq!(page["TotalRecordCount"], 322);
    assert_eq!(page["StartIndex"], 0);
}

#[test]
fn seeded_random_rank_matches_cross_client_vectors() {
    assert_eq!(library::rank("2026-12-21|m1"), 9_941_058_526_492_039_250);
    assert_eq!(
        library::rank("2026-12-21|Drama|m1"),
        13_204_314_138_053_317_407
    );
    assert_eq!(library::rank(""), 14_087_677_454_934_409_008);
}

#[tokio::test]
async fn items_random_with_seed_orders_by_rank_and_pages_consistently() {
    let s = Site::new(json!({})).await;
    let k = s.movie().await["Id"].as_str().unwrap().to_owned();
    let mut items = s.app.items.read().unwrap().to_vec();
    let film = items.iter().find(|i| i.key == k).unwrap().clone();
    for n in 0..25 {
        let mut it = film.clone();
        it.key = format!("m{n:02}");
        it.set_name(format!("Title {n:02}"));
        items.push(it);
    }
    *s.app.items.write().unwrap() = Arc::new(library::Catalog::new(items));

    let ids = |v: &V| {
        v["Items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["Id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };

    let seed = "2026-12-21";
    let full = s
        .get(&format!(
            "/Items?Recursive=true&IncludeItemTypes=Movie&SortBy=Random&Seed={seed}"
        ))
        .await;
    let got_full = ids(&full);
    assert_eq!(got_full.len(), 27);

    // Exact ascending order by rank("<Seed>|<Id>"), ties by Id.
    let mut expected = got_full.clone();
    expected.sort_by(|a, b| {
        library::rank(&format!("{seed}|{a}"))
            .cmp(&library::rank(&format!("{seed}|{b}")))
            .then_with(|| a.cmp(b))
    });
    assert_eq!(got_full, expected);

    // Repeating the same seed yields the exact same order, including across StartIndex/Limit pages
    // and when Limit < len/2 (partition fast path).
    let repeat = s
        .get(&format!(
            "/Items?Recursive=true&IncludeItemTypes=Movie&SortBy=Random&Seed={seed}&SortOrder=Descending"
        ))
        .await;
    assert_eq!(ids(&repeat), expected);

    let mut paged = Vec::new();
    let mut start = 0usize;
    while start < expected.len() {
        let page = s
            .get(&format!(
                "/Items?Recursive=true&IncludeItemTypes=Movie&SortBy=Random&Seed={seed}&StartIndex={start}&Limit=5"
            ))
            .await;
        assert_eq!(page["TotalRecordCount"], expected.len());
        assert_eq!(page["StartIndex"], start);
        let chunk = ids(&page);
        assert!(!chunk.is_empty());
        paged.extend(chunk);
        start = paged.len();
    }
    assert_eq!(paged, expected);

    // A different seed changes the order.
    let tomorrow = s
        .get("/Items?Recursive=true&IncludeItemTypes=Movie&SortBy=Random&Seed=2026-12-22")
        .await;
    assert_ne!(ids(&tomorrow), expected);
}
