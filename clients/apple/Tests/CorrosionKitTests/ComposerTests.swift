import Foundation
import Testing
@testable import CorrosionKit

@Suite struct ComposerTests {
    func item(_ id: String, _ type: String, position: Int64 = 0, backdrop: Bool = true, genres: [String] = [],
              season: Int? = nil, episode: Int? = nil, series: String? = nil) -> Item {
        Fixtures.decode(Fixtures.item(id, name: "Title \(id)", type: type, position: position, backdrop: backdrop,
                                      genres: genres, season: season, episode: episode, seriesId: series))
    }

    @Test func heroPoolExcludesInProgressAndBackdroplessAndIsStableForTheDay() {
        let pool = (1...12).map { item("m\($0)", "Movie") } + [item("busy", "Movie", position: 5), item("flat", "Series", backdrop: false)]
        let latest = [item("new1", "Movie"), item("new2", "Movie")]
        let a = HomeComposer.heroSlides(pool: pool, latest: latest, day: "2026-12-20")
        let b = HomeComposer.heroSlides(pool: pool, latest: latest, day: "2026-12-20")
        let other = HomeComposer.heroSlides(pool: pool, latest: latest, day: "2026-12-21")
        #expect(a.count == 6)
        #expect(a.map(\.id) == b.map(\.id))
        #expect(a.map(\.id) != other.map(\.id))
        #expect(a.first?.id == "new1")
        #expect(a[3].id == "new2")
        #expect(!a.contains { $0.id == "busy" || $0.id == "flat" })
        #expect(Set(a.map(\.id)).count == 6)
    }

    @Test func upNextMergesResumeThenNextUpAndSkipsPilots() {
        let resume = [item("e1", "Episode", position: 9, season: 2, episode: 3, series: "s1"), item("m1", "Movie", position: 9)]
        let nextUp = [item("e1", "Episode", season: 2, episode: 3, series: "s1"),
                      item("p1", "Episode", season: 1, episode: 1, series: "s2"),
                      item("e9", "Episode", season: 3, episode: 1, series: "s3")]
        #expect(HomeComposer.upNext(tab: .shows, resume: resume, nextUp: nextUp).map(\.id) == ["e1", "e9"])
        #expect(HomeComposer.upNext(tab: .movies, resume: resume, nextUp: nextUp).map(\.id) == ["m1"])
    }

    @Test func genreShelvesNeedThreeTitlesAndSortByName() {
        let items = [
            item("a", "Movie", genres: ["Drama", "Zebra"]), item("b", "Movie", genres: ["Drama"]),
            item("c", "Movie", genres: ["Drama", "Action"]), item("d", "Movie", genres: ["Action"]),
            item("e", "Movie", genres: ["Action"]), item("f", "Movie", genres: ["Zebra"]),
        ]
        let shelves = HomeComposer.genreShelves(items, day: "2026-12-20")
        #expect(shelves.map(\.title) == ["Action", "Drama"])
        #expect(shelves[1].items.count == 3)
    }

    @Test func stackedGenreShelvesDoNotRepeatTheirFirstCards() {
        // Ten blockbusters in three genres, plus ten more titles in each genre alone.
        let shared = (1...10).map { item("b\($0)", "Movie", genres: ["Action", "Adventure", "Science Fiction"]) }
        let solo = ["Action", "Adventure", "Science Fiction"].flatMap { genre in
            (1...10).map { item("\(genre.prefix(3))\($0)", "Movie", genres: [genre]) }
        }
        let featured = Array(shared.prefix(3))
        let shelves = HomeComposer.genreShelves(shared + solo, day: "2026-12-20", featured: featured, lead: 6)
        #expect(shelves.map(\.title) == ["Action", "Adventure", "Science Fiction"])
        var lead = Set(featured.map(\.id))
        for shelf in shelves {
            let first = shelf.items.prefix(6).map(\.id)
            #expect(lead.isDisjoint(with: first), "\(shelf.title) repeats a card shown earlier")
            lead.formUnion(first)
            #expect(shelf.items.count == 20, "every title stays in each of its genres")
        }
        // Stable for the day, different the next day.
        let again = HomeComposer.genreShelves(shared + solo, day: "2026-12-20", featured: featured, lead: 6)
        #expect(again.map { $0.items.map(\.id) } == shelves.map { $0.items.map(\.id) })
        let tomorrow = HomeComposer.genreShelves(shared + solo, day: "2026-12-21", featured: featured, lead: 6)
        #expect(tomorrow.map { $0.items.map(\.id) } != shelves.map { $0.items.map(\.id) })
        // The same titles in any fetch order give the same shelves.
        let reordered = HomeComposer.genreShelves((shared + solo).reversed(), day: "2026-12-20", featured: featured, lead: 6)
        #expect(reordered.map { $0.items.map(\.id) } == shelves.map { $0.items.map(\.id) })
    }

