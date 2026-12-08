import UIKit

/// Holds Rune's RuneView, which draws the reader and does the platform work itself: display
/// link, lifecycle, touch, insets, scale, text input and accessibility (ADR-0004, #24).
final class ReaderViewController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        // The Day paper colour, so nothing else shows before the first frame.
        view.backgroundColor = UIColor(named: "Paper")
        let runeView = Unmanaged<UIView>.fromOpaque(ook_ios_new_view()).takeRetainedValue()
        runeView.frame = view.bounds
        runeView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(runeView)
        #if DEBUG || OOK_PROBE
        TapProbe.start(on: runeView)
        #endif
    }
}
