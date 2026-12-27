import CorrosionKit
import Foundation
import Testing

@Suite struct IntegrationFeatureTests {
    @Test func deepLinkRoundTripsAllSupportedRoutes() {
        let cases: [DeepLink] = [
            .tab(.movies),
            .tab(.shows),
            .tab(.live),
            .tab(.settings),
            .search(query: nil),
            .search(query: "blade runner"),
            .item(itemId: "movie-42"),
            .play(itemId: "ep-99", positionTicks: nil),
            .play(itemId: "ep-99", positionTicks: 120_000_000),
            .tune(channelId: "ch-7"),
        ]
        for link in cases {
            let parsed = DeepLink(url: link.url)
            #expect(parsed == link, "Failed round-trip for \(link.url.absoluteString)")
        }

        // `corrosion://live/<channelId>` is an alias for tuning that channel.
        #expect(DeepLink(url: URL(string: "corrosion://live/ch-5")!) == .tune(channelId: "ch-5"))
        // Blank search query collapses to nil.
        #expect(DeepLink(url: URL(string: "corrosion://search?q=%20%20")!) == .search(query: nil))
        // Non-positive ticks are ignored.
        #expect(DeepLink(url: URL(string: "corrosion://play/m1?ticks=0")!) == .play(itemId: "m1", positionTicks: nil))
        // Invalid schemes, hosts, or missing IDs are rejected.
        #expect(DeepLink(url: URL(string: "https://example.com/item/1")!) == nil)
        #expect(DeepLink(url: URL(string: "corrosion://unknown/1")!) == nil)
        #expect(DeepLink(url: URL(string: "corrosion://item")!) == nil)
        #expect(DeepLink(url: URL(string: "corrosion://play")!) == nil)
        #expect(DeepLink(url: URL(string: "corrosion://tune")!) == nil)
    }

    @Test func deepLinkMapsQuickActionShortcutTypes() {
        #expect(DeepLink(shortcutType: DeepLink.ShortcutType.search) == .search(query: nil))
        #expect(DeepLink(shortcutType: DeepLink.ShortcutType.live) == .tab(.live))
        #expect(DeepLink(shortcutType: DeepLink.ShortcutType.movies) == .tab(.movies))
        #expect(DeepLink(shortcutType: DeepLink.ShortcutType.shows) == .tab(.shows))
        #expect(DeepLink(shortcutType: "io.github.isolson.corrosion.quickaction.nope") == nil)
    }

    @Test func handoffPayloadRoundTripsViewAndPlayback() throws {
        let view = HandoffPayload(itemId: "m1", title: "Arrival", serverKey: "https://tv.local", isPlayback: false)
        let decodedView = try #require(HandoffPayload(userInfo: view.userInfo, activityType: view.activityType))
        #expect(decodedView == view)
        #expect(decodedView.deepLink == .item(itemId: "m1"))

        let play = HandoffPayload(itemId: "e5", title: "Severance", serverKey: "https://tv.local", positionTicks: 45_000_000, isPlayback: true)
        let decodedPlay = try #require(HandoffPayload(userInfo: play.userInfo, activityType: play.activityType))
        #expect(decodedPlay == play)
        #expect(decodedPlay.deepLink == .play(itemId: "e5", positionTicks: 45_000_000))

        #expect(HandoffPayload(userInfo: view.userInfo, activityType: "com.example.other") == nil)
        #expect(HandoffPayload(userInfo: [:], activityType: Handoff.viewItemActivityType) == nil)
    }

