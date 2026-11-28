// PROTOTYPE (ook #7): minimal Swift host for Rune's LayerHost.
// The CADisplayLink runs only while Rune says it is animating; touches, Rune wakes and
// `wake_after` timers re-arm it. Launch with `-autotest` to drive turns and a selection.
import UIKit
import QuartzCore

final class MetalView: UIView {
    override class var layerClass: AnyClass { CAMetalLayer.self }
}

private func wakeTrampoline(_ ctx: UnsafeMutableRawPointer?) {
    guard let ctx else { return }
    let vc = Unmanaged<ReaderVC>.fromOpaque(ctx).takeUnretainedValue()
    DispatchQueue.main.async { vc.kick("wake") }
}

final class ReaderVC: UIViewController {
    var host: OpaquePointer?
    var link: CADisplayLink!
    let mview = MetalView()
    var wakeTimer: Timer?
    // Counters for the spike report.
    var ticks = 0, drawn = 0, pauses = 0, maxCpu: UInt64 = 0
    var sumCpu: UInt64 = 0
    var autotest = ProcessInfo.processInfo.arguments.contains("-autotest")

    override func loadView() { view = mview }
    override var prefersStatusBarHidden: Bool { false }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let b = mview.bounds
        guard b.width > 0 else { return }
        let scale = view.window?.windowScene?.screen.scale ?? 3
        let layer = mview.layer as! CAMetalLayer
        layer.contentsScale = scale
        if let host { ook_resize(host, Float(b.width), Float(b.height), Float(scale)); kick("resize"); return }
        let ins = view.safeAreaInsets
        let t0 = CACurrentMediaTime()
        host = ook_create(Unmanaged.passUnretained(layer).toOpaque(), Float(b.width), Float(b.height),
                                        Float(scale), Float(ins.top), Float(ins.bottom),
                                        Unmanaged.passUnretained(self).toOpaque(), wakeTrampoline)
        let s = ook_stats(host)
        print(String(format: "OOK create %.0f ms (fonts %.1f, layout+paginate %.1f ms, %d pages) view %.0fx%.0f @%.0fx",
                     (CACurrentMediaTime() - t0) * 1000, s.fonts_ms, s.layout_ms, s.pages, b.width, b.height, scale))
        link = CADisplayLink(target: self, selector: #selector(tick))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common)
        if autotest { DispatchQueue.main.asyncAfter(deadline: .now() + 2) { self.runAutotest() } }
    }

    var h: OpaquePointer { host! }

    func kick(_ why: String) {
        guard link != nil else { return }
        wakeTimer?.invalidate(); wakeTimer = nil
        link.isPaused = false
    }

    @objc func tick() {
        let f = ook_frame(h)
        ticks += 1
        if f.drew { drawn += 1 }
        maxCpu = max(maxCpu, f.cpu_us); sumCpu += f.cpu_us
        if !f.animating {
            link.isPaused = true
            pauses += 1
            if f.wake_after >= 0 {
                wakeTimer = Timer.scheduledTimer(withTimeInterval: f.wake_after, repeats: false) { [weak self] _ in self?.kick("timer") }
            }
        }
    }

