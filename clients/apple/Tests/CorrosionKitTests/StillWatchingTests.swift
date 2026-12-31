import Foundation
import Testing
@testable import CorrosionKit

@Suite struct StillWatchingTests {
    @Test func asksAfterThreeEpisodesOrNinetyMinutesOnlyWhenEnabled() {
        #expect(!StillWatching.shouldAsk(enabled: true, episodesSinceInteraction: 2, secondsSinceInteraction: 89 * 60))
        #expect(StillWatching.shouldAsk(enabled: true, episodesSinceInteraction: 3, secondsSinceInteraction: 0))
        #expect(StillWatching.shouldAsk(enabled: true, episodesSinceInteraction: 1, secondsSinceInteraction: 90 * 60))
        #expect(!StillWatching.shouldAsk(enabled: false, episodesSinceInteraction: 9, secondsSinceInteraction: 24 * 3600))
    }

    @Test func trackerCountsAutoplayedEpisodesAndInteractionResets() {
        let t0 = Date(timeIntervalSince1970: 1000)
        var tracker = StillWatchingTracker(now: t0)
        let asks = [20, 40, 60].map { tracker.episodeEnded(enabled: true, at: t0.addingTimeInterval(Double($0) * 60)) }
        #expect(asks == [false, false, true], "the third untouched episode asks")

        tracker.interacted(at: t0.addingTimeInterval(61 * 60))
        #expect(tracker.episodes == 0)
        let afterReset = tracker.episodeEnded(enabled: true, at: t0.addingTimeInterval(80 * 60))
        let disabled = tracker.episodeEnded(enabled: false, at: t0.addingTimeInterval(100 * 60))
        let idle = tracker.episodeEnded(enabled: true, at: t0.addingTimeInterval(200 * 60))
        #expect(!afterReset)
        #expect(!disabled)
        #expect(idle)
    }

    @Test func trackerAsksAfterNinetyIdleMinutesEvenOnTheFirstEpisode() {
        let t0 = Date(timeIntervalSince1970: 1000)
        var tracker = StillWatchingTracker(now: t0)
        let ask = tracker.episodeEnded(enabled: true, at: t0.addingTimeInterval(StillWatching.idleLimit))
        #expect(ask)
    }

    @Test func settingsSavedBeforeTheOptionLoadWithItOff() throws {
        let old = Data(#"{"autoplayNextEpisode":false,"preferredSubtitleLanguage":"en"}"#.utf8)
        let settings = try JSONDecoder().decode(PlaybackSettings.self, from: old)
        #expect(settings.autoplayNextEpisode == false)
        #expect(settings.preferredSubtitleLanguage == "en")
        #expect(settings.askStillWatching == false)
        #expect(try JSONDecoder().decode(PlaybackSettings.self, from: Data("{}".utf8)) == PlaybackSettings())

        var on = PlaybackSettings()
        on.askStillWatching = true
        #expect(try JSONDecoder().decode(PlaybackSettings.self, from: JSONEncoder().encode(on)) == on)
    }
}
