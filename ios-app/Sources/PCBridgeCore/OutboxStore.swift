import Foundation

public struct QueuedItem: Codable, Identifiable, Equatable, Sendable {
    public let id: String
    public let kind: ItemKind
    public let textContent: String?
    public let openLink: Bool
    public let fileName: String?
    public let mimeType: String?
    public let localBlobName: String?
    public let sizeBytes: UInt64?
    public let createdAtMs: Int64

    public init(
        id: String = UUID().uuidString,
        kind: ItemKind,
        textContent: String? = nil,
        openLink: Bool = false,
        fileName: String? = nil,
        mimeType: String? = nil,
        localBlobName: String? = nil,
        sizeBytes: UInt64? = nil,
        createdAtMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) {
        self.id = id
        self.kind = kind
        self.textContent = textContent
        self.openLink = openLink
        self.fileName = fileName
        self.mimeType = mimeType
        self.localBlobName = localBlobName
        self.sizeBytes = sizeBytes
        self.createdAtMs = createdAtMs
    }

    public var displayTitle: String {
        fileName ?? textContent ?? "Queued item"
    }
}

public struct OutboxStore: Sendable {
    public let directory: URL
    private let indexURL: URL

    public init(directory: URL) {
        self.directory = directory
        self.indexURL = directory.appendingPathComponent("outbox.json")
    }

    public static func defaultStore() -> OutboxStore {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        return OutboxStore(directory: base.appendingPathComponent("PCBridgeOutbox", isDirectory: true))
    }

    public func load() -> [QueuedItem] {
        guard let data = try? Data(contentsOf: indexURL),
              let items = try? JSONDecoder().decode([QueuedItem].self, from: data) else {
            return []
        }
        return items.filter { item in
            guard let blob = item.localBlobName else { return true }
            return FileManager.default.fileExists(atPath: blobURL(for: blob).path)
        }
    }

    @discardableResult
    public func enqueueText(_ text: String, kind: ItemKind, openLink: Bool = false) throws -> QueuedItem {
        try ensureDirectory()
        let item = QueuedItem(kind: kind, textContent: text, openLink: openLink)
        var list = load()
        list.append(item)
        try save(list)
        return item
    }

    @discardableResult
    public func enqueueFile(data: Data, fileName: String, mimeType: String, kind: ItemKind) throws -> QueuedItem {
        try ensureDirectory()
        let id = UUID().uuidString
        let safeName = fileName.replacingOccurrences(of: "/", with: "_")
        let blobName = "\(id)-\(safeName)"
        try data.write(to: blobURL(for: blobName), options: .atomic)
        let item = QueuedItem(
            id: id,
            kind: kind,
            fileName: fileName,
            mimeType: mimeType,
            localBlobName: blobName,
            sizeBytes: UInt64(data.count)
        )
        var list = load()
        list.append(item)
        try save(list)
        return item
    }

    @discardableResult
    public func enqueueFile(copyingFrom sourceURL: URL, fileName: String, mimeType: String, kind: ItemKind) throws -> QueuedItem {
        try ensureDirectory()
        let id = UUID().uuidString
        let safeName = fileName.replacingOccurrences(of: "/", with: "_")
        let blobName = "\(id)-\(safeName)"
        let dest = blobURL(for: blobName)
        try FileManager.default.copyItem(at: sourceURL, to: dest)
        let attrs = try? FileManager.default.attributesOfItem(atPath: dest.path)
        let size = (attrs?[.size] as? NSNumber)?.uint64Value
        let item = QueuedItem(
            id: id,
            kind: kind,
            fileName: fileName,
            mimeType: mimeType,
            localBlobName: blobName,
            sizeBytes: size
        )
        var list = load()
        list.append(item)
        try save(list)
        return item
    }

    public func blobURL(for blobName: String) -> URL {
        directory.appendingPathComponent(blobName)
    }

    public func remove(id: String) {
        var list = load()
        if let idx = list.firstIndex(where: { $0.id == id }) {
            let removed = list.remove(at: idx)
            if let blob = removed.localBlobName {
                try? FileManager.default.removeItem(at: blobURL(for: blob))
            }
            try? save(list)
        }
    }

    private func ensureDirectory() throws {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    private func save(_ items: [QueuedItem]) throws {
        let data = try JSONEncoder().encode(items)
        try data.write(to: indexURL, options: .atomic)
    }
}
