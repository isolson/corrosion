import Foundation
import Testing
@testable import CorrosionKit

@Suite struct PerformanceBenchmarkTests {
    static let sampleHashes = [
        "LEHV6nWB2yk8pyo0adR*.7kCMdnj",
        "LGF5]+Yk^6#M@-5c,1J5@[or[Q6.",
        "L6PZfSi_.AyE_3t7t7R**0o#DgR4",
        "LKN]Rv%2Tw=w]~RBVZRi};RPxuwH",
    ]

    static func largeCatalogJSON(count: Int) -> Data {
        var parts: [String] = []
        parts.reserveCapacity(count)
        for i in 0..<count {
            let hash = sampleHashes[i % sampleHashes.count]
            let s = """
            {"Id":"m\(i)","Name":"Feature Film Number \(i)","Type":"Movie","Overview":"A sweeping story about item \(i) in the catalog.","ProductionYear":\(1980 + (i % 46)),"OfficialRating":"PG-13","RunTimeTicks":\(60_000_000_000 + Int64(i % 60) * 600_000_000),"Genres":["Drama","Action","Sci-Fi"],"ImageTags":{"Primary":"p\(i)","Logo":"l\(i)"},"BackdropImageTags":["b\(i)"],"ImageBlurHashes":{"Primary":{"p\(i)":"\(hash)"},"Backdrop":{"b\(i)":"\(hash)"}},"UserData":{"PlaybackPositionTicks":\((i % 5 == 0) ? 12_000_000_000 : 0),"Played":\(i % 3 == 0 ? "true" : "false"),"IsFavorite":\(i % 7 == 0 ? "true" : "false")},"MediaStreams":[{"Index":0,"Type":"Video","Codec":"hevc"},{"Index":1,"Type":"Audio","Codec":"aac","Language":"eng"},{"Index":2,"Type":"Subtitle","Codec":"vtt","IsExternal":true,"Language":"eng","DeliveryUrl":"/Videos/m\(i)/m\(i)/Subtitles/2/Stream.vtt"}],"IsFolder":false,"DateCreated":"2026-12-19T10:15:30.000Z"}
            """
            parts.append(s)
        }
        return Data(("{\"Items\":[\(parts.joined(separator: ","))],\"TotalRecordCount\":\(count)}").utf8)
    }

    @Test func benchmarkBlurHash1000Decodes() {
        // Warmup
        _ = BlurHash.decode(Self.sampleHashes[0], width: 20, height: 12)
        let clock = ContinuousClock()
        var checksum = 0
        let elapsed = clock.measure {
            for i in 0..<1000 {
                let h = Self.sampleHashes[i % Self.sampleHashes.count]
                let wide = (i & 1) == 0
                if let px = BlurHash.decode(h, width: wide ? 20 : 12, height: wide ? 12 : 18) {
                    checksum &+= Int(px.rgba[0])
                }
            }
        }
        let ms = Double(elapsed.components.seconds) * 1000.0 + Double(elapsed.components.attoseconds) / 1e15
        print(String(format: "[BENCH-APPLE] BlurHash 1000x (20x12 / 12x18): %.2f ms (%.3f ms/decode) checksum=%d", ms, ms / 1000.0, checksum))
        #expect(checksum == 197_500)
    }

    @Test func blurHashRejectsMalformedInputsSafely() {
        #expect(BlurHash.decode(Self.sampleHashes[0], width: 0, height: 12) == nil)
        #expect(BlurHash.decode(Self.sampleHashes[0], width: 20, height: -4) == nil)
        #expect(BlurHash.decode(Self.sampleHashes[0], width: 2048, height: 12) == nil)
        #expect(BlurHash.decode("L!HV6nWB2yk8pyo0adR*.7kCMdnj", width: 20, height: 12) == nil)
        #expect(BlurHash.decode("LE!V6nWB2yk8pyo0adR*.7kCMdnj", width: 20, height: 12) == nil)
        #expect(BlurHash.decode("LéHV6nWB2yk8pyo0adR*.7kCMdnj", width: 20, height: 12) == nil)
    }

