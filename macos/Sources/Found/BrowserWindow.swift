import AppKit

/// A window that is one of several tabs. The commands about tabs live here:
/// they are about the window as a whole, not about what it shows.
final class BrowserWindow: NSWindow {
    private var tabs: [NSWindow] { tabGroup?.windows ?? [self] }
    private var browser: BrowserWindowController? { windowController as? BrowserWindowController }

    /// macOS keeps this per app too, but it has to start out as Found wants it.
    /// With several tabs the bar is there no matter what.
    func showTabBarIfWanted() {
        guard tabs.count == 1, (tabGroup?.isTabBarVisible ?? false) != Preferences.alwaysShowsTabBar else { return }
        super.toggleTabBar(nil)
    }

    /// Where it was among its tabs. By the time `windowWillClose` is called,
    /// AppKit has already taken the window out of its group.
    private(set) var lastPlace: (group: NSWindowTabGroup?, index: Int) = (nil, 0)

    override func close() {
        lastPlace = (tabGroup, tabGroup?.windows.firstIndex(of: self) ?? 0)
        super.close()
    }

    /// Whoever asks to show or hide the bar means it for good.
    override func toggleTabBar(_ sender: Any?) { Preferences.alwaysShowsTabBar.toggle() }

    @objc func duplicateTab(_ sender: Any?) {
        guard let browser else { return }
        BrowserWindowController.show(browser.state, asTabOf: self)
    }

    @objc func closeOtherTabs(_ sender: Any?) {
        tabs.filter { $0 !== self }.forEach { $0.performClose(sender) }
    }

    /// AppKit's own way can leave a tab behind if it was not on screen yet, as
    /// after a launch. This also keeps the tabs of each window in order.
    override func mergeAllWindows(_ sender: Any?) {
        let mine = tabs
        let others = NSApp.orderedWindows.compactMap { $0 as? BrowserWindow }
            .filter { !mine.contains($0) && $0.tabGroup?.selectedWindow === $0 }
            .flatMap(\.tabs)
        for window in others { tabs.last?.addTabbedWindow(window, ordered: .above) }
        makeKeyAndOrderFront(sender)
        Session.changed()
    }

    /// The item's tag counts from 1; 9 is the last tab however many there are.
    @objc func goToTab(_ sender: NSMenuItem) { tab(numbered: sender.tag)?.makeKeyAndOrderFront(sender) }

    private func tab(numbered number: Int) -> NSWindow? {
        number == 9 ? tabs.last : tabs.indices.contains(number - 1) ? tabs[number - 1] : nil
    }

    override func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(duplicateTab): return true
        case #selector(closeOtherTabs): return tabs.count > 1
        case #selector(toggleTabBar(_:)):
            item.state = Preferences.alwaysShowsTabBar ? .on : .off
            return true
        case #selector(goToTab):
            let tab = tab(numbered: item.tag)
            if item.tag != 9 {
                item.isHidden = tab == nil
                item.title = tab?.title ?? ""
            }
            item.state = tab === self ? .on : .off
            return tab != nil
        default: return super.validateMenuItem(item)
        }
    }
}