    // ── Touch: taps go to Rune as touches; a long press then drag selects (pointer-style). ──
    var pressing = false
    lazy var longPress: UILongPressGestureRecognizer = {
        let g = UILongPressGestureRecognizer(target: self, action: #selector(onLongPress(_:)))
        g.minimumPressDuration = 0.35
        g.cancelsTouchesInView = true
        return g
    }()
    override func viewDidLoad() { super.viewDidLoad(); view.addGestureRecognizer(longPress) }

    @objc func onLongPress(_ g: UILongPressGestureRecognizer) {
        let p = g.location(in: view)
        switch g.state {
        case .began: ook_pointer(h, 0, Float(p.x), Float(p.y))
        case .changed: ook_pointer(h, 1, Float(p.x), Float(p.y))
        default:
            ook_pointer(h, 2, Float(p.x), Float(p.y))
            logSelection()
        }
        kick("longpress")
    }

    func send(_ touches: Set<UITouch>, _ phase: Int32) {
        guard host != nil else { return }
        for t in touches {
            let p = t.location(in: view)
            ook_touch(h, UInt64(UInt(bitPattern: ObjectIdentifier(t).hashValue)), phase, Float(p.x), Float(p.y), t.timestamp)
        }
        kick("touch")
    }
    override func touchesBegan(_ t: Set<UITouch>, with e: UIEvent?) { send(t, 0) }
    override func touchesMoved(_ t: Set<UITouch>, with e: UIEvent?) { send(t, 1) }
    override func touchesEnded(_ t: Set<UITouch>, with e: UIEvent?) { send(t, 2) }
    override func touchesCancelled(_ t: Set<UITouch>, with e: UIEvent?) { send(t, 3) }

    func logSelection() {
        if let c = ook_selected(h) { print("OOK selected: \(String(cString: c))") } else { print("OOK selected: <none>") }
    }

    // ── Autotest: three tap turns, one long-press drag selection, then an idle check. ──
    func runAutotest() {
        let b = mview.bounds
        let steps: [(Double, () -> Void)] = [
            (0.0, { self.snap("start") }),
            (0.0, { self.tap(x: b.width - 12, y: b.height / 2) }),
            (1.2, { self.snap("after turn 1") }),
            (0.0, { self.tap(x: b.width - 12, y: b.height / 2) }),
            (1.2, { self.snap("after turn 2") }),
            (0.0, { self.tap(x: 12, y: b.height / 2) }),
            (1.2, { self.snap("after turn back") }),
            (0.0, { ook_pointer(self.h, 0, 60, Float(b.height * 0.30)); self.kick("auto") }),
            (0.1, { ook_pointer(self.h, 1, Float(b.width * 0.5), Float(b.height * 0.40)); self.kick("auto") }),
            (0.1, { ook_pointer(self.h, 1, Float(b.width - 40), Float(b.height * 0.52)); self.kick("auto") }),
            (0.1, { ook_pointer(self.h, 2, Float(b.width - 40), Float(b.height * 0.52)); self.kick("auto"); self.logSelection() }),
            (1.0, { self.snap("after selection") }),
            (3.0, { self.snap("after 3 s still"); print("OOK autotest done") }),
        ]
        var t = 0.0
        for (d, f) in steps { t += d; DispatchQueue.main.asyncAfter(deadline: .now() + t, execute: f) }
    }
    func tap(x: CGFloat, y: CGFloat) {
        let id: UInt64 = 7, now = CACurrentMediaTime()
        ook_touch(h, id, 0, Float(x), Float(y), now)
        ook_touch(h, id, 2, Float(x), Float(y), now + 0.05)
        kick("auto")
    }
    var lastTicks = 0
    func snap(_ label: String) {
        let s = ook_stats(h)
        print(String(format: "OOK [%@] page %d | ticks %d (+%d) drawn %d pauses %d paused=%@ | cpu/frame max %.2f ms mean %.2f ms | rasters max %.1f mean %.1f ms",
                     label, ook_page(h) + 1, ticks, ticks - lastTicks, drawn, pauses, link.isPaused ? "yes" : "no",
                     Double(maxCpu) / 1000, Double(sumCpu) / 1000 / Double(max(ticks, 1)), s.raster_max_ms, s.raster_mean_ms))
        lastTicks = ticks
    }
}

@objc(AppDelegate)
final class AppDelegate: UIResponder, UIApplicationDelegate {
    func application(_ app: UIApplication, didFinishLaunchingWithOptions o: [UIApplication.LaunchOptionsKey: Any]?) -> Bool { true }
}

@objc(SceneDelegate)
final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    func scene(_ scene: UIScene, willConnectTo s: UISceneSession, options o: UIScene.ConnectionOptions) {
        guard let ws = scene as? UIWindowScene else { return }
        window = UIWindow(windowScene: ws)
        window?.rootViewController = ReaderVC()
        window?.makeKeyAndVisible()
    }
}

setvbuf(stdout, nil, _IOLBF, 0)
UIApplicationMain(CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(AppDelegate.self))