    @Test func metadataAndCaptions() {
        let movie = Fixtures.decode("""
        {"Id":"m","Name":"Harbor Lights","Type":"Movie","ProductionYear":2023,"OfficialRating":"PG-13","RunTimeTicks":70800000000,"Genres":["Drama","Romance","Noir","Extra"]}
        """)
        #expect(movie.metadataLine == "2023 · PG-13 · 1 h 58 min · Drama, Romance, Noir")
        let episode = Fixtures.decode("""
        {"Id":"e","Name":"Undertow","Type":"Episode","SeriesName":"Tides","ParentIndexNumber":2,"IndexNumber":3,"RunTimeTicks":30000000000,"UserData":{"PlaybackPositionTicks":6000000000}}
        """)
        #expect(episode.episodeCode == "S2 E3")
        #expect(episode.upNextCaption == "S2 E3 · 40 min left")
        #expect(episode.displayTitle == "Tides")
        #expect(abs(episode.progress - 0.2) < 0.001)
        #expect(Format.clock(3723) == "1:02:03")
        #expect(Format.clock(59) == "0:59")
    }

    @Test func rankMatchesTheSharedVectors() {
        // FNV-1a 64 over UTF-8, then one SplitMix64 step. Every client and the server use these values.
        #expect(HomeComposer.rank("2026-12-21|Drama|m1") == 13_204_314_138_053_317_407)
        #expect(HomeComposer.rank("2026-12-21|Drama|m2") == 14_845_257_111_727_424_823)
        #expect(HomeComposer.rank("2026-12-21|m1") == 9_941_058_526_492_039_250)
        #expect(HomeComposer.rank("") == 14_087_677_454_934_409_008)
    }

    @Test func aNewTitleTakesItsOwnSpotWithoutMovingTheOthers() {
        let drama = (1...8).map { item("m\($0)", "Movie", genres: ["Drama"]) }
        let before = HomeComposer.genreShelves(drama, day: "2026-12-21")
        #expect(before.first?.items.map(\.id) == ["m6", "m8", "m5", "m4", "m7", "m3", "m1", "m2"])
        let after = HomeComposer.genreShelves(drama + [item("m9", "Movie", genres: ["Drama"])], day: "2026-12-21")
        #expect(after.first?.items.map(\.id) == ["m6", "m8", "m5", "m9", "m4", "m7", "m3", "m1", "m2"])
    }

    @Test func randomSampleCarriesTheSeed() async throws {
        let t = MockTransport()
        t.respond("GET", "/Items", body: "{\"Items\":[],\"TotalRecordCount\":0}")
        _ = try await CorrosionClient.mock(t).items(type: .movie, sortBy: "Random", limit: 300, seed: "2026-12-21")
        let query = try #require(t.requests("GET", "/Items").first).query
        #expect(query["SortBy"] == "Random")
        #expect(query["Seed"] == "2026-12-21")
        #expect(query["Limit"] == "300")
    }

