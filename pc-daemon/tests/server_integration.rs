use axum::body::Body;
use axum::http::{Request, StatusCode};
use futures_util::StreamExt;
use http_body_util::BodyExt;
use pc_daemon::config::Config;
use pc_daemon::server::{build_router, IncomingSink};
use pc_daemon::state::{AppState, FeedItem};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tempfile::tempdir;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tower::ServiceExt;

#[derive(Default)]
struct MockSink {
    texts: Mutex<Vec<String>>,
    opened_urls: Mutex<Vec<String>>,
    images: Mutex<Vec<PathBuf>>,
    docs: Mutex<Vec<PathBuf>>,
}

impl IncomingSink for MockSink {
    fn on_text(&self, text: &str) {
        self.texts.lock().unwrap().push(text.to_string());
    }
    fn on_open_url(&self, url: &str) {
        self.opened_urls.lock().unwrap().push(url.to_string());
    }
    fn on_image_file(&self, path: &Path) {
        self.images.lock().unwrap().push(path.to_path_buf());
    }
    fn on_document_file(&self, path: &Path) {
        self.docs.lock().unwrap().push(path.to_path_buf());
    }
}

fn setup(max_upload_bytes: usize) -> (tempfile::TempDir, Arc<AppState>, Arc<MockSink>, axum::Router) {
    let dir = tempdir().unwrap();
    let cfg = Config {
        port: 0,
        token: "secret-token-123".into(),
        auto_open_links: false,
        auto_sync_clipboard: false,
        retention_hours: None,
        received_dir: dir.path().join("received"),
    };
    std::fs::create_dir_all(&cfg.received_dir).unwrap();
    let state = AppState::new(cfg, dir.path().join("config.json"));
    let sink = Arc::new(MockSink::default());
    let app = build_router(state.clone(), sink.clone(), max_upload_bytes);
    (dir, state, sink, app)
}

#[tokio::test]
async fn health_is_unauthenticated() {
    let (_dir, _state, _sink, app) = setup(1024 * 1024);
    let resp = app
        .oneshot(Request::builder().uri("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["ok"], true);
}

#[tokio::test]
async fn api_and_ws_reject_missing_or_wrong_token() {
    let (_dir, _state, _sink, app) = setup(1024 * 1024);
    for (method, uri) in [
        ("GET", "/api/items"),
        ("POST", "/api/items"),
        ("POST", "/api/files"),
        ("GET", "/ws"),
    ] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header("Authorization", "Bearer wrong")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "{method} {uri}");
    }
}

