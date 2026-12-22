#if os(iOS)
import AVKit
import CorrosionKit
import SwiftUI

/// The lower half of a clamshell fold while a movie or episode plays: what is on, a scrubber in thumb reach,
/// transport, captions, audio, speed, AirPlay, chapters, and the series' episodes.
struct VideoDeck: View {
    var model: PlayerModel
    var subtitleLanguage: String?
    var client: CorrosionClient
    var onEpisode: (Item) -> Void

    private static let speeds: [Float] = [0.5, 0.75, 1, 1.25, 1.5, 2]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                header
                DeckScrubber(model: model)
                transport
                options
                if item.chapters.count > 1 { ChapterRail(model: model, chapters: item.chapters) }
                if model.episodes.count > 1 { episodeRail }
            }
            .padding(.horizontal, Theme.safeInset)
            .padding(.top, 16)
            .padding(.bottom, 28)
        }
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize)
        .background(Theme.canvas)
    }

    private var item: Item { model.presentation.item }

    private var header: some View {
        HStack(alignment: .center, spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(item.seriesName ?? item.name)
                    .themeFont(Theme.body + 2, weight: .semibold, relativeTo: .headline).foregroundStyle(Theme.text).lineLimit(1)
                let line = item.type == .episode ? [item.episodeCode, item.name].compactMap { $0 }.joined(separator: " · ") : item.metadataLine
                if !line.isEmpty {
                    Text(line).themeFont(Theme.caption, relativeTo: .caption).foregroundStyle(Theme.text2).lineLimit(1)
                }
            }
            Spacer(minLength: 0)
            AirPlayButton().frame(width: 44, height: 44).accessibilityLabel("AirPlay")
        }
    }

    @State private var transportHaptic = 0

    private var transport: some View {
        HStack(spacing: 20) {
            Spacer(minLength: 0)
            round("gobackward.10", label: "Back 10 seconds", size: 52) {
                transportHaptic += 1
                model.skip(by: -10)
            }
            round(model.playing ? "pause.fill" : "play.fill", label: model.playing ? "Pause" : "Play", size: 64) {
                transportHaptic += 1
                model.togglePlay()
            }
            round("goforward.10", label: "Forward 10 seconds", size: 52) {
                transportHaptic += 1
                model.skip(by: 10)
            }
            Spacer(minLength: 0)
        }
        .haptic(.impactLight, trigger: transportHaptic)
        .overlay(alignment: .trailing) {
            if let next = model.nextEpisode {
                round("forward.end.fill", label: "Next episode", size: 52) { onEpisode(next) }
            }
        }
    }

    private func round(_ symbol: String, label: String, size: CGFloat, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: size * 0.4, weight: .semibold))
                .foregroundStyle(Theme.text)
                .frame(width: size, height: size)
                .glass(Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }

    /// Captions toggle and track, audio track, speed. Rows wrap sideways on a narrow fold.
    private var options: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 10) {
                let tracks = model.presentation.subtitles
                if !tracks.isEmpty {
                    let on = model.selectedSubtitle != nil
                    Button { model.toggleCaptions(language: subtitleLanguage) } label: {
                        Label(on ? "Captions On" : "Captions Off", systemImage: on ? "captions.bubble.fill" : "captions.bubble")
                    }
                    .glassPillStyle()
                    .haptic(.selection, trigger: on)
                    .accessibilityAddTraits(on ? .isSelected : [])
                }
                if tracks.count > 1 {
                    Menu {
                        ForEach(tracks) { track in
                            Button { model.select(track) } label: {
                                if track == model.selectedSubtitle { Label(track.label, systemImage: "checkmark") } else { Text(track.label) }
                            }
                        }
                    } label: {
                        Label(model.selectedSubtitle?.label ?? "Caption language", systemImage: "globe")
                    }
                    .glassPillStyle()
                }
                if let group = model.audioGroup {
                    Menu {
                        ForEach(group.options, id: \.self) { option in
                            Button { model.selectAudio(option) } label: {
                                if option == model.audioOption { Label(option.displayName, systemImage: "checkmark") } else { Text(option.displayName) }
                            }
                        }
                    } label: {
                        Label(model.audioOption?.displayName ?? "Audio", systemImage: "speaker.wave.2")
                    }
                    .glassPillStyle()
                }
                Menu {
                    ForEach(Self.speeds, id: \.self) { speed in
                        Button { model.setRate(speed) } label: {
                            if speed == model.rate { Label(Self.speedLabel(speed), systemImage: "checkmark") } else { Text(Self.speedLabel(speed)) }
                        }
                    }
                } label: {
                    Label(Self.speedLabel(model.rate), systemImage: "gauge.with.dots.needle.50percent")
                }
                .glassPillStyle()
                .accessibilityLabel("Speed \(Self.speedLabel(model.rate))")
            }
            .padding(.vertical, 4)
        }
        .scrollIndicators(.hidden)
        .scrollClipDisabled()
    }

    static func speedLabel(_ speed: Float) -> String {
        speed == 1 ? "1×" : "\(speed.formatted(.number.precision(.fractionLength(0...2))))×"
    }

    private var episodeRail: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Episodes").font(.system(size: Theme.caption, weight: .semibold)).foregroundStyle(Theme.text2)
            ScrollViewReader { proxy in
                ScrollView(.horizontal) {
                    LazyHStack(spacing: Theme.railGap) {
                        ForEach(model.episodes) { episode in
                            episodeCard(episode)
                        }
                    }
                    .padding(.vertical, 4)
                }
                .scrollIndicators(.hidden)
                .scrollClipDisabled()
                .onAppear { proxy.scrollTo(item.id, anchor: .center) }
            }
        }
    }

    private func episodeCard(_ episode: Item) -> some View {
        let current = episode.id == item.id
        return Button { if !current { onEpisode(episode) } } label: {
            VStack(alignment: .leading, spacing: 3) {
                Text(episode.episodeCode ?? "").font(.system(size: Theme.caption, weight: .semibold, design: .monospaced))
                    .foregroundStyle(current ? Theme.accent : Theme.text3)
                Text(episode.name).font(.system(size: Theme.caption + 1, weight: .medium)).foregroundStyle(Theme.text).lineLimit(2)
                Spacer(minLength: 0)
            }
            .padding(10)
            .frame(width: 168, height: 72, alignment: .topLeading)
            .background(current ? Theme.glassStrong : Theme.glass, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(current ? Theme.rim : .clear, lineWidth: 1))
        }
        .buttonStyle(.plain)
        .id(episode.id)
        .accessibilityLabel([episode.episodeCode, episode.name].compactMap { $0 }.joined(separator: ", "))
        .accessibilityAddTraits(current ? .isSelected : [])
    }
}