    @Test func playerInfoFillsTheTitleLineAndInfoTab() {
        let movie = Fixtures.decode("""
        {"Id":"m","Name":"Harbor Lights","Type":"Movie","ProductionYear":2023,"OfficialRating":"PG-13","Overview":"A keeper's last summer.","Genres":["Drama","Romance","Noir","Extra"]}
        """)
        let info = PlayerInfo(item: movie)
        #expect(info.title == "Harbor Lights")
        #expect(info.subtitle == "2023 · PG-13")
        #expect(info.description == "A keeper's last summer.")
        #expect(info.rating == "PG-13")
        #expect(info.genre == "Drama, Romance, Noir")
        let episode = Fixtures.decode("""
        {"Id":"e","Name":"Undertow","Type":"Episode","SeriesName":"Tides","ParentIndexNumber":2,"IndexNumber":3,"Overview":""}
        """)
        let episodeInfo = PlayerInfo(item: episode)
        #expect(episodeInfo.title == "Tides")
        #expect(episodeInfo.subtitle == "S2 E3 · Undertow")
        #expect(episodeInfo.description == nil)
        #expect(episodeInfo.genre == nil)
    }

    @Test func rowCaptionSkipsZeroRuntimes() {
        let series = Fixtures.decode("""
        {"Id":"s","Name":"Arrested Development","Type":"Series","ProductionYear":2003,"OfficialRating":"TV-14","RunTimeTicks":0,"Genres":["Comedy"]}
        """)
        #expect(series.rowCaption == "2003 · TV-14 · Comedy")
        let movie = Fixtures.decode("""
        {"Id":"m","Name":"Harbor Lights","Type":"Movie","ProductionYear":2023,"RunTimeTicks":70800000000}
        """)
        #expect(movie.rowCaption == "2023 · 1 h 58 min")
        let episode = Fixtures.decode("""
        {"Id":"e","Name":"Pilot","Type":"Episode","RunTimeTicks":13200000000}
        """)
        #expect(episode.rowCaption == "22 min")
        let short = Fixtures.decode("""
        {"Id":"x","Name":"Teaser","Type":"Episode","RunTimeTicks":300000000}
        """)
        #expect(short.rowCaption == nil)
        let bare = Fixtures.decode("""
        {"Id":"b","Name":"Bare","Type":"Series"}
        """)
        #expect(bare.rowCaption == nil)
    }

    @Test func episodeOrderAndNextEpisode() {
        let episodes = [item("b", "Episode", season: 1, episode: 2, series: "s"), item("c", "Episode", season: 2, episode: 1, series: "s"),
                        item("a", "Episode", season: 1, episode: 1, series: "s"), item("x", "Episode", season: 1, episode: 3, series: "other")]
        #expect(EpisodeOrder.sorted(episodes).map(\.id) == ["a", "b", "x", "c"])
        #expect(EpisodeOrder.next(after: episodes[0], in: episodes) == nil, "next in order belongs to another series")
        #expect(EpisodeOrder.next(after: episodes[2], in: episodes)?.id == "b")
        #expect(EpisodeOrder.next(after: episodes[1], in: episodes) == nil)
        let entry = EpisodeOrder.entryPoint(seriesId: "s", resume: [], nextUp: [item("c", "Episode", season: 2, episode: 1, series: "s")], episodes: episodes)
        #expect(entry?.id == "c")
        #expect(EpisodeOrder.entryPoint(seriesId: "s", resume: [], nextUp: [], episodes: episodes)?.id == "a")
    }

