// PROTOTYPE (ook #23): hosts Rune's RuneView (rune::ios::view_app) and walks the UIAccessibility
// elements it exposes, the way VoiceOver does; then tries the page-turn paths VoiceOver uses.
import UIKit

func dump(_ o: NSObject, _ d: Int, _ out: inout [String]) {
    let pad = String(repeating: "  ", count: d)
    let t = o.accessibilityTraits
    var tr: [String] = []
    if t.contains(.header) { tr.append("header") }
    if t.contains(.staticText) { tr.append("staticText") }
    if t.contains(.button) { tr.append("button") }
    if t.contains(.link) { tr.append("link") }
    if t.contains(.causesPageTurn) { tr.append("causesPageTurn") }
    if t.contains(.updatesFrequently) { tr.append("updatesFrequently") }
    let label = (o.accessibilityLabel ?? "-").replacingOccurrences(of: "\n", with: "⏎")
    let f0 = o.accessibilityFrame
    let f = (f0 == .zero) ? ((o as? UIAccessibilityElement)?.accessibilityFrameInContainerSpace ?? f0) : f0
    let isEl = o.isAccessibilityElement
    let acts = (o.accessibilityCustomActions ?? []).map { $0.name }
    var cont = ""
    if #available(iOS 13.0, *) { cont = " container=\(o.accessibilityContainerType.rawValue)" }
    out.append("\(pad)\(type(of: o)) el=\(isEl) traits=\(tr) label=\(label.prefix(70))\(label.count > 70 ? "…" : "") value=\(o.accessibilityValue ?? "-") frame=(\(Int(f.minX)),\(Int(f.minY)),\(Int(f.width)),\(Int(f.height)))\(cont) actions=\(acts)")
    for c in (o.accessibilityElements as? [NSObject]) ?? [] { dump(c, d + 1, &out) }
}
func walk(_ v: UIView, label: String) {
    var out = ["== \(label) =="]
    dump(v, 0, &out)
    print(out.joined(separator: "\n"))
}
func all(_ o: NSObject) -> [NSObject] { [o] + ((o.accessibilityElements as? [NSObject]) ?? []).flatMap(all) }

final class VC: UIViewController {
    var rv: UIView!
    override func viewDidAppear(_ a: Bool) {
        super.viewDidAppear(a)
        let b = view.bounds
        let raw = ook_a11y_create_view(Float(b.width), Float(b.height))!
        rv = Unmanaged<UIView>.fromOpaque(raw).takeRetainedValue()
        rv.frame = b
        view.addSubview(rv)
        DispatchQueue.main.asyncAfter(deadline: .now() + 4) { self.run() }
    }
    func run() {
        walk(rv, label: "page 1 (RuneView accessibilityElements)")
        // 1. Read-all / three-finger swipe path: VoiceOver calls accessibilityScroll(.next).
        let scrolled = rv.accessibilityScroll(.next)
        let anyPageTurn = all(rv).contains { $0.accessibilityTraits.contains(.causesPageTurn) }
        print("OOK accessibilityScroll(.next) on RuneView -> \(scrolled); any element with causesPageTurn: \(anyPageTurn)")
        // 2. The Actions rotor: run the document's "Next page" custom action.
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
            let doc = all(self.rv).first { ($0.accessibilityCustomActions ?? []).contains { $0.name == "Next page" } }
            if let a = doc?.accessibilityCustomActions?.first(where: { $0.name == "Next page" }) {
                let ok: Bool
                if let h = a.actionHandler { ok = h(a) } else { ok = false }
                print("OOK custom action 'Next page' handler -> \(ok)")
            } else { print("OOK no 'Next page' custom action found") }
            // 3. VoiceOver double-tap on the "Next page" button: accessibilityActivate.
            if let btn = all(self.rv).first(where: { $0.accessibilityLabel == "Next page" && $0.isAccessibilityElement }) {
                print("OOK accessibilityActivate('Next page' button) -> \(btn.accessibilityActivate())")
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
                walk(self.rv, label: "after custom action")
                exit(0)
            }
        }
    }
}
@objc(AppDelegate)
final class AppDelegate: UIResponder, UIApplicationDelegate {}
@objc(SceneDelegate)
final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    func scene(_ scene: UIScene, willConnectTo s: UISceneSession, options o: UIScene.ConnectionOptions) {
        guard let ws = scene as? UIWindowScene else { return }
        window = UIWindow(windowScene: ws)
        window!.rootViewController = VC()
        window!.makeKeyAndVisible()
    }
}
setvbuf(stdout, nil, _IOLBF, 0)
let _ = UIApplicationMain(CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(AppDelegate.self))