#[tokio::test]
async fn post_link_with_open_triggers_sink_and_broadcasts_ws() {
    let (_dir, _state, sink, app) = setup(1024 * 1024);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let mut ws_req = format!("ws://{addr}/ws").into_client_request().unwrap();
    ws_req
        .headers_mut()
        .insert("Authorization", "Bearer secret-token-123".parse().unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(ws_req).await.unwrap();
    // Consume initial snapshot message
    let _snapshot = ws.next().await.unwrap().unwrap();

    // Send link via HTTP
    let client_req = Request::builder()
        .method("POST")
        .uri("/api/items")
        .header("Authorization", "Bearer secret-token-123")
        .header("Content-Type", "application/json")
        .body(Body::from(
            r#"{"kind":"link","content":"https://example.com","open":true}"#,
        ))
        .unwrap();

    let resp = tokio::net::TcpStream::connect(addr).await.unwrap();
    drop(resp);
    // Use hyper/raw or test via second router? Better: send over real TCP via tokio
    let payload = r#"{"kind":"link","content":"https://example.com","open":true}"#;
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let http = format!(
        "POST /api/items HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer secret-token-123\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(http.as_bytes()).await.unwrap();
    let mut buf = String::new();
    stream.read_to_string(&mut buf).await.unwrap();
    assert!(buf.starts_with("HTTP/1.1 201"), "unexpected response: {buf}");
    drop(client_req);

    let msg = ws.next().await.unwrap().unwrap();
    let text = msg.into_text().unwrap();
    let item: FeedItem = serde_json::from_str(&text).unwrap();
    assert_eq!(item.content, "https://example.com");
    assert_eq!(sink.texts.lock().unwrap().as_slice(), ["https://example.com"]);
    assert_eq!(
        sink.opened_urls.lock().unwrap().as_slice(),
        ["https://example.com"]
    );
}

#[tokio::test]
async fn upload_sanitizes_path_and_downloads_exact_bytes() {
    let (_dir, state, sink, app) = setup(1024 * 1024);
    let content = b"PDF-mock-content-12345";
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/files")
                .header("Authorization", "Bearer secret-token-123")
                .header("X-Filename", "../../evil.pdf")
                .header("Content-Type", "application/pdf")
                .body(Body::from(content.as_slice()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let item: FeedItem = serde_json::from_slice(&body).unwrap();
    assert_eq!(item.file_name.as_deref(), Some("evil.pdf"));
    let saved = state.received_dir().join("evil.pdf");
    assert!(saved.exists());
    assert_eq!(sink.docs.lock().unwrap().len(), 1);

    let dl = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/files/{}", item.id))
                .header("Authorization", "Bearer secret-token-123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dl.status(), StatusCode::OK);
    let dl_bytes = dl.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(dl_bytes.as_ref(), content);
}

#[tokio::test]
async fn oversized_upload_returns_413_and_leaves_no_partial_file() {
    let (_dir, state, _sink, app) = setup(1024);
    let big = vec![b'x'; 2048];
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/files")
                .header("Authorization", "Bearer secret-token-123")
                .header("X-Filename", "huge.bin")
                .header("Content-Type", "application/octet-stream")
                .body(Body::from(big))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let entries: Vec<_> = std::fs::read_dir(state.received_dir()).unwrap().collect();
    assert!(entries.is_empty(), "expected no partial files left on disk");
}

#[tokio::test]
async fn upload_preserves_utf8_filename_and_sync_echo_mark_works_in_tokio() {
    let (_dir, state, _sink, app) = setup(1024 * 1024);
    // Verify synchronous echo marking does not panic inside Tokio async runtime
    state.mark_incoming_hash_sync(b"img-bytes");
    assert!(state.should_suppress_echo_sync(b"img-bytes"));

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/files")
                .header("Authorization", "Bearer secret-token-123")
                .header("X-Filename", "caf\u{00e9}\u{202f}shot.png".as_bytes())
                .header("Content-Type", "image/png")
                .body(Body::from(&b"png-bytes"[..]))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let item: FeedItem = serde_json::from_slice(&body).unwrap();
    assert_eq!(item.file_name.as_deref(), Some("caf\u{00e9}\u{202f}shot.png"));
}

#[tokio::test]
async fn post_items_keeps_default_body_limit() {
    let (_dir, _state, _sink, app) = setup(100 * 1024 * 1024);
    // 3 MB JSON payload should be rejected by Axum's 2 MB default limit on /api/items
    let huge_text = "a".repeat(3 * 1024 * 1024);
    let payload = format!(r#"{{"kind":"text","content":"{huge_text}"}}"#);
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/items")
                .header("Authorization", "Bearer secret-token-123")
                .header("Content-Type", "application/json")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn ws_accepts_query_token_for_browser_miniplayer() {
    let (_dir, _state, _sink, app) = setup(1024 * 1024);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    // Wrong query token rejected
    let bad = tokio_tungstenite::connect_async(format!("ws://{addr}/ws?token=wrong")).await;
    assert!(bad.is_err());

    // Valid query token connects and receives snapshot
    let (mut ws, _) =
        tokio_tungstenite::connect_async(format!("ws://{addr}/ws?token=secret-token-123"))
            .await
            .unwrap();
    let snap = ws.next().await.unwrap().unwrap().into_text().unwrap();
    assert!(snap.contains("\"snapshot\""));
}

#[tokio::test]
async fn delete_item_endpoint_removes_item_and_broadcasts_ws() {
    let (_dir, state, _sink, app) = setup(1024 * 1024);
    let item = FeedItem::text(pc_daemon::state::ItemSource::Pc, "to-delete".into());
    let id = item.id.clone();
    state.push_item(item, None).await;

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/items/{id}"))
                .header("Authorization", "Bearer secret-token-123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);
    assert!(state.recent_items().await.is_empty());

    let missing = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/items/{id}"))
                .header("Authorization", "Bearer secret-token-123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn settings_endpoint_updates_retention_and_prunes_old_items() {
    let (_dir, state, _sink, app) = setup(1024 * 1024);
    let mut old = FeedItem::text(pc_daemon::state::ItemSource::Pc, "old".into());
    old.created_at_ms -= 48 * 3_600_000;
    let fresh = FeedItem::text(pc_daemon::state::ItemSource::Pc, "new".into());
    state.push_item(old, None).await;
    state.push_item(fresh, None).await;

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/settings")
                .header("Authorization", "Bearer secret-token-123")
                .header("Content-Type", "application/json")
                .body(Body::from(r#"{"retention_hours":24}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let remaining = state.recent_items().await;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].content, "new");

    let get_resp = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/settings")
                .header("Authorization", "Bearer secret-token-123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_resp.status(), StatusCode::OK);
    let body = get_resp.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["retention_hours"], 24);
}

#[tokio::test]
async fn security_headers_rate_limit_and_settings_validation() {
    let (_dir, _state, _sink, app) = setup(1024 * 1024);

    // 1. Security headers present on responses
    let health = app
        .clone()
        .oneshot(Request::builder().uri("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(health.headers().get("x-content-type-options").unwrap(), "nosniff");
    assert_eq!(health.headers().get("x-frame-options").unwrap(), "DENY");
    assert_eq!(health.headers().get("referrer-policy").unwrap(), "no-referrer");
    assert_eq!(health.headers().get("cache-control").unwrap(), "no-store");

    // 2. Invalid retention_hours rejected with 400
    let bad_ret = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/settings")
                .header("Authorization", "Bearer secret-token-123")
                .header("Content-Type", "application/json")
                .body(Body::from(r#"{"retention_hours":99999}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_ret.status(), StatusCode::BAD_REQUEST);

    // 3. Repeated failed auth attempts trigger 429 Too Many Requests
    for _ in 0..20 {
        let r = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/items")
                    .header("Authorization", "Bearer wrong")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    }
    let throttled = app
        .oneshot(
            Request::builder()
                .uri("/api/items")
                .header("Authorization", "Bearer wrong")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(throttled.status(), StatusCode::TOO_MANY_REQUESTS);
}
