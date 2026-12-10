import XCTest
@testable import PCBridgeCore

final class PCBridgeCoreTests: XCTestCase {
    func testPairingPayloadParsesValidQR() throws {
        let qr = #"{"host":"192.168.1.42","port":7878,"token":"abc123def","name":"Raiden-PC"}"#
        let payload = try PairingPayload.parse(qrString: qr)
        XCTAssertEqual(payload.host, "192.168.1.42")
        XCTAssertEqual(payload.port, 7878)
        XCTAssertEqual(payload.token, "abc123def")
        XCTAssertEqual(payload.name, "Raiden-PC")
    }

    func testPairingPayloadRejectsMalformedAndMissingFields() {
        XCTAssertThrowsError(try PairingPayload.parse(qrString: "not-json"))
        XCTAssertThrowsError(try PairingPayload.parse(qrString: #"{"host":"192.168.1.1","port":7878,"token":"","name":"PC"}"#))
        XCTAssertThrowsError(try PairingPayload.parse(qrString: #"{"host":"192.168.1.1","port":99999,"token":"tok","name":"PC"}"#))
    }

    func testServerEndpointPrefersManualTailscaleHostOverBonjour() {
        let ep1 = ServerEndpoint.resolve(
            discoveredHost: "192.168.1.10",
            discoveredPort: 7878,
            manualHost: "100.64.0.5"
        )
        XCTAssertEqual(ep1?.httpBaseURL.absoluteString, "http://100.64.0.5:7878")

        let ep2 = ServerEndpoint.resolve(
            discoveredHost: "192.168.1.10",
            discoveredPort: 7878,
            manualHost: "http://100.64.0.5:9000"
        )
        XCTAssertEqual(ep2?.webSocketURL.absoluteString, "ws://100.64.0.5:9000/ws")

        let ep3 = ServerEndpoint.resolve(
            discoveredHost: "192.168.1.10",
            discoveredPort: 7878,
            manualHost: "   "
        )
        XCTAssertEqual(ep3?.httpBaseURL.absoluteString, "http://192.168.1.10:7878")

        let ep4 = ServerEndpoint.resolve(
            discoveredHost: nil,
            discoveredPort: nil,
            manualHost: "[fd7a:115c:a1e0::1]:7878"
        )
        XCTAssertEqual(ep4?.httpBaseURL.absoluteString, "http://[fd7a:115c:a1e0::1]:7878")
        XCTAssertEqual(ep4?.webSocketURL.absoluteString, "ws://[fd7a:115c:a1e0::1]:7878/ws")
    }

    func testFeedItemDecodesRustSchema() throws {
        let json = """
        {"id":"1","kind":"file","source":"pc","content":"report.pdf","file_name":"report.pdf","mime_type":"application/pdf","size_bytes":2048,"created_at_ms":1700000000000}
        """
        let item = try JSONDecoder().decode(FeedItem.self, from: Data(json.utf8))
        XCTAssertEqual(item.kind, .file)
        XCTAssertEqual(item.source, .pc)
        XCTAssertEqual(item.fileName, "report.pdf")
        XCTAssertEqual(item.sizeBytes, 2048)
    }

    func testWsIncomingMessageDecodesSnapshotAndLiveItem() throws {
        let snapJSON = #"{"type":"snapshot","items":[{"id":"1","kind":"link","source":"pc","content":"https://example.com","file_name":null,"mime_type":null,"size_bytes":null,"created_at_ms":100}]}"#
        let snap = try WsIncomingMessage.decode(text: snapJSON)
        if case .snapshot(let items) = snap {
            XCTAssertEqual(items.count, 1)
            XCTAssertEqual(items[0].kind, .link)
        } else {
            XCTFail("Expected snapshot")
        }

        let liveJSON = #"{"id":"2","kind":"text","source":"iphone","content":"hi","file_name":null,"mime_type":null,"size_bytes":null,"created_at_ms":200}"#
        let live = try WsIncomingMessage.decode(text: liveJSON)
        if case .item(let item) = live {
            XCTAssertEqual(item.content, "hi")
        } else {
            XCTFail("Expected live item")
        }
    }

    func testOutboxStoreEnqueuesPersistsAndRemovesTextAndFiles() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("pcbridge-outbox-test-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let store = OutboxStore(directory: dir)
        let q1 = try store.enqueueText("https://example.com", kind: .link, openLink: true)
        let q2 = try store.enqueueFile(
            data: Data("pdf-body".utf8),
            fileName: "notes.pdf",
            mimeType: "application/pdf",
            kind: .file
        )

        // Reload from disk and verify FIFO order
        let reloaded = OutboxStore(directory: dir).load()
        XCTAssertEqual(reloaded.count, 2)
        XCTAssertEqual(reloaded[0].id, q1.id)
        XCTAssertEqual(reloaded[0].openLink, true)
        XCTAssertEqual(reloaded[1].id, q2.id)
        XCTAssertEqual(reloaded[1].fileName, "notes.pdf")

        let blobURL = store.blobURL(for: q2.localBlobName!)
        XCTAssertTrue(FileManager.default.fileExists(atPath: blobURL.path))

        store.remove(id: q2.id)
        XCTAssertFalse(FileManager.default.fileExists(atPath: blobURL.path))
        XCTAssertEqual(store.load().count, 1)
    }

    func testFeedItemGroupByRecencyAndWsDeleteMessages() throws {
        let nowMs: Int64 = 1_765_400_000_000
        let fresh = FeedItem(id: "1", kind: .text, source: .pc, content: "fresh", createdAtMs: nowMs - 3_600_000)
        let old1 = FeedItem(id: "2", kind: .link, source: .pc, content: "https://a.com", createdAtMs: nowMs - 30 * 3_600_000)
        let old2 = FeedItem(id: "3", kind: .file, source: .iphone, content: "doc.pdf", fileName: "doc.pdf", createdAtMs: nowMs - 72 * 3_600_000)

        let sections = FeedItem.groupByRecency([old2, fresh, old1], nowMs: nowMs)
        XCTAssertEqual(sections.count, 3)
        XCTAssertEqual(sections[0].title, "Last 24 hours")
        XCTAssertEqual(sections[0].items.map(\.id), ["1"])
        XCTAssertNotEqual(sections[1].title, "Last 24 hours")
        XCTAssertNotEqual(sections[1].title, sections[2].title)

        let del = try WsIncomingMessage.decode(text: #"{"type":"deleted","id":"42"}"#)
        XCTAssertEqual(del, .deleted("42"))
        let clr = try WsIncomingMessage.decode(text: #"{"type":"cleared"}"#)
        XCTAssertEqual(clr, .cleared)
    }
}
