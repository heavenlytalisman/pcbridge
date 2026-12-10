#if canImport(UIKit) && canImport(WebKit)
import Foundation
import SwiftUI
import UIKit
import WebKit

/// Renders real MIT-licensed procedural ASCII animations from ascii-magic.com/ascii
/// 100% offline via a local WKURLSchemeHandler (`ascii://local/...`).
public struct AsciiStageView: UIViewRepresentable {
    public let isConnected: Bool

    public init(isConnected: Bool) {
        self.isConnected = isConnected
    }

    public func makeCoordinator() -> Coordinator {
        Coordinator()
    }

    public func makeUIView(context: Context) -> WKWebView {
        let config = WKWebViewConfiguration()
        config.setURLSchemeHandler(AsciiBundleSchemeHandler(), forURLScheme: "ascii")
        config.allowsInlineMediaPlayback = true

        let webView = WKWebView(frame: .zero, configuration: config)
        webView.isOpaque = false
        webView.backgroundColor = .clear
        webView.scrollView.backgroundColor = .clear
        webView.scrollView.isScrollEnabled = false
        webView.scrollView.bounces = false
        webView.isUserInteractionEnabled = false

        if let url = URL(string: "ascii://local/index.html") {
            webView.load(URLRequest(url: url))
        }
        return webView
    }

    public func updateUIView(_ webView: WKWebView, context: Context) {
        webView.alpha = isConnected ? 1.0 : 0.65
    }

    public final class Coordinator {}
}

private final class AsciiBundleSchemeHandler: NSObject, WKURLSchemeHandler {
    func webView(_ webView: WKWebView, start urlSchemeTask: any WKURLSchemeTask) {
        guard let url = urlSchemeTask.request.url else {
            urlSchemeTask.didFailWithError(URLError(.badURL))
            return
        }
        let relPath = url.path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        let baseDir = Bundle.main.resourceURL?.appendingPathComponent("ascii", isDirectory: true)
        guard let fileURL = baseDir?.appendingPathComponent(relPath),
              let data = try? Data(contentsOf: fileURL) else {
            urlSchemeTask.didFailWithError(URLError(.fileDoesNotExist))
            return
        }

        let mime: String
        switch fileURL.pathExtension.lowercased() {
        case "html": mime = "text/html; charset=utf-8"
        case "js": mime = "text/javascript; charset=utf-8"
        case "css": mime = "text/css; charset=utf-8"
        case "json": mime = "application/json; charset=utf-8"
        default: mime = "application/octet-stream"
        }

        let response = HTTPURLResponse(
            url: url,
            statusCode: 200,
            httpVersion: "HTTP/1.1",
            headerFields: [
                "Content-Type": mime,
                "Content-Length": "\(data.count)",
                "Access-Control-Allow-Origin": "*"
            ]
        )!
        urlSchemeTask.didReceive(response)
        urlSchemeTask.didReceive(data)
        urlSchemeTask.didFinish()
    }

    func webView(_ webView: WKWebView, stop urlSchemeTask: any WKURLSchemeTask) {}
}
#endif
