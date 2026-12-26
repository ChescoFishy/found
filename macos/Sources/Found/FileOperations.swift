import AppKit

/// Everything that changes files goes through here, so that all of it can be
/// undone, shows progress, and reports problems the same way.
final class FileOperations {
    static let shared = FileOperations()
    /// Files or folders are no longer where they were.
    static let moved = Notification.Name("FoundFilesMoved")

    let undoManager = UndoManager()
    private let progress = ProgressPanel()

    typealias Completion = ([String]) -> Void

    // MARK: Copying and moving

    /// Copy or move into `folder`, asking what to do about names already taken.
    func transfer(_ paths: [String], to folder: String, move: Bool, then done: Completion? = nil) {
        let items = paths.map { (from: $0, to: folder.appending(name: $0.fileName)) }
        let taken = items.filter { $0.from != $0.to && $0.to.itemExists }
        var conflict = Core.Conflict.keepBoth
        if !taken.isEmpty {
            guard let choice = askAboutConflict(taken, total: items.count) else { return }
            conflict = choice
        }
        run(move ? .move : .copy, items, conflict: conflict, then: done)
    }

    func duplicate(_ paths: [String], then done: Completion? = nil) {
        run(.copy, paths.map { ($0, $0) }, conflict: .keepBoth, then: done)
    }

    private func run(
        _ action: Core.Action, _ items: [(from: String, to: String)],
        conflict: Core.Conflict, then done: Completion?
    ) {
        let title = action == .move
            ? L("Moving %@", Format.count(items.count)) : L("Copying %@", Format.count(items.count))
        let canUndo = undoStep(action == .move ? L("Move") : L("Copy"))
        watch(Core.transfer(action, items, conflict: conflict), title: title) { job in
            let results = job.results
            // Replacing destroyed something, so going back would only half work.
            let undoable = results.filter { !$0.replaced }
            if undoable.isEmpty {
                canUndo(nil)
            } else {
                canUndo {
                    if action == .move {
                        // A merge move may have removed emptied source folders; recreate them before moving back.
                        for pair in undoable {
                            let parent = pair.from.parentFolder
                            if !parent.isFolder {
                                try? FileManager.default.createDirectory(
                                    atPath: parent, withIntermediateDirectories: true)
                            }
                        }
                        $0.run(.move, undoable.map { ($0.to, $0.from) }, conflict: .keepBoth, then: nil)
                    } else {
                        $0.trash(undoable.map(\.to))
                    }
                }
            }
            if action == .move, !results.isEmpty { self.tellMoved() }
            done?(results.map(\.to))
        }
    }

    private func tellMoved() { NotificationCenter.default.post(name: FileOperations.moved, object: nil) }

    private func askAboutConflict(_ taken: [(from: String, to: String)], total: Int) -> Core.Conflict? {
        let canMerge = taken.contains { $0.from.isRealDirectory && $0.to.isRealDirectory }
        let alert = NSAlert()
        alert.messageText = taken.count == 1
            ? L("“%@” already exists here.", FileItem.shown(taken[0].to.fileName))
            : L("%d items already exist here.", taken.count)
        alert.informativeText = canMerge
            ? L("Replacing deletes the existing item and can’t be undone. Merging combines folders and keeps both when files inside clash.")
            : L("Replacing deletes the existing item and can’t be undone.")
        if taken.count == 1 {
            alert.accessoryView = ConflictView.compare(existing: taken[0].to, incoming: taken[0].from)
        }

        var choices: [Core.Conflict?] = []
        alert.addButton(withTitle: L("Keep Both"))
        choices.append(.keepBoth)
        if canMerge {
            alert.addButton(withTitle: L("Merge"))
            choices.append(.merge)
        }
        alert.addButton(withTitle: L("Cancel"))
        choices.append(nil)
        alert.addButton(withTitle: L("Replace")).hasDestructiveAction = true
        choices.append(.replace)
        if total > 1 {
            alert.addButton(withTitle: L("Skip"))
            choices.append(.skip)
        }
        let idx = alert.runModal().rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
        return choices.indices.contains(idx) ? choices[idx] : nil
    }