/// The file's chapters. The playing one is marked and stays in view; a tap seeks to its start.
/// Reads the clock on its own, so the rest of the deck does not redraw twice a second.
struct ChapterRail: View {
    var model: PlayerModel
    var chapters: [Chapter]

    var body: some View {
        let current = Chapter.current(at: model.position, in: chapters)
        VStack(alignment: .leading, spacing: 8) {
            Text("Chapters").font(.system(size: Theme.caption, weight: .semibold)).foregroundStyle(Theme.text2)
            ScrollViewReader { proxy in
                ScrollView(.horizontal) {
                    LazyHStack(spacing: Theme.railGap) {
                        ForEach(Array(chapters.enumerated()), id: \.offset) { index, chapter in
                            card(chapter, index: index, playing: index == current)
                        }
                    }
                    .padding(.vertical, 4)
                }
                .scrollIndicators(.hidden)
                .scrollClipDisabled()
                .onAppear { if let current { proxy.scrollTo(current, anchor: .center) } }
                .onChange(of: current) { _, now in
                    guard let now else { return }
                    withAnimation(.easeInOut(duration: 0.3)) { proxy.scrollTo(now, anchor: .center) }
                }
            }
        }
    }

    private func card(_ chapter: Chapter, index: Int, playing: Bool) -> some View {
        let title = chapter.title(index: index)
        let start = Format.clock(chapter.startTicks.seconds)
        return Button { model.seek(to: chapter.startTicks.seconds) } label: {
            VStack(alignment: .leading, spacing: 3) {
                Text(start).font(.system(size: Theme.caption, weight: .semibold).monospacedDigit())
                    .foregroundStyle(playing ? Theme.accent : Theme.text3)
                Text(title).font(.system(size: Theme.caption + 1, weight: .medium)).foregroundStyle(Theme.text).lineLimit(2)
                Spacer(minLength: 0)
            }
            .padding(10)
            .frame(width: 148, height: 72, alignment: .topLeading)
            .background(playing ? Theme.glassStrong : Theme.glass, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(playing ? Theme.rim : .clear, lineWidth: 1))
        }
        .buttonStyle(.plain)
        .id(index)
        .accessibilityLabel("\(title), \(start)")
        .accessibilityAddTraits(playing ? .isSelected : [])
    }
}

/// Reads the clock on its own, so the rest of the deck does not redraw twice a second.
struct DeckScrubber: View {
    var model: PlayerModel
    @State private var scrub: Double?

    var body: some View {
        let total = max(model.duration, 1)
        let shown = min(scrub ?? model.position, total)
        VStack(spacing: 2) {
            Slider(value: Binding(get: { shown }, set: { scrub = $0 }), in: 0...total, onEditingChanged: { editing in
                guard !editing, let target = scrub else { return }
                model.seek(to: target)
                scrub = nil
            })
            .tint(Theme.accent)
            .frame(minHeight: 44)
            .accessibilityLabel("Position")
            .accessibilityValue("\(Format.clock(shown)) of \(Format.clock(total))")
            HStack {
                Text(Format.clock(shown))
                Spacer()
                Text("−" + Format.clock(total - shown))
            }
            .font(.system(size: Theme.caption, weight: .medium).monospacedDigit())
            .foregroundStyle(Theme.text2)
            .accessibilityHidden(true)
        }
    }
}

/// The system AirPlay picker.
struct AirPlayButton: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView {
        let view = AVRoutePickerView()
        view.prioritizesVideoDevices = true
        view.tintColor = UIColor(Theme.text)
        view.activeTintColor = UIColor(Theme.accent)
        return view
    }

    func updateUIView(_ view: AVRoutePickerView, context: Context) {}
}
#endif
