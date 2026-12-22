import Foundation

/// A WebVTT cue, times in seconds. Tags are stripped; the player draws plain text.
public struct SubtitleCue: Hashable, Sendable {
    public var start: Double
    public var end: Double
    public var text: String

    public init(start: Double, end: Double, text: String) {
        self.start = start
        self.end = end
        self.text = text
    }
}

/// The system player cannot attach a sidecar file to a progressive MP4, so the
/// client parses WebVTT and draws the active cue itself.
public enum WebVTT {
    public static func parse(_ source: String) -> [SubtitleCue] {
        var cues: [SubtitleCue] = []
        let blocks = source.replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "\r", with: "\n")
            .components(separatedBy: "\n\n")
        for block in blocks {
            let lines = block.split(separator: "\n", omittingEmptySubsequences: true).map(String.init)
            guard let timingIndex = lines.firstIndex(where: { $0.contains("-->") }) else { continue }
            let timing = lines[timingIndex].components(separatedBy: "-->")
            guard timing.count == 2, let start = seconds(timing[0]), let end = seconds(timing[1]), end >= start else { continue }
            let text = lines[(timingIndex + 1)...].joined(separator: "\n")
            let plain = strip(text)
            guard !plain.isEmpty else { continue }
            cues.append(SubtitleCue(start: start, end: end, text: plain))
        }
        return cues.sorted { $0.start < $1.start }
    }

    /// Every cue active at `time`, joined for display.
    /// `cues` is sorted by `start`, so scanning stops as soon as `cue.start > time`.
    public static func text(at time: Double, in cues: [SubtitleCue]) -> String? {
        var active: [String] = []
        for cue in cues {
            if cue.start > time { break }
            if time < cue.end { active.append(cue.text) }
        }
        return active.isEmpty ? nil : active.joined(separator: "\n")
    }

    /// `01:02:03.456` or `02:03.456`, ignoring cue settings after the time.
    static func seconds(_ raw: String) -> Double? {
        let token = raw.trimmingCharacters(in: .whitespaces).split(separator: " ").first.map(String.init) ?? ""
        let parts = token.split(separator: ":").map(String.init)
        guard (2...3).contains(parts.count) else { return nil }
        var total = 0.0
        for part in parts {
            guard let v = Double(part.replacingOccurrences(of: ",", with: ".")) else { return nil }
            total = total * 60 + v
        }
        return total
    }

    static func strip(_ text: String) -> String {
        var out = ""
        var inTag = false
        for ch in text {
            if ch == "<" { inTag = true; continue }
            if ch == ">" { inTag = false; continue }
            if !inTag { out.append(ch) }
        }
        return out.replacingOccurrences(of: "&amp;", with: "&").replacingOccurrences(of: "&lt;", with: "<")
            .replacingOccurrences(of: "&gt;", with: ">").replacingOccurrences(of: "&nbsp;", with: " ")
            .trimmingCharacters(in: .whitespacesAndNewlines)
    }
}