    @Test func upNextCueLeadsWithCreditsChapterElseTwentySecondsBeforeEnd() {
        let duration = 2_700.0
        let chapters = [
            Chapter(startTicks: 0, name: "Opening Credits"),
            Chapter(startTicks: Ticks(seconds: 600), name: "Act 1"),
            Chapter(startTicks: Ticks(seconds: 2_580), name: "End Credits"),
        ]
        #expect(UpNextCue.start(duration: duration, chapters: chapters) == 2_580)
        #expect(UpNextCue.start(duration: duration, chapters: Array(chapters.prefix(2))) == 2_680, "opening credits never count")
        #expect(UpNextCue.start(duration: duration, chapters: [Chapter(startTicks: Ticks(seconds: 2_698), name: "Credits")]) == 2_680,
                "a credits chapter in the last seconds is too late to use")
        #expect(UpNextCue.start(duration: duration, chapters: [Chapter(startTicks: Ticks(seconds: 2_400), name: "Outro")]) == 2_400)
        #expect(UpNextCue.start(duration: 12, chapters: []) == 0)
        #expect(UpNextCue.start(duration: 0, chapters: chapters) == nil)
        #expect(UpNextCue.start(duration: .nan, chapters: []) == nil)
    }

    @Test func upNextCountdownIsFifteenSecondsOrWhatIsLeft() {
        #expect(UpNextCue.seconds(position: 2_580, duration: 2_700) == 15)
        #expect(UpNextCue.seconds(position: 2_692, duration: 2_700) == 8)
        #expect(UpNextCue.seconds(position: 2_700, duration: 2_700) == 1)
    }

    @Test func reportScheduleFiresEveryFifteenSeconds() {
        var schedule = ReportSchedule(interval: 15)
        let t0 = Date(timeIntervalSince1970: 1000)
        let first = schedule.shouldReport(at: t0)
        let early = schedule.shouldReport(at: t0.addingTimeInterval(10))
        let forced = schedule.shouldReport(at: t0.addingTimeInterval(10), force: true)
        let tooSoon = schedule.shouldReport(at: t0.addingTimeInterval(20))
        let due = schedule.shouldReport(at: t0.addingTimeInterval(25.5))
        #expect([first, early, forced, tooSoon, due] == [true, false, true, false, true])
    }

    @Test func guideRowsPickNowAndNextAndZapWraps() throws {
        let now = Date(timeIntervalSince1970: 1_700_000_000)
        func program(_ id: String, channel: String, start: TimeInterval, end: TimeInterval) -> Item {
            Fixtures.decode("""
            {"Id":"\(id)","Name":"P \(id)","Type":"Program","ChannelId":"\(channel)","StartDate":"\(Format.rfc3339(now.addingTimeInterval(start)))","EndDate":"\(Format.rfc3339(now.addingTimeInterval(end)))"}
            """)
        }
        let channels = [Fixtures.decode("{\"Id\":\"c2\",\"Name\":\"Two\",\"Type\":\"TvChannel\",\"Number\":\"10\"}"),
                        Fixtures.decode("{\"Id\":\"c1\",\"Name\":\"One\",\"Type\":\"TvChannel\",\"Number\":\"7\"}")]
        let airing = [program("a1", channel: "c1", start: -1800, end: 1800)]
        let upcoming = [program("u2", channel: "c1", start: 5400, end: 9000), program("u1", channel: "c1", start: 1800, end: 5400),
                        program("x", channel: "c2", start: 600, end: 1200)]
        let rows = GuideComposer.rows(channels: channels, airing: airing, upcoming: upcoming, at: now)
        #expect(rows.map(\.channel.id) == ["c1", "c2"], "sorted by channel number")
        #expect(rows[0].now?.id == "a1")
        #expect(rows[0].next?.id == "u1")
        #expect(abs(rows[0].progress(at: now) - 0.5) < 0.001)
        #expect(rows[1].now == nil)
        #expect(rows[1].next?.id == "x")
        #expect(try #require(rows[0].nextLine).hasPrefix("Next · "))

        let ordered = rows.map(\.channel)
        #expect(GuideComposer.neighbor(of: "c2", in: ordered, step: 1)?.id == "c1")
        #expect(GuideComposer.neighbor(of: "c1", in: ordered, step: -1)?.id == "c2")
        #expect(GuideComposer.upcomingLimit(channelCount: 1) == 8)
        #expect(GuideComposer.upcomingLimit(channelCount: 50) == 200)
    }

    func channel(_ id: String, _ name: String, number: String, tags: [String]? = nil) -> Item {
        Item(id: id, name: name, type: .tvChannel, number: number, tags: tags)
    }

    func program(_ id: String, _ name: String, channel: String) -> Item {
        Item(id: id, name: name, type: .other, channelId: channel)
    }

    @Test func guideGroupsNeedTwoDistinctValuesAndKeepChannelOrder() {
        let flat = [GuideRow(channel: channel("a", "One", number: "1"), now: nil, next: nil),
                    GuideRow(channel: channel("b", "Two", number: "2", tags: ["News"]), now: nil, next: nil)]
        #expect(GuideComposer.groups(in: flat).isEmpty, "a single group shows no pills")
        #expect(GuideComposer.groups(in: []).isEmpty)

        let rows = [GuideRow(channel: channel("a", "One", number: "1", tags: ["Sports"]), now: nil, next: nil),
                    GuideRow(channel: channel("b", "Two", number: "2", tags: ["", " News "]), now: nil, next: nil),
                    GuideRow(channel: channel("c", "Three", number: "3", tags: ["Sports", "Kids"]), now: nil, next: nil),
                    GuideRow(channel: channel("d", "Four", number: "4"), now: nil, next: nil),
                    GuideRow(channel: channel("e", "Five", number: "5", tags: ["Kids"]), now: nil, next: nil)]
        #expect(GuideComposer.groups(in: rows) == ["Sports", "News", "Kids"], "first non-empty tag, deduplicated, in channel order")
        #expect(GuideComposer.groups(in: Array(rows.reversed())) == ["Kids", "Sports", "News"])
    }

    @Test func guideGroupsIgnoreCaseAndTrimNewlines() {
        let rows = [GuideRow(channel: channel("a", "One", number: "1", tags: ["\n", " News\r\n"]), now: nil, next: nil),
                    GuideRow(channel: channel("b", "Two", number: "2", tags: ["news"]), now: nil, next: nil),
                    GuideRow(channel: channel("c", "Three", number: "3", tags: ["Sports"]), now: nil, next: nil)]
        let groups = GuideComposer.groups(in: rows)
        #expect(groups == ["News", "Sports"])
        #expect(GuideComposer.filter(rows, group: "NEWS", query: "").map(\.id) == ["a", "b"])
        #expect(GuideComposer.selectedGroup("news", in: groups) == "News")
        #expect(GuideComposer.selectedGroup("Kids", in: groups) == nil)
    }

    @Test func guideFilterMatchesChannelNumberNowAndNextWithinGroup() {
        let rows = [GuideRow(channel: channel("a", "ESPN", number: "206", tags: ["Sports"]), now: program("p1", "SportsCenter", channel: "a"), next: program("p2", "NBA Tonight", channel: "a")),
                    GuideRow(channel: channel("b", "CNN", number: "202", tags: ["News"]), now: program("p3", "Newsroom", channel: "b"), next: nil),
                    GuideRow(channel: channel("c", "FS1", number: "219", tags: ["Sports"]), now: nil, next: program("p4", "The Herd", channel: "c")),
                    GuideRow(channel: channel("d", "Local 5", number: "5"), now: nil, next: nil)]
        func ids(_ query: String, in group: String? = nil) -> [String] { GuideComposer.filter(rows, group: group, query: query).map(\.channel.id) }
        #expect(ids("") == ["a", "b", "c", "d"], "empty query keeps every row")
        #expect(ids("   ") == ["a", "b", "c", "d"], "whitespace is an empty query")
        #expect(ids("espn") == ["a"], "channel name, case-insensitive")
        #expect(ids("20") == ["a", "b"], "channel number substring")
        #expect(ids("newsroom") == ["b"], "current programme")
        #expect(ids("herd") == ["c"], "next programme")
        #expect(ids("nba") == ["a"])
        #expect(ids("", in: "Sports") == ["a", "c"], "group alone")
        #expect(ids("the", in: "Sports") == ["c"], "group and query combine")
        #expect(ids("espn", in: "News").isEmpty)
        #expect(ids("zzz").isEmpty)
    }

    @Test func channelTagsDecodeAndStayOptional() {
        let tagged: Item = Fixtures.decode("{\"Id\":\"c\",\"Name\":\"ESPN\",\"Type\":\"TvChannel\",\"Tags\":[\"Sports\"]}")
        #expect(tagged.tags == ["Sports"])
        let plain: Item = Fixtures.decode("{\"Id\":\"c\",\"Name\":\"ESPN\",\"Type\":\"TvChannel\"}")
        #expect(plain.tags == nil)
    }

    @Test func searchGroupsAndTopResult() {
        let hints = [item("e", "Episode"), item("m", "Movie"), Fixtures.decode("{\"Id\":\"s\",\"Name\":\"Tides\",\"Type\":\"Series\"}"),
                     Fixtures.decode("{\"Id\":\"c\",\"Name\":\"Tides TV\",\"Type\":\"TvChannel\"}")]
        let groups = SearchGrouper.groups(for: "tides", hints: hints)
        #expect(groups.map(\.title) == ["Top Result", "Movies", "TV Shows", "Episodes", "Live TV"])
        #expect(groups[0].items.first?.id == "s", "exact match wins over prefix")
        #expect(SearchGrouper.topResult(for: "tides t", hints: hints)?.id == "c")
        #expect(SearchGrouper.topResult(for: "zzz", hints: hints)?.id == "m", "first movie or series")
        #expect(SearchGrouper.groups(for: "x", hints: []).isEmpty)
    }

    @Test func blurHashDecodesKnownHash() throws {
        let pixels = try #require(BlurHash.decode("LEHV6nWB2yk8pyo0adR*.7kCMdnj", width: 8, height: 8))
        #expect(pixels.rgba.count == 8 * 8 * 4)
        #expect(pixels.rgba.enumerated().filter { $0.offset % 4 == 3 }.allSatisfy { $0.element == 255 })
        #expect(pixels.rgba.contains { $0 > 0 && $0 < 255 }, "decoded colors are not flat")
        #expect(BlurHash.decode("L") == nil)
        #expect(BlurHash.decode("LEHV6nWB2yk8pyo0adR*") == nil)
    }

    @Test func webVTTParsesCuesAndStripsTags() {
        let vtt = """
        WEBVTT

        1
        00:00:01.000 --> 00:00:04.000 align:start position:10%
        <i>Hello</i> &amp; welcome

        00:01:02.500 --> 00:01:05.000
        Second line
        continues
        """
        let cues = WebVTT.parse(vtt)
        #expect(cues.count == 2)
        #expect(cues[0].text == "Hello & welcome")
        #expect(cues[0].start == 1)
        #expect(cues[0].end == 4)
        #expect(cues[1].start == 62.5)
        #expect(cues[1].text == "Second line\ncontinues")
        #expect(WebVTT.text(at: 2, in: cues) == "Hello & welcome")
        #expect(WebVTT.text(at: 10, in: cues) == nil)
    }

    @Test func credentialStoreRoundTrip() throws {
        let store = MemoryCredentialStore()
        let url = URL(string: "https://tv.example.com")!
        try store.save(StoredSession(serverURL: url, token: "a", userId: "u1", userName: "house"))
        try store.save(StoredSession(serverURL: url, token: "b", userId: "u1", userName: "house"))
        #expect(store.load().count == 1, "one session per server")
        #expect(store.load().first?.token == "b")
        store.remove(key: StoredSession.key(for: url))
        #expect(store.load().isEmpty)

        let history = MemoryServerHistory()
        history.remember(server: url, userName: "house")
        history.remember(server: URL(string: "http://10.0.0.5:8097")!, userName: nil)
        #expect(history.recentServers().first?.host == "10.0.0.5")
        #expect(history.lastUserName(for: url) == "house")
    }

    @Test func historyMatchesServersRegardlessOfHostCase() {
        let mixed = URL(string: "https://Media.example")!
        let lower = URL(string: "https://media.example")!
        let other = URL(string: "https://other.example")!
        let history = MemoryServerHistory()
        history.remember(server: other, userName: nil)
        history.remember(server: mixed, userName: "house")
        history.remember(server: lower, userName: "house")
        #expect(history.recentServers() == [lower, other], "one entry per server, newest spelling wins")
        history.forget(server: mixed)
        #expect(history.recentServers() == [other], "forget drops every spelling")
        #expect(history.lastUserName(for: lower) == nil)

        // The iCloud store matches its saved strings the same way.
        #expect(CloudServerHistory.same("https://Media.example", lower))
        #expect(CloudServerHistory.same("https://media.example/", mixed))
        #expect(!CloudServerHistory.same("https://other.example", lower))
        #expect(!CloudServerHistory.same("", lower))
    }
}

