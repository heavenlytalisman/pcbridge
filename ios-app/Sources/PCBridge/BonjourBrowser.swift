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
            guard let first = results.first else { return }
            Task { @MainActor [weak self] in
                self?.resolve(result: first)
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

    private func resolve(result: NWBrowser.Result) {
        if case let .service(name, _, _, _) = result.endpoint {
            discoveredName = name
        }
        resolver?.cancel()
        let conn = NWConnection(to: result.endpoint, using: .tcp)
        conn.stateUpdateHandler = { [weak self] state in
            if case .ready = state,
               let remote = conn.currentPath?.remoteEndpoint,
               case let .hostPort(host, port) = remote {
                let hostStr = Self.cleanHost(host)
                let portInt = Int(port.rawValue)
                Task { @MainActor [weak self] in
                    self?.discoveredHost = hostStr
                    self?.discoveredPort = portInt
                    self?.resolver?.cancel()
                    self?.resolver = nil
                }
            }
        }
        conn.start(queue: .main)
        self.resolver = conn
    }

    private nonisolated static func cleanHost(_ host: NWEndpoint.Host) -> String {
        switch host {
        case .ipv4(let addr):
            return "\(addr)".components(separatedBy: "%").first ?? "\(addr)"
        case .ipv6(let addr):
            let raw = "\(addr)".components(separatedBy: "%").first ?? "\(addr)"
            return "[\(raw)]"
        case .name(let name, _):
            return name
        @unknown default:
            return "\(host)"
        }
    }
}
#endif
