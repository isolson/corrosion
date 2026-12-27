import Foundation
import Testing
@testable import CorrosionKit

@Suite struct ClientTests {
    @Test func liveOnlyPolicyDefaultsToMixedOnOlderServers() throws {
        let decoder = JSONDecoder()
        #expect(try decoder.decode(UserPolicy.self, from: Data("{}".utf8)).liveOnly == false)
        #expect(try decoder.decode(UserPolicy.self, from: Data(#"{"LiveOnly":true}"#.utf8)).liveOnly)
    }

    @Test func recentlyAddedUsesServerOrderAcrossLibraries() async throws {
        let t = MockTransport()
        t.respond("GET", "/Items", body: """
        {"Items":[{"Id":"s","Name":"Show","Type":"Series","IsFolder":true,"ImageTags":{"Primary":"p"}},
                  {"Id":"m","Name":"Movie","Type":"Movie"},
                  {"Id":"e","Name":"Episode","Type":"Episode"},
                  {"Id":"m","Name":"Movie","Type":"Movie"}],"TotalRecordCount":4}
        """)
        let entries = try await CorrosionClient.mock(t).recentlyAdded(accountKey: "profile")
        let query = try #require(t.requests("GET", "/Items").first).query
        #expect(query["IncludeItemTypes"] == "Movie,Series")
        #expect(query["SortBy"] == "DateCreated")
        #expect(query["SortOrder"] == "Descending")
        #expect(query["Limit"] == "8")
        #expect(entries.map(\.tab) == [.shows, .movies])
        #expect(entries.map { DeepLink(url: $0.detailURL) } == [.item(itemId: "s"), .item(itemId: "m")])
        #if os(tvOS)
        #expect(entries.first?.posterURL?.path.hasSuffix("/Items/s/Images/Primary") == true)
        #endif
    }