@Suite struct AuditRegressionTests {
    @Test func appleProfileAdmitsVideoOnlyFilesLikeTheWeb() {
        let profile = DeviceProfile.apple.directPlayProfiles[0]
        #expect(profile.audioCodec == "aac,ac3,eac3,alac,flac,mp3,")
        #expect(profile.videoCodec == "h264,hevc")
        #expect(profile.container == "mp4,m4v,mov")
    }

    @Test func scheduleStartedNowWaitsAFullInterval() {
        let t0 = Date(timeIntervalSince1970: 50)
        var schedule = ReportSchedule(interval: 15, startedAt: t0)
        let early = schedule.shouldReport(at: t0.addingTimeInterval(0.5))
        let due = schedule.shouldReport(at: t0.addingTimeInterval(15))
        #expect([early, due] == [false, true])
    }

    @Test func upNextDeduplicatesAcrossResumeAndNextUp() {
        let shared = Fixtures.decode(Fixtures.item("e1", name: "Same", type: "Episode", position: 5, season: 2, episode: 2, seriesId: "s"))
        let fresh = Fixtures.decode(Fixtures.item("e1", name: "Same", type: "Episode", season: 2, episode: 2, seriesId: "s"))
        let merged = HomeComposer.upNext(tab: .shows, resume: [shared], nextUp: [fresh])
        #expect(merged.count == 1)
        #expect(merged.first?.isInProgress == true, "the resume copy wins")
    }

