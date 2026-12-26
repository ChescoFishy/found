import AppKit

/// Sheet for renaming multiple selected items at once: Replace Text, Add Text,
/// or Number in Sequence, with live preview and conflict detection in the Rust core.
final class BatchRenameController: NSWindowController, NSTableViewDataSource, NSTableViewDelegate,
    NSTextFieldDelegate
{
    private let items: [(path: String, isDirectory: Bool)]
    private var plan: [Core.PlannedRename] = []
    private var onApply: ([(from: String, to: String)]) -> Void

    let modes = NSSegmentedControl(
        labels: [L("Replace Text"), L("Add Text"), L("Format")], trackingMode: .selectOne, target: nil, action: nil)
    let previewTable = NSTableView()
    let statusLabel = NSTextField(labelWithString: "")
    let renameButton = NSButton(title: L("Rename"), target: nil, action: nil)
    let cancelButton = NSButton(title: L("Cancel"), target: nil, action: nil)

    // Mode 0: Replace Text
    private let replaceControls = NSView()
    private let findField = NSTextField()
    private let replaceField = NSTextField()
    private let caseCheck = NSButton(checkboxWithTitle: L("Match case"), target: nil, action: nil)

    // Mode 1: Add Text
    private let addControls = NSView()
    private let addField = NSTextField()
    private let addPosition = NSPopUpButton()

    // Mode 2: Format (Number in sequence)
    private let formatControls = NSView()
    private let baseNameField = NSTextField()
    private let startNumberField = NSTextField()
    private let paddingPopup = NSPopUpButton()
    private let formatPosition = NSPopUpButton()

    init(items: [FileItem], onApply: @escaping ([(from: String, to: String)]) -> Void) {
        self.items = items.map { ($0.path, $0.entry.isDirectory) }
        self.onApply = onApply
        let sheet = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 560, height: 420),
            styleMask: [.titled, .closable, .resizable],
            backing: .buffered, defer: false)
        sheet.title = L("Rename %d Items", items.count)
        sheet.minSize = NSSize(width: 480, height: 340)
        sheet.isReleasedWhenClosed = false
        super.init(window: sheet)
        buildUI()
        refreshPlan()
    }

    required init?(coder: NSCoder) { fatalError() }

    func beginSheet(for parent: NSWindow, onDismiss: (() -> Void)? = nil) {
        guard let sheet = window else { return }
        parent.beginSheet(sheet) { _ in onDismiss?() }
        sheet.makeFirstResponder(findField)
    }

    private func buildUI() {
        guard let content = window?.contentView else { return }

        modes.selectedSegment = 0
        modes.target = self
        modes.action = #selector(modeChanged)

        // Replace Text controls
        findField.placeholderString = L("Find")
        findField.delegate = self
        replaceField.placeholderString = L("Replace with")
        replaceField.delegate = self
        caseCheck.target = self
        caseCheck.action = #selector(optionChanged)

        let findRow = labeledRow(L("Find:"), findField)
        let replaceRow = labeledRow(L("Replace with:"), replaceField)
        let replaceStack = NSStackView(views: [findRow, replaceRow, labeledRow("", caseCheck)])
        replaceStack.orientation = .vertical
        replaceStack.alignment = .leading
        replaceStack.spacing = 8
        embed(replaceStack, in: replaceControls)

        // Add Text controls
        addField.placeholderString = L("Text to add")
        addField.delegate = self
        addPosition.addItems(withTitles: [L("After Name"), L("Before Name")])
        addPosition.target = self
        addPosition.action = #selector(optionChanged)

        let addStack = NSStackView(views: [
            labeledRow(L("Text:"), addField),
            labeledRow(L("Position:"), addPosition),
        ])
        addStack.orientation = .vertical
        addStack.alignment = .leading
        addStack.spacing = 8
        embed(addStack, in: addControls)

        // Format (Number in sequence) controls
        baseNameField.placeholderString = L("Custom Name")
        baseNameField.delegate = self
        startNumberField.stringValue = "1"
        startNumberField.delegate = self
        paddingPopup.addItems(withTitles: ["1 (1, 2, 3)", "2 (01, 02, 03)", "3 (001, 002, 003)", "4 (0001, 0002)"])
        paddingPopup.target = self
        paddingPopup.action = #selector(optionChanged)
        formatPosition.addItems(withTitles: [L("After Name"), L("Before Name")])
        formatPosition.target = self
        formatPosition.action = #selector(optionChanged)

        let numRow = NSStackView(views: [
            labeledRow(L("Start numbers at:"), startNumberField, fieldWidth: 70),
            labeledRow(L("Digits:"), paddingPopup, fieldWidth: 130),
        ])
        numRow.spacing = 16
        let formatStack = NSStackView(views: [
            labeledRow(L("Base Name:"), baseNameField),
            numRow,
            labeledRow(L("Position:"), formatPosition),
        ])
        formatStack.orientation = .vertical
        formatStack.alignment = .leading
        formatStack.spacing = 8
        embed(formatStack, in: formatControls)

        // A stack closes up around the controls on show; each mode has its own height.
        let controlsHolder = NSStackView(views: [replaceControls, addControls, formatControls])
        controlsHolder.orientation = .vertical
        controlsHolder.alignment = .leading
        addControls.isHidden = true
        formatControls.isHidden = true

        // Live preview table
        let oldCol = NSTableColumn(identifier: .init("old"))
        oldCol.title = L("Current Name")
        oldCol.width = 220
        let newCol = NSTableColumn(identifier: .init("new"))
        newCol.title = L("New Name")
        newCol.width = 280
        previewTable.addTableColumn(oldCol)
        previewTable.addTableColumn(newCol)
        previewTable.style = .fullWidth
        previewTable.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        previewTable.allowsColumnSelection = false
        previewTable.allowsEmptySelection = true
        previewTable.rowHeight = Style.rowHeight
        previewTable.dataSource = self
        previewTable.delegate = self

        let scroll = NSScrollView()
        scroll.documentView = previewTable
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.borderType = .lineBorder

        statusLabel.font = .systemFont(ofSize: 12)
        statusLabel.textColor = .secondaryLabelColor
        statusLabel.lineBreakMode = .byTruncatingTail

        cancelButton.keyEquivalent = "\u{1b}"
        cancelButton.target = self
        cancelButton.action = #selector(cancel)

        renameButton.keyEquivalent = "\r"
        renameButton.bezelStyle = .rounded
        renameButton.target = self
        renameButton.action = #selector(confirm)

        let footer = NSStackView(views: [statusLabel, NSView(), cancelButton, renameButton])
        footer.spacing = 8
        footer.alignment = .centerY
        statusLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        for view in [modes, controlsHolder, scroll, footer] {
            view.translatesAutoresizingMaskIntoConstraints = false
            content.addSubview(view)
        }
        NSLayoutConstraint.activate([
            modes.topAnchor.constraint(equalTo: content.topAnchor, constant: 16),
            modes.centerXAnchor.constraint(equalTo: content.centerXAnchor),

            controlsHolder.topAnchor.constraint(equalTo: modes.bottomAnchor, constant: 14),
            controlsHolder.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 16),
            controlsHolder.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -16),

            scroll.topAnchor.constraint(equalTo: controlsHolder.bottomAnchor, constant: 12),
            scroll.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 16),
            scroll.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -16),
            scroll.bottomAnchor.constraint(equalTo: footer.topAnchor, constant: -12),
            scroll.heightAnchor.constraint(greaterThanOrEqualToConstant: 150),

            footer.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 16),
            footer.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -16),
            footer.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -14),
        ])
    }

    private func labeledRow(_ title: String, _ control: NSView, fieldWidth: CGFloat? = nil) -> NSView {
        let label = NSTextField(labelWithString: title)
        label.alignment = .right
        label.font = .systemFont(ofSize: 12)
        label.widthAnchor.constraint(greaterThanOrEqualToConstant: 110).isActive = true
        if let fieldWidth {
            control.widthAnchor.constraint(equalToConstant: fieldWidth).isActive = true
        } else {
            control.widthAnchor.constraint(greaterThanOrEqualToConstant: 240).isActive = true
        }
        let stack = NSStackView(views: [label, control])
        stack.spacing = 8
        stack.alignment = .centerY
        return stack
    }

    private func embed(_ child: NSView, in container: NSView) {
        child.translatesAutoresizingMaskIntoConstraints = false
        container.addSubview(child)
        NSLayoutConstraint.activate([
            child.topAnchor.constraint(equalTo: container.topAnchor),
            child.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            child.trailingAnchor.constraint(equalTo: container.trailingAnchor),
            child.bottomAnchor.constraint(equalTo: container.bottomAnchor),
        ])
    }

    private func currentMode() -> Core.BatchRenameMode {
        switch modes.selectedSegment {
        case 1:
            return .add(text: addField.stringValue, afterName: addPosition.indexOfSelectedItem == 0)
        case 2:
            let start = Int64(startNumberField.stringValue.trimmingCharacters(in: .whitespaces)) ?? 1
            let pad = UInt32(paddingPopup.indexOfSelectedItem + 1)
            return .format(
                baseName: baseNameField.stringValue, startNumber: start,
                padding: pad, afterName: formatPosition.indexOfSelectedItem == 0)
        default:
            return .replace(
                find: findField.stringValue, replace: replaceField.stringValue,
                caseSensitive: caseCheck.state == .on)
        }
    }

    private func refreshPlan() {
        plan = Core.planBatchRename(items: items, mode: currentMode())
        previewTable.reloadData()

        let conflicts = plan.filter { $0.conflict != .none }
        let changing = plan.filter { !$0.unchanged && $0.conflict == .none }

        if !conflicts.isEmpty {
            statusLabel.textColor = .systemRed
            statusLabel.stringValue = conflicts.count == 1
                ? L("1 name conflict must be resolved before renaming.")
                : L("%d name conflicts must be resolved before renaming.", conflicts.count)
            renameButton.isEnabled = false
        } else if changing.isEmpty {
            statusLabel.textColor = .secondaryLabelColor
            statusLabel.stringValue = L("No items will change.")
            renameButton.isEnabled = false
        } else {
            statusLabel.textColor = .secondaryLabelColor
            statusLabel.stringValue = changing.count == 1
                ? L("1 item will be renamed.")
                : L("%d items will be renamed.", changing.count)
            renameButton.isEnabled = true
        }
    }

    @objc private func modeChanged() {
        let idx = modes.selectedSegment
        replaceControls.isHidden = idx != 0
        addControls.isHidden = idx != 1
        formatControls.isHidden = idx != 2
        switch idx {
        case 1: window?.makeFirstResponder(addField)
        case 2: window?.makeFirstResponder(baseNameField)
        default: window?.makeFirstResponder(findField)
        }
        refreshPlan()
    }

    @objc private func optionChanged() { refreshPlan() }
    func controlTextDidChange(_ obj: Notification) { refreshPlan() }

    @objc private func cancel() {
        guard let sheet = window else { return }
        sheet.sheetParent?.endSheet(sheet, returnCode: .cancel)
    }

    @objc private func confirm() {
        guard renameButton.isEnabled, let sheet = window else { return }
        let pairs = plan.filter { !$0.unchanged && $0.conflict == .none }.map { ($0.from, $0.to) }
        sheet.sheetParent?.endSheet(sheet, returnCode: .OK)
        onApply(pairs)
    }

    // MARK: Preview Table

    func numberOfRows(in tableView: NSTableView) -> Int { plan.count }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard let colId = tableColumn?.identifier else { return nil }
        let entry = plan[row]
        let cell = tableView.makeView(withIdentifier: colId, owner: nil) as? NSTableCellView ?? {
            let c = NSTableCellView()
            c.identifier = colId
            let label = NSTextField(labelWithString: "")
            label.lineBreakMode = .byTruncatingMiddle
            label.font = .systemFont(ofSize: 12)
            label.translatesAutoresizingMaskIntoConstraints = false
            c.addSubview(label)
            c.textField = label
            NSLayoutConstraint.activate([
                label.leadingAnchor.constraint(equalTo: c.leadingAnchor, constant: 4),
                label.trailingAnchor.constraint(equalTo: c.trailingAnchor, constant: -4),
                label.centerYAnchor.constraint(equalTo: c.centerYAnchor),
            ])
            return c
        }()

        if colId.rawValue == "old" {
            cell.textField?.stringValue = FileItem.shown(entry.from.fileName)
            cell.textField?.textColor = .secondaryLabelColor
        } else {
            let shown = FileItem.shown(entry.newName)
            switch entry.conflict {
            case .none:
                cell.textField?.stringValue = shown
                cell.textField?.textColor = entry.unchanged ? .tertiaryLabelColor : .labelColor
            case .invalidName:
                cell.textField?.stringValue = "\(shown) — \(L("Invalid name"))"
                cell.textField?.textColor = .systemRed
            case .duplicateTarget:
                cell.textField?.stringValue = "\(shown) — \(L("Duplicate name"))"
                cell.textField?.textColor = .systemRed
            case .alreadyExists:
                cell.textField?.stringValue = "\(shown) — \(L("Already exists"))"
                cell.textField?.textColor = .systemRed
            }
        }
        return cell
    }
}
