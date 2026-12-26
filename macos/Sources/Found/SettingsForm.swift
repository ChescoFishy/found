import AppKit

/// Rows of labeled controls. Each control is told once how to read and how to
/// change its setting; from then on it shows what is true, whoever changes it.
final class SettingsForm: NSGridView {
    private final class Action: NSObject {
        let run: () -> Void
        init(_ run: @escaping () -> Void) { self.run = run }
        @objc func fire(_ sender: Any?) { run() }
    }

    private var actions: [Action] = []
    private var refreshers: [() -> Void] = []
    private var space: CGFloat = 0
    /// After a refresh, for a window or popover that has to fit around this.
    var onRefresh: (() -> Void)?

    init() {
        super.init(frame: .zero)
        rowSpacing = 8
        columnSpacing = 8
        rowAlignment = .firstBaseline
        translatesAutoresizingMaskIntoConstraints = false
        for change in [Preferences.changed, ViewSettings.changed, SidebarStore.changed] {
            NotificationCenter.default.addObserver(self, selector: #selector(refresh), name: change, object: nil)
        }
    }

    required init?(coder: NSCoder) { fatalError() }

    @objc func refresh() {
        refreshers.forEach { $0() }
        onRefresh?()
    }

    // MARK: Rows

    /// Choices in a menu. They may differ every time, as with recent folders.
    func popUp<Value: Equatable>(
        _ label: String, _ options: @escaping () -> [(title: String, value: Value)],
        get: @escaping () -> Value, set: @escaping (Value) -> Void
    ) {
        let popUp = NSPopUpButton()
        connect(popUp) { [unowned popUp] in
            let options = options()
            if options.indices.contains(popUp.indexOfSelectedItem) { set(options[popUp.indexOfSelectedItem].value) }
        } refresh: { [unowned popUp] in
            let options = options()
            if popUp.itemTitles != options.map(\.title) {
                popUp.removeAllItems()
                // Unlike `addItems`, this keeps two options with the same title.
                options.forEach { popUp.menu?.addItem(withTitle: $0.title, action: nil, keyEquivalent: "") }
            }
            popUp.selectItem(at: options.firstIndex { $0.value == get() } ?? -1)
        }
        add(label, popUp)
    }

    func checkbox(_ title: String, label: String = "", get: @escaping () -> Bool, set: @escaping (Bool) -> Void) {
        let box = NSButton(checkboxWithTitle: title, target: nil, action: nil)
        connect(box) { [unowned box] in set(box.state == .on) } refresh: { [unowned box] in box.state = get() ? .on : .off }
        add(label, box)
    }

    /// Choices as symbols next to each other.
    func symbols<Value: Equatable>(
        _ label: String, _ options: [(title: String, symbol: String, value: Value)],
        get: @escaping () -> Value, set: @escaping (Value) -> Void
    ) {
        let control = NSSegmentedControl(
            images: options.map { NSImage(systemSymbolName: $0.symbol, accessibilityDescription: $0.title)! },
            trackingMode: .selectOne, target: nil, action: nil)
        for (index, option) in options.enumerated() { control.setToolTip(option.title, forSegment: index) }
        connect(control) { [unowned control] in
            if options.indices.contains(control.selectedSegment) { set(options[control.selectedSegment].value) }
        } refresh: { [unowned control] in
            control.selectedSegment = options.firstIndex { $0.value == get() } ?? -1
        }
        // Segments have no text whose baseline the label could stand on.
        add(label, control).rowAlignment = .none
        cell(for: control)?.row?.yPlacement = .center
    }

    func slider(
        _ label: String, _ range: ClosedRange<CGFloat>, get: @escaping () -> CGFloat, set: @escaping (CGFloat) -> Void
    ) {
        let slider = NSSlider(value: get(), minValue: range.lowerBound, maxValue: range.upperBound, target: nil, action: nil)
        slider.controlSize = .small
        slider.widthAnchor.constraint(equalToConstant: 160).isActive = true
        connect(slider) { [unowned slider] in set(slider.doubleValue.rounded()) } refresh: { [unowned slider] in
            if slider.doubleValue.rounded() != get() { slider.doubleValue = get() }
        }
        add(label, slider).rowAlignment = .none
        cell(for: slider)?.row?.yPlacement = .center
    }

    /// What is the case, and a button to change it. The row is there only while
    /// there is something to say.
    func status(_ label: String, _ text: @escaping () -> String?, button title: String, action: @escaping () -> Void) {
        let words = NSTextField(labelWithString: "")
        let button = NSButton(title: title, target: nil, action: nil)
        button.controlSize = .small
        let line = NSStackView(views: [words, button])
        line.alignment = .firstBaseline
        let row = add(label, line)
        connect(button, action: action) { [unowned row, unowned words] in
            let text = text()
            words.stringValue = text ?? ""
            row.isHidden = text == nil
        }
        refreshers.last?()
    }

    /// A button for what has a window of its own.
    func button(_ title: String, label: String = "", action: @escaping (NSWindow) -> Void) {
        let button = NSButton(title: title, target: nil, action: nil)
        connect(button) { [unowned button] in button.window.map(action) } refresh: {}
        add(label, button)
    }

    /// An explanation of the row above.
    func note(_ text: String, width: CGFloat = 330) {
        let words = NSTextField(wrappingLabelWithString: text)
        words.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        words.textColor = .secondaryLabelColor
        words.isSelectable = false
        words.preferredMaxLayoutWidth = width
        add("", words).topPadding -= 4
    }

    /// Set what follows apart. Belongs to the next row, as the last may be hidden.
    func gap() { space = 12 }

    /// Something that needs the whole width and no label.
    func wide(_ view: NSView) {
        let row = addRow(with: [view, NSGridCell.emptyContentView])
        row.mergeCells(in: NSRange(location: 0, length: 2))
        row.cell(at: 0).xPlacement = .center
        row.rowAlignment = .none
        row.topPadding = space
        space = 0
    }

    // MARK: Plumbing

    private func connect(_ control: NSControl, action: @escaping () -> Void, refresh: @escaping () -> Void) {
        let action = Action(action)
        actions.append(action)
        control.target = action
        control.action = #selector(Action.fire)
        refreshers.append(refresh)
    }

    @discardableResult
    private func add(_ label: String, _ control: NSView) -> NSGridRow {
        let title = NSTextField(labelWithString: label)
        if !label.isEmpty { control.setAccessibilityTitleUIElement(title) }
        let row = addRow(with: [title, control])
        column(at: 0).xPlacement = .trailing
        row.topPadding = space
        space = 0
        refreshers.last?()
        return row
    }
}