    @Test func upNextShowsAtMostOneEpisodePerSeries() {
        let recent = Fixtures.decode(Fixtures.item("e3", name: "Three", type: "Episode", position: 50, season: 1, episode: 3, seriesId: "s1"))
        let older = Fixtures.decode(Fixtures.item("e1", name: "One", type: "Episode", position: 20, season: 1, episode: 1, seriesId: "s1"))
        let otherResume = Fixtures.decode(Fixtures.item("b2", name: "Other", type: "Episode", position: 10, season: 2, episode: 2, seriesId: "s2"))
        let sameSeriesNextUp = Fixtures.decode(Fixtures.item("e4", name: "Four", type: "Episode", season: 1, episode: 4, seriesId: "s1"))
        let newSeriesNextUp = Fixtures.decode(Fixtures.item("c2", name: "Next", type: "Episode", season: 1, episode: 2, seriesId: "s3"))
        let dupNextUp = Fixtures.decode(Fixtures.item("c3", name: "Next 2", type: "Episode", season: 1, episode: 3, seriesId: "s3"))

        let merged = HomeComposer.upNext(
            tab: .shows,
            resume: [recent, older, otherResume],
            nextUp: [sameSeriesNextUp, newSeriesNextUp, dupNextUp]
        )
        #expect(merged.map(\.id) == ["e3", "b2", "c2"])
    }

