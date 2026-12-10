#if canImport(Darwin)
import Foundation

public enum BridgeClientError: Error, Sendable {
    case invalidResponse
    case unauthorized
    case payloadTooLarge
    case httpStatus(Int)
}

public final class BridgeClient: Sendable {
    public let endpoint: ServerEndpoint
    public let token: String
    private let session: URLSession

    public init(endpoint: ServerEndpoint, token: String, session: URLSession = .shared) {
        self.endpoint = endpoint
        self.token = token
        self.session = session
    }

    private func authorizedRequest(url: URL, method: String) -> URLRequest {
        var req = URLRequest(url: url)
        req.httpMethod = method
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        return req
    }

    private func checkStatus(_ response: URLResponse) throws {
        guard let http = response as? HTTPURLResponse else {
            throw BridgeClientError.invalidResponse
        }
        switch http.statusCode {
        case 200...299:
            return
        case 401:
            throw BridgeClientError.unauthorized
        case 413:
            throw BridgeClientError.payloadTooLarge
        default:
            throw BridgeClientError.httpStatus(http.statusCode)
        }
    }

    public func fetchItems() async throws -> [FeedItem] {
        let url = endpoint.httpBaseURL.appendingPathComponent("api/items")
        let req = authorizedRequest(url: url, method: "GET")
        let (data, resp) = try await session.data(for: req)
        try checkStatus(resp)
        return try JSONDecoder().decode([FeedItem].self, from: data)
    }

    public func sendText(_ content: String, kind: ItemKind? = nil, open: Bool = false) async throws -> FeedItem {
        struct Body: Encodable {
            let kind: ItemKind?
            let content: String
            let open: Bool
        }
        let url = endpoint.httpBaseURL.appendingPathComponent("api/items")
        var req = authorizedRequest(url: url, method: "POST")
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = try JSONEncoder().encode(Body(kind: kind, content: content, open: open))
        let (data, resp) = try await session.data(for: req)
        try checkStatus(resp)
        return try JSONDecoder().decode(FeedItem.self, from: data)
    }

    public func uploadFile(data: Data, fileName: String, mimeType: String) async throws -> FeedItem {
        let url = endpoint.httpBaseURL.appendingPathComponent("api/files")
        var req = authorizedRequest(url: url, method: "POST")
        req.setValue(mimeType, forHTTPHeaderField: "Content-Type")
        req.setValue(fileName, forHTTPHeaderField: "X-Filename")
        let (respData, resp) = try await session.upload(for: req, from: data)
        try checkStatus(resp)
        return try JSONDecoder().decode(FeedItem.self, from: respData)
    }

    public func uploadFile(fromFileURL fileURL: URL, fileName: String, mimeType: String) async throws -> FeedItem {
        let url = endpoint.httpBaseURL.appendingPathComponent("api/files")
        var req = authorizedRequest(url: url, method: "POST")
        req.setValue(mimeType, forHTTPHeaderField: "Content-Type")
        req.setValue(fileName, forHTTPHeaderField: "X-Filename")
        let (respData, resp) = try await session.upload(for: req, fromFile: fileURL)
        try checkStatus(resp)
        return try JSONDecoder().decode(FeedItem.self, from: respData)
    }

    public func downloadFile(id: String, fileName: String) async throws -> URL {
        let url = endpoint.httpBaseURL.appendingPathComponent("api/files/\(id)")
        let req = authorizedRequest(url: url, method: "GET")
        let (data, resp) = try await session.data(for: req)
        try checkStatus(resp)
        let safeName = fileName.replacingOccurrences(of: "/", with: "_")
        let dest = FileManager.default.temporaryDirectory.appendingPathComponent("\(id)-\(safeName)")
        try data.write(to: dest, options: .atomic)
        return dest
    }

    public func deleteItem(id: String) async throws {
        let url = endpoint.httpBaseURL.appendingPathComponent("api/items/\(id)")
        let req = authorizedRequest(url: url, method: "DELETE")
        let (_, resp) = try await session.data(for: req)
        try checkStatus(resp)
    }

    public func clearItems() async throws {
        let url = endpoint.httpBaseURL.appendingPathComponent("api/items")
        let req = authorizedRequest(url: url, method: "DELETE")
        let (_, resp) = try await session.data(for: req)
        try checkStatus(resp)
    }

    public func fetchSettings() async throws -> BridgeSettings {
        let url = endpoint.httpBaseURL.appendingPathComponent("api/settings")
        let req = authorizedRequest(url: url, method: "GET")
        let (data, resp) = try await session.data(for: req)
        try checkStatus(resp)
        return try JSONDecoder().decode(BridgeSettings.self, from: data)
    }

    public func updateRetentionHours(_ hours: Int?) async throws -> BridgeSettings {
        let url = endpoint.httpBaseURL.appendingPathComponent("api/settings")
        var req = authorizedRequest(url: url, method: "PUT")
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let json = hours.map { "{\"retention_hours\":\($0)}" } ?? "{\"retention_hours\":null}"
        req.httpBody = Data(json.utf8)
        let (data, resp) = try await session.data(for: req)
        try checkStatus(resp)
        return try JSONDecoder().decode(BridgeSettings.self, from: data)
    }

    public func makeWebSocketTask() -> URLSessionWebSocketTask {
        let req = authorizedRequest(url: endpoint.webSocketURL, method: "GET")
        return session.webSocketTask(with: req)
    }
}
#endif
