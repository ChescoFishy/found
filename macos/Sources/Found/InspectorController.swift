import AppKit
import QuickLookThumbnailing
import SwiftUI

/// The panel on the right: a preview and the facts about what is selected.
/// Defers mounting SwiftUI until the user actually opens the inspector so
/// window launch never pays SwiftUI startup cost while collapsed.
final class InspectorController: NSViewController {
    private let model = InspectorModel()
    private var hosted: NSHostingController<InspectorView>?

    override func loadView() {
        view = surface
        dress()
        NotificationCenter.default.addObserver(self, selector: #selector(restyle), name: Style.changed, object: nil)
    }

    private let surface = Surface()
    private func dress() { surface.fill = Style.look.isSystem ? nil : Style.look.window }

    @objc private func restyle() {
        dress()
        model.objectWillChange.send()
    }

    /// Nothing is read, measured or hosted in SwiftUI while the panel is closed.
    var isOpen = false {
        didSet {
            guard isOpen != oldValue else { return }
            if isOpen { mountIfNeeded() }
            model.show(isOpen ? latest : [])
        }
    }
    private var latest: [FileItem] = []

    func show(_ items: [FileItem]) {
        latest = items
        if isOpen { model.show(items) }
    }

    private func mountIfNeeded() {
        guard hosted == nil else { return }
        let host = NSHostingController(rootView: InspectorView(model: model))
        addChild(host)
        host.view.frame = view.bounds
        host.view.autoresizingMask = [.width, .height]
        view.addSubview(host.view)
        hosted = host
    }
}

final class InspectorModel: ObservableObject {
    struct Fact: Identifiable {
        let id: String
        let value: String
    }

    @Published var title = ""
    @Published var images: [NSImage] = []
    /// A preview of what is inside, rather than an icon.
    @Published var isPage = false
    @Published var facts: [Fact] = []
    @Published var tags: [FinderTag] = []
    @Published var size = ""
    @Published private var kind = ""
    /// What it is and how big, in one line under the name.
    var summary: String { [kind, size].filter { !$0.isEmpty }.joined(separator: " · ") }
    private var measuring: Core.Job?
    private var shownFingerprint = ""
    private var shownPath = ""

    init() {
        NotificationCenter.default.addObserver(
            self, selector: #selector(tagsDidChange(_:)), name: FinderTags.didChange, object: nil)
    }

    deinit { NotificationCenter.default.removeObserver(self) }

    @objc private func tagsDidChange(_ notification: Notification) {
        guard !shownPath.isEmpty,
              let paths = notification.userInfo?[FinderTags.pathsUserInfoKey] as? Set<String>,
              paths.contains(shownPath) else { return }
        if let updated = (notification.userInfo?["tags"] as? [String: [FinderTag]])?[shownPath] {
            tags = updated
        } else {
            let path = shownPath
            DispatchQueue.global(qos: .utility).async { [weak self] in
                let loaded = FinderTags.readSync(at: path)
                DispatchQueue.main.async {
                    if self?.shownPath == path { self?.tags = loaded }
                }
            }
        }
    }

    private static func fingerprint(_ items: [FileItem]) -> String {
        guard !items.isEmpty else { return "" }
        if items.count == 1 {
            return "1|\(items[0].path)|\(items[0].entry.modified.timeIntervalSince1970)"
        }
        let first = items[0]
        let last = items[items.count - 1]
        return "\(items.count)|\(first.path)|\(last.path)|\(first.entry.modified.timeIntervalSince1970)"
    }

    func show(_ items: [FileItem]) {
        let key = InspectorModel.fingerprint(items)
        guard key != shownFingerprint else { return }
        shownFingerprint = key
        measuring = nil
        images = items.prefix(3).map(\.icon)
        isPage = false
        kind = ""
        facts = []
        tags = []
        size = ""
        shownPath = items.count == 1 ? items[0].path : ""
        guard !items.isEmpty else { return title = "" }
        measure(items)
        guard items.count == 1 else { return title = L("%d items", items.count) }

        let item = items[0]
        title = item.displayName
        if let readyTags = FinderTags.shared.cached(for: item) {
            tags = readyTags
        } else {
            FinderTags.shared.load(for: item) { [weak self] loaded in
                if self?.shownFingerprint == key { self?.tags = loaded }
            }
        }
        kind = item.kind
        facts = [
            Fact(id: L("Location"), value: (item.path.parentFolder as NSString).abbreviatingWithTildeInPath),
            Fact(id: L("Created"), value: Format.date(item.entry.created)),
            Fact(id: L("Modified"), value: Format.date(item.entry.modified)),
        ]
        if item.cachedIcon == nil {
            MetadataCache.shared.loadIcon(for: item) { [weak self] icon in
                if self?.shownFingerprint == key, self?.isPage == false { self?.images = [icon] }
            }
        }
        // Read symlink target / POSIX permissions off the main thread.
        let path = item.path
        let isSymlink = item.entry.isSymlink
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            var extra: [Fact] = []
            if isSymlink, let original = try? FileManager.default.destinationOfSymbolicLink(atPath: path) {
                extra.append(Fact(id: L("Original"), value: original))
            }
            if let attributes = try? FileManager.default.attributesOfItem(atPath: path) {
                let owner = attributes[.ownerAccountName] as? String ?? "?"
                let mode = (attributes[.posixPermissions] as? Int ?? 0)
                extra.append(Fact(id: L("Permissions"), value: "\(owner) · \(InspectorModel.describe(mode))"))
            }
            guard !extra.isEmpty else { return }
            DispatchQueue.main.async {
                if self?.shownFingerprint == key { self?.facts.append(contentsOf: extra) }
            }
        }

        let request = QLThumbnailGenerator.Request(
            fileAt: item.url, size: CGSize(width: 240, height: 240), scale: 2, representationTypes: .thumbnail)
        QLThumbnailGenerator.shared.generateBestRepresentation(for: request) { [weak self] thumbnail, _ in
            guard let image = thumbnail?.nsImage else { return }
            DispatchQueue.main.async {
                guard let self, self.shownFingerprint == key else { return }
                self.isPage = true
                self.images = [image]
            }
        }
    }