    @Test func searchHintsDecodeWithItemIdOnly() throws {
        let page = try JSONDecoder().decode(ItemPage.self, from: Data("{\"SearchHints\":[{\"ItemId\":\"x1\",\"Name\":\"Hint\",\"Type\":\"Movie\"}],\"TotalRecordCount\":1}".utf8))
        #expect(page.items.first?.id == "x1")
        #expect(page.totalRecordCount == 1)
    }

    @Test func errorCodeWithSourcesStillMeansIncompatible() async {
        let t = MockTransport()
        t.respond("POST", "/Items/m/PlaybackInfo", body: "{\"ErrorCode\":\"NoCompatibleStream\",\"MediaSources\":[{\"Id\":\"m\"}]}")
        let item = Fixtures.decode(Fixtures.item("m", name: "M", type: "Movie"))
        await #expect(throws: CorrosionError.incompatible) { _ = try await CorrosionClient.mock(t).presentation(for: item) }
    }

    @Test func neighborOfUnknownChannelFallsBackToFirst() {
        let channels = [Fixtures.decode("{\"Id\":\"a\",\"Name\":\"A\",\"Type\":\"TvChannel\"}"), Fixtures.decode("{\"Id\":\"b\",\"Name\":\"B\",\"Type\":\"TvChannel\"}")]
        #expect(GuideComposer.neighbor(of: "zzz", in: channels, step: 1)?.id == "a")
        #expect(GuideComposer.neighbor(of: "a", in: [], step: 1) == nil)
    }

