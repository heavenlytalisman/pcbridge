#if canImport(Network)
import Foundation
import Network

@MainActor
public final class BonjourBrowser: ObservableObject {
    @Published public private(set) var discoveredHost: String?
    @Published public private(set) var discoveredPort: Int?
    @Published public private(set) var discoveredName: String?

    private var browser: NWBrowser?
    private var resolver: NWConnection?

    public init() {}

    public func start() {
        stop()
        let params = NWParameters.tcp
        params.includePeerToPeer = true
        let browser = NWBrowser(for: .bonjour(type: "_pcbridge._tcp", domain: nil), using: params)
        browser.browseResultsChangedHandler = { [weak self] results, _ in
            guard let endpoint = results.first?.endpoint else { return }
            Task { @MainActor [weak self] in
                self?.resolve(endpoint: endpoint)
            }
        }
        browser.start(queue: .main)
        self.browser = browser
    }

    public func stop() {
        resolver?.cancel()
        resolver = nil
        browser?.cancel()
        browser = nil
    }

    private func resolve(endpoint: NWEndpoint) {
        if case let .service(name, _, _, _) = endpoint {
            discoveredName = name
        }
        resolver?.cancel()
        let conn = NWConnection(to: endpoint, using: .tcp)
        conn.stateUpdateHandler = { [weak self] state in
            if case .ready = state {
                Task { @MainActor [weak self] in
                    guard let self,
                          let active = self.resolver,
                          let remote = active.currentPath?.remoteEndpoint,
                          case let .hostPort(host, port) = remote else { return }
                    if let hostStr = Self.cleanHost(host) {
                        self.discoveredHost = hostStr
                        self.discoveredPort = Int(port.rawValue)
                    }
                    active.cancel()
                    self.resolver = nil
                }
            }
        }
        conn.start(queue: .main)
        self.resolver = conn
    }

    private nonisolated static func cleanHost(_ host: NWEndpoint.Host) -> String? {
        switch host {
        case .ipv4(let addr):
            return "\(addr)".components(separatedBy: "%").first ?? "\(addr)"
        case .ipv6(let addr):
            let raw = "\(addr)"
            // Skip link-local fe80:: without zone index; HTTP clients reject unzoned link-local IPv6
            if raw.lowercased().hasPrefix("fe80:") {
                return nil
            }
            return raw.components(separatedBy: "%").first ?? raw
        case .name(let name, _):
            return name
        @unknown default:
            return nil
        }
    }
}
#endif
