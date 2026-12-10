#if canImport(UIKit)
import PCBridgeCore
import PhotosUI
import QuickLook
import SwiftUI

private enum Palette {
    // Graphite neutral ramp (adaptive dark / light)
    static let background = Color(uiColor: UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0x141415) : UIColor(hex: 0xFAFAFA)
    })
    static let card = Color(uiColor: UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0x19191B) : UIColor(hex: 0xFFFFFF)
    })
    static let raised = Color(uiColor: UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0x232325) : UIColor(hex: 0xF4F4F5)
    })
    static let textPrimary = Color(uiColor: UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0xEDEDED) : UIColor(hex: 0x171717)
    })
    static let textSecondary = Color(uiColor: UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0xA1A1A6) : UIColor(hex: 0x525252)
    })
    static let textMuted = Color(uiColor: UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0x85858B) : UIColor(hex: 0x737373)
    })
    static let hairline = textPrimary.opacity(0.08)
    static let statusConnected = Color(uiColor: UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0x4CC38A) : UIColor(hex: 0x16A34A)
    })
    static let statusWaiting = Color(uiColor: UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0xD99B3C) : UIColor(hex: 0xB45309)
    })
    static let primaryFill = Color(uiColor: UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0xEDEDED) : UIColor(hex: 0x171717)
    })
    static let primaryLabel = Color(uiColor: UIColor { tc in
        tc.userInterfaceStyle == .dark ? UIColor(hex: 0x141415) : UIColor(hex: 0xFAFAFA)
    })
}

private extension UIColor {
    convenience init(hex: UInt32) {
        let r = CGFloat((hex >> 16) & 0xFF) / 255.0
        let g = CGFloat((hex >> 8) & 0xFF) / 255.0
        let b = CGFloat(hex & 0xFF) / 255.0
        self.init(red: r, green: g, blue: b, alpha: 1.0)
    }
}

private struct SubtlePressStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed ? 0.98 : 1.0)
            .opacity(configuration.isPressed ? 0.88 : 1.0)
            .animation(.easeOut(duration: 0.14), value: configuration.isPressed)
    }
}

private enum FeedCategory: String, CaseIterable, Identifiable {
    case all, text, link, image, file
    var id: String { rawValue }
    var label: String {
        switch self {
        case .all: return "All"
        case .text: return "Text"
        case .link: return "Links"
        case .image: return "Images"
        case .file: return "Docs"
        }
    }
    func matches(_ item: FeedItem) -> Bool {
        switch self {
        case .all: return true
        case .text: return item.kind == .text
        case .link: return item.kind == .link
        case .image: return item.kind == .image
        case .file: return item.kind == .file
        }
    }
}

