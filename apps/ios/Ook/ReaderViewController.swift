import UIKit

/// Holds Rune's RuneView, which draws the reader and does the platform work itself: display
/// link, lifecycle, touch, insets, text input and accessibility (ADR-0004, #24).
final class ReaderViewController: UIViewController {
    /// The screen's scale. A Metal-backed view's `contentScaleFactor` starts at 1, and RuneView
    /// reads it for its drawable size when it joins the window, so the host sets it first (#46).
    /// A workaround for https://github.com/anomalyco/rune/issues/3890: remove it, and this
    /// property, once that is fixed and the pinned Rune rev includes the fix.
    private let scale: CGFloat

    init(scale: CGFloat) {
        self.scale = scale
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not used")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        // The Day paper colour, so nothing else shows before the first frame.
        view.backgroundColor = UIColor(named: "Paper")
        let runeView = Unmanaged<UIView>.fromOpaque(ook_ios_new_view()).takeRetainedValue()
        runeView.contentScaleFactor = scale
        runeView.frame = view.bounds
        runeView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(runeView)
    }
}
