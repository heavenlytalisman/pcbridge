#if canImport(UIKit)
import Foundation
import PCBridgeCore
import Security
import SwiftUI
import UIKit
import UniformTypeIdentifiers

@objc(ShareViewController)
public final class ShareViewController: UIViewController {
    private var hostingController: UIHostingController<ShareSheetView>?

    public override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .clear

        let vm = ShareExtensionViewModel(extensionContext: extensionContext)
        let root = ShareSheetView(vm: vm) { [weak self] in
            self?.extensionContext?.completeRequest(returningItems: nil, completionHandler: nil)
        }
        let host = UIHostingController(rootView: root)
        host.view.backgroundColor = .clear
        addChild(host)
        view.addSubview(host.view)
        host.view.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            host.view.topAnchor.constraint(equalTo: view.topAnchor),
            host.view.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            host.view.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            host.view.trailingAnchor.constraint(equalTo: view.trailingAnchor)
        ])
        host.didMove(toParent: self)
        self.hostingController = host
    }
}

private enum ShareStorage {
    private static let hostKey = "pcbridge.share.host"
    private static let tokenKey = "pcbridge.share.token"
    private static let keychainService = "com.heavenlytalisman.pcbridge.share"

    static var host: String {
        get { UserDefaults.standard.string(forKey: hostKey) ?? "" }
        set { UserDefaults.standard.set(newValue, forKey: hostKey) }
    }

    static var token: String {
        get {
            if let saved = loadKeychainToken(), !saved.isEmpty {
                return saved
            }
            if let legacy = UserDefaults.standard.string(forKey: tokenKey), !legacy.isEmpty {
                saveKeychainToken(legacy)
                UserDefaults.standard.removeObject(forKey: tokenKey)
                return legacy
            }
            return ""
        }
        set {
            UserDefaults.standard.removeObject(forKey: tokenKey)
            saveKeychainToken(newValue)
        }
    }

    private static func loadKeychainToken() -> String? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: keychainService,
            kSecAttrAccount as String: tokenKey,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne
        ]
        var result: AnyObject?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
              let data = result as? Data else {
            return nil
        }
        return String(data: data, encoding: .utf8)
    }

    private static func saveKeychainToken(_ value: String) {
        let baseQuery: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: keychainService,
            kSecAttrAccount as String: tokenKey
        ]
        SecItemDelete(baseQuery as CFDictionary)
        guard !value.isEmpty, let data = value.data(using: .utf8) else { return }
        var item = baseQuery
        item[kSecValueData as String] = data
        item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        SecItemAdd(item as CFDictionary, nil)
    }
}

@MainActor
private final class ShareExtensionViewModel: ObservableObject {
    enum Phase: Equatable {
        case needsSetup
        case sending(String)
        case done(String)
        case failed(String)
    }

    @Published var phase: Phase = .needsSetup
    @Published var hostInput: String = ShareStorage.host
    @Published var tokenInput: String = ShareStorage.token
    @Published var setupHint: String?

    private weak var extensionContext: NSExtensionContext?
    private var didStart = false

    init(extensionContext: NSExtensionContext?) {
        self.extensionContext = extensionContext
        if !ShareStorage.host.isEmpty && !ShareStorage.token.isEmpty {
            self.phase = .sending("Preparing…")
        }
    }

    func onAppear(onFinish: @escaping @MainActor () -> Void) {
        guard !didStart else { return }
        didStart = true
        if !ShareStorage.host.isEmpty && !ShareStorage.token.isEmpty {
            Task { await sendSharedItems(onFinish: onFinish) }
        }
    }

    func pasteConfigFromClipboard() {
        guard let raw = UIPasteboard.general.string?.trimmingCharacters(in: .whitespacesAndNewlines),
              !raw.isEmpty else {
            setupHint = "Clipboard is empty"
            return
        }
        if let payload = try? PairingPayload.parse(qrString: raw) {
            hostInput = "\(payload.host):\(payload.port)"
            tokenInput = payload.token
            setupHint = "Loaded config for \(payload.name)"
        } else {
            setupHint = "Copy Share Sheet config from PCBridge Settings first"
        }
    }

