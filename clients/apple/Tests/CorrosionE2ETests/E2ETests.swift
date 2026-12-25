// The harness starts the server with Process, which exists on macOS only.
#if os(macOS)
import CorrosionKit
import Foundation
import Testing
@testable import CorrosionUI

/// Every user journey against a real `corrosion` process. See clients/e2e/harness.py.
@Suite(.enabled(if: LiveServer.available, "needs target/debug/corrosion"), .serialized)
struct E2ETests {
    let server = LiveServer.shared

    // MARK: Discovery and sign-in

    @Test func serverDiscoveryAndQuickConnectForTheKid() async throws {
        let tv = server.anonymous("tvOS")
        let info = try await tv.publicInfo()
        #expect(info.serverName == "Corrosion")

        let start = try await tv.quickConnectInitiate()
        #expect(start.code.count == 6)
        #expect(try await tv.quickConnectStatus(secret: start.secret).authenticated == false)

        // The phone previews the device, then approves it as the kid.
        let (previewStatus, previewData) = try await server.web("GET", "account/quickconnect/\(start.code)")
        #expect(previewStatus == 200)
        let preview = try #require(try JSONSerialization.jsonObject(with: previewData) as? [String: Any])
        #expect(preview["AppName"] as? String == "Corrosion tvOS")
        #expect(preview["DeviceName"] as? String == "E2E tvOS")
        let (approve, _) = try await server.web("POST", "QuickConnect/Authorize", body: ["code": start.code, "user_id": server.info.kidId])
        #expect(approve == 200 || approve == 204)

        #expect(try await tv.quickConnectStatus(secret: start.secret).authenticated == true)
        let auth = try await tv.authenticateWithQuickConnect(secret: start.secret)
        #expect(auth.user.name == "Junior")
        let me = try await tv.with(token: auth.accessToken).me()
        #expect(me.policy.isAdministrator == false)
        #expect(me.policy.enableLiveTvAccess == false, "a capped kid has no Live TV")

        // A used secret is gone.
        await #expect(throws: CorrosionError.self) { _ = try await tv.quickConnectStatus(secret: start.secret) }
    }

