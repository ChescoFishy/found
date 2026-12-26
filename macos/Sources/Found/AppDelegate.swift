import AppKit
import os

final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuItemValidation {
    private var wasAskedToOpen = false
    private var launchInterval: OSSignpostIntervalState?

    func applicationWillFinishLaunching(_ notification: Notification) {
        let id = Perf.signposter.makeSignpostID()
        launchInterval = Perf.signposter.beginInterval("AppLaunch", id: id)
        NSApp.mainMenu = MainMenu.make()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        if wasAskedToOpen {
            Session.setAsideLastWindows()
        } else if !Session.restore() {
            newWindow(nil)
        }
        NSApp.activate()
        if let launchInterval {
            Perf.signposter.endInterval("AppLaunch", launchInterval)
            self.launchInterval = nil
        }
    }

    /// Folders dropped on the Dock icon or passed to `open -a Found`.
    func application(_ application: NSApplication, open urls: [URL]) {
        wasAskedToOpen = true
        for path in urls.filter(\.isFileURL).map(\.path) {
            if path.isFolder {
                BrowserWindowController.show(path)
            } else {
                BrowserWindowController.show(path.parentFolder).activePane.go(to: path.parentFolder, selecting: [path])
            }
        }
    }

    func applicationWillTerminate(_ notification: Notification) { Session.save() }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        if !hasVisibleWindows { newWindow(nil) }
        return true
    }

    func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool { true }

    @objc func newWindow(_ sender: Any?) {
        BrowserWindowController.show(AppDelegate.startFolder)
    }

    /// Where new windows start, and new tabs if they are to start the same way.
    static var startFolder: String {
        let folder = Preferences.newWindowFolder ?? Preferences.lastFolder
        return folder.isFolder ? folder : NSHomeDirectory()
    }

    /// Only reached when no window is open; otherwise the window takes it.
    @objc func newWindowForTab(_ sender: Any?) { newWindow(sender) }

    @objc func reopenClosedTab(_ sender: Any?) { Session.reopenTab() }

    @objc func showSettings(_ sender: Any?) { SettingsWindowController.shared.show() }
    /// Only reached when no window is open, like `newWindowForTab`.
    @objc func toggleHidden(_ sender: Any?) { ViewSettings.shared.setDefaults { $0.showsHidden.toggle() } }
    @objc func toggleFolderSizes(_ sender: Any?) { Preferences.showFolderSizes.toggle() }
    /// The menu item's tag is the theme's place in the list.
    @objc func changeTheme(_ sender: NSMenuItem) { Style.use(Theme.all[sender.tag]) }
    @objc func emptyTrash(_ sender: Any?) { FileOperations.shared.emptyTrash() }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(toggleHidden): item.state = ViewSettings.shared.defaults.showsHidden ? .on : .off
        case #selector(toggleFolderSizes): item.state = Preferences.showFolderSizes ? .on : .off
        case #selector(changeTheme): item.state = Theme.all[item.tag].id == Style.look.theme.id ? .on : .off
        case #selector(reopenClosedTab): return Session.canReopenTab
        default: break
        }
        return true
    }
}
