import Foundation

public enum ItemKind: String, Codable, Equatable, Sendable {
    case text
    case link
    case image
    case file
}

public enum ItemSource: String, Codable, Equatable, Sendable {
    case pc
    case iphone
}

public struct FeedItem: Codable, Identifiable, Equatable, Sendable {
    public let id: String
    public let kind: ItemKind
    public let source: ItemSource
    public let content: String
    public let fileName: String?
    public let mimeType: String?
    public let sizeBytes: UInt64?
    public let createdAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case id, kind, source, content
        case fileName = "file_name"
        case mimeType = "mime_type"
        case sizeBytes = "size_bytes"
        case createdAtMs = "created_at_ms"
    }

    public init(
        id: String,
        kind: ItemKind,
        source: ItemSource,
        content: String,
        fileName: String? = nil,
        mimeType: String? = nil,
        sizeBytes: UInt64? = nil,
        createdAtMs: Int64 = 0
    ) {
        self.id = id
        self.kind = kind
        self.source = source
        self.content = content
        self.fileName = fileName
        self.mimeType = mimeType
        self.sizeBytes = sizeBytes
        self.createdAtMs = createdAtMs
    }
}

public enum PairingError: Error, Equatable, Sendable {
    case invalidJSON
    case emptyHost
    case emptyToken
    case invalidPort
}

public struct PairingPayload: Codable, Equatable, Sendable {
    public let host: String
    public let port: Int
    public let token: String
    public let name: String

    public init(host: String, port: Int, token: String, name: String) {
        self.host = host
        self.port = port
        self.token = token
        self.name = name
    }

    public static func parse(qrString: String) throws -> PairingPayload {
        guard let data = qrString.data(using: .utf8),
              let decoded = try? JSONDecoder().decode(PairingPayload.self, from: data) else {
            throw PairingError.invalidJSON
        }
        guard !decoded.host.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw PairingError.emptyHost
        }
        guard !decoded.token.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw PairingError.emptyToken
        }
        guard (1...65535).contains(decoded.port) else {
            throw PairingError.invalidPort
        }
        return decoded
    }
}

public struct ServerEndpoint: Equatable, Sendable {
    public let host: String
    public let port: Int
    public let httpBaseURL: URL
    public let webSocketURL: URL

    public init?(host: String, port: Int) {
        guard (1...65535).contains(port) else { return nil }
        let clean = host.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else { return nil }
        let formatted = (clean.contains(":") && !clean.hasPrefix("[")) ? "[\(clean)]" : clean
        guard let http = URL(string: "http://\(formatted):\(port)"),
              let ws = URL(string: "ws://\(formatted):\(port)/ws") else {
            return nil
        }
        self.host = clean
        self.port = port
        self.httpBaseURL = http
        self.webSocketURL = ws
    }

    public static func resolve(
        discoveredHost: String?,
        discoveredPort: Int?,
        manualHost: String?,
        fallbackPort: Int = 7878
    ) -> ServerEndpoint? {
        if let rawManual = manualHost?.trimmingCharacters(in: .whitespacesAndNewlines),
           !rawManual.isEmpty {
            let normalized = rawManual.contains("://") ? rawManual : "http://\(rawManual)"
            if let comps = URLComponents(string: normalized),
               let h = comps.host, !h.isEmpty {
                let p = comps.port ?? fallbackPort
                return ServerEndpoint(host: h, port: p)
            }
            return nil
        }

        if let h = discoveredHost?.trimmingCharacters(in: .whitespacesAndNewlines),
           !h.isEmpty {
            let p = discoveredPort ?? fallbackPort
            return ServerEndpoint(host: h, port: p)
        }
        return nil
    }
}

public struct BridgeSettings: Codable, Equatable, Sendable {
    public let retentionHours: Int?
    public let autoOpenLinks: Bool
    public let autoSyncClipboard: Bool

    enum CodingKeys: String, CodingKey {
        case retentionHours = "retention_hours"
        case autoOpenLinks = "auto_open_links"
        case autoSyncClipboard = "auto_sync_clipboard"
    }

    public init(retentionHours: Int?, autoOpenLinks: Bool = false, autoSyncClipboard: Bool = false) {
        self.retentionHours = retentionHours
        self.autoOpenLinks = autoOpenLinks
        self.autoSyncClipboard = autoSyncClipboard
    }
}

public struct FeedSection: Identifiable, Equatable, Sendable {
    public let id: String
    public let title: String
    public let items: [FeedItem]

    public init(title: String, items: [FeedItem]) {
        self.id = title
        self.title = title
        self.items = items
    }
}

public extension FeedItem {
    static func groupByRecency(
        _ items: [FeedItem],
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) -> [FeedSection] {
        let cutoffMs: Int64 = 24 * 3_600_000
        let sorted = items.sorted { $0.createdAtMs > $1.createdAtMs }
        let formatter = DateFormatter()
        formatter.dateStyle = .medium
        formatter.timeStyle = .none

        var result: [FeedSection] = []
        for item in sorted {
            let label: String
            if nowMs - item.createdAtMs <= cutoffMs {
                label = "Last 24 hours"
            } else {
                let date = Date(timeIntervalSince1970: TimeInterval(item.createdAtMs) / 1000.0)
                label = formatter.string(from: date)
            }
            if let last = result.last, last.title == label {
                result[result.count - 1] = FeedSection(title: label, items: last.items + [item])
            } else {
                result.append(FeedSection(title: label, items: [item]))
            }
        }
        return result
    }
}

public enum WsIncomingMessage: Equatable, Sendable {
    case snapshot([FeedItem])
    case item(FeedItem)
    case deleted(String)
    case cleared

    private struct SnapshotEnvelope: Decodable {
        let type: String
        let items: [FeedItem]
    }

    private struct DeletedEnvelope: Decodable {
        let type: String
        let id: String
    }

    private struct TypeEnvelope: Decodable {
        let type: String
    }

    public static func decode(text: String) throws -> WsIncomingMessage {
        guard let data = text.data(using: .utf8) else {
            throw PairingError.invalidJSON
        }
        if let snap = try? JSONDecoder().decode(SnapshotEnvelope.self, from: data),
           snap.type == "snapshot" {
            return .snapshot(snap.items)
        }
        if let del = try? JSONDecoder().decode(DeletedEnvelope.self, from: data),
           del.type == "deleted" {
            return .deleted(del.id)
        }
        if let env = try? JSONDecoder().decode(TypeEnvelope.self, from: data),
           env.type == "cleared" {
            return .cleared
        }
        let item = try JSONDecoder().decode(FeedItem.self, from: data)
        return .item(item)
    }
}
