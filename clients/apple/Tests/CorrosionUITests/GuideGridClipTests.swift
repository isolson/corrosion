#if os(tvOS)
import CorrosionKit
import SwiftUI
import Testing
import UIKit
@testable import CorrosionUI

/// The Apple TV guide rows scroll inside a clipped view, so a row scrolled past the top never draws
/// over the time header, the preview and programme info, or the tab bar.
@Suite @MainActor struct GuideGridClipTests {
    @Test func rowsScrollInsideAClippedView() async throws {
        let t = ScriptedTransport()
        let (session, _, _) = makeSession(t)
        let auth = try JSONDecoder().decode(AuthResult.self, from: Data("{\"AccessToken\":\"x\",\"User\":\(me)}".utf8))
        session.complete(auth, server: server)
        let account = try #require(session.account)
        let start = GuideGrid.slotStart(Date())
        let channels = (1...12).map { #"{"Id":"c\#($0)","Name":"Channel \#($0)","Type":"TvChannel","Number":"\#($0)"}"# }
        let programs = (1...12).map {
            #"{"Id":"p\#($0)","Name":"Show \#($0)","Type":"Program","ChannelId":"c\#($0)","StartDate":"\#(Format.rfc3339(start))","EndDate":"\#(Format.rfc3339(start.addingTimeInterval(7200)))"}"#
        }
        t.respond("GET", "/LiveTv/Channels", body: #"{"Items":[\#(channels.joined(separator: ","))],"TotalRecordCount":12}"#)
        t.respond("GET", "/LiveTv/Programs", body: #"{"Items":[\#(programs.joined(separator: ","))],"TotalRecordCount":12}"#)
        let model = LiveModel(account: account)
        await model.refresh()

        let controller = UIHostingController(rootView: GuideGridView(model: model, account: account)
            .environment(session)
            .environment(PlaybackCoordinator()))
        // The test host has no window scene, so the window takes a frame.
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 1920, height: 1080))
        window.rootViewController = controller
        window.makeKeyAndVisible()
        defer { window.isHidden = true }

        func scrollViews(_ view: UIView) -> [UIScrollView] {
            if let scroll = view as? UIScrollView { return [scroll] }
            return view.subviews.flatMap(scrollViews)
        }
        for _ in 0..<200 where scrollViews(controller.view).isEmpty {
            controller.view.layoutIfNeeded()
            try await Task.sleep(for: .milliseconds(10))
        }
        let grid = scrollViews(controller.view).filter { $0.contentSize.height > 0 }
        #expect(!grid.isEmpty, "the rows live in a scroll view")
        for scroll in grid {
            #expect(scroll.clipsToBounds, "rows scrolled past the top are clipped, never drawn over the header")
        }
    }
}
#endif
