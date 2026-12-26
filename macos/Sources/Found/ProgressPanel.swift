import AppKit
import CFound
import SwiftUI

/// Copies, moves and deletions under way: a card in the corner of the window
/// they were started from, there only as long as they are.
final class ProgressPanel {
    fileprivate final class Model: ObservableObject {
        struct Row: Identifiable {
            let id: ObjectIdentifier
            let job: Core.Job
            let title: String
            let start = Date()
            var detail = ""
            var fraction: Double?
            var remaining = ""
            var isDone = false
            var isCancelled = false
        }
        @Published var rows: [Row] = []

        func cancel(_ row: Row) {
            row.job.cancel()
            if let index = rows.firstIndex(where: { $0.id == row.id }) { rows[index].isCancelled = true }
        }
    }

    private let model = Model()
    private lazy var panel: NSPanel = {
        let host = NSHostingView(rootView: ProgressList(model: model))
        host.sizingOptions = [.intrinsicContentSize]
        let panel = NSPanel(
            contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.contentView = Style.floating(host, corner: 18)
        panel.title = L("Transfers")
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.isFloatingPanel = true
        panel.hidesOnDeactivate = false
        panel.animationBehavior = .none
        self.host = host
        return panel
    }()
    private weak var host: NSView?

    func show(_ job: Core.Job, title: String, state: FdProgress) {
        var row = model.rows.first { $0.id == ObjectIdentifier(job) }
            ?? Model.Row(id: ObjectIdentifier(job), job: job, title: title)
        row.detail = FileItem.shown(job.currentPath.fileName)
        if state.bytes_total > 0 {
            row.fraction = min(1, Double(state.bytes_done) / Double(state.bytes_total))
            row.detail = L("%1$@ of %2$@", Format.size(Int64(state.bytes_done)), Format.size(Int64(state.bytes_total)))
        } else if state.items_total > 1 {
            row.fraction = Double(state.items_done) / Double(state.items_total)
        }
        row.remaining = ProgressPanel.remaining(since: row.start, fraction: row.fraction)

        if let index = model.rows.firstIndex(where: { $0.id == row.id }) {
            model.rows[index] = row
        } else {
            model.rows.append(row)
        }
        // A window that closed took the card with it; bring it back elsewhere.
        if !panel.isVisible || panel.parent == nil { appear() } else { place() }
    }

    /// A tick for a moment, so that finishing looks different from giving up.
    func remove(_ job: Core.Job) {
        guard let index = model.rows.firstIndex(where: { $0.id == ObjectIdentifier(job) }) else { return }
        guard job.failures.isEmpty, !model.rows[index].isCancelled else { return drop(job) }
        model.rows[index].fraction = 1
        model.rows[index].isDone = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) { self.drop(job) }
    }

    private func drop(_ job: Core.Job) {
        guard model.rows.count > 1 || model.rows.first?.id != ObjectIdentifier(job) else {
            guard let card = panel.contentView else { return }
            return Motion.leave(card, to: CGVector(dx: 0, dy: -20)) { [self] in
                model.rows.removeAll { $0.id == ObjectIdentifier(job) }
                guard model.rows.isEmpty else { return place() }
                panel.parent?.removeChildWindow(panel)
                panel.orderOut(nil)
            }
        }
        model.rows.removeAll { $0.id == ObjectIdentifier(job) }
        place()
    }

    private func appear() {
        place()
        if let window = NSApp.mainWindow ?? NSApp.windows.first(where: { $0.windowController is BrowserWindowController }) {
            window.addChildWindow(panel, ordered: .above)
        }
        panel.orderFront(nil)
        if let card = panel.contentView { Motion.arrive(card, from: CGVector(dx: 0, dy: -20)) }
    }

    /// Above the bar of the window it belongs to, on the right.
    private func place() {
        guard let host else { return panel.setContentSize(NSSize(width: 300, height: 80)) }
        host.layoutSubtreeIfNeeded()
        let size = host.intrinsicContentSize
        let area = (panel.parent ?? NSApp.mainWindow)?.frame ?? NSScreen.main?.visibleFrame ?? .zero
        let frame = NSRect(x: area.maxX - size.width - 14, y: area.minY + 42, width: size.width, height: size.height)
        if panel.frame != frame { panel.setFrame(frame, display: true) }
    }

    private static let durations: DateComponentsFormatter = {
        let formatter = DateComponentsFormatter()
        formatter.unitsStyle = .short
        formatter.maximumUnitCount = 1
        return formatter
    }()

    /// Said only once there is enough behind it to go by.
    private static func remaining(since start: Date, fraction: Double?) -> String {
        let elapsed = -start.timeIntervalSinceNow
        guard let fraction, elapsed > 1.5, fraction > 0.02, fraction < 1,
              let text = durations.string(from: max(1, elapsed / fraction - elapsed)) else { return "" }
        return L("%@ left", text)
    }
}

private struct ProgressList: View {
    @ObservedObject var model: ProgressPanel.Model

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            ForEach(model.rows) { row in
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 5) {
                        Text(row.title).font(.system(size: 12, weight: .semibold)).lineLimit(1)
                        ProgressView(value: row.fraction).controlSize(.small)
                        HStack {
                            Text(row.detail).lineLimit(1).truncationMode(.middle)
                            Spacer(minLength: 8)
                            Text(row.remaining).fixedSize()
                        }
                        .font(.system(size: 11)).foregroundStyle(.secondary).monospacedDigit()
                    }
                    if row.isDone {
                        Image(systemName: "checkmark.circle.fill")
                            .foregroundStyle(.green).accessibilityLabel(L("Done"))
                    } else {
                        Button { model.cancel(row) } label: { Image(systemName: "xmark.circle.fill") }
                            .buttonStyle(.plain).foregroundStyle(.secondary)
                            .help(L("Cancel")).accessibilityLabel(L("Cancel"))
                    }
                }
                .font(.system(size: 16))
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 13)
        .frame(width: 300)
    }
}
