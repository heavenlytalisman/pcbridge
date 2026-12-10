#if canImport(UIKit)
import Combine
import Foundation
import PCBridgeCore
import SwiftUI
import UIKit
import UniformTypeIdentifiers

@MainActor
public final class BridgeViewModel: ObservableObject {
    @Published public private(set) var items: [FeedItem] = []
    @Published public private(set) var queuedItems: [QueuedItem] = []
    @Published public private(set) var isConnected: Bool = false
    @Published public private(set) var statusText: String = "Searching for PC…"
    @Published public private(set) var toastMessage: String?
    @Published public var manualHost: String {
        didSet {
            KeychainStore.save(manualHost, account: "manualHost")
            reconnect()
        }
    }
    @Published public private(set) var pcName: String
    @Published public private(set) var token: String
    @Published public var retentionHours: Int = 0 // 0 = Never, 24, 72, 168, 720
    @Published public var previewFileURL: URL?

    private var lastHost: String?
    private var lastPort: Int
    private let browser = BonjourBrowser()
    private let outbox = OutboxStore.defaultStore()
    private var cancellables = Set<AnyCancellable>()
    private var wsLoopTask: Task<Void, Never>?
    private var isFlushingQueue = false

    public init() {
        self.token = KeychainStore.load(account: "token") ?? ""
        self.pcName = KeychainStore.load(account: "pcName") ?? "My PC"
        self.manualHost = KeychainStore.load(account: "manualHost") ?? ""
        self.lastHost = KeychainStore.load(account: "lastHost")
        self.lastPort = Int(KeychainStore.load(account: "lastPort") ?? "7878") ?? 7878
        self.queuedItems = outbox.load()

        browser.$discoveredHost
            .combineLatest(browser.$discoveredPort, browser.$discoveredName)
            .sink { [weak self] host, port, name in
                guard let self else { return }
                if let name, !name.isEmpty { self.pcName = name }
                if let host, !host.isEmpty {
                    self.lastHost = host
                    KeychainStore.save(host, account: "lastHost")
                }
                if let port {
                    self.lastPort = port
                    KeychainStore.save("\(port)", account: "lastPort")
                }
                self.reconnect()
            }
            .store(in: &cancellables)
    }

    public var currentEndpoint: ServerEndpoint? {
        ServerEndpoint.resolve(
            discoveredHost: browser.discoveredHost ?? lastHost,
            discoveredPort: browser.discoveredPort ?? lastPort,
            manualHost: manualHost,
            fallbackPort: lastPort
        )
    }

    public var isPaired: Bool { !token.isEmpty }

    public func start() {
        browser.start()
        reconnect()
    }

    public func stop() {
        wsLoopTask?.cancel()
        wsLoopTask = nil
        browser.stop()
    }

    public func reconnect() {
        wsLoopTask?.cancel()
        guard isPaired, let endpoint = currentEndpoint else {
            isConnected = false
            statusText = isPaired ? "Searching for PC…" : "Not paired — scan QR in Settings"
            return
        }

        let currentToken = token
        wsLoopTask = Task { [weak self] in
            var delay: UInt64 = 1_000_000_000
            while !Task.isCancelled {
                guard let self else { return }
                let client = BridgeClient(endpoint: endpoint, token: currentToken)
                let ws = client.makeWebSocketTask()
                ws.resume()
                self.statusText = "\(self.pcName) (Connecting…)"

                do {
                    while !Task.isCancelled {
                        let message = try await withTaskCancellationHandler {
                            try await ws.receive()
                        } onCancel: {
                            ws.cancel(with: .goingAway, reason: nil)
                        }
                        if !self.isConnected {
                            self.isConnected = true
                            self.statusText = "\(self.pcName) (Connected)"
                            delay = 1_000_000_000
                            Task { [weak self] in
                                await self?.flushQueue()
                            }
                        }
                        if case let .string(text) = message,
                           let decoded = try? WsIncomingMessage.decode(text: text) {
                            switch decoded {
                            case .snapshot(let list):
                                self.items = list
                            case .item(let item):
                                self.items.removeAll { $0.id == item.id }
                                self.items.insert(item, at: 0)
                                if self.items.count > 50 { self.items.removeLast() }
                            case .deleted(let id):
                                self.items.removeAll { $0.id == id }
                            case .cleared:
                                self.items.removeAll()
                            }
                        }
                    }
                } catch {
                    ws.cancel(with: .goingAway, reason: nil)
                    self.isConnected = false
                    self.statusText = "\(self.pcName) (Reconnecting…)"
                    try? await Task.sleep(nanoseconds: delay)
                    delay = min(delay * 2, 10_000_000_000)
                }
            }
        }
    }