    @Test func appPasswordSignInOnEveryPlatformName() async throws {
        for platform in ["macOS", "iOS", "tvOS"] {
            let client = try await server.admin(platform)
            let me = try await client.me()
            #expect(me.name == "admin")
            #expect(me.policy.isAdministrator)
            #expect(me.policy.enableLiveTvAccess)
        }
        let bad = server.anonymous()
        await #expect(throws: CorrosionError.unauthorized) {
            _ = try await bad.authenticateByName(username: "admin", password: "WRONG-WRON-GWRO-NGWR")
        }
    }

    @Test func storedSessionRestoresAgainstTheServerAndRevocationSignsOut() async throws {
        // A dedicated password, because this test revokes the device it creates.
        let password = try await server.appPassword(for: server.info.adminId, label: "E2E revoke me")
        let auth = try await server.anonymous("iOS").authenticateByName(username: "admin", password: password)
        let client = server.anonymous("iOS").with(token: auth.accessToken)
        let store = MemoryCredentialStore()
        try store.save(StoredSession(serverURL: server.info.baseURL, token: client.token!, userId: server.info.adminId, userName: "admin"))
        let session = await MainActor.run {
            SessionModel(credentials: store, history: MemoryServerHistory(), identity: server.identity("iOS"),
                         transport: URLSessionTransport(), defaults: UserDefaults(suiteName: "e2e-\(UUID().uuidString)")!)
        }
        await session.restore()
        #expect(await session.account?.user.name == "admin")

        // Revoke that device from the web; the next launch must sign out.
        let (_, data) = try await server.web("GET", "account")
        let account = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        let devices = try #require(account["Devices"] as? [[String: Any]])
        let mine = try #require(devices.first { ($0["device_label"] as? String) == "E2E revoke me" })
        let (status, _) = try await server.web("DELETE", "account/devices/\(mine["id"] as! String)")
        #expect(status == 200 || status == 204)
        await #expect(throws: CorrosionError.unauthorized) { _ = try await client.me() }
        let again = await MainActor.run {
            SessionModel(credentials: store, history: MemoryServerHistory(), identity: server.identity("iOS"),
                         transport: URLSessionTransport(), defaults: UserDefaults(suiteName: "e2e-\(UUID().uuidString)")!)
        }
        await again.restore()
        #expect(await again.account == nil)
        #expect(store.load().isEmpty, "a 401 removes the stored session")
    }

    // MARK: Catalog

    @Test @MainActor func homeComposesFromTheRealLibrary() async throws {
        let client = try await server.admin()
        let account = SessionModel.Account(client: client, user: try await client.me(),
                                           stored: StoredSession(serverURL: server.info.baseURL, token: client.token!, userId: server.info.adminId, userName: "admin"))
        let movies = HomeModel(tab: .movies, account: account)
        await movies.load()
        #expect(movies.phase == .ready)
        #expect(movies.total == 5)
        #expect(Set(movies.recent.map(\.name)) == ["Harbor Lights", "Blue Night", "Deep Field", "Alpha Rising", "9 Lives"])
        #expect(!movies.hero.isEmpty, "every movie has a fanart backdrop")
        #expect(movies.hero.allSatisfy { $0.hasBackdrop && !$0.isInProgress })
        #expect(movies.genres.map(\.title) == ["Drama"], "only Drama has three or more titles")
        // The fixture clip is shorter than a minute, so the probed runtime is left out of the line.
        #expect(movies.recent.first { $0.name == "Harbor Lights" }?.metadataLine == "2023 · PG-13 · Drama, Romance")

        let shows = HomeModel(tab: .shows, account: account)
        await shows.load()
        #expect(Set(shows.recent.map(\.name)) == ["Tides", "Sprouts"])
        #expect(shows.recent.allSatisfy { $0.type == .series })
        let recent = try await client.recentlyAdded(accountKey: account.stored.accountKey)
        #expect(Set(recent.map(\.id)) == Set((movies.recent + shows.recent).map(\.id)))
    }

    @Test func detailSeasonsEpisodesAndSimilar() async throws {
        let client = try await server.admin()
        let tides = try #require(try await client.items(type: .series).items.first { $0.name == "Tides" })
        let seasons = try await client.seasons(seriesId: tides.id)
        #expect(seasons.map(\.indexNumber) == [1, 2])
        let episodes = try await client.episodes(seriesId: tides.id)
        #expect(EpisodeOrder.sorted(episodes).map(\.name) == ["Pilot", "Undertow", "Slack Water"])
        let pilot = try #require(episodes.first { $0.name == "Pilot" })
        #expect(pilot.episodeCode == "S1 E1")
        #expect(EpisodeOrder.next(after: pilot, in: episodes)?.name == "Undertow")
        let entry = EpisodeOrder.entryPoint(seriesId: tides.id, resume: [], nextUp: try await client.nextUp(), episodes: episodes)
        #expect(entry?.name == "Pilot")
        let similar = try await client.similar(tides.id)
        #expect(similar.allSatisfy { $0.id != tides.id })
    }

    @Test func chaptersReachTheItemAndChapterTracksAreNotSubtitles() async throws {
        let client = try await server.admin()
        let movies = try await client.items(type: .movie).items
        let alpha = try #require(movies.first { $0.name == "Alpha Rising" })
        let titles = alpha.chapters.enumerated().map { $1.title(index: $0) }
        #expect(titles == ["Cold Open", "The Climb", "Summit"])
        #expect(alpha.chapters.map(\.startTicks) == [0, 4_000_000, 7_000_000])
        let embedded = alpha.mediaStreams.filter { $0.type == "Subtitle" && !$0.isExternal }
        #expect(embedded.isEmpty, "the chapter track is not a subtitle")
        let others = movies.filter { $0.name != "Alpha Rising" }
        #expect(others.flatMap(\.chapters).isEmpty)
    }

    @Test func alphabetJumpAndSearch() async throws {
        let client = try await server.admin()
        #expect(try await client.items(type: .movie, nameStartsWith: "A").items.map(\.name) == ["Alpha Rising"])
        #expect(try await client.items(type: .movie, nameLessThan: "A").items.map(\.name) == ["9 Lives"])
        #expect(try await client.items(type: .movie, nameStartsWith: "Q").items.isEmpty)
        let paged = try await client.items(type: .movie, startIndex: 3, limit: 2)
        #expect(paged.items.count == 2)
        #expect(paged.totalRecordCount == 5)

        let typo = try await client.searchHints("harbr lihgts")
        #expect(typo.first?.name == "Harbor Lights", "typo-tolerant search")
        let groups = SearchGrouper.groups(for: "harbr", hints: typo)
        #expect(groups.first?.title == "Top Result")

        let adultChannels = try await client.searchHints("news").filter { $0.type == .tvChannel }
        #expect(adultChannels.map(\.name) == ["News"])
        let kid = try await server.kid()
        let kidChannels = try await kid.searchHints("news").filter { $0.type == .tvChannel }
        #expect(kidChannels.isEmpty, "a capped kid sees no live channels in search")
    }

    // MARK: Artwork

    @Test func taggedAnonymousArtworkAndRefusals() async throws {
        let client = try await server.admin()
        let harbor = try #require(try await client.items(type: .movie).items.first { $0.name == "Harbor Lights" })
        #expect(Set(harbor.imageTags.keys).isSuperset(of: ["Primary", "Logo"]))
        #expect(!harbor.backdropImageTags.isEmpty)
        var art: [(String, URL?)] = [("poster", client.posterURL(harbor, width: 200)), ("backdrop", client.backdropURL(harbor, width: 400)), ("logo", client.logoURL(harbor, height: 60))]
        if let thumbTag = harbor.imageTags["Thumb"] { art.append(("thumb", client.imageURL(itemId: harbor.id, kind: .thumb, tag: thumbTag))) }
        for (kind, url) in art {
            let url = try #require(url, "\(kind) should exist")
            let (response, data) = try await server.fetch(url)
            #expect(response.statusCode == 200, "\(kind) with tag and no header")
            #expect(response.value(forHTTPHeaderField: "Content-Type")?.hasPrefix("image/") == true)
            #expect(!data.isEmpty)
        }
        var noTag = URLComponents(url: client.posterURL(harbor)!, resolvingAgainstBaseURL: false)!
        noTag.queryItems = noTag.queryItems?.filter { $0.name != "tag" }
        #expect(try await server.fetch(noTag.url!).0.statusCode == 401, "no tag, no header: refused")
        var wrongTag = URLComponents(url: client.posterURL(harbor)!, resolvingAgainstBaseURL: false)!
        wrongTag.queryItems = wrongTag.queryItems?.map { $0.name == "tag" ? URLQueryItem(name: "tag", value: "nope") : $0 }
        #expect(try await server.fetch(wrongTag.url!).0.statusCode == 401)
        #expect(harbor.blurHash(kind: .primary) == nil, "local sidecar art carries no BlurHash; the placeholder path must tolerate nil")
    }

    // MARK: Playback

    @Test func directPlayRangeSubtitlesAndResume() async throws {
        let client = try await server.admin()
        var harbor = try #require(try await client.items(type: .movie).items.first { $0.name == "Harbor Lights" })
        let presentation = try await client.presentation(for: harbor)
        #expect(presentation.url.query?.contains("api_key=") == true)
        #expect(presentation.startTicks == 0)
        let (range, body) = try await server.fetch(presentation.url, headers: ["Range": "bytes=0-99"])
        #expect(range.statusCode == 206)
        #expect(range.value(forHTTPHeaderField: "Content-Range")?.hasPrefix("bytes 0-99/") == true)
        #expect(body.count == 100)
        let (head, _) = try await server.fetch(presentation.url, method: "HEAD")
        #expect(head.statusCode == 200)
        #expect(head.value(forHTTPHeaderField: "Accept-Ranges") == "bytes")

        let subtitle = try #require(presentation.subtitles.first)
        #expect(subtitle.label.localizedCaseInsensitiveContains("English") || subtitle.label == "en")
        let (vttResponse, vtt) = try await server.fetch(subtitle.url)
        #expect(vttResponse.statusCode == 200)
        #expect(vttResponse.value(forHTTPHeaderField: "Content-Type")?.contains("text/vtt") == true)
        let cues = WebVTT.parse(String(decoding: vtt, as: UTF8.self))
        #expect(cues.map(\.text) == ["Hello from Harbor Lights", "Second cue"], "srt converted to vtt, tags stripped")

        // Report a tenth of the runtime, reload, and expect Resume everywhere.
        let runtime = try #require(harbor.runTimeTicks)
        let position = runtime / 10
        let report = PlaybackReport(itemId: harbor.id, positionTicks: position, playSessionId: presentation.playSessionId, mediaSourceId: presentation.mediaSourceId)
        try await client.reportStart(report)
        try await client.reportProgress(report)
        try await client.reportStopped(report)
        harbor = try await client.item(harbor.id)
        #expect(harbor.positionTicks == position)
        #expect(harbor.isInProgress)
        #expect(try await client.resume().contains { $0.id == harbor.id })
        let resumed = try await client.presentation(for: harbor)
        #expect(resumed.startTicks == position)
        #expect(try await client.presentation(for: harbor, fromStart: true).startTicks == 0)
        #expect(HomeComposer.upNext(tab: .movies, resume: try await client.resume(), nextUp: []).first?.id == harbor.id)
        #expect(harbor.upNextCaption.hasPrefix("Resume · "))

        // Finishing marks it played and clears the position.
        try await client.reportStopped(PlaybackReport(itemId: harbor.id, positionTicks: runtime - runtime / 20))
        harbor = try await client.item(harbor.id)
        #expect(harbor.played)
        #expect(harbor.positionTicks == 0)
        try await client.setPlayed(false, itemId: harbor.id, userId: server.info.adminId)
        #expect(try await client.item(harbor.id).played == false)
        try await client.setFavorite(true, itemId: harbor.id, userId: server.info.adminId)
        #expect(try await client.item(harbor.id).isFavorite)
        #expect(try await client.items(type: .movie, favoritesOnly: true).items.map(\.name) == ["Harbor Lights"])
    }

    @Test func episodeResumeFeedsNextUp() async throws {
        let client = try await server.admin()
        let tides = try #require(try await client.items(type: .series).items.first { $0.name == "Tides" })
        let episodes = try await client.episodes(seriesId: tides.id)
        let pilot = try #require(episodes.first { $0.name == "Pilot" })
        let runtime = try #require(pilot.runTimeTicks)
        try await client.reportStopped(PlaybackReport(itemId: pilot.id, positionTicks: runtime - runtime / 20))
        let nextUp = try await client.nextUp()
        #expect(nextUp.first { $0.seriesId == tides.id }?.name == "Undertow", "finishing the pilot makes E2 next up")
        let entry = EpisodeOrder.entryPoint(seriesId: tides.id, resume: try await client.resume(), nextUp: nextUp, episodes: episodes)
        #expect(entry?.name == "Undertow")
        #expect(HomeComposer.upNext(tab: .shows, resume: [], nextUp: nextUp).contains { $0.name == "Undertow" })
    }

    @Test func incompatibleContainerIsRefusedCleanly() async throws {
        let client = try await server.admin()
        let mkv = try #require(try await client.items(type: .movie).items.first { $0.name == "Deep Field" })
        await #expect(throws: CorrosionError.incompatible) { _ = try await client.presentation(for: mkv) }
        let hevc = try #require(try await client.items(type: .movie).items.first { $0.name == "Blue Night" })
        let presentation = try await client.presentation(for: hevc)
        #expect(presentation.mediaSourceId != nil, "HEVC in MP4 direct-plays on Apple")
    }

    // MARK: Live TV

    @Test func liveGuideTuneSegmentsAndLeaseRelease() async throws {
        let client = try await server.admin()
        let channels = try await client.channels()
        #expect(channels.map(\.name) == ["News", "Sports Net"])
        for channel in channels {
            let logo = try #require(client.channelLogoURL(channel), "channel logo tag present")
            let (response, data) = try await server.fetch(logo)
            #expect(response.statusCode == 200)
            #expect(response.value(forHTTPHeaderField: "Content-Type")?.hasPrefix("image/") == true)
            #expect(data.count > 8)
        }
        let airing = try await client.airingPrograms()
        let upcoming = try await client.upcomingPrograms(from: Date(), limit: GuideComposer.upcomingLimit(channelCount: channels.count))
        let rows = GuideComposer.rows(channels: channels, airing: airing, upcoming: upcoming)
        #expect(rows.map { $0.now?.name } == ["Today", "Match Day"])
        #expect(rows.map { $0.next?.name } == ["Late Edition", "Highlights"])
        #expect(rows[0].progress(at: Date()) > 0.3 && rows[0].progress(at: Date()) < 0.7)

        let tune = try await client.tune(channels[0])
        #expect(tune.url.path.hasSuffix("/live.m3u8"))
        let (playlistResponse, playlistData) = try await server.fetch(tune.url)
        #expect(playlistResponse.statusCode == 200, "the lease alone authorizes the playlist")
        let playlist = String(decoding: playlistData, as: UTF8.self)
        #expect(playlist.hasPrefix("#EXTM3U"))
        let segmentLine = try #require(playlist.split(separator: "\n").first { $0.contains("/segments/") })
        let segmentURL = try #require(URL(string: String(segmentLine), relativeTo: server.info.baseURL)?.absoluteURL)
        let (segmentResponse, segment) = try await server.fetch(segmentURL)
        #expect(segmentResponse.statusCode == 200)
        #expect(segment.first == 0x47, "MPEG-TS sync byte")
        #expect(segment.count % 188 == 0)

        let status = try await liveStatus()
        #expect(status["Used"] as? Int == 1)

        // Zap through the player model: the old lease closes before the new tune.
        let account = SessionModel.Account(client: client, user: try await client.me(),
                                           stored: StoredSession(serverURL: server.info.baseURL, token: client.token!, userId: server.info.adminId, userName: "admin"))
        let model = await MainActor.run {
            let model = LivePlayerModel(tune: tune, channels: channels, account: account)
            model.player.isMuted = true
            return model
        }
        await model.tune(to: channels[1])
        #expect(await model.channel.name == "Sports Net")
        #expect(await model.error == nil)
        #expect(try await liveStatus()["Used"] as? Int == 1, "one viewer, one slot")
        await model.stop()
        try await Task.sleep(for: .milliseconds(300))
        #expect(try await liveStatus()["Used"] as? Int == 0, "stop releases the lease")
    }

    /// The real player: the sharper feed loads beside the first, replaces it without a stop, and goes back.
    @Test @MainActor func betterPictureSwapsWithoutStoppingPlayback() async throws {
        let client = try await server.admin()
        let channels = try await client.channels()
        let sports = try #require(channels.first { $0.name == "Sports Net" })
        let account = SessionModel.Account(client: client, user: try await client.me(),
                                           stored: StoredSession(serverURL: server.info.baseURL, token: client.token!, userId: server.info.adminId, userName: "admin"))
        let model = LivePlayerModel(tune: try await client.tune(sports), channels: channels, account: account)
        model.player.isMuted = true
        model.betterEnabled = true
        model.betterTiming.settle = .milliseconds(200)
        let defaults = try #require(UserDefaults(suiteName: "better-e2e"))
        defaults.removePersistentDomain(forName: "better-e2e")
        model.betterMemory.defaults = defaults
        func wait(_ what: String, _ done: () -> Bool) async throws {
            for _ in 0..<300 where !done() { try await Task.sleep(for: .milliseconds(50)) }
            #expect(done(), "\(what): \(model.better), error \(model.error ?? "none")")
        }
        model.start()
        try await wait("first picture") { model.player.timeControlStatus == .playing }
        try await wait("offer") { model.better == .ready("1080p60") }

        // Stands in for the view: the swap waits until this layer shows the hidden player's frame.
        let layer = AVPlayerLayer()
        layer.frame = CGRect(x: 0, y: 0, width: 320, height: 180)
        func attach() {
            guard let next = model.incoming, layer.player !== next else { return }
            layer.player = next
            model.incomingLayer = layer
        }
        let first = model.player
        let lease = model.tune.leaseId
        model.showHUD()
        await model.select()
        #expect(model.better == .loading)
        while model.player === first, model.better.isLoading {
            #expect(first.timeControlStatus == .playing, "the first picture never stops while the next loads")
            attach()
            try await Task.sleep(for: .milliseconds(20))
        }
        #expect(model.better == .on("1080p60"))
        #expect(layer.isReadyForDisplay)
        #expect(model.player !== first && model.player.timeControlStatus == .playing)
        #expect(model.tune.leaseId != lease)
        try await wait("fade") { model.outgoing == nil }
        for _ in 0..<40 where try await liveStatus()["Used"] as? Int != 1 { try await Task.sleep(for: .milliseconds(50)) }
        #expect(try await liveStatus()["Used"] as? Int == 1, "the first feed is released")

        let sharp = model.player
        model.showHUD()
        await model.select()
        #expect(model.better == .returning)
        try await wait("way back") {
            attach()
            return model.player !== sharp && model.better == .ready("1080p60")
        }
        #expect(model.error == nil)
        await model.stop()
        for _ in 0..<40 where try await liveStatus()["Used"] as? Int != 0 { try await Task.sleep(for: .milliseconds(50)) }
        #expect(try await liveStatus()["Used"] as? Int == 0)
    }

    func liveStatus() async throws -> [String: Any] {
        let (_, data) = try await server.web("GET", "LiveTv/Status")
        return try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    }

    // MARK: Parental isolation

    @Test func cappedKidSeesOnlySafeTitlesAndNoLiveTV() async throws {
        let kid = try await server.kid("tvOS")
        let movies = try await kid.items(type: .movie).items.map(\.name)
        let recent = try await kid.recentlyAdded(accountKey: "kid")
        #expect(Set(recent.map(\.title)) == Set(movies + ["Sprouts"]))
        #expect(Set(movies) == ["Deep Field", "Alpha Rising", "9 Lives"], "PG-13 and R are hidden")
        #expect(try await kid.items(type: .series).items.map(\.name) == ["Sprouts"], "TV-14 is hidden")
        let admin = try await server.admin()
        let blue = try #require(try await admin.items(type: .movie).items.first { $0.name == "Blue Night" })
        await #expect(throws: CorrosionError.self) { _ = try await kid.item(blue.id) }
        await #expect(throws: CorrosionError.self) { _ = try await kid.presentation(for: blue) }
        let (poster, _) = try await server.fetch(kid.posterURL(blue)!, headers: ["Authorization": kid.identity.authorizationHeader(token: kid.token)])
        #expect(poster.statusCode == 403 || poster.statusCode == 404, "kid token cannot fetch R-rated art")
        await #expect(throws: CorrosionError.forbidden) { _ = try await kid.channels() }
        let news = try #require(try await admin.channels().first)
        await #expect(throws: CorrosionError.forbidden) { _ = try await kid.tune(news) }
        let (logo, _) = try await server.fetch(admin.channelLogoURL(news)!, headers: ["Authorization": kid.identity.authorizationHeader(token: kid.token)])
        #expect(logo.statusCode == 403 || logo.statusCode == 404)
        #expect(try await kid.searchHints("news").filter { $0.type == .tvChannel }.isEmpty)
    }

    // MARK: Telemetry

    @Test func telemetryLabelsEveryClientName() async throws {
        for platform in ["macOS", "iOS", "tvOS"] {
            _ = try await server.admin(platform).me()
        }
        try await Task.sleep(for: .milliseconds(200))
        let lines = try server.telemetry()
        #expect(!lines.isEmpty)
        let clients = Set(lines.compactMap { $0["client"] as? String })
        #expect(clients.isSuperset(of: ["Corrosion macOS", "Corrosion iOS", "Corrosion tvOS"]))
        // Unlabeled requests come only from the harness's cookie calls and from the
        // system loaders (AsyncImage, AVPlayer) that cannot send a MediaBrowser header.
        let headerless = ["/account", "/auth", "/health", "/QuickConnect/Authorize", "/LiveTv/Status", "/LiveTv/Channels",
                          "/LiveTv/Programs", "/Items/{id}/Images", "/Videos/"]
        let unlabeled = Set(lines.filter { ($0["client"] as? String) == "other" }.compactMap { $0["route"] as? String })
        let unexpected = unlabeled.filter { route in !headerless.contains { route.hasPrefix($0) } }
        #expect(unexpected.isEmpty, "client calls without a label: \(unexpected)")
        let labeled = lines.filter { ($0["client"] as? String)?.hasPrefix("Corrosion ") == true }.compactMap { $0["route"] as? String }
        #expect(Set(labeled).isSuperset(of: ["/Users/Me", "/Items/{id}/PlaybackInfo", "/QuickConnect/Initiate", "/Sessions/Playing/Progress", "/Search/Hints"]))
        for line in lines {
            #expect(!(line.description.contains(server.info.apiKey)), "the API key never reaches telemetry")
        }
    }
}