    private func measure(_ items: [FileItem]) {
        let files = items.filter { !$0.entry.isDirectory }.compactMap(\.entry.size).reduce(0, +)
        let folders = items.filter(\.entry.isDirectory).map(\.path)
        guard !folders.isEmpty else { return size = Format.size(files) }
        size = L("Calculating…")
        let job = Core.measure(folders)
        measuring = job
        job.observe { [weak self] in
            guard let self, self.measuring === job, job.progress.finished else { return }
            self.measuring = nil
            self.size = Format.size(files + folders.compactMap(Core.measuredSize).reduce(0, +))
        }
    }

    /// 0o755 → "rwxr-xr-x"
    private static func describe(_ mode: Int) -> String {
        String(zip("rwxrwxrwx", (0..<9).reversed()).map { letter, bit in mode & (1 << bit) != 0 ? letter : "-" })
    }
}

struct InspectorView: View {
    @ObservedObject var model: InspectorModel
    private var look: Look { Style.look }

    private func font(_ size: CGFloat, _ weight: NSFont.Weight = .regular) -> Font {
        guard look.isSystem else { return Font(look.font(size, weight)) }
        return .system(size: size, weight: weight == .semibold ? .semibold : .regular)
    }

    var body: some View {
        if model.title.isEmpty {
            VStack(spacing: 10) {
                Image(systemName: "info.circle").font(.system(size: 30, weight: .light)).foregroundStyle(.tertiary)
                Text(L("Nothing selected")).font(look.isSystem ? .callout : font(12)).foregroundStyle(look.softStyle)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollView {
                VStack(spacing: 0) {
                    preview
                        .frame(minHeight: model.images.count > 1 ? 170 : nil, maxHeight: 190)
                        .frame(maxWidth: .infinity)
                        .padding(.bottom, 14)
                        .accessibilityHidden(true)
                    Text(model.title)
                        .font(font(15, .semibold))
                        .foregroundStyle(look.inkStyle)
                        .multilineTextAlignment(.center)
                        .lineLimit(3)
                        .textSelection(.enabled)
                    Text(model.summary)
                        .font(font(12)).monospacedDigit()
                        .foregroundStyle(look.softStyle)
                        .padding(.top, 3)
                    if !model.tags.isEmpty { tags.padding(.top, 10) }
                    if !model.facts.isEmpty {
                        Divider().padding(.vertical, 16)
                        VStack(alignment: .leading, spacing: 11) {
                            ForEach(model.facts) { fact in
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(fact.id).font(font(11)).foregroundStyle(look.softStyle)
                                    Text(fact.value)
                                        .font(font(12)).monospacedDigit()
                                        .foregroundStyle(look.inkStyle)
                                        .lineLimit(4).textSelection(.enabled)
                                }
                                .accessibilityElement(children: .combine)
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
                .padding(.horizontal, 18)
                .padding(.vertical, 14)
            }
        }
    }

    /// One picture for one file; for several, the first few in a loose pile.
    @ViewBuilder private var preview: some View {
        let pictures = model.images
        ZStack {
            ForEach(Array(pictures.enumerated().reversed()), id: \.offset) { index, image in
                Image(nsImage: image)
                    .resizable().scaledToFit()
                    .clipShape(RoundedRectangle(cornerRadius: model.isPage ? 5 : 0))
                    .shadow(color: .black.opacity(model.isPage ? 0.3 : 0.15), radius: 5, y: 2)
                    .padding(pictures.count > 1 ? 34 : 4)
                    .rotationEffect(.degrees([0, -7, 8][index]))
                    .offset(x: [0, -26, 28][index], y: [0, -6, -4][index])
            }
        }
    }

    private var tags: some View {
        HStack(spacing: 6) {
            ForEach(Array(model.tags.enumerated()), id: \.offset) { _, tag in
                HStack(spacing: 5) {
                    if let color = tag.color {
                        Circle().fill(Color(nsColor: color)).frame(width: 8, height: 8)
                    }
                    Text(tag.name).font(.system(size: 11)).lineLimit(1)
                }
                .padding(.horizontal, 8).padding(.vertical, 3)
                .background(.quaternary.opacity(0.6), in: Capsule())
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(L("Tags"))
        .accessibilityValue(model.tags.map(\.name).joined(separator: ", "))
    }
}