    public func handleScannedQR(_ qrString: String) -> Bool {
        do {
            let payload = try PairingPayload.parse(qrString: qrString)
            self.token = payload.token
            self.pcName = payload.name
            self.lastHost = payload.host
            self.lastPort = payload.port
            KeychainStore.save(payload.token, account: "token")
            KeychainStore.save(payload.name, account: "pcName")
            KeychainStore.save(payload.host, account: "lastHost")
            KeychainStore.save("\(payload.port)", account: "lastPort")
            showToast("Paired with \(payload.name)")
            reconnect()
            return true
        } catch {
            showToast("Invalid pairing QR code")
            return false
        }
    }

    public func pasteAndSend(openLink: Bool = false) async {
        let pb = UIPasteboard.general

        if let img = pb.image, let jpeg = img.jpegData(compressionQuality: 0.9) {
            await sendOrQueueFileData(jpeg, fileName: "clipboard-\(timestamp()).jpg", mimeType: "image/jpeg", kind: .image)
            return
        }
        if let url = pb.url {
            await sendOrQueueText(url.absoluteString, kind: .link, open: openLink)
            return
        }
        if let str = pb.string, !str.isEmpty {
            let trimmed = str.trimmingCharacters(in: .whitespacesAndNewlines)
            let isURL = (trimmed.hasPrefix("http://") || trimmed.hasPrefix("https://"))
                && !trimmed.contains(where: \.isWhitespace)
            await sendOrQueueText(str, kind: isURL ? .link : .text, open: openLink && isURL)
            return
        }
        showToast("Clipboard is empty")
    }

    public func sendDraftText(_ text: String, openLink: Bool = false) async {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        let isURL = (trimmed.hasPrefix("http://") || trimmed.hasPrefix("https://"))
            && !trimmed.contains(where: \.isWhitespace)
        await sendOrQueueText(trimmed, kind: isURL ? .link : .text, open: openLink && isURL)
    }

    public func sendPhotoData(_ rawData: Data) async {
        let jpeg = UIImage(data: rawData)?.jpegData(compressionQuality: 0.9) ?? rawData
        await sendOrQueueFileData(jpeg, fileName: "photo-\(timestamp()).jpg", mimeType: "image/jpeg", kind: .image)
    }

