import AVFoundation
import CorrosionKit
import SwiftUI

/// The muted live preview above the guide grid. It tunes the focused channel once
/// focus rests for `delay`, and holds at most one lease: every tune closes the
/// previous lease first, and a superseded tune closes the lease it receives.
@MainActor @Observable
final class GuidePreview {
    let account: SessionModel.Account
    let player = AVPlayer()
    private(set) var tune: LiveTune?
    /// The channel the preview shows or is about to show.
    private(set) var targetId: String?
    private(set) var tuning = false
    private(set) var failed = false

    private let delay: Duration
    private var generation = 0
    private var pending: Task<Void, Never>?
    private var active: Task<Void, Never>?

    init(account: SessionModel.Account, delay: Duration = .seconds(2)) {
        self.account = account
        self.delay = delay
        player.isMuted = true
    }

    /// Focus moved to `channel`. Tunes it after the delay unless focus moves again.
    func focus(_ channel: Item) {
        guard channel.id != targetId else { return }
        targetId = channel.id
        pending?.cancel()
        let delay = delay
        pending = Task { [weak self] in
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled else { return }
            await self?.tune(to: channel)
        }
    }

    /// Tunes `channel` now, after the previous lease is closed.
    func tune(to channel: Item) async {
        generation += 1
        let mine = generation
        let prior = active
        let client = account.client
        tuning = true
        let task = Task { @MainActor [weak self] in
            await prior?.value
            guard let self, generation == mine else { return }
            await release()
            guard generation == mine else { return }
            do {
                // Unstructured, so cancellation cannot abort PlaybackInfo after the server allocated a lease.
                let fresh = try await Task { try await client.tune(channel) }.value
                guard generation == mine else {
                    await Task { try? await client.closeLiveStream(fresh.leaseId) }.value
                    return
                }
                tune = fresh
                failed = false
                let item = LivePlayerModel.livePlayerItem(url: fresh.url)
                player.replaceCurrentItem(with: item)
                player.play()
            } catch {
                guard generation == mine else { return }
                failed = true
            }
            if generation == mine { tuning = false }
        }
        active = task
        await task.value
    }

    /// Gives the open stream to the full-screen player. The preview no longer owns the lease.
    func handOff() async -> LiveTune? {
        pending?.cancel()
        await active?.value
        let out = tune
        tune = nil
        targetId = nil
        player.replaceCurrentItem(with: nil)
        return out
    }

    /// Stops the preview and closes its lease, once.
    func stop() async {
        await beginStop().value
    }

    /// Clear focus synchronously so a quick restore can select the same channel.
    /// Queue the close with tunes so the next lease waits for this one.
    @discardableResult
    func beginStop() -> Task<Void, Never> {
        pending?.cancel()
        pending = nil
        generation += 1
        targetId = nil
        tuning = false
        let prior = active
        let task = Task {
            await prior?.value
            await release()
        }
        active = task
        return task
    }

    private func release() async {
        player.replaceCurrentItem(with: nil)
        guard let open = tune else { return }
        tune = nil
        try? await account.client.closeLiveStream(open.leaseId)
    }
}
