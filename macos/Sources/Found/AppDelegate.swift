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
        if !wasAskedToOpen { newWindow(nil) }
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

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        if !hasVisibleWindows { newWindow(nil) }
        return true
    }

    func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool { true }

    @objc func newWindow(_ sender: Any?) {
        let last = Preferences.lastFolder
        BrowserWindowController.show(last.isFolder ? last : NSHomeDirectory())
    }

    /// Only reached when no window is open; otherwise the window takes it.
    @objc func newWindowForTab(_ sender: Any?) { newWindow(sender) }

    @objc func toggleHidden(_ sender: Any?) { Preferences.showHidden.toggle() }
    @objc func toggleFolderSizes(_ sender: Any?) { Preferences.showFolderSizes.toggle() }
    /// The menu item's tag is the theme's place in the list.
    @objc func changeTheme(_ sender: NSMenuItem) { Style.use(Theme.all[sender.tag]) }
    @objc func emptyTrash(_ sender: Any?) { FileOperations.shared.emptyTrash() }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(toggleHidden): item.state = Preferences.showHidden ? .on : .off
        case #selector(toggleFolderSizes): item.state = Preferences.showFolderSizes ? .on : .off
        case #selector(changeTheme): item.state = Theme.all[item.tag].id == Style.look.theme.id ? .on : .off
        default: break
        }
        return true
    }
}