    // MARK: Trash and deleting

    func trash(_ paths: [String], then done: Completion? = nil) {
        var moved: [(from: String, to: String)] = []
        var failures: [Core.Failure] = []
        for path in paths {
            do {
                var result: NSURL?
                try FileManager.default.trashItem(at: path.fileURL, resultingItemURL: &result)
                if let trashed = result?.path { moved.append((trashed, path)) }
            } catch {
                let posix = (error as NSError).underlyingErrors.first as NSError?
                failures.append(Core.Failure(code: Int32(posix?.code ?? Int(EPERM)), path: path))
            }
        }
        if !moved.isEmpty {
            registerUndo(L("Move to Trash")) { ops in
                ops.run(.move, moved, conflict: .keepBoth) { restored in
                    ops.selectRestored(restored)
                }
            }
        }
        if !moved.isEmpty { tellMoved() }
        report(failures)
        done?(moved.map(\.to))
    }

    /// Select items restored from the Trash in any open pane showing their folder.
    private func selectRestored(_ paths: [String]) {
        guard !paths.isEmpty else { return }
        let byFolder = Dictionary(grouping: paths, by: \.parentFolder)
        var seen: Set<ObjectIdentifier> = []
        for window in NSApp.windows {
            guard let browser = window.windowController as? BrowserWindowController else { continue }
            let panes = [browser.activePane, browser.otherPane(than: browser.activePane)].compactMap { $0 }
            for pane in panes where seen.insert(ObjectIdentifier(pane)).inserted {
                guard !pane.isSearching else { continue }
                let matching = byFolder.filter { pane.store.items(in: $0.key) != nil }
                guard !matching.isEmpty else { continue }
                if matching.count == 1, let (folder, files) = matching.first {
                    pane.show(files, in: folder)
                } else {
                    let allPaths = Set(matching.values.flatMap { $0 })
                    var remaining = matching.count
                    for folder in matching.keys {
                        pane.load(folder) { [weak pane] in
                            remaining -= 1
                            if remaining == 0 { pane?.select(allPaths) }
                        }
                    }
                }
            }
        }
    }

    func deleteForever(_ paths: [String], then done: Completion? = nil) {
        let what = paths.count == 1
            ? "“\(FileItem.shown(paths[0].fileName))”" : Format.count(paths.count)
        guard confirm(L("Delete %@ permanently?", what), button: L("Delete")) else { return }
        watch(Core.delete(paths), title: L("Deleting %@", Format.count(paths.count))) { _ in
            self.tellMoved()
            done?(paths)
        }
    }

    static let trashFolder = NSHomeDirectory().appending(name: ".Trash")

    func emptyTrash() {
        do {
            let contents = try Core.list(FileOperations.trashFolder, showHidden: true, order: .init())
                .filter { $0.name != ".DS_Store" }
            guard !contents.isEmpty,
                  confirm(L("Empty the Trash?"), button: L("Empty Trash")) else { return }
            watch(Core.delete(contents.map(\.path)), title: L("Emptying the Trash")) { _ in }
        } catch let failure as Core.Failure {
            report([failure])
        } catch {}
    }

    private func confirm(_ question: String, button: String) -> Bool {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = question
        alert.informativeText = L("You can’t undo this action.")
        alert.addButton(withTitle: button).hasDestructiveAction = true
        alert.addButton(withTitle: L("Cancel"))
        return alert.runModal() == .alertFirstButtonReturn
    }

    // MARK: Creating, renaming, compressing

    func create(in folder: String, isFolder: Bool) -> String? {
        let name = isFolder ? L("untitled folder") : L("untitled.txt")
        do {
            let path = try Core.create(folder.appending(name: name), folder: isFolder)
            registerUndo(isFolder ? L("New Folder") : L("New File")) { $0.trash([path]) }
            return path
        } catch {
            report([error as! Core.Failure])
            return nil
        }
    }