import AVFoundation

/// Real decoding through AVFoundation on the build host: the system player the
/// apps use. Same serialized suite, so lease counts never race.
extension E2ETests {
    @MainActor
    func waitReady(_ player: AVPlayer, seconds: Double) async throws -> AVPlayerItem.Status {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if let status = player.currentItem?.status, status != .unknown { return status }
            try await Task.sleep(for: .milliseconds(100))
        }
        return player.currentItem?.status ?? .unknown
    }

    @Test @MainActor func avPlayerPlaysTheDirectStreamToTheEnd() async throws {
        let client = try await server.admin()
        let harbor = try #require(try await client.items(type: .movie).items.first { $0.name == "Harbor Lights" })
        let presentation = try await client.presentation(for: harbor, fromStart: true)
        let player = AVPlayer(url: presentation.url)
        player.isMuted = true
        let item = try #require(player.currentItem)
        let ended = Task { for await _ in NotificationCenter.default.notifications(named: AVPlayerItem.didPlayToEndTimeNotification, object: item) { return true }; return false }
        player.play()
        #expect(try await waitReady(player, seconds: 10) == .readyToPlay, "\(String(describing: item.error))")
        let duration = item.duration.seconds
        #expect(duration > 0 && duration < 60, "fixture clip")
        let finished = await withTaskGroup(of: Bool.self) { group in
            group.addTask { await ended.value }
            group.addTask { try? await Task.sleep(for: .seconds(15)); return false }
            let first = await group.next() ?? false
            group.cancelAll()
            return first
        }
        #expect(finished, "the clip reaches its end through AVFoundation")
        #expect(item.error == nil)
    }

    @Test @MainActor func avPlayerFollowsTheLiveWindow() async throws {
        let client = try await server.admin()
        let news = try #require(try await client.channels().first)
        let tune = try await client.tune(news)
        let player = AVPlayer(url: tune.url)
        player.isMuted = true
        let item = try #require(player.currentItem)
        player.play()
        #expect(try await waitReady(player, seconds: 15) == .readyToPlay, "\(String(describing: item.error))")
        let start = player.currentTime().seconds
        // Longer than the server's segment ring: a player that falls behind the window fails here.
        try await Task.sleep(for: .seconds(14))
        #expect(item.status == .readyToPlay)
        #expect(item.error == nil)
        let diagnosis = "waiting=\(player.reasonForWaitingToPlay?.rawValue ?? "none") keepUp=\(item.isPlaybackLikelyToKeepUp) loaded=\(item.loadedTimeRanges.map { $0.timeRangeValue.start.seconds...$0.timeRangeValue.end.seconds }) seekable=\(item.seekableTimeRanges.map { $0.timeRangeValue.start.seconds...$0.timeRangeValue.end.seconds }) stalls=\(item.accessLog()?.events.map(\.numberOfStalls) ?? []) errors=\(item.errorLog()?.events.map { "\($0.errorStatusCode) \($0.errorComment ?? "")" } ?? [])"
        #expect(player.currentTime().seconds > start + 8, "playback advanced while the ring rolled over; \(diagnosis)")
        #expect(player.timeControlStatus != .paused)
        player.pause()
        player.replaceCurrentItem(with: nil)
        try await client.closeLiveStream(tune.leaseId)
    }
}
#endif
