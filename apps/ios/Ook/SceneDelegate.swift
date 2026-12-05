import UIKit

/// Makes the window for the one scene (Info.plist's scene manifest names this class).
final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(
        _ scene: UIScene, willConnectTo session: UISceneSession,
        options connectionOptions: UIScene.ConnectionOptions
    ) {
        guard let windowScene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: windowScene)
        window.rootViewController = ReaderViewController(scale: windowScene.screen.scale)
        window.makeKeyAndVisible()
        self.window = window
    }
}