    func saveAndSend(onFinish: @escaping @MainActor () -> Void) {
        let cleanHost = hostInput.trimmingCharacters(in: .whitespacesAndNewlines)
        let cleanToken = tokenInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard ServerEndpoint.resolve(discoveredHost: nil, discoveredPort: nil, manualHost: cleanHost) != nil else {
            setupHint = "Enter a valid host like 192.168.1.4:7878"
            return
        }
        guard !cleanToken.isEmpty else {
            setupHint = "Token cannot be empty"
            return
        }
        ShareStorage.host = cleanHost
        ShareStorage.token = cleanToken
        setupHint = nil
        Task { await sendSharedItems(onFinish: onFinish) }
    }

    func openSetup() {
        hostInput = ShareStorage.host
        tokenInput = ShareStorage.token
        phase = .needsSetup
    }

    func sendSharedItems(onFinish: @escaping @MainActor () -> Void) async {
        guard let endpoint = ServerEndpoint.resolve(
            discoveredHost: nil,
            discoveredPort: nil,
            manualHost: ShareStorage.host
        ), !ShareStorage.token.isEmpty else {
            phase = .needsSetup
            return
        }

        let client = BridgeClient(endpoint: endpoint, token: ShareStorage.token)
        let providers = extractProviders()
        guard !providers.isEmpty else {
            phase = .failed("Nothing supported to share")
            return
        }

        var sentCount = 0
        var lastLabel = "item"

        for provider in providers {
            do {
                if let uploadedName = try await uploadProvider(provider, client: client) {
                    sentCount += 1
                    lastLabel = uploadedName
                }
            } catch BridgeClientError.unauthorized {
                phase = .failed("Token rejected — check Settings")
                return
            } catch BridgeClientError.payloadTooLarge {
                phase = .failed("File exceeds 100 MB limit")
                return
            } catch {
                phase = .failed("Could not reach \(endpoint.host):\(endpoint.port)")
                return
            }
        }

        if sentCount > 0 {
            let summary = sentCount == 1 ? "Sent \(lastLabel)" : "Sent \(sentCount) items"
            phase = .done(summary)
            try? await Task.sleep(for: .milliseconds(650))
            onFinish()
        } else {
            phase = .failed("Unsupported item type")
        }
    }

    private func extractProviders() -> [NSItemProvider] {
        guard let items = extensionContext?.inputItems as? [NSExtensionItem] else { return [] }
        return items.flatMap { $0.attachments ?? [] }
    }

    private func uploadProvider(_ provider: NSItemProvider, client: BridgeClient) async throws -> String? {
        // 1. Concrete file URL (PDFs, WhatsApp documents, ZIPs, photos as files)
        if provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
            if let fileURL = try await loadFileCopy(provider: provider, typeID: UTType.fileURL.identifier) {
                defer { try? FileManager.default.removeItem(at: fileURL) }
                let name = fileURL.lastPathComponent.isEmpty ? "document.bin" : fileURL.lastPathComponent
                let mime = UTType(filenameExtension: fileURL.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
                phase = .sending("Sending \(name)…")
                _ = try await client.uploadFile(fromFileURL: fileURL, fileName: name, mimeType: mime)
                return name
            }
        }

        // 2. Direct PDF / generic data attachment (WhatsApp often shares PDFs as com.adobe.pdf)
        if provider.hasItemConformingToTypeIdentifier(UTType.pdf.identifier) {
            if let fileURL = try await loadFileCopy(provider: provider, typeID: UTType.pdf.identifier, fallbackExt: "pdf") {
                defer { try? FileManager.default.removeItem(at: fileURL) }
                let name = fileURL.lastPathComponent
                phase = .sending("Sending \(name)…")
                _ = try await client.uploadFile(fromFileURL: fileURL, fileName: name, mimeType: "application/pdf")
                return name
            }
        }

        // 3. Images (convert HEIC/UIImage to JPEG for pure-Rust PC clipboard compatibility)
        if provider.hasItemConformingToTypeIdentifier(UTType.image.identifier) {
            if let jpeg = try await loadImageAsJPEG(provider: provider) {
                let name = "shared-\(Int(Date().timeIntervalSince1970)).jpg"
                phase = .sending("Sending photo…")
                _ = try await client.uploadFile(data: jpeg, fileName: name, mimeType: "image/jpeg")
                return "photo"
            }
        }

        // 4. Web URLs (Safari, Chrome, WhatsApp links)
        if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
            if let url = try await loadURL(provider: provider), !url.isFileURL {
                phase = .sending("Sending link…")
                _ = try await client.sendText(url.absoluteString, kind: .link, open: false)
                return "link"
            }
        }