    @Test func widgetCaptionsAndArtworkAdaptToContent() throws {
        let movie = Item(id: "m", name: "Movie", type: .movie, productionYear: 2010, officialRating: "PG-13",
                         runTimeTicks: Ticks(seconds: 5880), genres: ["Comedy"], imageTags: ["Primary": "p"],
                         backdropImageTags: ["wide"], userData: UserData(playbackPositionTicks: Ticks(seconds: 120)))
        let recent = HomeScreenEntry(item: movie, tab: .movies, accountKey: "a", recent: true)
        #expect(recent.compactSubtitle == "2010 · 1h 38m")
        #expect(recent.progress == 0)
        #expect(recent.poster?.kind == .primary)
        #expect(recent.still?.kind == .backdrop)
        #expect(HomeScreenEntry(item: movie, tab: .movies, accountKey: "a").compactSubtitle == "96m left")
        var episode = Item(id: "ep", name: "Episode", type: .episode, runTimeTicks: Ticks(seconds: 3600),
                           indexNumber: 4, parentIndexNumber: 2, seriesId: "series", imageTags: ["Primary": "still"],
                           parentBackdropImageTags: ["parent"], userData: UserData(playbackPositionTicks: Ticks(seconds: 2521)))
        let next = HomeScreenEntry(item: episode, tab: .shows, accountKey: "a")
        #expect(next.compactSubtitle == "S2 E4 · 18m left")
        #expect(next.still?.tag == "still")
        episode.imageTags = [:]
        #expect(HomeScreenEntry(item: episode, tab: .shows, accountKey: "a").still?.id == "series")
        let old = Data(#"{"id":"1","tab":"movies","title":"Old","progress":0,"accountKey":"a"}"#.utf8)
        let legacy = try JSONDecoder().decode(HomeScreenEntry.self, from: old)
        #expect(legacy.still == nil && legacy.compactSubtitle == nil)
    }

    @Test func upNextSnapshotStoreIsolatesProfilesOnSameServer() {
        let suite = "corrosion.test.upnext.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }

        let movie = Item(
            id: "m1",
            name: "Dune",
            type: .movie,
            runTimeTicks: Ticks(seconds: 9000),
            userData: UserData(playbackPositionTicks: 3000 * 10_000_000, played: false, isFavorite: false)
        )
        let episode = Item(
            id: "e1",
            name: "Pilot",
            type: .episode,
            runTimeTicks: Ticks(seconds: 3000),
            indexNumber: 1,
            parentIndexNumber: 1,
            seriesId: "s1",
            seriesName: "Severance",
            userData: UserData(playbackPositionTicks: 1500 * 10_000_000, played: false, isFavorite: false)
        )

        let adminKey = StoredSession(serverURL: URL(string: "https://tv.local")!, token: "t1", userId: "admin", userName: "Admin").accountKey
        let kidKey = StoredSession(serverURL: URL(string: "https://tv.local")!, token: "t2", userId: "kid", userName: "Kid").accountKey
        #expect(adminKey != kidKey)

        UpNextSnapshotStore.update(tab: .movies, items: [movie], accountKey: adminKey, defaults: defaults)
        let merged = UpNextSnapshotStore.update(tab: .shows, items: [episode], accountKey: adminKey, defaults: defaults)
        #expect(merged.items.map(\.id) == ["e1", "m1"])
        #expect(merged.items[0].title == "Severance")
        #expect(merged.items[0].subtitle == "S1 E1 · Pilot")
        #expect(merged.items[0].playURL.absoluteString == "corrosion://play/e1")

        // Switching to a capped kid profile on the SAME server evicts admin's titles immediately.
        let kidSnapshot = UpNextSnapshotStore.update(tab: .movies, items: [], accountKey: kidKey, defaults: defaults)
        #expect(kidSnapshot.items.isEmpty)

        UpNextSnapshotStore.clear(defaults: defaults)
        #expect(UpNextSnapshotStore.load(defaults: defaults).items.isEmpty)
    }

    @Test func tuneClosesAllocatedLeaseWhenPlaybackURLIsUnusable() async throws {
        let mock = MockTransport()
        mock.respond("POST", "/Items/ch1/PlaybackInfo", body: """
            {"PlaySessionId":"ps1","MediaSources":[{"Id":"ch1","LiveStreamId":"lease-orphan","Path":"http://127.0.0.1:8096/internal"}]}
            """)
        mock.respond("POST", "/LiveStreams/Close", status: 204, body: "")
        let client = CorrosionClient(
            baseURL: URL(string: "https://tv.example.com")!,
            identity: ClientIdentity(clientName: "Corrosion iOS", deviceName: "Test", deviceId: "d1", version: "1"),
            token: "tok",
            transport: mock
        )
        await #expect(throws: CorrosionError.channelUnavailable) {
            _ = try await client.tune(Item(id: "ch1", name: "News", type: .tvChannel))
        }
        let closes = mock.recorded.filter { $0.path.hasSuffix("/LiveStreams/Close") }
        #expect(closes.count == 1)
        #expect(closes[0].query["LiveStreamId"] == "lease-orphan")
    }