public struct ContentView: View {
    @ObservedObject var vm: BridgeViewModel
    @State private var selectedCategory: FeedCategory = .all
    @State private var showRecent: Bool = false
    @State private var draftInput: String = ""
    @FocusState private var isDraftFocused: Bool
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
            ZStack {
                Palette.background
                    .ignoresSafeArea()
                    .onTapGesture { isDraftFocused = false }

                VStack(spacing: 16) {
                    headerBar
                    transferDock
                    if !vm.queuedItems.isEmpty {
                        queuedSection
                    }
                    feedSection
                }
                .padding(.horizontal, 16)
                .padding(.top, 12)
            }
            .toolbar(.hidden, for: .navigationBar)
            .toolbar {
                ToolbarItemGroup(placement: .keyboard) {
                    Spacer()
                    Button("Done") { isDraftFocused = false }
                }
            }
            .overlay(alignment: .bottom) {
                if let toast = vm.toastMessage {
                    Text(toast)
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(Palette.textPrimary)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 12)
                        .background(
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .fill(Palette.raised)
                                .overlay(
                                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                                        .stroke(Palette.hairline, lineWidth: 1)
                                )
                        )
                        .padding(.bottom, 20)
                        .transition(.opacity.combined(with: .offset(y: 8)))
                }
            }
            .animation(.easeOut(duration: 0.18), value: vm.toastMessage)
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

    private var headerBar: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text("PCBridge")
                    .font(.system(size: 18, weight: .medium))
                    .foregroundStyle(Palette.textPrimary)

                HStack(spacing: 8) {
                    Circle()
                        .fill(vm.isConnected ? Palette.statusConnected : Palette.statusWaiting)
                        .frame(width: 8, height: 8)
                    Text(connectionReadout)
                        .font(.system(size: 12, weight: .regular, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(Palette.textMuted)
                        .lineLimit(1)
                }
            }

            Spacer()

            Button {
                showSettings = true
            } label: {
                Image(systemName: "slider.horizontal.3")
                    .font(.system(size: 16, weight: .regular))
                    .foregroundStyle(Palette.textSecondary)
                    .frame(width: 36, height: 36)
                    .background(
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .fill(Palette.card)
                            .overlay(
                                RoundedRectangle(cornerRadius: 8, style: .continuous)
                                    .stroke(Palette.hairline, lineWidth: 1)
                            )
                    )
            }
            .buttonStyle(SubtlePressStyle())
            .accessibilityLabel("Settings")
        }
        .padding(.vertical, 4)
    }

    private var connectionReadout: String {
        if !vm.isPaired { return "Not paired" }
        let port = vm.currentEndpoint?.port ?? 7878
        if vm.isConnected {
            return "\(vm.pcName) · \(port)"
        }
        return "\(vm.pcName) · reconnecting"
    }

    private var transferDock: some View {
        VStack(spacing: 8) {
            HStack(spacing: 8) {
                TextField(vm.isConnected ? "Write note or link" : "Draft note or link (sends when PC connects)", text: $draftInput)
                    .font(.system(size: 13, weight: .regular))
                    .foregroundStyle(Palette.textPrimary)
                    .focused($isDraftFocused)
                    .padding(.horizontal, 12)
                    .frame(height: 36)
                    .background(
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .fill(Palette.raised)
                            .overlay(
                                RoundedRectangle(cornerRadius: 8, style: .continuous)
                                    .stroke(Palette.hairline, lineWidth: 1)
                            )
                    )
                    .submitLabel(.send)
                    .onSubmit {
                        let text = draftInput
                        draftInput = ""
                        isDraftFocused = false
                        Task { await vm.sendDraftText(text) }
                    }

                Button {
                    let text = draftInput
                    draftInput = ""
                    isDraftFocused = false
                    Task { await vm.sendDraftText(text) }
                } label: {
                    Text(vm.isConnected ? "Send" : "Queue")
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(Palette.textPrimary)
                        .padding(.horizontal, 12)
                        .frame(height: 36)
                        .background(
                            RoundedRectangle(cornerRadius: 8, style: .continuous)
                                .fill(Palette.raised)
                                .overlay(
                                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                                        .stroke(Palette.hairline, lineWidth: 1)
                                )
                        )
                }
                .buttonStyle(SubtlePressStyle())
                .disabled(draftInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }

            Button {
                Task { await vm.pasteAndSend(openLink: false) }
            } label: {
                HStack(spacing: 8) {
                    Image(systemName: vm.isConnected ? "arrow.up.circle" : "tray.and.arrow.up")
                        .font(.system(size: 16, weight: .medium))
                    Text(vm.isConnected ? "Paste to PC" : "Queue clipboard")
                        .font(.system(size: 15, weight: .medium))
                }
                .foregroundStyle(Palette.primaryLabel)
                .frame(maxWidth: .infinity)
                .frame(height: 44)
                .background(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(Palette.primaryFill)
                )
            }
            .buttonStyle(SubtlePressStyle())

            HStack(spacing: 8) {
                Button {
                    Task { await vm.pasteAndSend(openLink: true) }
                } label: {
                    DockSecondaryLabel(title: "Open link", systemImage: "arrow.up.right")
                }
                .buttonStyle(SubtlePressStyle())

                PhotosPicker(selection: $selectedPhoto, matching: .images) {
                    DockSecondaryLabel(title: "Photo", systemImage: "photo")
                }
                .buttonStyle(SubtlePressStyle())

                Button {
                    showFileImporter = true
                } label: {
                    DockSecondaryLabel(title: "File", systemImage: "doc")
                }
                .buttonStyle(SubtlePressStyle())
            }
        }
        .padding(12)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(Palette.card)
                .overlay(
                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                        .stroke(Palette.hairline, lineWidth: 1)
                )
        )
    }

    private var filteredItems: [FeedItem] {
        vm.items.filter { selectedCategory.matches($0) }
    }

    private func categoryCount(_ cat: FeedCategory) -> Int {
        if cat == .all { return vm.items.count }
        return vm.items.reduce(0) { $0 + (cat.matches($1) ? 1 : 0) }
    }

    private var categoryTabs: some View {
        HStack(spacing: 4) {
            ForEach(FeedCategory.allCases) { cat in
                let isSelected = selectedCategory == cat
                let count = categoryCount(cat)
                Button {
                    withAnimation(.easeOut(duration: 0.14)) {
                        selectedCategory = cat
                    }
                } label: {
                    HStack(spacing: 4) {
                        Text(cat.label)
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(isSelected ? Palette.textPrimary : Palette.textMuted)
                            .lineLimit(1)
                            .minimumScaleFactor(0.85)
                        if cat != .all && count > 0 {
                            Text("\(count)")
                                .font(.system(size: 11, weight: .regular, design: .monospaced))
                                .monospacedDigit()
                                .foregroundStyle(Palette.textMuted)
                                .lineLimit(1)
                        }
                    }
                    .frame(maxWidth: .infinity)
                    .frame(height: 30)
                    .contentShape(Rectangle())
                    .background(
                        RoundedRectangle(cornerRadius: 6, style: .continuous)
                            .fill(isSelected ? Palette.raised : Color.clear)
                            .overlay(
                                RoundedRectangle(cornerRadius: 6, style: .continuous)
                                    .stroke(isSelected ? Palette.hairline : Color.clear, lineWidth: 1)
                            )
                    )
                }
                .buttonStyle(.plain)
            }
        }
        .padding(4)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(Palette.card)
                .overlay(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .stroke(Palette.hairline, lineWidth: 1)
                )
        )
    }

    private var queuedSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                HStack(spacing: 6) {
                    Text("Queued")
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(Palette.textSecondary)
                    Text("\(vm.queuedItems.count)")
                        .font(.system(size: 12, weight: .regular, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(Palette.statusWaiting)
                }
                Spacer()
                if vm.isConnected {
                    Button("Send now") {
                        Task { await vm.flushQueue() }
                    }
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(Palette.textPrimary)
                } else {
                    Text("Sends when PC connects")
                        .font(.system(size: 11, weight: .regular))
                        .foregroundStyle(Palette.textMuted)
                }
            }
            .padding(.horizontal, 4)

            VStack(spacing: 0) {
                ForEach(Array(vm.queuedItems.enumerated()), id: \.element.id) { idx, q in
                    HStack(spacing: 12) {
                        Image(systemName: q.kind == .image ? "photo" : q.kind == .file ? "doc" : q.kind == .link ? "link" : "text.alignleft")
                            .font(.system(size: 15, weight: .regular))
                            .foregroundStyle(Palette.statusWaiting)
                            .frame(width: 24)
                        Text(q.displayTitle)
                            .font(.system(size: 13, weight: .regular))
                            .foregroundStyle(Palette.textPrimary)
                            .lineLimit(1)
                        Spacer()
                        Button {
                            vm.removeQueuedItem(q.id)
                        } label: {
                            Image(systemName: "xmark")
                                .font(.system(size: 11, weight: .medium))
                                .foregroundStyle(Palette.textMuted)
                                .frame(width: 28, height: 28)
                        }
                        .buttonStyle(.plain)
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    if idx < vm.queuedItems.count - 1 {
                        Rectangle().fill(Palette.hairline).frame(height: 1).padding(.leading, 48)
                    }
                }
            }
            .background(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(Palette.card)
                    .overlay(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .stroke(Palette.hairline, lineWidth: 1)
                    )
            )
        }
    }

    private var feedSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Button {
                    isDraftFocused = false
                    withAnimation(.easeOut(duration: 0.18)) {
                        showRecent.toggle()
                    }
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: "chevron.right")
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(Palette.textMuted)
                            .rotationEffect(.degrees(showRecent ? 90 : 0))
                        Text("Recent")
                            .font(.system(size: 13, weight: .medium))
                            .foregroundStyle(Palette.textSecondary)
                        Spacer()
                        Text("\(vm.items.count)")
                            .font(.system(size: 12, weight: .regular, design: .monospaced))
                            .monospacedDigit()
                            .foregroundStyle(Palette.textMuted)
                    }
                    .padding(.horizontal, 12)
                    .frame(height: 36)
                    .contentShape(Rectangle())
                    .background(
                        RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .fill(Palette.card)
                            .overlay(
                                RoundedRectangle(cornerRadius: 10, style: .continuous)
                                    .stroke(Palette.hairline, lineWidth: 1)
                            )
                    )
                }
                .buttonStyle(.plain)

                if showRecent && !vm.items.isEmpty {
                    Button("Clear") {
                        Task { await vm.clearAllItems() }
                    }
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(Palette.textMuted)
                    .padding(.horizontal, 10)
                    .frame(height: 36)
                    .background(
                        RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .fill(Palette.card)
                            .overlay(
                                RoundedRectangle(cornerRadius: 10, style: .continuous)
                                    .stroke(Palette.hairline, lineWidth: 1)
                            )
                    )
                }
            }

            if !showRecent && !isDraftFocused {
                AsciiStageView(
                    isConnected: vm.isConnected,
                    pcName: vm.pcName,
                    queuedCount: vm.queuedItems.count
                )
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Palette.card)
                    .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .overlay(
                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                            .stroke(Palette.hairline, lineWidth: 1)
                    )
                    .padding(.top, 4)
                    .padding(.bottom, 8)
                    .transition(.opacity)
                    .onTapGesture { isDraftFocused = false }
            }

            if showRecent {
                categoryTabs

                if filteredItems.isEmpty {
                    emptyState
                } else {
                    let sections = FeedItem.groupByRecency(filteredItems)
                    List {
                        ForEach(sections) { section in
                            Section {
                                ForEach(section.items) { item in
                                    FeedRow(item: item, vm: vm, onOpenURL: { url in openURL(url) })
                                        .listRowInsets(EdgeInsets(top: 0, leading: 0, bottom: 0, trailing: 0))
                                        .listRowBackground(Palette.card)
                                        .listRowSeparatorTint(Palette.hairline)
                                        .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                                            Button(role: .destructive) {
                                                Task { await vm.deleteItem(item) }
                                            } label: {
                                                Label("Delete", systemImage: "trash")
                                            }
                                        }
                                }
                            } header: {
                                Text(section.title)
                                    .font(.system(size: 11, weight: .regular, design: .monospaced))
                                    .foregroundStyle(Palette.textMuted)
                                    .textCase(nil)
                            }
                        }
                    }
                    .listStyle(.insetGrouped)
                    .scrollContentBackground(.hidden)
                    .contentMargins(.horizontal, 0, for: .scrollContent)
                    .contentMargins(.top, 4, for: .scrollContent)
                    .scrollIndicators(.hidden)
                    .scrollDismissesKeyboard(.interactively)
                }
            }
        }
        .frame(maxHeight: .infinity, alignment: .top)
    }

    private var emptyState: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(vm.isPaired
                 ? (vm.items.isEmpty ? "Ready for transfers" : "No \(selectedCategory.label.lowercased()) yet")
                 : "Pair with your PC")
                .font(.system(size: 15, weight: .medium))
                .foregroundStyle(Palette.textPrimary)
            Text(vm.isPaired
                 ? (vm.items.isEmpty
                    ? "Copy text, a screenshot, or a file on your PC to see it here, or send from above."
                    : "Items in this category will appear here automatically.")
                 : "Open Settings to scan the QR code from your Windows system tray.")
                .font(.system(size: 13, weight: .regular))
                .foregroundStyle(Palette.textSecondary)
                .fixedSize(horizontal: false, vertical: true)

            if !vm.isPaired {
                Button {
                    showScanner = true
                } label: {
                    Text("Scan QR code")
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(Palette.textPrimary)
                        .padding(.horizontal, 12)
                        .frame(height: 36)
                        .background(
                            RoundedRectangle(cornerRadius: 8, style: .continuous)
                                .fill(Palette.raised)
                                .overlay(
                                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                                        .stroke(Palette.hairline, lineWidth: 1)
                                )
                        )
                }
                .buttonStyle(SubtlePressStyle())
                .padding(.top, 4)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(20)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(Palette.card)
                .overlay(
                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                        .stroke(Palette.hairline, lineWidth: 1)
                )
        )
    }
}

