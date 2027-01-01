import AVFoundation
import CorrosionKit
import Foundation

/// The server reports a programme date at the midpoint of a short round trip.
/// Advance it locally with a monotonic clock, independent of the device's wall clock.
struct LiveSync {
    private var anchor: (date: Date, time: TimeInterval)?
    private var initialThreshold: Double?
    private var firstPlaying: TimeInterval?

    init(freshTune: Bool = false) {
        initialThreshold = freshTune ? 0.12 : 0.75
    }
    private var rate: Float = 1
    private var progressAt = 0.0
    private var progressGap = 0.0
    private var suspended = false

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
        if firstPlaying == nil { firstPlaying = now }
        let previous = rate
        rate = 1
        guard let date, let anchor, now - anchor.time < 16 else { return .rate(1) }
        let error = anchor.date.timeIntervalSince(date) + (now - anchor.time)
        let target = position + error
        guard range.contains(target) else { return .rate(1) }
        let gap = abs(error)
        // Only the first usable target can move the playhead, even if it was already aligned.
        let threshold = initialThreshold
        initialThreshold = nil
        if let threshold, let firstPlaying, now - firstPlaying < 10, gap > threshold {
            return .seek(target)
        }
        if gap <= 0.015 { suspended = false; return .rate(1) }
        // Start outside the jitter band and settle at normal speed without reversing.
        guard !suspended else { return .rate(1) }
        let direction: Float = error > 0 ? 1.005 : 0.995
        if (previous == 1 && gap > 0.05) || previous == direction {
            if previous == 1 || progressGap - gap >= 0.05 {
                progressAt = now
                progressGap = gap
            }
            if now - progressAt >= 160 { suspended = true } else { rate = direction }
        }
        return .rate(rate)
    }

    @MainActor
    static func follow(_ player: AVPlayer, item: AVPlayerItem, url: URL, freshTune: Bool) async {
        let origin = ContinuousClock.now
        func elapsed() -> TimeInterval {
            let duration = origin.duration(to: .now).components
            return Double(duration.seconds) + Double(duration.attoseconds) / 1e18
        }
        var sync = LiveSync(freshTune: freshTune)
        var nextSample = 0.0
        var appliedRate: Float = 1
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 2)
        request.httpMethod = "HEAD"
        let transport = URLSessionTransport()
        while !Task.isCancelled && player.currentItem === item {
            try? await Task.sleep(for: .milliseconds(500))
            guard !Task.isCancelled, player.currentItem === item else { return }
            if player.timeControlStatus == .paused, sync.firstPlaying != nil {
                appliedRate = 1
                sync = LiveSync()
                nextSample = 0
            }
            guard player.timeControlStatus == .playing else { continue }
            let sent = elapsed()
            if sync.firstPlaying == nil { sync.firstPlaying = sent }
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
                if appliedRate != rate {
                    player.rate = rate
                    appliedRate = rate
                }
            case .seek(let target):
                if appliedRate != 1 { player.rate = 1; appliedRate = 1 }
                _ = await player.seek(to: CMTime(seconds: target, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
            }
        }
    }
}