    @Test func metadataLineOmitsSubMinuteRuntimes() {
        let clip = Fixtures.decode("{\"Id\":\"c\",\"Name\":\"Clip\",\"Type\":\"Movie\",\"ProductionYear\":2020,\"RunTimeTicks\":5000000}")
        #expect(clip.metadataLine == "2020")
    }

    @Test func seriesEntryPointSkipsSpecials() {
        let special = Fixtures.decode(Fixtures.item("sp", name: "Special", type: "Episode", season: 0, episode: 1, seriesId: "s"))
        let pilot = Fixtures.decode(Fixtures.item("p", name: "Pilot", type: "Episode", season: 1, episode: 1, seriesId: "s"))
        #expect(EpisodeOrder.entryPoint(seriesId: "s", resume: [], nextUp: [], episodes: [special, pilot])?.id == "p")
        #expect(EpisodeOrder.entryPoint(seriesId: "s", resume: [], nextUp: [], episodes: [special])?.id == "sp")
    }

    @Test func connectAddressKeepsSchemeAndPort() {
        let identity = ClientIdentity(clientName: "Corrosion macOS", deviceName: "Mac", deviceId: "d", version: "1")
        #expect(CorrosionClient(baseURL: URL(string: "http://10.0.0.5:8097")!, identity: identity).connectAddress == "http://10.0.0.5:8097#/connect")
        #expect(CorrosionClient(baseURL: URL(string: "https://tv.example.com")!, identity: identity).connectAddress == "https://tv.example.com#/connect")
    }

    @Test func approvalURLCarriesTheCodeAndNeedsHTTPS() {
        let identity = ClientIdentity(clientName: "Corrosion iOS", deviceName: "Phone", deviceId: "d", version: "1")
        let secure = CorrosionClient(baseURL: URL(string: "https://tv.example.com:8443/")!, identity: identity)
        #expect(secure.approvalURL(code: "123456")?.absoluteString == "https://tv.example.com:8443#/connect?code=123456&return=corrosion")
        let plain = CorrosionClient(baseURL: URL(string: "http://10.0.0.5:8097")!, identity: identity)
        #expect(plain.approvalURL(code: "123456") == nil, "passkeys need HTTPS")
    }
}

@Suite struct ChapterTests {
    let chapters = [Chapter(startTicks: 0, name: "Opening"), Chapter(startTicks: 615_000_000), Chapter(startTicks: 6_000_000_000, name: "Finale")]

    @Test func decodesTheServerFieldAndDefaultsToNone() throws {
        let item = try JSONDecoder().decode(Item.self, from: Data("""
        {"Id":"m","Name":"M","Type":"Movie","Chapters":[{"StartPositionTicks":0,"Name":"Start"},{"StartPositionTicks":300000000,"Name":null}]}
        """.utf8))
        #expect(item.chapters == [Chapter(startTicks: 0, name: "Start"), Chapter(startTicks: 300_000_000)])
        let plain = try JSONDecoder().decode(Item.self, from: Data(#"{"Id":"p","Name":"P","Type":"Movie"}"#.utf8))
        #expect(plain.chapters.isEmpty)
    }

    @Test func untitledChaptersAreNumbered() {
        #expect(chapters[0].title(index: 0) == "Opening")
        #expect(chapters[1].title(index: 1) == "Chapter 2")
    }

    @Test func currentIsTheLastChapterStartedAtThePlayhead() {
        #expect(Chapter.current(at: 0, in: chapters) == 0)
        #expect(Chapter.current(at: 61.4, in: chapters) == 0)
        #expect(Chapter.current(at: 61.5, in: chapters) == 1)
        #expect(Chapter.current(at: 9_999, in: chapters) == 2)
        #expect(Chapter.current(at: 10, in: [Chapter(startTicks: 200_000_000)]) == nil)
    }
}
