import AVFoundation
import CorrosionKit
import Foundation

/// The server reports a programme date at the midpoint of a short round trip.
/// Advance it locally with a monotonic clock, independent of the device's wall clock.
struct LiveSync {
    private var anchor: (date: Date, time: TimeInterval)?
    private var lastSeek = -Double.infinity

    static func playlist(_ url: URL) -> URL? {
        guard url.lastPathComponent == "live.m3u8",
              URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.contains(where: { $0.name == "LiveStreamId" }) == true
        else { return nil }
        return url.appending(queryItems: [URLQueryItem(name: "LiveSync", value: "1")])
    }

    mutating func sample(milliseconds: Int64?, sent: TimeInterval, received: TimeInterval) {
        guard let milliseconds, received - sent <= 0.25 else { return }
        anchor = (Date(timeIntervalSince1970: Double(milliseconds) / 1000), (sent + received) / 2)
    }

    enum Correction: Equatable {
        case rate(Float)
        case seek(TimeInterval)
    }

    mutating func correction(now: TimeInterval, date: Date?, position: Double, range: Range<Double>) -> Correction {
        guard let date, let anchor, now - anchor.time < 16 else { return .rate(1) }
        let error = anchor.date.timeIntervalSince(date) + (now - anchor.time)
        let target = position + error
        guard range.contains(target), abs(error) > 0.015 else { return .rate(1) }
        if abs(error) > 0.75 {
            guard now - lastSeek > 15 else { return .rate(1) }
            lastSeek = now
            return .seek(target)
        }
        return .rate(error > 0 ? 1.02 : 0.98)
    }

    @MainActor
    static func follow(_ player: AVPlayer, item: AVPlayerItem, url: URL) async {
        let origin = ContinuousClock.now
        func elapsed() -> TimeInterval {
            let duration = origin.duration(to: .now).components
            return Double(duration.seconds) + Double(duration.attoseconds) / 1e18
        }
        var sync = LiveSync()
        var nextSample = 0.0
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 2)
        request.httpMethod = "HEAD"
        let transport = URLSessionTransport()
        while !Task.isCancelled && player.currentItem === item {
            try? await Task.sleep(for: .milliseconds(500))
            guard !Task.isCancelled, player.currentItem === item else { return }
            guard player.timeControlStatus == .playing else { continue }
            let sent = elapsed()
            if sent >= nextSample, item.currentDate() != nil {
                let response = try? await transport.send(request).1
                guard !Task.isCancelled, player.currentItem === item else { return }
                let value = response?.statusCode == 200 ? response?.value(forHTTPHeaderField: "X-Corrosion-Playout-Ms") : nil
                sync.sample(milliseconds: value.flatMap(Int64.init), sent: sent, received: elapsed())
                nextSample = sent + (value == nil ? 2 : 8)
            }
            guard player.timeControlStatus == .playing else { continue }
            var correction = Correction.rate(1)
            if let range = item.seekableTimeRanges.last?.timeRangeValue,
               range.start.seconds.isFinite, range.end.seconds.isFinite, range.start.seconds < range.end.seconds {
                correction = sync.correction(now: elapsed(), date: item.currentDate(),
                                             position: item.currentTime().seconds, range: range.start.seconds..<range.end.seconds)
            }
            switch correction {
            case .rate(let rate):
                if player.rate != rate { player.rate = rate }
            case .seek(let target):
                if player.rate != 1 { player.rate = 1 }
                _ = await player.seek(to: CMTime(seconds: target, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
            }
        }
    }
}
