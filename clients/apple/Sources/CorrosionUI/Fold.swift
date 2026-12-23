import SwiftUI

/// A foldable iPhone bent part open with the fold across the screen: the picture sits on the upper half
/// and the lower half becomes a control deck.
struct Clamshell: Equatable {
    /// The fold band in window coordinates, its margins included. Nothing interactive sits inside it.
    var band: CGRect

    /// A fold across the screen (wider than tall) with the hinge part open. A flat or closed hinge,
    /// or a fold down the screen (book posture), is not a clamshell.
    static func resolve(folds: [CGRect], partOpen: Bool) -> Clamshell? {
        guard partOpen, let fold = folds.first(where: { $0.width > $0.height }) else { return nil }
        return Clamshell(band: fold)
    }
}

#if os(iOS)
import UIKit

extension View {
    /// Keeps `clamshell` set while the fold runs across the screen and the hinge is part open.
    func readClamshell(_ clamshell: Binding<Clamshell?>) -> some View {
        background { FoldReader(clamshell: clamshell).ignoresSafeArea().allowsHitTesting(false) }
    }
}

/// UIKit's division region places the fold. The hinge status says whether it is bent.
/// Layout follows the region, as UIKit advises; the hinge only gates the posture.
struct FoldReader: UIViewRepresentable {
    @Binding var clamshell: Clamshell?

    func makeUIView(context: Context) -> FoldReaderView {
        let view = FoldReaderView()
        view.isUserInteractionEnabled = false
        view.onChange = { clamshell = $0 }
        return view
    }

    func updateUIView(_ view: FoldReaderView, context: Context) {
        view.onChange = { clamshell = $0 }
    }
}

final class FoldReaderView: UIView {
    var onChange: ((Clamshell?) -> Void)?
    private var partOpen = false
    private var folds: [CGRect] = []
    private var reported: Clamshell?

    override init(frame: CGRect) {
        super.init(frame: frame)
        if #available(iOS 27.1, *) {
            addInteraction(UIHingeInteraction { [weak self] _, update in
                self?.hingeChanged(partOpen: update.hinge?.status == .partiallyOpen)
            })
        }
    }

    required init?(coder: NSCoder) { nil }

    /// The regions and the window coordinates both depend on the window, which a first layout pass may not have yet.
    override func didMoveToWindow() {
        super.didMoveToWindow()
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard #available(iOS 27.1, *) else { return }
        // Reading the regions here makes UIKit lay this view out again when the fold moves.
        folds = reservedRegions(kind: .division).filter(\.isActive).map { convert($0.frame, to: nil) }
        publish()
    }

    private func hingeChanged(partOpen: Bool) {
        guard partOpen != self.partOpen else { return }
        self.partOpen = partOpen
        publish()
    }

    private func publish() {
        let value = Clamshell.resolve(folds: folds, partOpen: partOpen)
        guard value != reported else { return }
        reported = value
        // Never write SwiftUI state from inside a layout pass.
        DispatchQueue.main.async { [weak self] in self?.onChange?(value) }
    }
}
#endif