    public func sendFile(url: URL) async {
        let granted = url.startAccessingSecurityScopedResource()
        defer { if granted { url.stopAccessingSecurityScopedResource() } }
        do {
            let values = try url.resourceValues(forKeys: [.fileSizeKey])
            if let size = values.fileSize, size > 104_857_600 {
                showToast("File exceeds 100 MB limit")
                return
            }
            let name = url.lastPathComponent.isEmpty ? "document.bin" : url.lastPathComponent
            let mime = UTType(filenameExtension: url.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
            let kind: ItemKind = mime.hasPrefix("image/") ? .image : .file

            if isConnected, let client = makeClient(silent: true) {
                do {
                    _ = try await client.uploadFile(fromFileURL: url, fileName: name, mimeType: mime)
                    hapticSuccess()
                    showToast("Sent \(name)")
                    return
                } catch BridgeClientError.payloadTooLarge {
                    showToast("File exceeds 100 MB limit")
                    return
                } catch BridgeClientError.unauthorized {
                    showToast("Pairing token rejected")
                    return
                } catch {
                    // Fall through to offline queue
                }
            }
            _ = try outbox.enqueueFile(copyingFrom: url, fileName: name, mimeType: mime, kind: kind)
            queuedItems = outbox.load()
            hapticSuccess()
            showToast("Queued \(name)")
        } catch {
            showToast("Failed to queue file")
        }
    }

    public func removeQueuedItem(_ id: String) {
        outbox.remove(id: id)
        queuedItems = outbox.load()
    }

    public func flushQueue() async {
        guard !isFlushingQueue, isConnected, let client = makeClient(silent: true) else { return }
        let pending = outbox.load()
        guard !pending.isEmpty else { return }
        isFlushingQueue = true
        defer { isFlushingQueue = false }

        var sentCount = 0
        for item in pending {
            do {
                if let text = item.textContent {
                    _ = try await client.sendText(text, kind: item.kind, open: item.openLink)
                } else if let blob = item.localBlobName {
                    let fileURL = outbox.blobURL(for: blob)
                    _ = try await client.uploadFile(
                        fromFileURL: fileURL,
                        fileName: item.fileName ?? "file.bin",
                        mimeType: item.mimeType ?? "application/octet-stream"
                    )
                }
                outbox.remove(id: item.id)
                queuedItems = outbox.load()
                sentCount += 1
            } catch {
                break
            }
        }
        if sentCount > 0 {
            hapticSuccess()
            showToast(sentCount == 1 ? "Sent 1 queued item" : "Sent \(sentCount) queued items")
        }
    }

    public func copyItem(_ item: FeedItem) async {
        switch item.kind {
        case .text, .link:
            UIPasteboard.general.string = item.content
            hapticSuccess()
            showToast("Copied")
        case .image:
            guard let client = makeClient() else { return }
            do {
                let url = try await client.downloadFile(id: item.id, fileName: item.fileName ?? "image.png")
                let data = try Data(contentsOf: url)
                if let img = UIImage(data: data) {
                    UIPasteboard.general.image = img
                    hapticSuccess()
                    showToast("Image copied")
                }
            } catch {
                showToast("Download failed")
            }
        case .file:
            await previewDocument(item)
        }
    }

    public func saveImageToPhotos(_ item: FeedItem) async {
        guard let client = makeClient() else { return }
        do {
            let url = try await client.downloadFile(id: item.id, fileName: item.fileName ?? "image.png")
            let data = try Data(contentsOf: url)
            if let img = UIImage(data: data) {
                UIImageWriteToSavedPhotosAlbum(img, nil, nil, nil)
                hapticSuccess()
                showToast("Saved to Photos")
            }
        } catch {
            showToast("Save failed")
        }
    }

    public func previewDocument(_ item: FeedItem) async {
        guard let client = makeClient() else { return }
        do {
            let url = try await client.downloadFile(id: item.id, fileName: item.fileName ?? "file.bin")
            self.previewFileURL = url
        } catch {
            showToast("Download failed")
        }
    }

    public func deleteItem(_ item: FeedItem) async {
        items.removeAll { $0.id == item.id }
        guard let client = makeClient(silent: true) else { return }
        do {
            try await client.deleteItem(id: item.id)
            hapticSuccess()
            showToast("Deleted")
        } catch {
            showToast("Delete failed")
        }
    }

    public func clearAllItems() async {
        items.removeAll()
        guard let client = makeClient(silent: true) else { return }
        do {
            try await client.clearItems()
            hapticSuccess()
            showToast("Cleared")
        } catch {
            showToast("Clear failed")
        }
    }

    public func loadSettings() async {
        guard let client = makeClient(silent: true) else { return }
        if let settings = try? await client.fetchSettings() {
            self.retentionHours = settings.retentionHours ?? 0
        }
    }

    public func setRetentionHours(_ hours: Int) async {
        self.retentionHours = hours
        guard let client = makeClient(silent: true) else { return }
        do {
            let updated = try await client.updateRetentionHours(hours == 0 ? nil : hours)
            self.retentionHours = updated.retentionHours ?? 0
            hapticSuccess()
            showToast(hours == 0 ? "Auto-clear off" : "Auto-clear updated")
        } catch {
            showToast("Failed to save setting")
        }
    }

    private func makeClient(silent: Bool = false) -> BridgeClient? {
        guard isPaired, let ep = currentEndpoint else {
            if !silent { showToast("Not connected to PC") }
            return nil
        }
        return BridgeClient(endpoint: ep, token: token)
    }

    private func sendOrQueueText(_ text: String, kind: ItemKind, open: Bool) async {
        if isConnected, let client = makeClient(silent: true) {
            do {
                _ = try await client.sendText(text, kind: kind, open: open)
                hapticSuccess()
                showToast(open ? "Sent & opened on PC" : "Sent to PC")
                return
            } catch BridgeClientError.unauthorized {
                showToast("Pairing token rejected")
                return
            } catch {
                // Fall through to offline queue
            }
        }
        if (try? outbox.enqueueText(text, kind: kind, openLink: open)) != nil {
            queuedItems = outbox.load()
            hapticSuccess()
            showToast("Queued — sends when PC is online")
        } else {
            showToast("Failed to queue item")
        }
    }

    private func sendOrQueueFileData(_ data: Data, fileName: String, mimeType: String, kind: ItemKind) async {
        if isConnected, let client = makeClient(silent: true) {
            do {
                _ = try await client.uploadFile(data: data, fileName: fileName, mimeType: mimeType)
                hapticSuccess()
                showToast("Sent \(fileName)")
                return
            } catch BridgeClientError.payloadTooLarge {
                showToast("File exceeds 100 MB limit")
                return
            } catch BridgeClientError.unauthorized {
                showToast("Pairing token rejected")
                return
            } catch {
                // Fall through to offline queue
            }
        }
        if (try? outbox.enqueueFile(data: data, fileName: fileName, mimeType: mimeType, kind: kind)) != nil {
            queuedItems = outbox.load()
            hapticSuccess()
            showToast("Queued \(fileName)")
        } else {
            showToast("Failed to queue file")
        }
    }

    private func timestamp() -> String {
        "\(Int(Date().timeIntervalSince1970))"
    }

    private func hapticSuccess() {
        UINotificationFeedbackGenerator().notificationOccurred(.success)
    }

    private func showToast(_ msg: String) {
        toastMessage = msg
        Task {
            try? await Task.sleep(nanoseconds: 2_000_000_000)
            if self.toastMessage == msg { self.toastMessage = nil }
        }
    }
}
#endif
