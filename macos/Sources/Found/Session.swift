import AppKit

/// Remembers the windows and tabs that are open, so the next launch can start
/// with them, and the tabs that were closed, so they can come back.
enum Session {
    private static let key = "openWindows"
    private static var pendingSave: DispatchWorkItem?
    /// While tabs are still coming back, what is open is not the whole story.
    private static var isRestoring = false

    // MARK: Saving

    /// Something about the windows changed. Saved a moment later and once for
    /// many changes, rather than only on quitting, so a crash loses nothing.
    static func changed() {
        guard pendingSave == nil, !isRestoring, Preferences.restoresTabs else { return }
        let save = DispatchWorkItem { save() }
        pendingSave = save
        DispatchQueue.main.asyncAfter(deadline: .now() + 1, execute: save)
    }

    static func save() {
        pendingSave?.cancel()
        pendingSave = nil
        guard Preferences.restoresTabs, !isRestoring else { return }
        UserDefaults.standard.set(try? JSONEncoder().encode(openWindows()), forKey: key)
    }

    static func forget() {
        pendingSave?.cancel()
        pendingSave = nil
        UserDefaults.standard.removeObject(forKey: key)
    }

    /// What is open now, the frontmost window first.
    private static func openWindows() -> [WindowState] {
        var groups: [[NSWindow]] = []
        for case let window? in BrowserWindowController.open.map(\.window)
        where !groups.contains(where: { $0.contains(window) }) {
            groups.append(window.tabGroup?.windows ?? [window])
        }
        let order = NSApp.orderedWindows
        func shown(_ tabs: [NSWindow]) -> NSWindow { tabs[0].tabGroup?.selectedWindow ?? tabs[0] }
        return groups
            .map { (tabs: $0, depth: order.firstIndex(of: shown($0)) ?? .max) }
            .sorted { $0.depth < $1.depth }
            .map { group in
                WindowState(
                    tabs: group.tabs.compactMap { ($0.windowController as? BrowserWindowController)?.state },
                    selected: group.tabs.firstIndex(of: shown(group.tabs)) ?? 0,
                    frame: shown(group.tabs).frameDescriptor)
            }
    }

    // MARK: Restoring

    private static func lastWindows() -> [WindowState] {
        guard Preferences.restoresTabs, let data = UserDefaults.standard.data(forKey: key),
              let windows = try? JSONDecoder().decode([WindowState].self, from: data) else { return [] }
        return windows.filter { !$0.tabs.isEmpty && $0.tabs.allSatisfy { !$0.panes.isEmpty } }
    }

    /// Bring back the windows of the last launch. Returns false if there are none.
    static func restore() -> Bool {
        let windows = lastWindows()
        guard !windows.isEmpty else { return false }
        isRestoring = true
        var waiting: [(tab: TabState, index: Int, window: NSWindow)] = []
        for state in windows.reversed() {
            let selected = min(max(state.selected, 0), state.tabs.count - 1)
            let shown = BrowserWindowController.show(state.tabs[selected], frame: state.frame)
            guard let window = shown.window else { continue }
            waiting += state.tabs.enumerated().filter { $0.offset != selected }.map { ($0.element, $0.offset, window) }
        }
        addTabs(waiting[...])
        return true
    }

    /// The other tabs come one at a time once the windows are on screen, and
    /// read their folders only when they are looked at: a launch with twenty
    /// tabs takes no longer than one with none.
    private static func addTabs(_ waiting: ArraySlice<(tab: TabState, index: Int, window: NSWindow)>) {
        DispatchQueue.main.async {
            guard let next = waiting.first else {
                isRestoring = false
                return changed()
            }
            if next.window.isVisible || next.window.isMiniaturized {
                BrowserWindowController.show(next.tab, asTabOf: next.window, at: next.index, inBackground: true)
            }
            addTabs(waiting.dropFirst())
        }
    }

    // MARK: Closed tabs

    /// The window that tabs closed one after another were in, or the one that
    /// took its place, so that they come back together.
    private final class Home {
        weak var group: NSWindowTabGroup?
        init(_ group: NSWindowTabGroup? = nil) { self.group = group }
    }

    private struct ClosedTab {
        let state: TabState
        let index: Int
        let frame: String
        let home: Home
    }

    private static var closed: [ClosedTab] = []
    private static let mostClosed = 30

    static var canReopenTab: Bool { !closed.isEmpty }

    static func tabWillClose(_ controller: BrowserWindowController) {
        guard let window = controller.window as? BrowserWindow else { return }
        let group = window.lastPlace.group
        let home = closed.last { group != nil && $0.home.group === group }?.home ?? Home(group)
        closed.append(ClosedTab(
            state: controller.state, index: window.lastPlace.index,
            frame: (group?.selectedWindow ?? window).frameDescriptor, home: home))
        if closed.count > mostClosed { closed.removeFirst() }
        changed()
    }

    /// A folder was opened instead of the last windows: they are not lost, but
    /// come back tab by tab like any other tab that was closed.
    static func setAsideLastWindows() {
        let tabs = lastWindows().flatMap { window in
            let home = Home()
            return window.tabs.enumerated().map {
                ClosedTab(state: $0.element, index: $0.offset, frame: window.frame, home: home)
            }
        }
        closed = tabs.prefix(mostClosed).reversed() + closed
    }

    static func reopenTab() {
        guard let tab = closed.popLast() else { return NSSound.beep() }
        if let sibling = tab.home.group?.selectedWindow {
            BrowserWindowController.show(tab.state, asTabOf: sibling, at: tab.index)
        } else {
            tab.home.group = BrowserWindowController.show(tab.state, frame: tab.frame).window?.tabGroup
        }
    }
}
