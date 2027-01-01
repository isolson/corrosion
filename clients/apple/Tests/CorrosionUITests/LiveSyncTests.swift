import Foundation
import Testing
@testable import CorrosionUI

@Suite struct LiveSyncTests {
    @Test func onlyFreshTunesJumpHalfASecond() {
        let date = Date(timeIntervalSince1970: 4.5)
        for fresh in [true, false] {
            var sync = LiveSync(freshTune: fresh)
            sync.sample(milliseconds: 5000, sent: 0, received: 0)
            let first = sync.correction(now: 0, date: date, position: 4.5, range: 0..<10)
            #expect(first == (fresh ? .seek(5) : .rate(1.005)))
            #expect(sync.correction(now: 1, date: date, position: 4.5, range: 0..<10) == .rate(1.005))
        }
        var late = LiveSync(freshTune: true)
        _ = late.correction(now: 0, date: nil, position: 0, range: 0..<10)
        late.sample(milliseconds: 5000, sent: 11, received: 11)
        #expect(late.correction(now: 11, date: date, position: 4.5, range: 0..<10) == .rate(1.005))
    }

    @Test func twoClocksConverge() {
        var players = [LiveSync(), LiveSync()]
        var positions = [4.75, 5.25]
        for tick in 0...120 {
            let t = Double(tick) / 2
            for i in players.indices {
                let now = t + Double(i * 90)
                if tick % 16 == 0 {
                    players[i].sample(milliseconds: 5000 + Int64(t * 1000), sent: now - 0.01, received: now + 0.01)
                }
                let date = Date(timeIntervalSince1970: positions[i])
                let result = players[i].correction(now: now, date: date, position: positions[i], range: 0..<90)
                guard case .rate(let rate) = result else { Issue.record("Unexpected seek"); return }
                #expect(abs(rate - 1) <= 0.00501)
                positions[i] += Double(rate) * 0.5
            }
        }
        #expect(abs(positions[0] - positions[1]) < 0.03)
    }

    @Test(arguments: [-2.0, 2.0])
    func longMidstreamRecovery(offset: Double) {
        var sync = LiveSync(freshTune: true)
        var position = 5.0
        for tick in 0...820 {
            let now = Double(tick) / 2
            if tick == 1 { position += offset }
            if tick.isMultiple(of: 16) {
                sync.sample(milliseconds: 5000 + Int64(tick * 500), sent: now, received: now)
            }
            let date = Date(timeIntervalSince1970: position)
            let change = sync.correction(now: now, date: date, position: position, range: 0..<500)
            guard case .rate(let rate) = change else { Issue.record("Unexpected seek"); return }
            #expect(abs(rate - 1) <= 0.00501)
            if tick == 820 {
                #expect(abs(position - (5 + now)) <= 0.015)
                #expect(rate == 1)
            }
            position += Double(rate) / 2
        }
    }

    @Test func jitterAndFailedCorrectionsStayAtNormalSpeed() {
        var sync = LiveSync()
        for second in 0...200 {
            let now = Double(second)
            sync.sample(milliseconds: 5000, sent: now, received: now)
            let date = Date(timeIntervalSince1970: 5 + (second.isMultiple(of: 2) ? 0.04 : -0.04))
            #expect(sync.correction(now: now, date: date, position: 5, range: 0..<9) == .rate(1))
        }
        for second in 201...470 {
            let now = Double(second)
            sync.sample(milliseconds: 5000, sent: now, received: now)
            // One improvement after 100 s earns another window. Small fluctuations do not.
            let position = (second < 301 ? 4.5 : 4.6) + (second.isMultiple(of: 2) ? 0.02 : 0)
            let date = Date(timeIntervalSince1970: position)
            let result = sync.correction(now: now, date: date, position: position, range: 0..<9)
            #expect(result == .rate(second < 461 ? 1.005 : 1))
        }
    }

    @Test func staleSlowAndUnseekableSamples() {
        var sync = LiveSync()
        let date = Date(timeIntervalSince1970: 1)
        sync.sample(milliseconds: 3000, sent: 0, received: 0.4)
        #expect(sync.correction(now: 1, date: date, position: 1, range: 0..<9) == .rate(1))
        sync.sample(milliseconds: 3000, sent: 1, received: 1)
        #expect(sync.correction(now: 1, date: date, position: 1, range: 0..<2) == .rate(1))
        #expect(sync.correction(now: 1, date: date, position: 1, range: 0..<9) == .seek(3))
        #expect(sync.correction(now: 2, date: date, position: 1, range: 0..<9) == .rate(1.005))
        #expect(sync.correction(now: 18, date: date, position: 1, range: 0..<90) == .rate(1))
        sync.sample(milliseconds: 3000, sent: 22, received: 22)
        #expect(sync.correction(now: 22, date: date, position: 1, range: 0..<9) == .rate(1.005))
    }
}