    @Test func benchmarkJsonDecode500And2000Items() async throws {
        let data500 = Self.largeCatalogJSON(count: 500)
        let data2000 = Self.largeCatalogJSON(count: 2000)

        let transport = MockTransport()
        transport.respond("GET", "/Items", body: String(decoding: data500, as: UTF8.self))
        let client = CorrosionClient.mock(transport)
        // Warmup
        _ = try await client.items(limit: 500)

        let clock = ContinuousClock()
        let e500 = try await clock.measure {
            for _ in 0..<10 {
                let page = try await client.items(limit: 500)
                #expect(page.items.count == 500)
            }
        }
        let ms500 = (Double(e500.components.seconds) * 1000.0 + Double(e500.components.attoseconds) / 1e15) / 10.0

        let transport2 = MockTransport()
        transport2.respond("GET", "/Items", body: String(decoding: data2000, as: UTF8.self))
        let client2 = CorrosionClient.mock(transport2)
        let e2000 = try await clock.measure {
            for _ in 0..<5 {
                let page = try await client2.items(limit: 2000)
                #expect(page.items.count == 2000)
            }
        }
        let ms2000 = (Double(e2000.components.seconds) * 1000.0 + Double(e2000.components.attoseconds) / 1e15) / 5.0
        print(String(format: "[BENCH-APPLE] JSON decode 500 items: %.2f ms | 2000 items: %.2f ms", ms500, ms2000))
    }

    @Test func benchmarkGuideComposer100Channels500Programs() throws {
        // Verify fast RFC 3339 parser handles Z, fractional seconds, and +/- offsets accurately.
        let dZ = try #require(Format.date("2026-12-20T20:15:00Z"))
        let dFrac = try #require(Format.date("2026-12-20T20:15:00.500Z"))
        let dOff = try #require(Format.date("2026-12-20T14:15:00-06:00"))
        #expect(abs(dZ.timeIntervalSince(dOff)) < 0.001)
        #expect(abs(dFrac.timeIntervalSince(dZ) - 0.5) < 0.001)

        let now = Date(timeIntervalSince1970: 1_766_260_800)
        let channels = (0..<100).map { i in
            Item(id: "ch-\(i)", name: "Channel \(i)", type: .tvChannel, number: "\(100 - i)")
        }
        let airing = (0..<100).map { i in
            Item(id: "air-\(i)", name: "Live Show \(i)", type: .other, channelId: "ch-\(i)",
                 startDate: Format.rfc3339(now.addingTimeInterval(-1800)),
                 endDate: Format.rfc3339(now.addingTimeInterval(1800)))
        }
        var upcoming: [Item] = []
        upcoming.reserveCapacity(400)
        for i in 0..<100 {
            for k in 1...4 {
                upcoming.append(Item(
                    id: "up-\(i)-\(k)", name: "Next \(i)-\(k)", type: .other, channelId: "ch-\(i)",
                    startDate: Format.rfc3339(now.addingTimeInterval(Double(k) * 1800)),
                    endDate: Format.rfc3339(now.addingTimeInterval(Double(k + 1) * 1800))
                ))
            }
        }
        _ = GuideComposer.rows(channels: channels, airing: airing, upcoming: upcoming, at: now)
        let clock = ContinuousClock()
        var rowCount = 0
        let elapsed = clock.measure {
            for _ in 0..<20 {
                let rows = GuideComposer.rows(channels: channels, airing: airing, upcoming: upcoming, at: now)
                rowCount = rows.count
            }
        }
        let ms = (Double(elapsed.components.seconds) * 1000.0 + Double(elapsed.components.attoseconds) / 1e15) / 20.0
        print(String(format: "[BENCH-APPLE] GuideComposer (100ch x 500prog): %.2f ms/run (rows=%d)", ms, rowCount))
        #expect(rowCount == 100)
    }

    @Test func artworkURLsUsePngForLogosAndJpgForPosters() {
        let client = CorrosionClient.mock(MockTransport())
        let movie = Item(id: "m1", name: "Film", type: .movie, imageTags: ["Primary": "p1", "Logo": "l1"], backdropImageTags: ["b1"])
        let channel = Item(id: "c1", name: "News", type: .tvChannel, imageTags: ["Primary": "c1t"])
        #expect(client.posterURL(movie, width: 480)?.absoluteString == "https://tv.example.com/Items/m1/Images/Primary?format=jpg&maxWidth=480&tag=p1")
        #expect(client.backdropURL(movie, width: 1920)?.absoluteString == "https://tv.example.com/Items/m1/Images/Backdrop?format=jpg&maxWidth=1920&tag=b1")
        #expect(client.logoURL(movie, height: 240)?.absoluteString == "https://tv.example.com/Items/m1/Images/Logo?format=png&maxHeight=240&tag=l1")
        #expect(client.channelLogoURL(channel, height: 160)?.absoluteString == "https://tv.example.com/Items/c1/Images/Primary?format=png&maxHeight=160&tag=c1t")
    }
}
