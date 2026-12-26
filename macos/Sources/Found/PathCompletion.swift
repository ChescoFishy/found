import Foundation

/// The folders a half-typed path could go on to.
final class PathCompletion {
    /// `text` with `name` in place of its last, unfinished part.
    struct Option {
        let name: String
        let text: String
    }

    private static let queue = DispatchQueue(label: "found.path.completion", qos: .userInitiated)
    /// The last folder that was read: typing on only narrows it down. Used on the queue.
    private var known: (folder: String, showsHidden: Bool, names: [String])?
    private var asked = 0

    /// Calls `done` on the main thread, unless something newer was asked for.
    func options(for text: String, from folder: String, then done: @escaping ([Option]) -> Void) {
        asked += 1
        let request = asked
        PathCompletion.queue.async { [weak self] in
            guard let self else { return }
            let options = self.find(text, from: folder)
            DispatchQueue.main.async { if request == self.asked { done(options) } }
        }
    }

    private func find(_ text: String, from folder: String) -> [Option] {
        guard let path = PathText.candidates(in: text + (text.hasSuffix("/") ? "." : ""), from: folder).last else { return [] }
        let isWhole = text.hasSuffix("/")
        let parent = isWhole ? path : path.parentFolder
        let start = isWhole ? "" : path.fileName
        let showsHidden = start.hasPrefix(".")
        if known?.folder != parent || known?.showsHidden != showsHidden {
            let entries = (try? Core.list(parent, showHidden: showsHidden, order: .init())) ?? []
            known = (parent, showsHidden, entries.filter(\.isDirectory).map(\.name))
        }
        // Keep what was typed as it was, but not quotes and the like: they
        // would have to be closed again.
        let isPlain = !text.contains("\\") && !["'", "\"", "file:"].contains(where: text.hasPrefix)
        let before = isPlain ? String(text[..<(text.lastIndex(of: "/").map(text.index(after:)) ?? text.startIndex)])
            : (parent as NSString).abbreviatingWithTildeInPath + "/"
        return (known?.names ?? []).filter {
            start.isEmpty || $0.range(of: start, options: [.anchored, .caseInsensitive, .diacriticInsensitive]) != nil
        }.map { Option(name: $0, text: before + $0 + "/") }
    }
}