        // 5. Plain text
        if provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) {
            if let text = try await loadText(provider: provider), !text.isEmpty {
                phase = .sending("Sending text…")
                _ = try await client.sendText(text, kind: nil, open: false)
                return "text"
            }
        }

        // 6. Fallback for any other binary document type
        if let firstType = provider.registeredTypeIdentifiers.first,
           let fileURL = try await loadFileCopy(provider: provider, typeID: firstType) {
            defer { try? FileManager.default.removeItem(at: fileURL) }
            let name = fileURL.lastPathComponent
            let mime = UTType(filenameExtension: fileURL.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
            phase = .sending("Sending \(name)…")
            _ = try await client.uploadFile(fromFileURL: fileURL, fileName: name, mimeType: mime)
            return name
        }

        return nil
    }

    private func loadFileCopy(provider: NSItemProvider, typeID: String, fallbackExt: String? = nil) async throws -> URL? {
        try await withCheckedThrowingContinuation { cont in
            provider.loadFileRepresentation(forTypeIdentifier: typeID) { url, error in
                if let error {
                    cont.resume(throwing: error)
                    return
                }
                guard let url else {
                    cont.resume(returning: nil)
                    return
                }
                var fileName = url.lastPathComponent
                if let ext = fallbackExt, !fileName.lowercased().hasSuffix(".\(ext)") {
                    fileName = fileName.isEmpty ? "document.\(ext)" : "\(fileName).\(ext)"
                }
                let dest = FileManager.default.temporaryDirectory
                    .appendingPathComponent("\(UUID().uuidString)-\(fileName)")
                do {
                    try FileManager.default.copyItem(at: url, to: dest)
                    cont.resume(returning: dest)
                } catch {
                    cont.resume(throwing: error)
                }
            }
        }
    }

    private func loadImageAsJPEG(provider: NSItemProvider) async throws -> Data? {
        if let fileURL = try await loadFileCopy(provider: provider, typeID: UTType.image.identifier) {
            defer { try? FileManager.default.removeItem(at: fileURL) }
            let data = try Data(contentsOf: fileURL)
            return UIImage(data: data)?.jpegData(compressionQuality: 0.9) ?? data
        }
        return nil
    }

    private func loadURL(provider: NSItemProvider) async throws -> URL? {
        try await withCheckedThrowingContinuation { cont in
            provider.loadItem(forTypeIdentifier: UTType.url.identifier, options: nil) { item, error in
                if let error {
                    cont.resume(throwing: error)
                } else if let url = item as? URL {
                    cont.resume(returning: url)
                } else if let str = item as? String, let url = URL(string: str) {
                    cont.resume(returning: url)
                } else {
                    cont.resume(returning: nil)
                }
            }
        }
    }

    private func loadText(provider: NSItemProvider) async throws -> String? {
        try await withCheckedThrowingContinuation { cont in
            provider.loadItem(forTypeIdentifier: UTType.plainText.identifier, options: nil) { item, error in
                if let error {
                    cont.resume(throwing: error)
                } else if let str = item as? String {
                    cont.resume(returning: str)
                } else {
                    cont.resume(returning: nil)
                }
            }
        }
    }
}

private struct ShareSheetView: View {
    @ObservedObject var vm: ShareExtensionViewModel
    let onClose: @MainActor () -> Void

