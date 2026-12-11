use crate::config::{allocate_unique_path, sanitize_filename};
use crate::state::{AppState, FeedEvent, FeedItem, ItemKind, ItemSource};
use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path as AxumPath, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;
use uuid::Uuid;

pub const MAX_UPLOAD_BYTES: usize = 100 * 1024 * 1024;
const AUTH_RATE_WINDOW: Duration = Duration::from_secs(60);
const AUTH_MAX_FAILURES: usize = 20;

#[derive(Default)]
struct AuthRateLimiter {
    failures: Mutex<HashMap<IpAddr, Vec<Instant>>>,
}

impl AuthRateLimiter {
    fn is_blocked(&self, ip: IpAddr, now: Instant) -> bool {
        let mut map = self.failures.lock().unwrap();
        let Some(times) = map.get_mut(&ip) else {
            return false;
        };
        times.retain(|&t| now.duration_since(t) < AUTH_RATE_WINDOW);
        if times.is_empty() {
            map.remove(&ip);
            return false;
        }
        times.len() >= AUTH_MAX_FAILURES
    }

    fn record_failure(&self, ip: IpAddr, now: Instant) {
        let mut map = self.failures.lock().unwrap();
        if map.len() > 256 {
            map.retain(|_, v| {
                v.retain(|&t| now.duration_since(t) < AUTH_RATE_WINDOW);
                !v.is_empty()
            });
        }
        let times = map.entry(ip).or_default();
        times.retain(|&t| now.duration_since(t) < AUTH_RATE_WINDOW);
        times.push(now);
    }
}

pub trait IncomingSink: Send + Sync {
    fn on_text(&self, text: &str);
    fn on_open_url(&self, url: &str);
    fn on_image_file(&self, path: &Path);
    fn on_document_file(&self, path: &Path);
}

#[derive(Clone)]
struct ServerState {
    app: Arc<AppState>,
    sink: Arc<dyn IncomingSink>,
    max_upload_bytes: usize,
    auth_limiter: Arc<AuthRateLimiter>,
}

pub fn build_router(
    state: Arc<AppState>,
    sink: Arc<dyn IncomingSink>,
    max_upload_bytes: usize,
) -> Router {
    let shared = ServerState {
        app: state,
        sink,
        max_upload_bytes,
        auth_limiter: Arc::new(AuthRateLimiter::default()),
    };

    let protected = Router::new()
        .route("/ws", get(ws_handler))
        .route(
            "/api/items",
            get(get_items).post(post_item).delete(clear_items_handler),
        )
        .route("/api/items/{id}", delete(delete_item_handler))
        .route("/api/settings", get(get_settings).put(put_settings))
        .route(
            "/api/files",
            post(post_file).layer(DefaultBodyLimit::disable()),
        )
        .route("/api/files/{id}", get(get_file))
        .route_layer(middleware::from_fn_with_state(shared.clone(), require_bearer));

    Router::new()
        .route("/health", get(health_handler))
        .merge(protected)
        .layer(middleware::from_fn(security_headers))
        .with_state(shared)
}

async fn security_headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    res
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

async fn require_bearer(
    State(st): State<ServerState>,
    req: Request,
    next: Next,
) -> Response {
    let ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip())
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let now = Instant::now();
    if st.auth_limiter.is_blocked(ip, now) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, "60")],
            "too many failed attempts",
        )
            .into_response();
    }

    let expected = st.app.token().as_bytes();
    let header_ok = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(|tok| constant_time_eq(tok.as_bytes(), expected))
        .unwrap_or(false);

    let ws_query_ok = !header_ok
        && req.uri().path() == "/ws"
        && req
            .uri()
            .query()
            .and_then(|q| {
                q.split('&')
                    .find_map(|pair| pair.strip_prefix("token="))
            })
            .map(|tok| constant_time_eq(tok.as_bytes(), expected))
            .unwrap_or(false);

    if !header_ok && !ws_query_ok {
        st.auth_limiter.record_failure(ip, now);
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    next.run(req).await
}

#[derive(Serialize)]
struct HealthResponse {
    ok: bool,
    name: String,
}

async fn health_handler() -> Json<HealthResponse> {
    let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".to_string());
    Json(HealthResponse { ok: true, name })
}

