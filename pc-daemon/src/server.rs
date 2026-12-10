use crate::config::{allocate_unique_path, sanitize_filename};
use crate::state::{AppState, FeedItem, ItemKind, ItemSource};
use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;
use uuid::Uuid;

pub const MAX_UPLOAD_BYTES: usize = 100 * 1024 * 1024;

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
    };

    let protected = Router::new()
        .route("/ws", get(ws_handler))
        .route("/api/items", get(get_items).post(post_item))
        .route("/api/files", post(post_file))
        .route("/api/files/{id}", get(get_file))
        .layer(DefaultBodyLimit::disable())
        .route_layer(middleware::from_fn_with_state(shared.clone(), require_bearer));

    Router::new()
        .route("/health", get(health_handler))
        .merge(protected)
        .with_state(shared)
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
    let expected = st.app.token().as_bytes();
    let authorized = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(|tok| constant_time_eq(tok.as_bytes(), expected))
        .unwrap_or(false);

    if !authorized {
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

    st.app.mark_incoming_hash(req.content.as_bytes()).await;
    st.sink.on_text(&req.content);

    let should_open = req.open.unwrap_or(false) || st.app.auto_open_links().await;
    if kind == ItemKind::Link && should_open && looks_like_url(&req.content) {
        st.sink.on_open_url(req.content.trim());
    }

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

async fn post_file(
    State(st): State<ServerState>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let raw_name = headers
        .get("x-filename")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("file.bin")
        .to_string();
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();

    if let Err(e) = tokio::fs::create_dir_all(st.app.received_dir()).await {
        return (StatusCode::INTERNAL_SERVER_ERROR, format!("mkdir error: {e}")).into_response();
    }

    let tmp_path = st
        .app
        .received_dir()
        .join(format!(".pcbridge-tmp-{}", Uuid::new_v4()));

    let mut file = match tokio::fs::File::create(&tmp_path).await {
        Ok(f) => f,
        Err(e) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, format!("create error: {e}"))
                .into_response();
        }
    };

    let mut stream = body.into_data_stream();
    let mut total_bytes: usize = 0;

    while let Some(chunk_res) = stream.next().await {
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                drop(file);
                let _ = tokio::fs::remove_file(&tmp_path).await;
                return (StatusCode::BAD_REQUEST, format!("body stream error: {e}"))
                    .into_response();
            }
        };
        total_bytes = total_bytes.saturating_add(chunk.len());
        if total_bytes > st.max_upload_bytes {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return (StatusCode::PAYLOAD_TOO_LARGE, "file exceeds upload limit").into_response();
        }
        if let Err(e) = file.write_all(&chunk).await {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return (StatusCode::INTERNAL_SERVER_ERROR, format!("write error: {e}"))
                .into_response();
        }
    }

    if let Err(e) = file.flush().await {
        drop(file);
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return (StatusCode::INTERNAL_SERVER_ERROR, format!("flush error: {e}")).into_response();
    }
    drop(file);

    let safe_name = sanitize_filename(&raw_name);
    let final_path = allocate_unique_path(st.app.received_dir(), &safe_name);
    if let Err(e) = tokio::fs::rename(&tmp_path, &final_path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return (StatusCode::INTERNAL_SERVER_ERROR, format!("rename error: {e}")).into_response();
    }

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
        .mark_incoming_hash(final_path.to_string_lossy().as_bytes())
        .await;
    match kind {
        ItemKind::Image => st.sink.on_image_file(&final_path),
        _ => st.sink.on_document_file(&final_path),
    }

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
        while let Ok(item) = rx.recv().await {
            if let Ok(json) = serde_json::to_string(&item) {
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
