import Foundation
import Testing
@testable import CorrosionUI

@Suite struct LiveSyncTests {
    @Test func twoClocksConverge() {
        var players = [LiveSync(), LiveSync()]
        var positions = [4.75, 5.25]
        for tick in 0...30 {
            let t = Double(tick) / 2
            for i in players.indices {
                let now = t + Double(i * 90)
                if tick % 16 == 0 {
                    players[i].sample(milliseconds: 5000 + Int64(t * 1000), sent: now - 0.01, received: now + 0.01)
                }
                let date = Date(timeIntervalSince1970: positions[i])
                let result = players[i].correction(now: now, date: date, position: positions[i], range: 0..<30)
                guard case .rate(let rate) = result else { Issue.record("Unexpected seek"); return }
                positions[i] += Double(rate) * 0.5
            }
        }
        #expect(abs(positions[0] - positions[1]) < 0.03)
    }

    @Test func staleSlowAndUnseekableSamples() {
        var sync = LiveSync()
        let date = Date(timeIntervalSince1970: 1)
        sync.sample(milliseconds: 3000, sent: 0, received: 0.4)
        #expect(sync.correction(now: 1, date: date, position: 1, range: 0..<9) == .rate(1))
        sync.sample(milliseconds: 3000, sent: 1, received: 1)
        #expect(sync.correction(now: 1, date: date, position: 1, range: 0..<2) == .rate(1))
        #expect(sync.correction(now: 1, date: date, position: 1, range: 0..<9) == .seek(3))
        #expect(sync.correction(now: 2, date: date, position: 1, range: 0..<9) == .rate(1))
        #expect(sync.correction(now: 18, date: date, position: 1, range: 0..<30) == .rate(1))
    }
}
