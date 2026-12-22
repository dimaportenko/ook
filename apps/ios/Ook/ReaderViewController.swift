import UIKit

/// Holds Rune's RuneView, which draws the reader and does the platform work itself: display
/// link, lifecycle, touch, insets, scale, text input and accessibility (ADR-0004, #24).
///
/// The status bar's style is the app's (#203: light content under the Night theme). Rune keeps
/// it on the RuneView (`Tx::set_system_chrome`), and UIKit asks a view controller for it, so this
/// one reads it from Rune (`rune_ios_view_system_chrome`) when Rune says it changed
/// (`runeSystemChromeDidChange`, which Rune calls on an embedding controller that has it) and
/// once it's on screen, and hands it to UIKit (`preferredStatusBarStyle`).
final class ReaderViewController: UIViewController {
    private var runeView: UIView?
    private var statusBarStyle: UIStatusBarStyle = .default

    /// Shown in the keyboard's place while the page itself is first responder.
    private let noKeyboard = UIView()

    /// Keeps the keyboard off the page (#403). Since iOS 26, "›" in the selection menu opens a
    /// list with type-to-select, and UIKit then reloads the first responder's keyboard. That's the
    /// RuneView, which takes no text and has no `inputView`, so the system keyboard came up. UIKit
    /// asks for `inputView` up the responder chain, so this answers for the RuneView. Rune's text
    /// input is a subview of it, so it isn't answered for and keeps its keyboard.
    ///
    /// Reported as anomalyco/rune#11547. It can go once RuneView returns an empty `inputView` while it is first responder itself, or
    /// UIKit stops reloading the keyboard for that list.
    override var inputView: UIView? {
        runeView?.isFirstResponder == true ? noKeyboard : super.inputView
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        // The Day paper colour, so nothing else shows before the first frame.
        view.backgroundColor = UIColor(named: "Paper")
        let runeView = Unmanaged<UIView>.fromOpaque(ook_ios_new_view()).takeRetainedValue()
        runeView.frame = view.bounds
        runeView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(runeView)
        self.runeView = runeView
        #if DEBUG || OOK_PROBE
        TapProbe.start(on: runeView)
        #endif
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        // The app may have set it before this controller could hear of it.
        runeSystemChromeDidChange()
    }

    override var preferredStatusBarStyle: UIStatusBarStyle {
        statusBarStyle
    }

    /// Rune's hook for an embedding controller: the app changed the system chrome.
    @objc func runeSystemChromeDidChange() {
        guard let runeView else { return }
        let chrome = rune_ios_view_system_chrome(Unmanaged.passUnretained(runeView).toOpaque())
        let style = UIStatusBarStyle(rawValue: Int(chrome.status_bar_style)) ?? .default
        if style != statusBarStyle {
            statusBarStyle = style
            setNeedsStatusBarAppearanceUpdate()
        }
    }
}