    var body: some View {
        ZStack {
            Color.black.opacity(0.45)
                .ignoresSafeArea()
                .onTapGesture { onClose() }

            VStack(alignment: .leading, spacing: 16) {
                HStack {
                    Text("PCBridge")
                        .font(.system(size: 16, weight: .medium))
                        .foregroundStyle(Color(red: 0.93, green: 0.93, blue: 0.93))
                    Spacer()
                    Button("Close") { onClose() }
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(Color(red: 0.63, green: 0.63, blue: 0.65))
                }

                switch vm.phase {
                case .needsSetup:
                    setupBody
                case .sending(let msg):
                    HStack(spacing: 12) {
                        ProgressView().tint(Color(red: 0.93, green: 0.93, blue: 0.93))
                        Text(msg)
                            .font(.system(size: 14, weight: .regular))
                            .foregroundStyle(Color(red: 0.93, green: 0.93, blue: 0.93))
                            .lineLimit(1)
                    }
                    .padding(.vertical, 8)
                case .done(let msg):
                    HStack(spacing: 10) {
                        Image(systemName: "checkmark.circle.fill")
                            .foregroundStyle(Color(red: 0.30, green: 0.76, blue: 0.54))
                        Text(msg)
                            .font(.system(size: 14, weight: .medium))
                            .foregroundStyle(Color(red: 0.93, green: 0.93, blue: 0.93))
                            .lineLimit(1)
                    }
                    .padding(.vertical, 8)
                case .failed(let msg):
                    VStack(alignment: .leading, spacing: 12) {
                        Text(msg)
                            .font(.system(size: 13, weight: .regular))
                            .foregroundStyle(Color(red: 0.90, green: 0.28, blue: 0.30))
                        HStack(spacing: 8) {
                            Button("Retry") {
                                Task { await vm.sendSharedItems(onFinish: onClose) }
                            }
                            .buttonStyle(.borderedProminent)
                            Button("Edit PC") { vm.openSetup() }
                                .buttonStyle(.bordered)
                        }
                    }
                }
            }
            .padding(20)
            .frame(maxWidth: 340)
            .background(
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .fill(Color(red: 0.10, green: 0.10, blue: 0.11))
                    .overlay(
                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                            .stroke(Color.white.opacity(0.08), lineWidth: 1)
                    )
            )
            .padding(.horizontal, 20)
        }
        .onAppear { vm.onAppear(onFinish: onClose) }
    }

    private var setupBody: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("One-time Share Sheet setup (Free Apple ID)")
                .font(.system(size: 12, weight: .regular))
                .foregroundStyle(Color(red: 0.63, green: 0.63, blue: 0.65))

            Button {
                vm.pasteConfigFromClipboard()
            } label: {
                Text("Paste config from PCBridge")
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(Color(red: 0.93, green: 0.93, blue: 0.93))
                    .frame(maxWidth: .infinity)
                    .frame(height: 36)
                    .background(
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .fill(Color(red: 0.14, green: 0.14, blue: 0.15))
                            .overlay(
                                RoundedRectangle(cornerRadius: 8, style: .continuous)
                                    .stroke(Color.white.opacity(0.08), lineWidth: 1)
                            )
                    )
            }

            TextField("192.168.1.4:7878", text: $vm.hostInput)
                .font(.system(size: 13, design: .monospaced))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .padding(10)
                .background(Color(red: 0.14, green: 0.14, blue: 0.15), in: RoundedRectangle(cornerRadius: 8))
                .foregroundStyle(Color(red: 0.93, green: 0.93, blue: 0.93))

            SecureField("Bearer token", text: $vm.tokenInput)
                .font(.system(size: 13, design: .monospaced))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .padding(10)
                .background(Color(red: 0.14, green: 0.14, blue: 0.15), in: RoundedRectangle(cornerRadius: 8))
                .foregroundStyle(Color(red: 0.93, green: 0.93, blue: 0.93))

            if let hint = vm.setupHint {
                Text(hint)
                    .font(.system(size: 12))
                    .foregroundStyle(Color(red: 0.63, green: 0.63, blue: 0.65))
            }

            Button {
                vm.saveAndSend(onFinish: onClose)
            } label: {
                Text("Save and send")
                    .font(.system(size: 14, weight: .medium))
                    .foregroundStyle(Color(red: 0.08, green: 0.08, blue: 0.08))
                    .frame(maxWidth: .infinity)
                    .frame(height: 40)
                    .background(
                        RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .fill(Color(red: 0.93, green: 0.93, blue: 0.93))
                    )
            }
        }
    }
}
#endif