async fn get_items(State(st): State<ServerState>) -> Json<Vec<FeedItem>> {
    Json(st.app.recent_items().await)
}

async fn delete_item_handler(
    State(st): State<ServerState>,
    AxumPath(id): AxumPath<String>,
) -> StatusCode {
    if st.app.delete_item(&id).await {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}

async fn clear_items_handler(State(st): State<ServerState>) -> StatusCode {
    st.app.clear_items().await;
    StatusCode::NO_CONTENT
}

#[derive(Serialize)]
struct SettingsResponse {
    retention_hours: Option<u32>,
    auto_open_links: bool,
    auto_sync_clipboard: bool,
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
struct UpdateSettingsRequest {
    #[serde(default, deserialize_with = "deserialize_double_option")]
    retention_hours: Option<Option<u32>>,
    auto_open_links: Option<bool>,
    auto_sync_clipboard: Option<bool>,
}

async fn get_settings(State(st): State<ServerState>) -> Json<SettingsResponse> {
    Json(SettingsResponse {
        retention_hours: st.app.retention_hours().await,
        auto_open_links: st.app.auto_open_links().await,
        auto_sync_clipboard: st.app.auto_sync_clipboard().await,
    })
}

async fn put_settings(
    State(st): State<ServerState>,
    Json(req): Json<UpdateSettingsRequest>,
) -> impl IntoResponse {
    if let Some(hours) = req.retention_hours {
        if !matches!(hours, None | Some(24 | 72 | 168 | 720)) {
            return (StatusCode::BAD_REQUEST, "invalid retention_hours").into_response();
        }
        if st.app.set_retention_hours(hours).await.is_err() {
            return (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response();
        }
    }
    if let Some(open) = req.auto_open_links {
        let _ = st.app.set_auto_open_links(open).await;
    }
    if let Some(sync) = req.auto_sync_clipboard {
        let _ = st.app.set_auto_sync_clipboard(sync).await;
    }
    get_settings(State(st)).await.into_response()
}

#[derive(Deserialize)]
struct CreateItemRequest {
    kind: Option<ItemKind>,
    content: String,
    open: Option<bool>,
}

fn looks_like_url(s: &str) -> bool {
    let t = s.trim();
    (t.starts_with("http://") || t.starts_with("https://")) && !t.chars().any(char::is_whitespace)
}

async fn post_item(
    State(st): State<ServerState>,
    Json(req): Json<CreateItemRequest>,
) -> impl IntoResponse {
    if req.content.is_empty() {
        return (StatusCode::BAD_REQUEST, "empty content").into_response();
    }

    let kind = req.kind.unwrap_or_else(|| {
        if looks_like_url(&req.content) {
            ItemKind::Link
        } else {
            ItemKind::Text
        }
    });

    st.app.mark_incoming_hash_sync(req.content.as_bytes());
    let should_open = req.open.unwrap_or(false) || st.app.auto_open_links().await;
    let open_url = if kind == ItemKind::Link && should_open && looks_like_url(&req.content) {
        Some(req.content.trim().to_string())
    } else {
        None
    };

    let sink = st.sink.clone();
    let text_for_sink = req.content.clone();
    let _ = tokio::task::spawn_blocking(move || {
        sink.on_text(&text_for_sink);
        if let Some(url) = open_url {
            sink.on_open_url(&url);
        }
    })
    .await;

    let item = match kind {
        ItemKind::Link => FeedItem::link(ItemSource::Iphone, req.content),
        _ => FeedItem::text(ItemSource::Iphone, req.content),
    };
    st.app.push_item(item.clone(), None).await;
    (StatusCode::CREATED, Json(item)).into_response()
}

fn is_image_mime_or_name(mime: &str, file_name: &str) -> bool {
    if mime.to_ascii_lowercase().starts_with("image/") {
        return true;
    }
    let ext = Path::new(file_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    matches!(
        ext.as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif")
    )
}

struct TempFileGuard {
    path: Option<std::path::PathBuf>,
}

impl TempFileGuard {
    fn new(path: std::path::PathBuf) -> Self {
        Self { path: Some(path) }
    }
    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

async fn post_file(
    State(st): State<ServerState>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let raw_name = headers
        .get("x-filename")
        .and_then(|v| std::str::from_utf8(v.as_bytes()).ok())
        .unwrap_or("file.bin")
        .to_string();
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();

    if tokio::fs::create_dir_all(st.app.received_dir()).await.is_err() {
        return (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response();
    }

    let tmp_path = st
        .app
        .received_dir()
        .join(format!(".pcbridge-tmp-{}", Uuid::new_v4()));
    let mut tmp_guard = TempFileGuard::new(tmp_path.clone());

    let mut file = match tokio::fs::File::create(&tmp_path).await {
        Ok(f) => f,
        Err(_) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response();
        }
    };

    let mut stream = body.into_data_stream();
    let mut total_bytes: usize = 0;

    while let Some(chunk_res) = stream.next().await {
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(_) => {
                drop(file);
                return (StatusCode::BAD_REQUEST, "invalid body stream").into_response();
            }
        };
        total_bytes = total_bytes.saturating_add(chunk.len());
        if total_bytes > st.max_upload_bytes {
            drop(file);
            return (StatusCode::PAYLOAD_TOO_LARGE, "file exceeds upload limit").into_response();
        }
        if file.write_all(&chunk).await.is_err() {
            drop(file);
            return (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response();
        }
    }

    if file.flush().await.is_err() {
        drop(file);
        return (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response();
    }
    drop(file);

    let safe_name = sanitize_filename(&raw_name);
    let final_path = allocate_unique_path(st.app.received_dir(), &safe_name);
    if tokio::fs::rename(&tmp_path, &final_path).await.is_err() {
        return (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response();
    }
    tmp_guard.disarm();

    let final_name = final_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&safe_name)
        .to_string();

    let kind = if is_image_mime_or_name(&mime, &final_name) {
        ItemKind::Image
    } else {
        ItemKind::File
    };

    st.app
        .mark_incoming_hash_sync(final_path.to_string_lossy().as_bytes());
    let sink = st.sink.clone();
    let sink_path = final_path.clone();
    let _ = tokio::task::spawn_blocking(move || match kind {
        ItemKind::Image => sink.on_image_file(&sink_path),
        _ => sink.on_document_file(&sink_path),
    })
    .await;

    let item = FeedItem::file(
        ItemSource::Iphone,
        kind,
        final_name,
        mime,
        total_bytes as u64,
    );
    st.app.push_item(item.clone(), Some(final_path)).await;
    (StatusCode::CREATED, Json(item)).into_response()
}

async fn get_file(
    State(st): State<ServerState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let Some((path, file_name, mime)) = st.app.resolve_file_path(&id).await else {
        return (StatusCode::NOT_FOUND, "file not found").into_response();
    };

    let file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(_) => return (StatusCode::NOT_FOUND, "file missing on disk").into_response(),
    };

    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);
    let safe_disp_name = sanitize_filename(&file_name);

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{safe_disp_name}\""),
        )
        .body(body)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(st): State<ServerState>,
) -> Response {
    ws.on_upgrade(move |socket| handle_socket(socket, st))
}

#[derive(Serialize)]
struct WsSnapshot {
    #[serde(rename = "type")]
    msg_type: &'static str,
    items: Vec<FeedItem>,
}

async fn handle_socket(socket: WebSocket, st: ServerState) {
    let (mut sender, mut receiver) = socket.split();
    let mut rx = st.app.subscribe();

    let snapshot = WsSnapshot {
        msg_type: "snapshot",
        items: st.app.recent_items().await,
    };
    if let Ok(json) = serde_json::to_string(&snapshot) {
        if sender.send(Message::Text(json.into())).await.is_err() {
            return;
        }
    }

    let send_task = tokio::spawn(async move {
        while let Ok(event) = rx.recv().await {
            let json = match event {
                FeedEvent::Added(item) => serde_json::to_string(&item).ok(),
                FeedEvent::Deleted(id) => {
                    serde_json::to_string(&serde_json::json!({ "type": "deleted", "id": id })).ok()
                }
                FeedEvent::Cleared => {
                    serde_json::to_string(&serde_json::json!({ "type": "cleared" })).ok()
                }
            };
            if let Some(json) = json {
                if sender.send(Message::Text(json.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        if matches!(msg, Message::Close(_)) {
            break;
        }
    }
    send_task.abort();
}