    @Test func authorizationHeaderCarriesIdentityAndToken() {
        let identity = ClientIdentity(clientName: "Corrosion iOS", deviceName: "Isaac's \"Phone\"", deviceId: "abc", version: "1.2.3")
        #expect(identity.authorizationHeader(token: "t0k")
            == "MediaBrowser Client=\"Corrosion iOS\", Device=\"Isaac's \\\"Phone\\\"\", DeviceId=\"abc\", Version=\"1.2.3\", Token=\"t0k\"")
        #expect(!identity.authorizationHeader(token: nil).contains("Token"))
    }

    @Test func authorizationHeaderIsPrintableASCII() {
        let identity = ClientIdentity(clientName: "Corrosion macOS", deviceName: "Isaac’s “Café” Mac 🎬", deviceId: "abc", version: "1")
        let header = identity.authorizationHeader(token: "t0k")
        #expect(header.contains("Device=\"Isaac's \\\"Cafe\\\" Mac \""))
        #expect(header.hasSuffix("Token=\"t0k\""))
        #expect(header.unicodeScalars.allSatisfy { (0x20...0x7E).contains($0.value) })
    }

    @Test func quickConnectFlowStoresTokenAndUser() async throws {
        let t = MockTransport()
        t.respond("POST", "/QuickConnect/Initiate", body: "{\"Code\":\"123456\",\"Secret\":\"s3cret\"}")
        t.respond("GET", "/QuickConnect/Connect", body: "{\"Secret\":\"s3cret\",\"Code\":\"123456\",\"Authenticated\":false}")
        t.respond("GET", "/QuickConnect/Connect", body: "{\"Secret\":\"s3cret\",\"Code\":\"123456\",\"Authenticated\":true}")
        t.respond("POST", "/Users/AuthenticateWithQuickConnect", body: "{\"AccessToken\":\"tv-token\",\"User\":{\"Id\":\"u1\",\"Name\":\"house\",\"Policy\":{\"IsAdministrator\":true,\"EnableLiveTvAccess\":true}}}")
        let client = CorrosionClient.mock(t, token: nil)

        let start = try await client.quickConnectInitiate()
        #expect(start.code == "123456")
        // Initiate carries the client identity without a token, so the server records the device.
        #expect(t.requests("POST", "/QuickConnect/Initiate").first?.authorization
            == "MediaBrowser Client=\"Corrosion tvOS\", Device=\"Living Room\", DeviceId=\"dev-1\", Version=\"1.0\"")

        #expect(try await client.quickConnectStatus(secret: start.secret).authenticated == false)
        #expect(try await client.quickConnectStatus(secret: start.secret).authenticated == true)
        #expect(t.requests("GET", "/QuickConnect/Connect").first?.query["secret"] == "s3cret")

        let auth = try await client.authenticateWithQuickConnect(secret: start.secret)
        #expect(auth.accessToken == "tv-token")
        #expect(auth.user.name == "house")
        #expect(auth.user.policy.isAdministrator)
        #expect(t.requests("POST", "/Users/AuthenticateWithQuickConnect").first?.json["Secret"] as? String == "s3cret")

        let signed = client.with(token: auth.accessToken)
        #expect(signed.identity.authorizationHeader(token: signed.token).hasSuffix("Token=\"tv-token\""))
    }

    @Test func initiateRateLimitSurfacesAsRateLimited() async {
        let t = MockTransport()
        t.respond("POST", "/QuickConnect/Initiate", status: 429, body: "")
        await #expect(throws: CorrosionError.rateLimited) {
            _ = try await CorrosionClient.mock(t, token: nil).quickConnectInitiate()
        }
        #expect(CorrosionError.rateLimited.message == "Too many attempts. Try again in a minute.")
    }

    @Test func appPasswordSignInPostsUsernameAndPw() async throws {
        let t = MockTransport()
        t.respond("POST", "/Users/AuthenticateByName", body: "{\"AccessToken\":\"app-token\",\"User\":{\"Id\":\"u2\",\"Name\":\"Junior\"}}")
        let auth = try await CorrosionClient.mock(t, token: nil).authenticateByName(username: "Junior", password: "ABCD-EFGH-JKLM-NPQR")
        #expect(auth.user.id == "u2")
        #expect(!auth.user.policy.isAdministrator)
        let body = try #require(t.requests("POST", "/Users/AuthenticateByName").first).json
        #expect(body["Username"] as? String == "Junior")
        #expect(body["Pw"] as? String == "ABCD-EFGH-JKLM-NPQR")
    }

    @Test func unauthorizedMeIsTypedSoTheSessionCanClear() async {
        let t = MockTransport()
        t.respond("GET", "/Users/Me", status: 401, body: "")
        await #expect(throws: CorrosionError.unauthorized) { _ = try await CorrosionClient.mock(t).me() }
    }

    @Test func playbackInfoBuildsStreamURLWithApiKeyAndSubtitles() async throws {
        let t = MockTransport()
        t.respond("POST", "/Items/m1/PlaybackInfo", body: """
        {"PlaySessionId":"ps1","MediaSources":[{"Id":"m1","Container":"mp4","SupportsDirectPlay":true,
          "DirectStreamUrl":"/Videos/m1/stream?Static=true",
          "MediaStreams":[{"Index":0,"Type":"Video","Codec":"h264"},{"Index":2,"Type":"Subtitle","IsExternal":true,"Language":"eng","DeliveryUrl":"/Videos/m1/m1/Subtitles/2/Stream.vtt"},
            {"Index":3,"Type":"Subtitle","IsExternal":false,"Codec":"subrip","Language":"spa","DeliveryMethod":"External","DeliveryUrl":"/Videos/m1/m1/Subtitles/3/Stream.vtt"},
            {"Index":4,"Type":"Subtitle","IsExternal":false,"Codec":"PGSSUB","Language":"fra"}]}]}
        """)
        let item = Fixtures.decode(Fixtures.item("m1", name: "Harbor Lights", type: "Movie", position: 1_200_000_000))
        let p = try await CorrosionClient.mock(t).presentation(for: item)
        #expect(p.url.absoluteString == "https://tv.example.com/Videos/m1/stream?Static=true&api_key=tok-123")
        #expect(p.startTicks == 1_200_000_000)
        #expect(p.playSessionId == "ps1")
        #expect(p.subtitles.map(\.id) == [2, 3], "embedded text with a DeliveryUrl is listed; image subtitles without one are not")
        #expect(p.subtitles.first?.url.absoluteString == "https://tv.example.com/Videos/m1/m1/Subtitles/2/Stream.vtt?api_key=tok-123")
        let body = try #require(t.requests("POST", "/Items/m1/PlaybackInfo").first).json
        let profile = try #require(body["DeviceProfile"] as? [String: Any])
        let direct = try #require((profile["DirectPlayProfiles"] as? [[String: Any]])?.first)
        #expect(direct["Container"] as? String == "mp4,m4v,mov")
        #expect(direct["VideoCodec"] as? String == "h264,hevc")
        let transcode = try #require((profile["TranscodingProfiles"] as? [[String: Any]])?.first)
        #expect(transcode["Protocol"] as? String == "hls")
        let subProfile = try #require((profile["SubtitleProfiles"] as? [[String: Any]])?.first)
        #expect(subProfile["Format"] as? String == "vtt")
        #expect(subProfile["Method"] as? String == "External")
        #expect(body["StartTimeTicks"] as? Int64 == 1_200_000_000)
    }

    @Test func jellyfinVodDirectPlayAndTranscodeFallback() async throws {
        let t = MockTransport()
        // Jellyfin direct play leaves DirectStreamUrl nil and sets SupportsDirectPlay=true.
        t.respond("POST", "/jellyfin/Items/m1/PlaybackInfo", body: """
        {"PlaySessionId":"ps-jf","MediaSources":[{"Id":"src-1","Container":"mp4","SupportsDirectPlay":true,"MediaStreams":[
          {"Index":2,"Type":"Subtitle","IsExternal":false,"Language":"eng","DeliveryMethod":"External",
           "DeliveryUrl":"/Videos/m1/src-1/Subtitles/2/0/Stream.vtt?api_key=tok-123"}]}]}
        """)
        // Jellyfin transcode/remux sets SupportsDirectPlay=false and supplies TranscodingUrl.
        t.respond("POST", "/jellyfin/Items/m2/PlaybackInfo", body: """
        {"PlaySessionId":"ps-tr","MediaSources":[{"Id":"src-2","Container":"mkv","SupportsDirectPlay":false,
          "SupportsTranscoding":true,"TranscodingUrl":"/videos/m2/master.m3u8?PlaySessionId=ps-tr&api_key=tok-123"}]}
        """)
        // Jellyfin truly unplayable (transcoding disabled): SupportsDirectPlay=false, no TranscodingUrl.
        t.respond("POST", "/jellyfin/Items/m3/PlaybackInfo", body: """
        {"PlaySessionId":"ps-no","MediaSources":[{"Id":"src-3","Container":"mkv","SupportsDirectPlay":false,"SupportsTranscoding":false}]}
        """)
        let client = CorrosionClient(baseURL: URL(string: "https://jf.example.com/jellyfin")!,
                                     identity: ClientIdentity(clientName: "Corrosion tvOS", deviceName: "Living Room", deviceId: "dev-1", version: "1.0"),
                                     token: "tok-123", transport: t)
        let p1 = try await client.presentation(for: Fixtures.decode(Fixtures.item("m1", name: "Direct", type: "Movie")))
        #expect(p1.url.absoluteString == "https://jf.example.com/jellyfin/Videos/m1/stream?Static=true&MediaSourceId=src-1&DeviceId=dev-1&PlaySessionId=ps-jf&api_key=tok-123")
        #expect(p1.subtitles.first?.url.absoluteString == "https://jf.example.com/jellyfin/Videos/m1/src-1/Subtitles/2/0/Stream.vtt?api_key=tok-123",
                "does not duplicate api_key and preserves subpath")

        let p2 = try await client.presentation(for: Fixtures.decode(Fixtures.item("m2", name: "MKV", type: "Movie")))
        #expect(p2.url.absoluteString == "https://jf.example.com/jellyfin/videos/m2/master.m3u8?PlaySessionId=ps-tr&api_key=tok-123")

        await #expect(throws: CorrosionError.incompatible) {
            _ = try await client.presentation(for: Fixtures.decode(Fixtures.item("m3", name: "Blocked", type: "Movie")))
        }
    }

    @Test func jellyfinLiveTunePrefersTranscodingUrlOverInternalPath() async throws {
        let t = MockTransport()
        t.respond("POST", "/Items/c1/PlaybackInfo", body: """
        {"PlaySessionId":"ps-live","MediaSources":[{"Id":"native_1","LiveStreamId":"live-99",
          "Path":"http://127.0.0.1:8096/LiveTv/LiveStreamFiles/abc.ts",
          "TranscodingUrl":"/videos/c1/master.m3u8?LiveStreamId=live-99&api_key=tok-123"}]}
        """)
        let channel = Fixtures.decode("{\"Id\":\"c1\",\"Name\":\"News\",\"Type\":\"TvChannel\",\"Number\":\"7\"}")
        let tune = try await CorrosionClient.mock(t).tune(channel)
        #expect(tune.leaseId == "live-99")
        #expect(tune.url.absoluteString == "https://tv.example.com/videos/c1/master.m3u8?LiveStreamId=live-99&api_key=tok-123")
        let reqBody = try #require(t.requests("POST", "/Items/c1/PlaybackInfo").first).json
        #expect(reqBody["AutoOpenLiveStream"] as? Bool == true)
        #expect(reqBody["EnableDirectPlay"] as? Bool == false)
        #expect(reqBody["EnableDirectStream"] as? Bool == false)
    }

    @Test func refreshLiveTvFallsBackToJellyfinScheduledTask() async throws {
        let t = MockTransport()
        t.respond("POST", "/LiveTv/Refresh", status: 404, body: "")
        t.respond("GET", "/ScheduledTasks", body: "[{\"Id\":\"task-guide\",\"Key\":\"RefreshGuide\"}]")
        t.respond("POST", "/ScheduledTasks/Running/task-guide", status: 204, body: "")
        try await CorrosionClient.mock(t).refreshLiveTv()
        #expect(t.requests("POST", "/ScheduledTasks/Running/task-guide").count == 1)
    }

    @Test func multiSourcePresentationPreservesFallbacksAndNextFallbackChain() async throws {
        let t = MockTransport()
        t.respond("POST", "/Items/m1/PlaybackInfo", body: """
        {"PlaySessionId":"ps2","MediaSources":[
          {"Id":"unknown","DirectStreamUrl":"/Videos/m1/stream?Static=true&MediaSourceId=unknown"},
          {"Id":"fb1","Name":"720p","Bitrate":1800000,"Container":"mp4","SupportsDirectPlay":true,
           "DirectStreamUrl":"/Videos/m1/stream?Static=true&MediaSourceId=fb1",
           "MediaStreams":[{"Index":0,"Type":"Video","Codec":"h264"},{"Index":1,"Type":"Audio","Codec":"aac"},
             {"Index":2,"Type":"Subtitle","IsExternal":true,"Language":"eng","DeliveryUrl":"/Videos/m1/fb1/Subtitles/2/Stream.vtt"}]},
          {"Id":"m1","Name":"Harbor Lights","Bitrate":12000000,"Container":"mp4","SupportsDirectPlay":true,
           "DirectStreamUrl":"/Videos/m1/stream?Static=true",
           "MediaStreams":[{"Index":0,"Type":"Video","Codec":"hevc"},{"Index":1,"Type":"Audio","Codec":"eac3"}]}
        ]}
        """)
        let item = Fixtures.decode(Fixtures.item("m1", name: "Harbor Lights", type: "Movie"))
        let p = try await CorrosionClient.mock(t).presentation(for: item)
        #expect(p.variants.map(\.id) == ["m1", "fb1", "unknown"])
        #expect(p.mediaSourceId == "m1")
        #expect(p.url == p.variants[0].url)
        #expect(p.variants[0].id == "m1")
        #expect(p.variants[1].id == "fb1")
        #expect(p.variants[1].url.absoluteString == "https://tv.example.com/Videos/m1/stream?Static=true&MediaSourceId=fb1&api_key=tok-123")
        #expect(p.variants[1].subtitles.first?.url.absoluteString == "https://tv.example.com/Videos/m1/fb1/Subtitles/2/Stream.vtt?api_key=tok-123")
        let next = p.nextFallback(after: "m1", excluding: ["m1"])
        #expect(next?.id == "fb1")
        #expect(p.nextFallback(after: "fb1", excluding: ["m1", "fb1"])?.id == "unknown")
        #expect(p.nextFallback(after: "unknown", excluding: ["m1", "fb1", "unknown"]) == nil)
    }

    @Test func incompatibleStreamIsAClearError() async {
        let t = MockTransport()
        t.respond("POST", "/Items/x/PlaybackInfo", body: "{\"ErrorCode\":\"NoCompatibleStream\",\"MediaSources\":[]}")
        let item = Fixtures.decode(Fixtures.item("x", name: "DTS Movie", type: "Movie"))
        await #expect(throws: CorrosionError.incompatible) { _ = try await CorrosionClient.mock(t).presentation(for: item) }
        #expect(CorrosionError.incompatible.message == "Can't play this title on this device.")
    }

    @Test func liveTuneUsesLeaseAndPathAndClosesLease() async throws {
        let t = MockTransport()
        t.respond("POST", "/Items/c1/PlaybackInfo", body: """
        {"PlaySessionId":"lease-1","MediaSources":[{"Id":"c1","Container":"ts","LiveStreamId":"lease-1",
          "DirectStreamUrl":"/Videos/c1/stream?LiveStreamId=lease-1","Path":"/Videos/c1/live.m3u8?LiveStreamId=lease-1"}]}
        """)
        t.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        let channel = Fixtures.decode("{\"Id\":\"c1\",\"Name\":\"News\",\"Type\":\"TvChannel\",\"Number\":\"7\"}")
        let client = CorrosionClient.mock(t)
        let tune = try await client.tune(channel)
        #expect(tune.leaseId == "lease-1")
        #expect(tune.url.absoluteString == "https://tv.example.com/Videos/c1/live.m3u8?LiveStreamId=lease-1")
        try await client.closeLiveStream(tune.leaseId)
        #expect(t.requests("POST", "/LiveStreams/Close").first?.query["LiveStreamId"] == "lease-1")
    }

    @Test func tuneGatewayErrorsBecomeChannelUnavailable() async {
        let t = MockTransport()
        t.respond("POST", "/Items/c9/PlaybackInfo", status: 502, body: "")
        t.respond("POST", "/Items/c9/PlaybackInfo", status: 429, body: "")
        let channel = Fixtures.decode("{\"Id\":\"c9\",\"Name\":\"Dead\",\"Type\":\"TvChannel\"}")
        await #expect(throws: CorrosionError.channelUnavailable) { _ = try await CorrosionClient.mock(t).tune(channel) }
        await #expect(throws: CorrosionError.channelUnavailable, "429: provider slots full") { _ = try await CorrosionClient.mock(t).tune(channel) }
        #expect(CorrosionError.channelUnavailable.message == "Channel unavailable right now.")
    }

    @Test func progressReportsCarrySessionFields() async throws {
        let t = MockTransport()
        for path in ["/Sessions/Playing", "/Sessions/Playing/Progress", "/Sessions/Playing/Stopped"] {
            t.respond("POST", path, status: 204, body: "")
        }
        let client = CorrosionClient.mock(t)
        let report = PlaybackReport(itemId: "m1", positionTicks: 50_000_000, playSessionId: "ps1", mediaSourceId: "m1", isPaused: true)
        try await client.reportStart(report)
        try await client.reportProgress(report)
        try await client.reportStopped(report)
        let body = try #require(t.requests("POST", "/Sessions/Playing/Progress").first).json
        #expect(body["ItemId"] as? String == "m1")
        #expect(body["PositionTicks"] as? Int64 == 50_000_000)
        #expect(body["PlaySessionId"] as? String == "ps1")
        #expect(body["MediaSourceId"] as? String == "m1")
        #expect(body["IsPaused"] as? Bool == true)
        #expect(t.requests("POST", "/Sessions/Playing/Stopped").count == 1)
    }

    @Test func playedAndFavoriteUseCanonicalRoutesWithLegacyFallback() async throws {
        let t = MockTransport()
        t.respond("POST", "/UserPlayedItems/e1", body: "{}")
        t.respond("DELETE", "/UserFavoriteItems/e1", status: 404, body: "")
        t.respond("DELETE", "/Users/u1/FavoriteItems/e1", body: "{}")
        let client = CorrosionClient.mock(t)
        try await client.setPlayed(true, itemId: "e1", userId: "u1")
        try await client.setFavorite(false, itemId: "e1", userId: "u1")
        #expect(t.requests("POST", "/UserPlayedItems/e1").count == 1)
        #expect(t.requests("DELETE", "/Users/u1/FavoriteItems/e1").count == 1)
    }

    @Test func listQueriesRequestJellyfinFieldsAndDecodeFlatSearchHints() async throws {
        let t = MockTransport()
        t.respond("GET", "/Items", body: Fixtures.page([Fixtures.item("m1", name: "Alpha", type: "Movie")]))
        t.respond("GET", "/Search/Hints", body: """
        {"SearchHints":[
          {"ItemId":"m1","Name":"Harbor Lights","Type":"Movie","PrimaryImageTag":"p1","BackdropImageTag":"b1","BackdropImageItemId":"m1"},
          {"ItemId":"e1","Name":"Pilot","Type":"Episode","Series":"Tides","BackdropImageTag":"sb1","BackdropImageItemId":"s1"}
        ],"TotalRecordCount":2}
        """)
        let client = CorrosionClient.mock(t)
        let page = try await client.items(type: .movie, sortBy: "DateCreated", descending: true, nameStartsWith: "A")
        #expect(page.items.first?.name == "Alpha")
        let q = try #require(t.requests("GET", "/Items").first).query
        #expect(q["IncludeItemTypes"] == "Movie")
        #expect(q["SortBy"] == "DateCreated")
        #expect(q["SortOrder"] == "Descending")
        #expect(q["NameStartsWith"] == "A")
        #expect(q["Recursive"] == "true")
        #expect(q["Fields"] == "Overview,Genres,DateCreated")
        #expect(q["UserId"] == nil)
        let hints = try await client.searchHints("harbor")
        #expect(hints[0].imageTags["Primary"] == "p1")
        #expect(hints[0].backdropImageTags == ["b1"])
        #expect(hints[1].seriesName == "Tides")
        #expect(hints[1].parentBackdropItemId == "s1")
        #expect(hints[1].parentBackdropImageTags == ["sb1"])
    }

    @Test func artworkURLsFollowTagsAndFallBackToSeriesBackdrop() {
        let client = CorrosionClient.mock(MockTransport())
        let episode = Fixtures.decode("""
        {"Id":"e1","Name":"Pilot","Type":"Episode","SeriesId":"s1","ParentBackdropItemId":"s1","ParentBackdropImageTags":["bb"],"ImageTags":{"Primary":"pp"}}
        """)
        #expect(client.backdropURL(episode, width: 640)?.absoluteString
            == "https://tv.example.com/Items/s1/Images/Backdrop?format=jpg&maxWidth=640&tag=bb")
        #expect(client.posterURL(episode, width: 480)?.absoluteString
            == "https://tv.example.com/Items/e1/Images/Primary?format=jpg&maxWidth=480&tag=pp")
        #expect(client.logoURL(episode) == nil)
    }

    @Test func serverAddressNormalization() {
        #expect((try? ServerAddress.parse(" tv.example.com ").get())?.absoluteString == "https://tv.example.com")
        #expect((try? ServerAddress.parse("http://10.0.0.5:8097/").get())?.absoluteString == "http://10.0.0.5:8097")
        #expect(ServerAddress.parse("") == .failure(.empty))
        #expect(ServerAddress.parse("ftp://x") == .failure(.invalid))
        #expect(StoredSession.key(for: URL(string: "https://TV.example.com/#/live")!) == "https://tv.example.com")
    }
}