    /// Returns the new path, or nil if nothing changed.
    @discardableResult
    func rename(_ path: String, to shownName: String) -> String? {
        let name = FileItem.stored(shownName)
        let target = path.parentFolder.appending(name: name)
        guard !name.isEmpty, name != path.fileName else { return nil }
        guard name != ".", name != ".." else { return nil }
        do {
            try Core.rename(path, to: target)
            registerUndo(L("Rename")) { $0.rename(target, to: FileItem.shown(path.fileName)) }
            tellMoved()
            return target
        } catch {
            report([error as! Core.Failure])
            return nil
        }
    }

    /// Apply a batch of renames atomically as a single undo step (supports swaps & cycles).
    @discardableResult
    func batchRename(_ pairs: [(from: String, to: String)]) -> [String]? {
        let changing = pairs.filter { $0.from != $0.to }
        guard !changing.isEmpty else { return nil }
        do {
            try Core.applyBatchRename(changing)
            let reverse = changing.map { (from: $0.to, to: $0.from) }
            registerUndo(L("Rename")) { $0.batchRename(reverse) }
            tellMoved()
            return changing.map(\.to)
        } catch let failure as Core.Failure {
            report([failure])
            return nil
        } catch {
            report([Core.Failure(code: -1, path: changing[0].from)])
            return nil
        }
    }

    // MARK: Finder tags (undoable)

    func toggleTag(_ color: FinderTagColor, on paths: [String]) {
        guard !paths.isEmpty else { return }
        DispatchQueue.global(qos: .userInitiated).async {
            var before: [String: [FinderTag]] = [:]
            for path in paths { before[path] = FinderTags.readSync(at: path) }
            // Remove if every selected item already carries this color; otherwise add it.
            let allHave = paths.allSatisfy { p in
                (before[p] ?? []).contains(where: { $0.colorIndex == color.rawValue })
            }
            var after: [String: [FinderTag]] = [:]
            for path in paths {
                var tags = before[path] ?? []
                if allHave {
                    tags.removeAll { $0.colorIndex == color.rawValue }
                } else if !tags.contains(where: { $0.colorIndex == color.rawValue }) {
                    tags.append(color.defaultTag)
                }
                after[path] = tags
            }
            DispatchQueue.main.async {
                self.applyTags(after, previous: before)
            }
        }
    }

    func clearTags(on paths: [String]) {
        guard !paths.isEmpty else { return }
        DispatchQueue.global(qos: .userInitiated).async {
            var before: [String: [FinderTag]] = [:]
            var after: [String: [FinderTag]] = [:]
            for path in paths {
                before[path] = FinderTags.readSync(at: path)
                after[path] = []
            }
            DispatchQueue.main.async {
                self.applyTags(after, previous: before)
            }
        }
    }

    private func applyTags(_ target: [String: [FinderTag]], previous: [String: [FinderTag]]) {
        let paths = Array(target.keys)
        let canUndo = undoStep(L("Tags"))
        DispatchQueue.global(qos: .userInitiated).async {
            var failures: [Core.Failure] = []
            var succeeded: [String: [FinderTag]] = [:]
            var undoPrev: [String: [FinderTag]] = [:]
            var stamps: [String: (modified: Date, changed: Int64)] = [:]
            for path in paths {
                let tags = target[path] ?? []
                do {
                    try FinderTags.shared.writeSync(tags, at: path)
                    succeeded[path] = tags
                    undoPrev[path] = previous[path] ?? []
                    if let stamp = FinderTags.fileStamp(at: path) {
                        stamps[path] = stamp
                    }
                } catch let failure as Core.Failure {
                    failures.append(failure)
                } catch {
                    failures.append(Core.Failure(code: -1, path: path))
                }
            }
            DispatchQueue.main.async {
                if !succeeded.isEmpty {
                    FinderTags.shared.invalidate(
                        paths: Array(succeeded.keys), newTags: succeeded, stamps: stamps)
                    canUndo { $0.applyTags(undoPrev, previous: succeeded) }
                } else {
                    canUndo(nil)
                }
                self.report(failures)
            }
        }
    }

