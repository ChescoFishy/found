import AppKit

Perf.startIfEnabled()
let delegate = AppDelegate()
NSApplication.shared.delegate = delegate
NSApplication.shared.run()
