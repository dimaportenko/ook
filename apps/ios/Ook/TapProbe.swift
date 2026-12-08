#if DEBUG || OOK_PROBE
import UIKit
import os

/// Synthetic touches for driving the app on the iPhone without a finger, for agents' device
/// measurements (`docs/agents/measuring-on-device.md`). Compiled into Debug builds, and into a
/// Release build only when it's made with the `OOK_PROBE` compilation condition; a plain Release
/// build has none of it. Inert unless the `OOK_PROBE` environment variable holds a plan
/// (`devicectl … process launch` passes it as `DEVICECTL_CHILD_OOK_PROBE`, `xctrace record` as
/// `--env OOK_PROBE=…`).
///
/// The plan is `;`-separated steps, each `<op>@<ms>[,args]`, the time counted from the view's
/// load, in points:
/// - `t@ms,x,y` taps: touch-down, then up 80 ms later.
/// - `d@ms,x1,y1,x2,y2,dur` drags a finger from (x1, y1) to (x2, y2) over `dur` ms (a move every
///   8 ms), then lifts it.
/// - `w@ms` posts a memory warning (`UIApplication.didReceiveMemoryWarningNotification`, which
///   RuneView observes).
/// - `m@ms` logs the app's memory footprint.
///
/// Each step fires from its own `.strict` dispatch timer (timer slack once merged two taps into a
/// drag, #88), logs `ook-probe: <ms> <step> footprint <MB>` to stderr, and is marked with a Points
/// of Interest signpost. The touches go straight into RuneView's `touchesBegan`/`Moved`/`Ended`,
/// skipping UIKit's hit-testing and gesture handling, so they aren't a finger: Rune reads only the
/// point, phase and timestamp.
@MainActor enum TapProbe {
    private static var timers: [DispatchSourceTimer] = []
    private static var started = false
    private static let log = OSLog(subsystem: "com.dimaportenko.ook", category: .pointsOfInterest)

    static func start(on view: UIView) {
        // Once per process: a second reader view would fire the plan twice.
        guard !started else { return }
        started = true
        guard let plan = ProcessInfo.processInfo.environment["OOK_PROBE"], !plan.isEmpty else { return }
        let start = DispatchTime.now()
        for step in plan.split(separator: ";") {
            let parts = step.split(separator: "@", maxSplits: 1)
            guard parts.count == 2 else { say("bad step \(step)"); continue }
            let op = String(parts[0])
            let numbers = parts[1].split(separator: ",").compactMap { Double($0) }
            guard let at = numbers.first else { say("bad step \(step)"); continue }
            let args = Array(numbers.dropFirst())
            schedule(start, at) {
                switch (op, args.count) {
                case ("t", 2):
                    let touch = ProbeTouch(view, CGPoint(x: args[0], y: args[1]))
                    mark("tap \(args[0]),\(args[1])", at)
                    view.touchesBegan([touch], with: nil)
                    schedule(.now(), 80) {
                        touch.move(.ended)
                        view.touchesEnded([touch], with: nil)
                    }
                case ("d", 5):
                    drag(view, from: CGPoint(x: args[0], y: args[1]), to: CGPoint(x: args[2], y: args[3]), ms: args[4])
                    mark("drag \(args[0]),\(args[1]) to \(args[2]),\(args[3]) over \(args[4]) ms", at)
                case ("w", 0):
                    mark("memory warning", at)
                    NotificationCenter.default.post(name: UIApplication.didReceiveMemoryWarningNotification, object: UIApplication.shared)
                case ("m", 0):
                    mark("memory", at)
                default:
                    say("bad step \(step)")
                }
            }
        }
    }

    private static func drag(_ view: UIView, from: CGPoint, to: CGPoint, ms: Double) {
        let touch = ProbeTouch(view, from)
        view.touchesBegan([touch], with: nil)
        let steps = max(1, Int(ms / 8))
        let begun = DispatchTime.now()
        for i in 1...steps {
            let f = Double(i) / Double(steps)
            schedule(begun, Double(i) * 8) {
                touch.move(.moved, to: CGPoint(x: from.x + (to.x - from.x) * f, y: from.y + (to.y - from.y) * f))
                view.touchesMoved([touch], with: nil)
                if i == steps {
                    touch.move(.ended)
                    view.touchesEnded([touch], with: nil)
                }
            }
        }
    }

    /// Runs `work` on the main queue `ms` after `from`, with no timer slack.
    private static func schedule(_ from: DispatchTime, _ ms: Double, _ work: @escaping @MainActor () -> Void) {
        let timer = DispatchSource.makeTimerSource(flags: .strict, queue: .main)
        timer.schedule(deadline: from + .microseconds(Int(ms * 1000)), leeway: .nanoseconds(0))
        timer.setEventHandler { MainActor.assumeIsolated { work() } }
        timer.resume()
        timers.append(timer)
    }

    private static func mark(_ what: String, _ at: Double) {
        os_signpost(.event, log: log, name: "probe", "%{public}s", what)
        say(String(format: "%.0f %@ footprint %.1f MB", at, what, footprintMB()))
    }

    private static func say(_ line: String) {
        FileHandle.standardError.write(Data("ook-probe: \(line)\n".utf8))
    }

    /// The footprint the system's memory limits count (`phys_footprint`), in MB.
    nonisolated private static func footprintMB() -> Double {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        let kr = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        return kr == KERN_SUCCESS ? Double(info.phys_footprint) / 1_048_576 : -1
    }
}

/// A one-finger touch reporting only what Rune reads: point, phase and timestamp.
private final class ProbeTouch: UITouch {
    private weak var target: UIView?
    private var point: CGPoint
    private var touchPhase: UITouch.Phase = .began
    private var time = ProcessInfo.processInfo.systemUptime

    init(_ view: UIView, _ point: CGPoint) {
        self.target = view
        self.point = point
        super.init()
    }

    func move(_ phase: UITouch.Phase, to point: CGPoint? = nil) {
        touchPhase = phase
        if let point { self.point = point }
        time = ProcessInfo.processInfo.systemUptime
    }

    override func location(in view: UIView?) -> CGPoint { point }
    override func previousLocation(in view: UIView?) -> CGPoint { point }
    override var phase: UITouch.Phase { touchPhase }
    override var timestamp: TimeInterval { time }
    override var view: UIView? { target }
    override var window: UIWindow? { target?.window }
    override var type: UITouch.TouchType { .direct }
    override var tapCount: Int { 1 }
}
#endif
