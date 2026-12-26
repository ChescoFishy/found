import AppKit

/// The path as text: to type, to paste, or to complete with Tab. Takes the
/// place of the steps in the bar until you go somewhere or leave it.
final class PathEditor: NSView, NSTextFieldDelegate {
    var onGo: ((PathText.Place) -> Void)?
    /// `hadFocus` tells whether the keyboard needs a new place to be.
    var onEnd: ((_ hadFocus: Bool) -> Void)?

    private let folder: String
    private let field = NSTextField()
    private let problem = NSTextField(labelWithString: L("Not found"))
    private let completion = PathCompletion()
    private var isOver = false

    init(folder: String) {
        self.folder = folder
        super.init(frame: .zero)
        field.stringValue = (folder as NSString).abbreviatingWithTildeInPath
        field.controlSize = .small
        field.font = .systemFont(ofSize: 11)
        field.placeholderString = L("Type or paste a path")
        field.setAccessibilityLabel(L("Path"))
        field.toolTip = L("Press Tab to complete the path.")
        field.cell?.usesSingleLineMode = true
        field.cell?.isScrollable = true
        field.delegate = self
        field.setContentHuggingPriority(.defaultLow - 1, for: .horizontal)
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        if #available(macOS 15, *) { field.suggestionsDelegate = self }

        problem.font = .systemFont(ofSize: 11)
        problem.textColor = .systemRed
        problem.isHidden = true
        dress()

        let paste = button(L("Paste and Go"), #selector(pasteAndGo))
        paste.isHidden = NSPasteboard.general.types?.contains(.string) != true
        let go = button(L("Go"), #selector(go))

        let stack = NSStackView(views: [field, problem, paste, go])
        stack.spacing = 6
        stack.distribution = .fill
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        // The end gives way for the moment before the editor has its size.
        let trailing = stack.trailingAnchor.constraint(equalTo: trailingAnchor)
        trailing.priority = .defaultHigh
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor), trailing,
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError() }

    private func button(_ title: String, _ action: Selector) -> NSButton {
        let button = NSButton(title: title, target: self, action: action)
        button.controlSize = .small
        button.font = .systemFont(ofSize: 11)
        // A click must not take the keyboard from the field: that would end it.
        button.refusesFirstResponder = true
        return button
    }

    /// The theme's type and colors; the buttons are the system's.
    func dress() {
        let look = Style.look
        let font = look.isSystem ? NSFont.systemFont(ofSize: 11) : look.barFont
        (field.font, problem.font) = (font, font)
        field.textColor = look.isSystem ? .controlTextColor : look.ink
        field.backgroundColor = look.isSystem ? .textBackgroundColor : look.panel
        // Plain red is too pale for small letters on a colored strip.
        problem.textColor = look.isSystem ? .systemRed : look.legible(.systemRed, on: look.bar ?? look.panel, toward: look.ink, ratio: 4.5)
    }

    /// Everything is selected, so that pasting or typing replaces it.
    func begin() {
        layoutSubtreeIfNeeded()
        field.selectText(nil)
    }

    private func end() {
        guard !isOver else { return }
        isOver = true
        onEnd?(field.currentEditor() != nil)
    }

    // MARK: Going

    @objc private func pasteAndGo() {
        guard let text = Clipboard.text else { return }
        field.stringValue = text.split(whereSeparator: \.isNewline).first.map(String.init) ?? ""
        go()
    }

    @objc private func go() {
        let text = field.stringValue
        let folder = folder
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let place = PathText.place(in: text, from: folder)
            DispatchQueue.main.async {
                guard let self, !self.isOver, self.field.stringValue == text else { return }
                guard let place else { return self.showProblem() }
                self.end()
                self.onGo?(place)
            }
        }
    }

    private func showProblem() {
        problem.isHidden = false
        NSSound.beep()
        NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested, userInfo: [
            .announcement: problem.stringValue, .priority: NSAccessibilityPriorityLevel.high.rawValue,
        ])
    }

    // MARK: Typing

    func controlTextDidChange(_ notification: Notification) { problem.isHidden = true }

    /// Also sent when the field changes size, and then editing goes right on.
    func controlTextDidEndEditing(_ notification: Notification) {
        DispatchQueue.main.async { [weak self] in
            if self?.field.currentEditor() == nil { self?.end() }
        }
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(insertNewline(_:)): go()
        case #selector(cancelOperation(_:)): end()
        case #selector(insertTab(_:)): complete()
        default: return false
        }
        return true
    }

    /// As in a shell: as far as all the options agree.
    private func complete() {
        let text = field.stringValue
        completion.options(for: text, from: folder) { [weak self] options in
            guard let self, self.field.stringValue == text else { return }
            guard let first = options.first else { return NSSound.beep() }
            let common = options.dropFirst().reduce(first.text) {
                $0.commonPrefix(with: $1.text, options: [.caseInsensitive, .diacriticInsensitive])
            }
            self.show(common)
        }
    }

    private func show(_ text: String) {
        field.stringValue = text
        problem.isHidden = true
        field.currentEditor()?.selectedRange = NSRange(location: (text as NSString).length, length: 0)
    }
}

@available(macOS 15, *)
extension PathEditor: NSTextSuggestionsDelegate {
    typealias SuggestionItemType = String

    func textField(_ textField: NSTextField, provideUpdatedSuggestions respond: @escaping (ItemResponse) -> Void) {
        completion.options(for: textField.stringValue, from: folder) { options in
            var response = ItemResponse(items: options.prefix(8).map { option in
                var item = Item(representedValue: option.text, title: FileItem.shown(option.name))
                item.image = NSImage(systemSymbolName: "folder", accessibilityDescription: nil)
                return item
            })
            response.phase = .final
            respond(response)
        }
    }

    func textField(_ textField: NSTextField, didSelect item: Item) { show(item.representedValue) }
}