private struct DockSecondaryLabel: View {
    let title: String
    let systemImage: String

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: systemImage)
                .font(.system(size: 14, weight: .regular))
                .foregroundStyle(Palette.textMuted)
            Text(title)
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(Palette.textPrimary)
                .lineLimit(1)
        }
        .frame(maxWidth: .infinity)
        .frame(height: 36)
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(Palette.raised)
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .stroke(Palette.hairline, lineWidth: 1)
                )
        )
    }
}

private struct FeedRow: View {
    let item: FeedItem
    let vm: BridgeViewModel
    let onOpenURL: (URL) -> Void

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            Image(systemName: iconName)
                .font(.system(size: 16, weight: .regular))
                .foregroundStyle(Palette.textMuted)
                .frame(width: 24, alignment: .center)

            VStack(alignment: .leading, spacing: 4) {
                Text(item.fileName ?? item.content)
                    .font(.system(size: 14, weight: .regular))
                    .foregroundStyle(Palette.textPrimary)
                    .lineLimit(2)

                HStack(spacing: 8) {
                    Text(item.source == .pc ? "PC" : "iOS")
                        .font(.system(size: 11, weight: .medium, design: .monospaced))
                        .foregroundStyle(Palette.textSecondary)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(
                            RoundedRectangle(cornerRadius: 4, style: .continuous)
                                .fill(Palette.raised)
                                .overlay(
                                    RoundedRectangle(cornerRadius: 4, style: .continuous)
                                        .stroke(Palette.hairline, lineWidth: 1)
                                )
                        )

                    Text(metaText)
                        .font(.system(size: 12, weight: .regular, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(Palette.textMuted)
                }
            }

            Spacer(minLength: 8)

            rowAction
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .contentShape(Rectangle())
        .onTapGesture {
            Task { await vm.copyItem(item) }
        }
    }

    @ViewBuilder
    private var rowAction: some View {
        switch item.kind {
        case .link:
            if let url = URL(string: item.content) {
                actionButton("Open") { onOpenURL(url) }
            }
        case .image:
            actionButton("Save") { Task { await vm.saveImageToPhotos(item) } }
        case .file:
            actionButton("Open") { Task { await vm.previewDocument(item) } }
        case .text:
            actionButton("Copy") { Task { await vm.copyItem(item) } }
        }
    }

    private func actionButton(_ label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(label)
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(Palette.textPrimary)
                .padding(.horizontal, 12)
                .frame(height: 32)
                .background(
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
                        .fill(Palette.raised)
                        .overlay(
                            RoundedRectangle(cornerRadius: 6, style: .continuous)
                                .stroke(Palette.hairline, lineWidth: 1)
                        )
                )
        }
        .buttonStyle(SubtlePressStyle())
    }

