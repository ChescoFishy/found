import Foundation

/// How tabs behave, shared by every window and saved between launches.
extension Preferences {
    /// On unless turned off: a bar with a + in it is what says there are tabs.
    static var alwaysShowsTabBar: Bool {
        get { UserDefaults.standard.object(forKey: "alwaysShowTabBar") as? Bool ?? true }
        set {
            UserDefaults.standard.set(newValue, forKey: "alwaysShowTabBar")
            BrowserWindowController.open.forEach { ($0.window as? BrowserWindow)?.showTabBarIfWanted() }
            NotificationCenter.default.post(name: changed, object: nil)
        }
    }

    /// Whether the next launch starts with the windows and tabs of this one.
    static var restoresTabs: Bool {
        get { UserDefaults.standard.object(forKey: "restoreTabs") as? Bool ?? true }
        set {
            UserDefaults.standard.set(newValue, forKey: "restoreTabs")
            newValue ? Session.changed() : Session.forget()
            NotificationCenter.default.post(name: changed, object: nil)
        }
    }
}
