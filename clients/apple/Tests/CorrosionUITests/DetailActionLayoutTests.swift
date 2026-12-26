// Apple TV uses focus-driven buttons with different sizing.
#if !os(tvOS)
import SwiftUI
import Testing
@testable import CorrosionUI

@MainActor struct DetailActionLayoutTests {
    private func render(width: Int, primaryWidth: Int, resume: Bool) throws -> CGImage {
        let renderer = ImageRenderer(content: DetailActionLayout {
            Color.white.frame(width: CGFloat(primaryWidth), height: 48)
        } secondary: {
            if resume {
                Button {} label: { Label("Start Over", systemImage: "arrow.counterclockwise") }
            }
            Button {} label: { Label("Mark as Watched", systemImage: "checkmark.circle") }
            Button {} label: { Label("Favorite", systemImage: "heart") }
        })
        renderer.proposedSize = ProposedViewSize(width: CGFloat(width), height: nil)
        return try #require(renderer.cgImage)
    }

    @Test func keepsPrimaryAndCompactActionsOnOneRow() throws {
        for resume in [false, true] {
            let primary = resume ? 130 : 100
            let icons = resume ? 3 : 2
            let compact = try render(width: 350, primaryWidth: primary, resume: resume)
            #expect(compact.width == primary + icons * 60)
            #expect(compact.height == 48)
            let wide = try render(width: 760, primaryWidth: primary, resume: resume)
            #expect(wide.width > compact.width)
            #expect(wide.height == 48)
        }
    }

    @Test func keepsVeryLargePrimaryReachable() throws {
        let stacked = try render(width: 350, primaryWidth: 240, resume: true)
        #expect(stacked.width == 240)
        #expect(stacked.height == 108)
        let scrolling = try render(width: 350, primaryWidth: 400, resume: true)
        #expect(scrolling.width == 350)
        #expect(scrolling.height >= 48)
    }
}
#endif
