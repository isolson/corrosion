import CorrosionKit
import SwiftUI

/// Autoplay paused after a run of untouched episodes. Waits for an answer; Menu or Escape stops.
struct StillWatchingCard: View {
    var next: Item
    var onContinue: () -> Void
    var onStop: () -> Void
    #if os(tvOS)
    @FocusState private var continueFocused: Bool
    #endif

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Are you still watching?")
                .font(.system(size: Theme.shelfTitle, weight: .semibold))
                .foregroundStyle(Theme.text)
            Text([next.episodeCode, next.name].compactMap { $0 }.joined(separator: " · "))
                .font(.system(size: Theme.body))
                .foregroundStyle(Theme.text2)
                .lineLimit(2)
            HStack(spacing: 16) {
                Button(action: onContinue) { Label("Continue watching", systemImage: "play.fill") }
                    .playPillStyle()
                    .remotePriority(5)
                    #if os(tvOS)
                    .focused($continueFocused)
                    #endif
                Button(action: onStop) { Label("Stop", systemImage: "xmark") }.glassPillStyle()
            }
            .padding(.top, 12)
        }
        .padding(24)
        .glass(RoundedRectangle(cornerRadius: 24))
        .padding(Theme.safeInset)
        #if os(tvOS)
        .focusSection()
        .onExitCommand(perform: onStop)
        .onAppear { continueFocused = true }
        #endif
    }
}
