import Foundation
@testable import CorrosionKit

/// Records every request and answers from a scripted table keyed by method + path.
final class MockTransport: Transport, @unchecked Sendable {
    struct Recorded: Sendable {
        let request: URLRequest
        var method: String { request.httpMethod ?? "GET" }
        var path: String { request.url?.path ?? "" }
        var query: [String: String] {
            Dictionary(uniqueKeysWithValues: (URLComponents(url: request.url!, resolvingAgainstBaseURL: false)?.queryItems ?? [])
                .map { ($0.name, $0.value ?? "") })
        }
        var json: [String: Any] {
            request.httpBody.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] } ?? [:]
        }
        var authorization: String { request.value(forHTTPHeaderField: "Authorization") ?? "" }
    }

    struct Reply {
        var status: Int
        var body: String
    }

    let retryDelays: [Duration]
    init(retryDelays: [Duration] = []) { self.retryDelays = retryDelays }

    private let lock = NSLock()
    private var replies: [String: [Reply]] = [:]
    private(set) var recorded: [Recorded] = []

    func respond(_ method: String, _ path: String, status: Int = 200, body: String) {
        lock.withLock { replies["\(method) \(path)", default: []].append(Reply(status: status, body: body)) }
    }

    func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        let key = "\(request.httpMethod ?? "GET") \(request.url?.path ?? "")"
        let reply: Reply = lock.withLock {
            recorded.append(Recorded(request: request))
            guard var queue = replies[key], !queue.isEmpty else { return Reply(status: 404, body: "no script for \(key)") }
            let first = queue.removeFirst()
            // The last scripted reply repeats.
            replies[key] = queue.isEmpty ? [first] : queue
            return first
        }
        // Status 0 scripts a dropped connection.
        if reply.status == 0 { throw URLError(.networkConnectionLost) }
        let response = HTTPURLResponse(url: request.url!, statusCode: reply.status, httpVersion: nil, headerFields: ["Content-Type": "application/json"])!
        return (Data(reply.body.utf8), response)
    }

    func requests(_ method: String, _ path: String) -> [Recorded] {
        lock.withLock { recorded.filter { $0.method == method && $0.path == path } }
    }
}

extension CorrosionClient {
    static func mock(_ transport: MockTransport, token: String? = "tok-123") -> CorrosionClient {
        CorrosionClient(
            baseURL: URL(string: "https://tv.example.com")!,
            identity: ClientIdentity(clientName: "Corrosion tvOS", deviceName: "Living Room", deviceId: "dev-1", version: "1.0"),
            token: token,
            transport: transport
        )
    }
}

enum Fixtures {
    static func item(_ id: String, name: String, type: String, position: Int64 = 0, played: Bool = false,
                     backdrop: Bool = true, genres: [String] = [], season: Int? = nil, episode: Int? = nil,
                     seriesId: String? = nil, runtime: Int64 = 60 * 60 * 10_000_000) -> String {
        var fields: [String] = [
            "\"Id\":\"\(id)\"", "\"Name\":\"\(name)\"", "\"Type\":\"\(type)\"", "\"RunTimeTicks\":\(runtime)",
            "\"UserData\":{\"PlaybackPositionTicks\":\(position),\"Played\":\(played),\"IsFavorite\":false}",
            "\"Genres\":[\(genres.map { "\"\($0)\"" }.joined(separator: ","))]",
            "\"ImageTags\":{\"Primary\":\"p\(id)\"}",
        ]
        if backdrop { fields.append("\"BackdropImageTags\":[\"b\(id)\"]") }
        if let season { fields.append("\"ParentIndexNumber\":\(season)") }
        if let episode { fields.append("\"IndexNumber\":\(episode)") }
        if let seriesId { fields.append("\"SeriesId\":\"\(seriesId)\"") }
        return "{" + fields.joined(separator: ",") + "}"
    }

    static func page(_ items: [String]) -> String {
        "{\"Items\":[\(items.joined(separator: ","))],\"TotalRecordCount\":\(items.count)}"
    }

    static func decode(_ json: String) -> Item {
        try! JSONDecoder().decode(Item.self, from: Data(json.utf8))
    }
}
