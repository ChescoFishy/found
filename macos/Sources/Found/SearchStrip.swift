import AppKit

/// A search field below the toolbar, for windows whose toolbar has none:
/// ⌘F has to work whatever the user took out of the toolbar.
final class SearchStrip: NSTitlebarAccessoryViewController {
    let field = NSSearchField()

    init(placeholder: String, toolTip: String, delegate: NSSearchFieldDelegate) {
        super.init(nibName: nil, bundle: nil)
        layoutAttribute = .bottom
        field.placeholderString = placeholder
        field.toolTip = toolTip
        field.delegate = delegate
    }

    required init?(coder: NSCoder) { fatalError() }

    override func loadView() {
        view = NSView(frame: NSRect(x: 0, y: 0, width: 400, height: 38))
        field.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(field)
        // The strip runs under the sidebar too; the field stays with the files.
        let leading = field.leadingAnchor.constraint(greaterThanOrEqualTo: view.leadingAnchor, constant: 10)
        let width = field.widthAnchor.constraint(equalToConstant: 320)
        width.priority = .defaultHigh
        NSLayoutConstraint.activate([
            leading, width,
            field.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -10),
            field.centerYAnchor.constraint(equalTo: view.centerYAnchor),
        ])
    }
}
