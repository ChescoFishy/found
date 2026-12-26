import AppKit

Perf.startIfEnabled()
// `Session` brings windows back. Without this, macOS would first ask after a
// force quit whether to reopen windows that it knows nothing about.
UserDefaults.standard.register(defaults: ["ApplePersistenceIgnoreState": true])
let delegate = AppDelegate()
NSApplication.shared.delegate = delegate
NSApplication.shared.run()
