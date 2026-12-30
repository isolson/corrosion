#if os(tvOS)
import CorrosionKit
import SwiftUI
import Testing
import UIKit
@testable import CorrosionUI

/// In All Movies / All Shows on Apple TV, each grid tile uses `.buttonStyle(.card)`.
/// The single-line caption must sit inset from the card's bottom-leading and bottom-trailing
/// corners so the card's rounded clip never slices off the first letter or trailing ellipsis.
@Suite @MainActor struct LibraryGridTileTests {
    @Test func captionStaysClearOfCardCorners() async throws {
        let client = CorrosionClient(
            baseURL: server,
            identity: ClientIdentity(clientName: "Corrosion tvOS", deviceName: "Test", deviceId: "d", version: "0"),
            transport: ScriptedTransport()
        )
        let items = [
            Item(id: "m1", name: "I Want a Dog for Christmas, Charlie Brown", type: .movie),
            Item(id: "m2", name: "I'm Thinking of Ending Things", type: .movie),
            Item(id: "m3", name: "I, Tonya", type: .movie),
        ]

        // 1. Measure tvOS `.buttonStyle(.card)` corner radius in a real UIWindow and verify
        // `LibraryGridTile.captionInsets` clears the bottom rounded corners with margin.
        var measured = false
        let host = UIHostingController(rootView: NavigationStack {
            HStack(spacing: Theme.railGap) {
                ForEach(items) { item in
                    NavigationLink(value: Route.item(item)) {
                        LibraryGridTile(item: item, client: client)
                    }
                    .cardStyle()
                    .frame(width: Theme.posterWidth)
                }
            }
            .padding(Theme.safeInset)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Theme.canvas)
            .onAppear { measured = true }
        })
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 1200, height: 800))
        window.rootViewController = host
        window.makeKeyAndVisible()
        defer { window.isHidden = true }

        func findCardViews(_ view: UIView) -> [UIView] {
            var res: [UIView] = []
            if view.layer.cornerRadius >= 16 && view.layer.masksToBounds { res.append(view) }
            for sub in view.subviews { res += findCardViews(sub) }
            return res
        }

        for _ in 0..<100 where !measured || findCardViews(host.view).isEmpty {
            host.view.layoutIfNeeded()
            try await Task.sleep(for: .milliseconds(10))
        }

        let cards = findCardViews(host.view)
        #expect(cards.count == items.count)
        let cardRadius = try #require(cards.map(\.layer.cornerRadius).max())
        let y = min(LibraryGridTile.captionInsets.bottom, cardRadius)
        let cornerInsetAtBottom = cardRadius - sqrt(max(0, cardRadius * cardRadius - (cardRadius - y) * (cardRadius - y)))
        #expect(LibraryGridTile.captionInsets.leading > cornerInsetAtBottom + 6)
        #expect(LibraryGridTile.captionInsets.trailing > cornerInsetAtBottom + 6)
        #expect(LibraryGridTile.captionInsets.bottom >= 10)

        // 2. Render one tile against a dark card background and verify the caption text
        // stays completely clear of the outer leading, trailing, and bottom margins.
        let tile = LibraryGridTile(item: items[0], client: client)
            .frame(width: Theme.posterWidth)
            .background(Color.black)

        let renderer = ImageRenderer(content: tile)
        renderer.scale = 1
        let cg = try #require(renderer.cgImage)
        let width = cg.width
        let height = cg.height
        let posterHeight = Int((Theme.posterWidth * 3 / 2).rounded())
        #expect(height > posterHeight + 20)

        var rgba = [UInt8](repeating: 0, count: width * height * 4)
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let ctx = try #require(CGContext(
            data: &rgba,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: width * 4,
            space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ))
        ctx.draw(cg, in: CGRect(x: 0, y: 0, width: width, height: height))

        func hasBrightPixel(xs: Range<Int>, ys: Range<Int>) -> Bool {
            for py in ys {
                for px in xs {
                    let i = (py * width + px) * 4
                    if rgba[i] > 100 || rgba[i + 1] > 100 || rgba[i + 2] > 100 {
                        return true
                    }
                }
            }
            return false
        }

        let captionTop = posterHeight
        let safeMargin = 10
        #expect(hasBrightPixel(xs: safeMargin..<(width - safeMargin), ys: captionTop..<(height - safeMargin)),
                "caption text should render inside the inset band")
        #expect(!hasBrightPixel(xs: 0..<safeMargin, ys: captionTop..<height),
                "leading corner margin must be free of caption glyphs")
        #expect(!hasBrightPixel(xs: (width - safeMargin)..<width, ys: captionTop..<height),
                "trailing corner margin must be free of caption glyphs")
        #expect(!hasBrightPixel(xs: 0..<width, ys: (height - safeMargin)..<height),
                "bottom corner margin must be free of caption glyphs")
    }
}
#endif
