import Foundation

/// Finds the path in text someone typed or copied: from a terminal, a script, a
/// browser or another file manager, each with its own way of writing one.
enum PathText {
    struct Place {
        let path: String
        let isFolder: Bool
    }

    /// What `text` could mean, the most literal reading first. Text that is not
    /// a whole path counts from `folder`, or as nothing if there is none.
    static func candidates(in text: String, from folder: String? = nil) -> [String] {
        // Whole documents get copied too; a path is in the first line or nowhere.
        let line = text.prefix(4096).split(whereSeparator: \.isNewline)
            .lazy.map { $0.trimmingCharacters(in: .whitespaces) }.first { !$0.isEmpty }
        guard var line else { return [] }
        for (open, close) in [("'", "'"), ("\"", "\""), ("`", "`"), ("“", "”"), ("‘", "’"), ("<", ">")]
        where line.count > 2 && line.hasPrefix(open) && line.hasSuffix(close) {
            line = String(line.dropFirst().dropLast())
            break
        }
        if line.lowercased().hasPrefix("file:") {
            guard let path = URL(string: line)?.path(percentEncoded: false), path.hasPrefix("/") else { return [] }
            return [clean(path)]
        }
        // A backslash may be part of a name, but far more often a shell put it there.
        let readings = line.contains("\\") ? [line, unescaped(line)] : [line]
        return readings.compactMap { reading in
            let path = (reading as NSString).expandingTildeInPath
            if path.hasPrefix("/") { return clean(path) }
            return folder.map { clean($0 + "/" + path) }
        }
    }

    /// The first reading that is really there. Asks the disk, which can take
    /// long on a network, so not for the main thread.
    static func place(in text: String, from folder: String? = nil) -> Place? {
        candidates(in: text, from: folder).lazy.filter(\.itemExists).first.map { Place(path: $0, isFolder: $0.isFolder) }
    }

    private static func unescaped(_ text: String) -> String {
        var result = ""
        var isEscaped = false
        for character in text {
            if character == "\\", !isEscaped {
                isEscaped = true
            } else {
                result.append(character)
                isEscaped = false
            }
        }
        return result
    }

    /// Without ".", "..", doubled slashes or one at the end.
    private static func clean(_ path: String) -> String {
        var parts: [Substring] = []
        for part in path.split(separator: "/") where part != "." {
            if part == ".." { _ = parts.popLast() } else { parts.append(part) }
        }
        return "/" + parts.joined(separator: "/")
    }
}
