import CoreGraphics
import Testing
@testable import CorrosionUI

@Suite struct ClamshellTests {
    /// An unfolded iPhone Duo held with the fold across the screen: a 34 pt band at mid height.
    let across = CGRect(x: 0, y: 322, width: 466, height: 34)
    /// The same fold held as a book: the band runs down the screen.
    let down = CGRect(x: 428, y: 0, width: 34, height: 626)

    @Test func partOpenWithFoldAcrossIsClamshell() {
        #expect(Clamshell.resolve(folds: [across], partOpen: true) == Clamshell(band: across))
    }

    @Test func flatOrClosedHingeKeepsFullScreen() {
        #expect(Clamshell.resolve(folds: [across], partOpen: false) == nil)
    }

    @Test func bookPostureKeepsFullScreen() {
        #expect(Clamshell.resolve(folds: [down], partOpen: true) == nil)
    }

    @Test func noFoldKeepsFullScreen() {
        #expect(Clamshell.resolve(folds: [], partOpen: true) == nil)
    }

    @Test func picksTheFoldAcrossWhenBothAreReported() {
        #expect(Clamshell.resolve(folds: [down, across], partOpen: true)?.band == across)
    }
}
