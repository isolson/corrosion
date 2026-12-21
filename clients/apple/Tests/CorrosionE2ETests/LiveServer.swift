// The harness starts the server with Process, which exists on macOS only.
#if os(macOS)
import CorrosionKit
import Foundation
@testable import CorrosionUI

/// One real Corrosion server per test process, started through clients/e2e/harness.py.
/// Tests are enabled only when the debug server binary exists.
final class LiveServer: @unchecked Sendable {
    struct Info: Decodable {
        var baseURL: URL
        var apiKey: String
        var cookie: String
        var adminId: String
        var adminName: String
        var kidId: String
        var kidName: String
        var requestsLog: String
        var tempDir: String
        var provider: String
    }

    static let repoRoot: URL = {
        var url = URL(fileURLWithPath: #filePath)
        for _ in 0..<5 { url.deleteLastPathComponent() } // Tests/CorrosionE2ETests/LiveServer.swift → clients/apple → repo
        return url
    }()

    static var binary: String {
        ProcessInfo.processInfo.environment["CORROSION_BIN"] ?? repoRoot.appendingPathComponent("target/debug/corrosion").path
    }

    static var available: Bool {
        FileManager.default.isExecutableFile(atPath: binary)
    }

    static let shared: LiveServer = {
        do {
            return try LiveServer()
        } catch {
            fatalError("E2E harness failed to start: \(error)")
        }
    }()

    let info: Info
    private let process: Process
    private let stdin: FileHandle

    private init() throws {
        let harness = Self.repoRoot.appendingPathComponent("clients/e2e/harness.py").path
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = ["python3", harness, "--bin", Self.binary]
        let out = Pipe()
        let input = Pipe()
        process.standardOutput = out
        process.standardInput = input
        process.standardError = FileHandle.standardError
        try process.run()
        var buffer = Data()
        while !buffer.contains(UInt8(ascii: "\n")) {
            let chunk = out.fileHandleForReading.availableData
            if chunk.isEmpty { break }
            buffer.append(chunk)
        }
        guard let line = String(data: buffer, encoding: .utf8)?.split(separator: "\n").first else {
            throw CorrosionError.transport("harness printed nothing")
        }
        info = try JSONDecoder().decode(Info.self, from: Data(line.utf8))
        self.process = process
        self.stdin = input.fileHandleForWriting
        atexit_b { LiveServer.shared.stop() }
    }

    func stop() {
        try? stdin.close()
        process.waitUntilExit()
    }

    // MARK: Clients

    func identity(_ platform: String) -> ClientIdentity {
        ClientIdentity(clientName: "Corrosion \(platform)", deviceName: "E2E \(platform)", deviceId: "e2e-\(platform.lowercased())", version: "0.1.0")
    }

    func anonymous(_ platform: String = "macOS") -> CorrosionClient {
        CorrosionClient(baseURL: info.baseURL, identity: identity(platform))
    }

    /// A signed-in client for the admin through an app password, cached per platform.
    private let lock = NSLock()
    private var cache: [String: CorrosionClient] = [:]

    func admin(_ platform: String = "macOS") async throws -> CorrosionClient {
        try await signedIn(user: info.adminId, platform: platform)
    }

    func kid(_ platform: String = "macOS") async throws -> CorrosionClient {
        try await signedIn(user: info.kidId, platform: platform)
    }

    private func signedIn(user: String, platform: String) async throws -> CorrosionClient {
        let key = "\(user)/\(platform)"
        if let cached = lock.withLock({ cache[key] }) { return cached }
        let password = try await appPassword(for: user, label: "E2E \(platform)")
        let name = user == info.kidId ? info.kidName : info.adminName
        let auth = try await anonymous(platform).authenticateByName(username: name, password: password)
        let client = anonymous(platform).with(token: auth.accessToken)
        lock.withLock { cache[key] = client }
        return client
    }

    // MARK: The phone: web-session calls with the bootstrap cookie

    func web(_ method: String, _ path: String, body: [String: Any]? = nil) async throws -> (Int, Data) {
        var request = URLRequest(url: info.baseURL.appendingPathComponent(path))
        request.httpMethod = method
        request.setValue(info.cookie, forHTTPHeaderField: "Cookie")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        if let body {
            request.httpBody = try JSONSerialization.data(withJSONObject: body)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        let (data, response) = try await URLSession.shared.data(for: request)
        return ((response as? HTTPURLResponse)?.statusCode ?? 0, data)
    }

    func appPassword(for user: String, label: String) async throws -> String {
        let (status, data) = try await web("POST", "account/passwords", body: ["Label": label, "UserId": user])
        guard status == 200, let json = try JSONSerialization.jsonObject(with: data) as? [String: Any], let pw = json["Password"] as? String else {
            throw CorrosionError.http(status)
        }
        return pw
    }

    /// Raw fetch with no auth header at all, as a system image loader would do.
    func fetch(_ url: URL, headers: [String: String] = [:], method: String = "GET") async throws -> (HTTPURLResponse, Data) {
        var request = URLRequest(url: url)
        request.httpMethod = method
        for (k, v) in headers { request.setValue(v, forHTTPHeaderField: k) }
        let (data, response) = try await URLSession(configuration: .ephemeral).data(for: request)
        return (response as! HTTPURLResponse, data)
    }

    func telemetry() throws -> [[String: Any]] {
        let text = try String(contentsOfFile: info.requestsLog, encoding: .utf8)
        return text.split(separator: "\n").compactMap { line in
            (try? JSONSerialization.jsonObject(with: Data(line.utf8))) as? [String: Any]
        }
    }
}
#endif
