import AppKit

/// The file that is already here next to the one that wants its place: which is
/// newer and which is bigger is what the choice depends on.
enum ConflictView {
    static func compare(existing: String, incoming: String) -> NSView {
        let row = NSStackView(views: [side(L("Already here"), existing), side(L("Arriving"), incoming)])
        row.distribution = .fillEqually
        row.spacing = 12
        row.frame.size = NSSize(width: 260, height: row.fittingSize.height)
        return row
    }

    private static func side(_ title: String, _ path: String) -> NSView {
        let url = URL(fileURLWithPath: path)
        let values = try? url.resourceValues(forKeys: [.contentModificationDateKey, .fileSizeKey, .isDirectoryKey])
        let icon = NSImageView(image: NSWorkspace.shared.icon(forFile: path))
        icon.imageScaling = .scaleProportionallyUpOrDown
        icon.widthAnchor.constraint(equalToConstant: 48).isActive = true
        icon.heightAnchor.constraint(equalToConstant: 48).isActive = true
        icon.setAccessibilityElement(false)

        let isFolder = values?.isDirectory == true
        let facts = [
            values?.contentModificationDate.map(Format.date),
            isFolder ? L("Folder") : values?.fileSize.map { Format.size(Int64($0)) },
        ].compactMap { $0 }
        let column = NSStackView(
            views: [icon, label(title, .labelColor)] + facts.map { label($0, .secondaryLabelColor) })
        column.orientation = .vertical
        column.spacing = 2
        column.setCustomSpacing(6, after: icon)
        return column
    }

    private static func label(_ text: String, _ color: NSColor) -> NSTextField {
        let label = NSTextField(labelWithString: text)
        label.font = .systemFont(ofSize: 11, weight: color == .labelColor ? .semibold : .regular)
        label.textColor = color
        label.lineBreakMode = .byTruncatingTail
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return label
    }
}
