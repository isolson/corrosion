#if os(macOS)
import Foundation

enum RemoteAction: Equatable {
    case left, right, up, down, select, playPause, back, guide, lastChannel
    case louder, quieter, home, pointer, voiceSearch, keyboard, search

    static func click(fingers: Int, unobstructed: Bool) -> Self? {
        switch fingers {
        case 1: unobstructed ? .playPause : .select
        case 2: .playPause
        case 3: .home
        case 4: .pointer
        default: nil
        }
    }
}

/// Keep the peak contact count until lift. A staggered landing or lift must
/// never turn the tail of a chord into a one-finger swipe.
struct Clickpad {
    private var peak = 0
    private var origin = CGPoint.zero
    private var started = 0.0
    private var horizontal: Bool?
    private var distance = 0.0
    private var clicked = false
    private var deep = false
    private var moved = false
    var canForce: Bool { peak <= 1 }

    mutating func sample(count: Int, center: CGPoint, time: Double) {
        if count > peak {
            peak = count
            origin = center
            started = time
            moved = false
            horizontal = nil
            distance = 0
        }
        guard count == peak, count > 0 else { return }
        let x = center.x - origin.x, y = center.y - origin.y
        if max(abs(x), abs(y)) >= 0.035 { moved = true }
        guard count <= 2 else { return }
        if horizontal == nil, max(abs(x), abs(y)) >= 0.035 {
            horizontal = abs(x) > abs(y)
        }
        distance = horizontal == true ? x : y
    }

    mutating func press(force: Bool = false) {
        clicked = true
        deep = deep || force
    }

    mutating func finish(time: Double, unobstructed: Bool = false) -> [RemoteAction] {
        defer { self = Clickpad() }
        if clicked {
            if deep, peak <= 1 { return [.voiceSearch] }
            return RemoteAction.click(fingers: max(1, peak), unobstructed: unobstructed).map { [$0] } ?? []
        }
        let elapsed = max(0.01, time - started)
        guard let horizontal else {
            guard !moved, elapsed < 0.32 else { return [] }
            switch peak {
            case 2: return [.back]
            case 3: return [.voiceSearch]
            case 4: return [.keyboard]
            default: return []
            }
        }
        let length = abs(distance)
        guard length >= 0.075 else { return [] }
        if peak == 2 {
            if horizontal { return [distance < 0 ? .guide : .lastChannel] }
            return [distance < 0 ? .quieter : .louder]
        }
        let direction: RemoteAction = horizontal ? (distance < 0 ? .left : .right) : (distance < 0 ? .down : .up)
        let steps = 1 + Int((length - 0.075) / 0.13)
        let coast = length > 0.16 && length / elapsed > 1.5 ? 2 : 0
        return Array(repeating: direction, count: min(8, steps + coast))
    }
}
#endif
