import Foundation

/// Stays the same when a folder is renamed or moved on its volume, and is not
/// given to another folder later: a number can be used again, but not with the
/// same moment of birth.
struct FolderIdentity: Codable, Hashable {
    private let number: UInt64
    private let born: Int64

    /// Reads the disk: not for the main thread.
    init?(of path: String) {
        var info = stat()
        guard stat(path, &info) == 0 else { return nil }
        number = info.st_ino
        born = Int64(info.st_birthtimespec.tv_sec) * 1_000_000_000 + Int64(info.st_birthtimespec.tv_nsec)
    }

    /// Where the folder that was at `old` is now, if it is still on that volume
    /// and not in the Trash. Asks the file system for the number, so it takes no
    /// search and opens nothing. Not for the main thread either.
    func place(after old: String) -> String? {
        var volume = statfs()
        var around = old.parentFolder
        while statfs(around, &volume) != 0 {
            guard around != "/", !around.isEmpty else { return nil }
            around = around.parentFolder
        }
        // The number means something else on the disk its own disk was mounted on.
        guard old.volumeFolder == around.volumeFolder else { return nil }
        var buffer = [CChar](repeating: 0, count: Int(PATH_MAX))
        guard fsgetpath(&buffer, buffer.count, &volume.f_fsid, number) > 0 else { return nil }
        let path = String(cString: buffer)
        guard !path.contains("/.Trash"), FolderIdentity(of: path) == self else { return nil }
        return path.written(like: old)
    }
}

/// The folders the app keeps by path, each with its identity, so that they are
/// found again after a rename or a move, whoever did it.
struct KnownFolders {
    private static let key = "folderIdentities"
    /// Also those of paths given up since: undo can bring one of them back.
    private var identities: [String: FolderIdentity] = UserDefaults.standard.data(forKey: key)
        .flatMap { try? PropertyListDecoder().decode([String: FolderIdentity].self, from: $0) } ?? [:]
    private var saved: [String: FolderIdentity]?

    struct News {
        var missing: Set<String> = []
        /// From where a folder was to where it is.
        var moved: [String: String] = [:]
        fileprivate var seen: [String: FolderIdentity] = [:]
    }

    /// See what became of these folders. Reads the disk: not for the main thread.
    func look(at paths: Set<String>) -> News {
        var news = News()
        for path in paths {
            if path.itemExists {
                news.seen[path] = FolderIdentity(of: path)
            } else if let identity = identities[path], let place = identity.place(after: path),
                      place != path, place.itemExists {
                news.moved[path] = place
                news.seen[place] = identity
            } else {
                news.missing.insert(path)
            }
        }
        return news
    }

    /// Remember where these folders are now, and save it if that is new.
    mutating func learn(_ news: News) {
        identities.merge(news.seen) { $1 }
        var current = news.seen
        for path in news.missing { current[path] = identities[path] }
        guard current != saved else { return }
        saved = current
        let encoder = PropertyListEncoder()
        encoder.outputFormat = .binary
        if let data = try? encoder.encode(current) { UserDefaults.standard.set(data, forKey: KnownFolders.key) }
    }
}

extension String {
    /// `/Volumes/Disk` for anything on a disk mounted there, `/` for the rest.
    fileprivate var volumeFolder: String {
        let parts = split(separator: "/", maxSplits: 2)
        return parts.count > 1 && parts[0] == "Volumes" ? "/Volumes/" + parts[1] : "/"
    }

    /// This path once the folder at `old`, or one around it, is at `new`.
    func following(_ old: String, to new: String) -> String {
        isInside(old) ? new + dropFirst(old.count) : self
    }

    /// The system answers with the real path. If `other` went through a link
    /// such as /tmp, so should this.
    fileprivate func written(like other: String) -> String {
        var folder = other.parentFolder
        while folder != "/", !folder.isEmpty {
            if let pointer = realpath(folder, nil) {
                defer { free(pointer) }
                let real = String(cString: pointer)
                return real != folder && isInside(real) ? folder + dropFirst(real.count) : self
            }
            folder = folder.parentFolder
        }
        return self
    }
}
