#if canImport(UIKit)
import PCBridgeCore
import PhotosUI
import QuickLook
import SwiftUI

public struct ContentView: View {
    @ObservedObject var vm: BridgeViewModel
    @State private var selectedPhoto: PhotosPickerItem?
    @State private var showFileImporter = false
    @State private var showSettings = false
    @State private var showScanner = false
    @Environment(\.openURL) private var openURL

    public init(vm: BridgeViewModel) {
        self.vm = vm
    }

    public var body: some View {
        NavigationStack {
            VStack(spacing: 12) {
                HStack(spacing: 10) {
                    Button {
                        Task { await vm.pasteAndSend(openLink: false) }
                    } label: {
                        Label("Paste", systemImage: "doc.on.clipboard")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)

                    Button {
                        Task { await vm.pasteAndSend(openLink: true) }
                    } label: {
                        Image(systemName: "arrow.up.right.square")
                    }
                    .buttonStyle(.bordered)
                    .accessibilityLabel("Paste and open link on PC")

                    PhotosPicker(selection: $selectedPhoto, matching: .images) {
                        Label("Photo", systemImage: "photo")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.bordered)

                    Button {
                        showFileImporter = true
                    } label: {
                        Label("File", systemImage: "doc")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.bordered)
                }
                .padding(.horizontal)

                if vm.items.isEmpty {
                    ContentUnavailableView(
                        vm.isPaired ? "No recent items" : "Pair your PC",
                        systemImage: vm.isPaired ? "tray" : "qrcode.viewfinder",
                        description: Text(vm.isPaired
                            ? "Copy text, screenshots, or files on your PC, or tap Paste / Photo / File above."
                            : "Tap the gear icon to scan the QR code from your Windows system tray.")
                    )
                } else {
                    List(vm.items) { item in
                        FeedRow(item: item, vm: vm, onOpenURL: { url in openURL(url) })
                    }
                    .listStyle(.plain)
                }
            }
            .navigationTitle("PCBridge")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    HStack(spacing: 6) {
                        Circle()
                            .fill(vm.isConnected ? Color.green : Color.orange)
                            .frame(width: 9, height: 9)
                        Text(vm.statusText)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button { showSettings = true } label: {
                        Image(systemName: "gearshape")
                    }
                }
            }
            .overlay(alignment: .bottom) {
                if let toast = vm.toastMessage {
                    Text(toast)
                        .font(.subheadline.weight(.medium))
                        .padding(.horizontal, 16)
                        .padding(.vertical, 10)
                        .background(.ultraThinMaterial, in: Capsule())
                        .padding(.bottom, 18)
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .animation(.easeInOut(duration: 0.2), value: vm.toastMessage)
            .onChange(of: selectedPhoto) { _, newValue in
                guard let newValue else { return }
                Task {
                    if let data = try? await newValue.loadTransferable(type: Data.self) {
                        await vm.sendPhotoData(data)
                    }
                    selectedPhoto = nil
                }
            }
            .fileImporter(isPresented: $showFileImporter, allowedContentTypes: [.item]) { result in
                if case let .success(url) = result {
                    Task { await vm.sendFile(url: url) }
                }
            }
            .quickLookPreview($vm.previewFileURL)
            .sheet(isPresented: $showSettings) {
                SettingsSheet(vm: vm, showScanner: $showScanner)
            }
            .sheet(isPresented: $showScanner) {
                QRScannerView { code in
                    if vm.handleScannedQR(code) {
                        showScanner = false
                        return true
                    }
                    return false
                }
            }
        }
    }
}

private struct FeedRow: View {
    let item: FeedItem
    let vm: BridgeViewModel
    let onOpenURL: (URL) -> Void

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: iconName)
                .font(.title3)
                .foregroundStyle(.tint)
                .frame(width: 28)

            VStack(alignment: .leading, spacing: 3) {
                Text(item.fileName ?? item.content)
                    .font(.body)
                    .lineLimit(2)
                Text(subtitle)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            Spacer()

            switch item.kind {
            case .link:
                if let url = URL(string: item.content) {
                    Button("Open") { onOpenURL(url) }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                }
            case .image:
                Button("Save") { Task { await vm.saveImageToPhotos(item) } }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
            case .file:
                Button("Open") { Task { await vm.previewDocument(item) } }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
            case .text:
                Button("Copy") { Task { await vm.copyItem(item) } }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
            }
        }
        .contentShape(Rectangle())
        .onTapGesture {
            Task { await vm.copyItem(item) }
        }
    }

    private var iconName: String {
        switch item.kind {
        case .text: return "text.quote"
        case .link: return "link"
        case .image: return "photo"
        case .file: return "doc.fill"
        }
    }

    private var subtitle: String {
        let origin = item.source == .pc ? "from PC" : "from iPhone"
        if let bytes = item.sizeBytes {
            let formatted = ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file)
            return "\(origin) · \(formatted)"
        }
        return origin
    }
}

private struct SettingsSheet: View {
    @ObservedObject var vm: BridgeViewModel
    @Binding var showScanner: Bool
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section("Pairing") {
                    Button {
                        dismiss()
                        Task { @MainActor in
                            try? await Task.sleep(for: .milliseconds(350))
                            showScanner = true
                        }
                    } label: {
                        Label("Scan PC QR Code", systemImage: "qrcode.viewfinder")
                    }
                }

                Section("Network (Optional Tailscale / Manual Host)") {
                    TextField("e.g. 100.64.0.5:7878 (blank = auto)", text: $vm.manualHost)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                }

                Section("Apple Shortcut Setup") {
                    if let ep = vm.currentEndpoint {
                        Button("Copy Base URL (\(ep.httpBaseURL.absoluteString))") {
                            UIPasteboard.general.string = ep.httpBaseURL.absoluteString
                        }
                    }
                    if vm.isPaired {
                        Button("Copy Bearer Token") {
                            UIPasteboard.general.string = vm.token
                        }
                    }
                }
            }
            .navigationTitle("Settings")
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Done") { dismiss() }
                }
            }
        }
    }
}
#endif
