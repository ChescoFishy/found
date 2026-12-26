import AppKit

/// A file name that can be edited in place.
final class NameField: NSTextField, NSTextFieldDelegate {
    private var original = NSAttributedString()
    private var finish: ((String?) -> Void)?
    private var fullName = ""
    /// On a selected row of the pane with the keyboard.
    var isChosen = false
    /// Told when editing starts and ends, for cells that make room for it.
    var onEditing: (() -> Void)?

    convenience init() {
        self.init(labelWithString: "")
        lineBreakMode = .byTruncatingMiddle
        cell?.usesSingleLineMode = true
        // The whole name appears in place when there was no room for it.
        allowsExpansionToolTips = true
        delegate = self
    }

    var isCurrentlyEditing: Bool { finish != nil }

    /// Show a name that is not being edited right now.
    func show(_ name: String, of item: FileItem) {
        guard !isCurrentlyEditing else { return }
        let look = Style.look
        show(name, as: Style.fileName(
            name, font: item.isFolder ? look.folderFont : look.nameFont, alignment: .left,
            dimsExtension: !item.entry.isDirectory, isChosen: isChosen))
    }

    /// The same, for a cell that lays the name out itself and may shorten it.
    func show(_ name: String, as text: NSAttributedString) {
        fullName = name
        attributedStringValue = text
    }

    /// VoiceOver reads all of the name, however much of it fits.
    override func accessibilityValue() -> String? {
        isCurrentlyEditing ? super.accessibilityValue() : fullName
    }

    /// Calls `finish` with the new name, or nil if it was cancelled.
    func edit(name: String, finish: @escaping (String?) -> Void) {
        original = attributedStringValue
        self.finish = finish
        stringValue = name
        isEditable = true
        isSelectable = true
        drawsBackground = true
        backgroundColor = .textBackgroundColor
        textColor = .textColor
        onEditing?()
        window?.makeFirstResponder(self)
        // Typing should replace the name but keep the extension.
        let stem = (name as NSString).deletingPathExtension
        currentEditor()?.selectedRange = NSRange(location: 0, length: (stem as NSString).length)
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard selector == #selector(cancelOperation(_:)) else { return false }
        end(nil)
        return true
    }

    func controlTextDidEndEditing(_ notification: Notification) { end(stringValue) }

    private func end(_ name: String?) {
        guard let finish else { return }
        self.finish = nil
        abortEditing()
        isEditable = false
        isSelectable = false
        drawsBackground = false
        attributedStringValue = original
        onEditing?()
        finish(name)
    }
}

/// Icon, name, Finder tag dots and optional chevron, used in list rows and columns.
final class FileCell: NSTableCellView, FileFace, InkFollower {
    static let identifier = NSUserInterfaceItemIdentifier("FileCell")
    let nameField = NameField()
    let tagDots = TagDotsView()
    private let icon = NSImageView()
    private let chevron = NSImageView()
    /// Made once: a column that opens needs one for every row at the same time.
    private static let chevronImage = NSImage(systemSymbolName: "chevron.right", accessibilityDescription: nil)?
        .withSymbolConfiguration(.init(pointSize: 9, weight: .semibold))
    private var currentPath = ""
    private weak var currentItem: FileItem?
    private var iconSides: [NSLayoutConstraint] = []
    private var styled = 0

    init(showsChevron: Bool) {
        super.init(frame: .zero)
        identifier = FileCell.identifier
        if showsChevron {
            chevron.image = FileCell.chevronImage
        }
        let stack = NSStackView(views: [icon, nameField, tagDots] + (showsChevron ? [chevron] : []))
        stack.spacing = 7
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        textField = nameField
        imageView = icon
        nameField.setContentHuggingPriority(.defaultLow - 1, for: .horizontal)
        nameField.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        iconSides = [icon.widthAnchor.constraint(equalToConstant: 20), icon.heightAnchor.constraint(equalToConstant: 20)]
        NSLayoutConstraint.activate(iconSides + [
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 2),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -4),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        NotificationCenter.default.addObserver(
            self, selector: #selector(tagsDidChange(_:)), name: FinderTags.didChange, object: nil)
    }

    required init?(coder: NSCoder) { fatalError() }

    deinit {
        NotificationCenter.default.removeObserver(self)
    }

    var isChosen = false {
        didSet {
            guard isChosen != oldValue else { return }
            nameField.isChosen = isChosen
            chevron.contentTintColor = isChosen ? Style.look.selectionInkSoft : Style.look.inkFaint
            if let currentItem { nameField.show(currentItem.displayName, of: currentItem) }
        }
    }

    private func restyle() {
        styled = Style.look.version
        currentItem = nil
        isChosen = false
        nameField.font = Style.look.nameFont
        chevron.contentTintColor = Style.look.inkFaint
        iconSides.forEach { $0.constant = Style.look.theme.list.iconSize }
    }

    func show(_ item: FileItem) {
        if styled != Style.look.version { restyle() }
        let path = item.path
        currentPath = path
        currentItem = item
        icon.image = item.icon
        nameField.show(item.displayName, of: item)
        showFading(of: item)
        chevron.alphaValue = item.isFolder ? 1 : 0

        if let readyTags = FinderTags.shared.cached(for: item) {
            tagDots.show(readyTags)
        } else {
            tagDots.show([])
            FinderTags.shared.load(for: item) { [weak self] tags in
                guard let self, self.currentPath == path else { return }
                self.tagDots.show(tags)
            }
        }

        if item.cachedIcon == nil {
            MetadataCache.shared.loadIcon(for: item) { [weak self] image in
                guard let self, self.currentPath == path else { return }
                self.icon.image = image
            }
        }
        if !item.displayNameResolved {
            MetadataCache.shared.loadDisplayName(for: item) { [weak self] localized in
                guard let self, self.currentPath == path else { return }
                self.nameField.show(localized, of: item)
            }
        }
    }

    var iconView: NSView { icon }
    var iconImage: NSImage? { icon.image }

    func showFading(of item: FileItem) {
        let alpha = item.isFaded ? Style.faded : 1
        guard icon.alphaValue != alpha else { return }
        icon.alphaValue = alpha
        nameField.alphaValue = alpha
    }

    @objc private func tagsDidChange(_ notification: Notification) {
        guard let paths = notification.userInfo?[FinderTags.pathsUserInfoKey] as? Set<String>,
              paths.contains(currentPath), let item = currentItem else { return }
        if let updated = (notification.userInfo?["tags"] as? [String: [FinderTag]])?[currentPath] {
            item.loadedTags = updated
            tagDots.show(updated)
        } else {
            item.loadedTags = nil
            let path = currentPath
            FinderTags.shared.load(for: item) { [weak self] tags in
                guard let self, self.currentPath == path else { return }
                self.tagDots.show(tags)
            }
        }
    }
}