    @Test func presentationScopesApiKeyToSameOriginAndRespectsExplicitIncompatibility() async throws {
        let mock = MockTransport()
        // 1. Cross-origin absolute media & subtitle URLs MUST NOT receive api_key.
        mock.respond("POST", "/jellyfin/Items/m1/PlaybackInfo", body: """
            {"PlaySessionId":"ps","MediaSources":[{"Id":"s1","SupportsDirectPlay":true,
            "DirectStreamUrl":"https://cdn.other.invalid/video.mp4",
            "MediaStreams":[{"Index":2,"Type":"Subtitle","DeliveryUrl":"https://cdn.other.invalid/sub.vtt"}]}]}
            """)
        // 2. Same-origin reverse-proxy path preserves prefix once and appends api_key.
        mock.respond("POST", "/jellyfin/Items/m2/PlaybackInfo", body: """
            {"PlaySessionId":"ps","MediaSources":[{"Id":"s2","SupportsDirectPlay":true,
            "DirectStreamUrl":"/jellyfin/Videos/m2/stream?Static=true"}]}
            """)
        // 3. Explicit SupportsDirectPlay=false & SupportsDirectStream=false ignores DirectStreamUrl -> incompatible.
        mock.respond("POST", "/jellyfin/Items/m3/PlaybackInfo", body: """
            {"PlaySessionId":"ps","MediaSources":[{"Id":"s3","SupportsDirectPlay":false,"SupportsDirectStream":false,
            "DirectStreamUrl":"/Videos/m3/stream"}]}
            """)
        // 4. Explicit direct incompatibility with TranscodingUrl -> uses HLS fallback.
        mock.respond("POST", "/jellyfin/Items/m4/PlaybackInfo", body: """
            {"PlaySessionId":"ps","MediaSources":[{"Id":"s4","SupportsDirectPlay":false,"SupportsDirectStream":false,
            "DirectStreamUrl":"/Videos/m4/stream","TranscodingUrl":"/videos/m4/master.m3u8"}]}
            """)
        let client = CorrosionClient(
            baseURL: URL(string: "https://tv.example.com/jellyfin")!,
            identity: ClientIdentity(clientName: "Corrosion iOS", deviceName: "Test", deviceId: "d1", version: "1"),
            token: "secret-tok",
            transport: mock
        )

        let p1 = try await client.presentation(for: Item(id: "m1", name: "Cross", type: .movie))
        #expect(p1.url.absoluteString == "https://cdn.other.invalid/video.mp4")
        #expect(p1.subtitles.first?.url.absoluteString == "https://cdn.other.invalid/sub.vtt")

        let p2 = try await client.presentation(for: Item(id: "m2", name: "Same", type: .movie))
        #expect(p2.url.absoluteString == "https://tv.example.com/jellyfin/Videos/m2/stream?Static=true&api_key=secret-tok")

        await #expect(throws: CorrosionError.incompatible) {
            _ = try await client.presentation(for: Item(id: "m3", name: "Blocked", type: .movie))
        }

        let p4 = try await client.presentation(for: Item(id: "m4", name: "Transcode", type: .movie))
        #expect(p4.url.absoluteString == "https://tv.example.com/jellyfin/videos/m4/master.m3u8?api_key=secret-tok")
    }
}