    private var iconName: String {
        switch item.kind {
        case .text: return "text.alignleft"
        case .link: return "link"
        case .image: return "photo"
        case .file: return "doc"
        }
    }

    private var metaText: String {
        let time = Self.timeFormatter.string(from: Date(timeIntervalSince1970: TimeInterval(item.createdAtMs) / 1000.0))
        if let bytes = item.sizeBytes {
            let formatted = ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file)
            return "\(formatted) · \(time)"
        }
        return time
    }

    private static let timeFormatter: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "HH:mm"
        return f
    }()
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
                        Label("Scan PC QR code", systemImage: "qrcode.viewfinder")
                    }
                }

                Section("Auto-clear recent") {
                    Picker("Clear items older than", selection: Binding(
                        get: { vm.retentionHours },
                        set: { newVal in Task { await vm.setRetentionHours(newVal) } }
                    )) {
                        Text("Never").tag(0)
                        Text("24 hours").tag(24)
                        Text("3 days").tag(72)
                        Text("7 days").tag(168)
                        Text("30 days").tag(720)
                    }
                }

                Section("Manual host (optional Tailscale IP)") {
                    TextField("100.64.0.5:7878", text: $vm.manualHost)
                        .font(.system(size: 14, design: .monospaced))
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                }

                Section("Share Sheet (WhatsApp / Safari / Photos)") {
                    if let ep = vm.currentEndpoint, vm.isPaired {
                        Button("Copy config for Share Sheet") {
                            let payload = PairingPayload(
                                host: ep.host,
                                port: ep.port,
                                token: vm.token,
                                name: vm.pcName
                            )
                            if let data = try? JSONEncoder().encode(payload),
                               let json = String(data: data, encoding: .utf8) {
                                UIPasteboard.general.string = json
                            }
                        }
                    }
                    if let ep = vm.currentEndpoint {
                        Button("Copy base URL (\(ep.httpBaseURL.absoluteString))") {
                            UIPasteboard.general.string = ep.httpBaseURL.absoluteString
                        }
                    }
                    if vm.isPaired {
                        Button("Copy bearer token") {
                            UIPasteboard.general.string = vm.token
                        }
                    }
                }
            }
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .task { await vm.loadSettings() }
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Done") { dismiss() }
                }
            }
        }
    }
}
#endif