    func compress(_ paths: [String], then done: @escaping Completion) {
        let folder = paths[0].parentFolder
        let base = paths.count == 1 ? paths[0].fileName : L("Archive")
        var archive = folder.appending(name: base + ".zip")
        var number = 2
        while archive.itemExists {
            archive = folder.appending(name: "\(base) \(number).zip")
            number += 1
        }

        let process = Process()
        if paths.count == 1 {
            process.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
            process.arguments = ["-c", "-k", "--sequesterRsrc", "--keepParent", paths[0], archive]
        } else {
            process.executableURL = URL(fileURLWithPath: "/usr/bin/zip")
            process.currentDirectoryURL = folder.fileURL
            // "./" keeps a name that starts with "-" from being read as an option.
            process.arguments = ["-qry", archive] + paths.map { "./" + $0.fileName }
        }
        process.terminationHandler = { process in
            DispatchQueue.main.async {
                guard process.terminationStatus == 0 else {
                    try? FileManager.default.removeItem(atPath: archive)
                    return self.report([Core.Failure(code: -1, path: paths[0])])
                }
                self.registerUndo(L("Compress")) { $0.trash([archive]) }
                done([archive])
            }
        }
        do { try process.run() } catch { report([Core.Failure(code: -1, path: paths[0])]) }
    }

    // MARK: Shared machinery

    private func registerUndo(_ name: String, _ undo: @escaping (FileOperations) -> Void) {
        undoManager.registerUndo(withTarget: self, handler: undo)
        if !undoManager.isUndoing, !undoManager.isRedoing { undoManager.setActionName(name) }
    }

    /// What takes back work that is still going on.
    private final class LaterStep {
        var undo: ((FileOperations) -> Void)?
        var isDone = false
        var isWanted = false
    }

    /// Call before work in the background starts, and the result when it is
    /// done, with what takes it back. If the work is itself undoing something,
    /// its own step has to be there before the undo manager is done: later it
    /// would count as a new change, and undoing twice would go back and forth.
    private func undoStep(_ name: String) -> (((FileOperations) -> Void)?) -> Void {
        guard undoManager.isUndoing || undoManager.isRedoing else {
            return { undo in if let undo { self.registerUndo(name, undo) } }
        }
        let step = LaterStep()
        undoManager.registerUndo(withTarget: self) { ops in
            if step.isDone { step.undo?(ops) } else { step.isWanted = true }
        }
        return { undo in
            step.undo = undo
            step.isDone = true
            if step.isWanted { undo?(self) }
        }
    }

    private var activeJobs: [ObjectIdentifier: Core.Job] = [:]

    /// Follow a job via push notifications until it ends, showing progress only if it takes > 0.6s.
    private func watch(_ job: Core.Job, title: String, then done: @escaping (Core.Job) -> Void) {
        let key = ObjectIdentifier(job)
        activeJobs[key] = job
        var panelShown = false
        let showPanel = DispatchWorkItem { [weak self] in
            guard let self, self.activeJobs[key] === job else { return }
            let state = job.progress
            if !state.finished {
                panelShown = true
                self.progress.show(job, title: title, state: state)
            }
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6, execute: showPanel)

        job.observe { [weak self] in
            guard let self, self.activeJobs[key] === job else { return }
            let state = job.progress
            if state.finished {
                showPanel.cancel()
                self.activeJobs[key] = nil
                self.progress.remove(job)
                done(job)
                self.report(job.failures)
            } else if panelShown {
                self.progress.show(job, title: title, state: state)
            }
        }
    }

    private func report(_ failures: [Core.Failure]) {
        guard let first = failures.first else { return }
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = failures.count == 1
            ? L("“%@” couldn’t be processed.", FileItem.shown(first.path.fileName))
            : L("%d items couldn’t be processed.", failures.count)
        alert.informativeText = failures.count == 1
            ? first.localizedDescription
            : failures.prefix(6).map { "\(FileItem.shown($0.path.fileName)): \($0.localizedDescription)" }
                .joined(separator: "\n")
        alert.runModal()
    }
}
