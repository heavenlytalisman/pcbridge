use crate::config::{self, Config};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, RwLock};
use uuid::Uuid;

const RING_CAPACITY: usize = 50;
const ECHO_TTL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    Text,
    Link,
    Image,
    File,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ItemSource {
    Pc,
    Iphone,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FeedItem {
    pub id: String,
    pub kind: ItemKind,
    pub source: ItemSource,
    pub content: String,
    pub file_name: Option<String>,
    pub mime_type: Option<String>,
    pub size_bytes: Option<u64>,
    pub created_at_ms: i64,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl FeedItem {
    pub fn text(source: ItemSource, content: String) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            kind: ItemKind::Text,
            source,
            content,
            file_name: None,
            mime_type: None,
            size_bytes: None,
            created_at_ms: now_ms(),
        }
    }

    pub fn link(source: ItemSource, content: String) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            kind: ItemKind::Link,
            source,
            content,
            file_name: None,
            mime_type: None,
            size_bytes: None,
            created_at_ms: now_ms(),
        }
    }

    pub fn file(
        source: ItemSource,
        kind: ItemKind,
        file_name: String,
        mime_type: String,
        size_bytes: u64,
    ) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            kind,
            source,
            content: file_name.clone(),
            file_name: Some(file_name),
            mime_type: Some(mime_type),
            size_bytes: Some(size_bytes),
            created_at_ms: now_ms(),
        }
    }
}

struct Inner {
    items: VecDeque<FeedItem>,
    files: HashMap<String, (PathBuf, String, String)>,
    auto_open_links: bool,
    auto_sync_clipboard: bool,
    retention_hours: Option<u32>,
}

#[derive(Debug, Clone)]
pub enum FeedEvent {
    Added(FeedItem),
    Deleted(String),
    Cleared,
}

pub struct AppState {
    config: Config,
    config_path: PathBuf,
    inner: RwLock<Inner>,
    echo_hashes: std::sync::Mutex<HashMap<[u8; 32], Instant>>,
    tx: broadcast::Sender<FeedEvent>,
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize().into()
}

#[derive(Serialize, Deserialize)]
struct PersistedFeed {
    items: Vec<FeedItem>,
    files: HashMap<String, (PathBuf, String, String)>,
}

fn feed_path_for(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("feed.json")
}

fn load_persisted_feed(path: &Path) -> (VecDeque<FeedItem>, HashMap<String, (PathBuf, String, String)>) {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return (VecDeque::with_capacity(RING_CAPACITY), HashMap::new());
    };
    let Ok(parsed) = serde_json::from_str::<PersistedFeed>(&raw) else {
        return (VecDeque::with_capacity(RING_CAPACITY), HashMap::new());
    };
    let files: HashMap<_, _> = parsed
        .files
        .into_iter()
        .filter(|(_, (p, _, _))| p.exists())
        .collect();
    let mut items = VecDeque::with_capacity(RING_CAPACITY);
    for item in parsed.items.into_iter().take(RING_CAPACITY) {
        if matches!(item.kind, ItemKind::Image | ItemKind::File) && !files.contains_key(&item.id) {
            continue;
        }
        items.push_back(item);
    }
    (items, files)
}

fn save_persisted_feed(
    path: &Path,
    items: &VecDeque<FeedItem>,
    files: &HashMap<String, (PathBuf, String, String)>,
) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let payload = PersistedFeed {
        items: items.iter().cloned().collect(),
        files: files.clone(),
    };
    if let Ok(json) = serde_json::to_string(&payload) {
        let _ = std::fs::write(path, json);
    }
}

impl AppState {
    pub fn new(config: Config, config_path: PathBuf) -> Arc<Self> {
        let (tx, _) = broadcast::channel(64);
        let auto_open_links = config.auto_open_links;
        let auto_sync_clipboard = config.auto_sync_clipboard;
        let retention_hours = config.retention_hours;
        let (mut items, mut files) = load_persisted_feed(&feed_path_for(&config_path));
        if let Some(hours) = retention_hours {
            let cutoff = now_ms() - (hours as i64) * 3_600_000;
            items.retain(|it| {
                let keep = it.created_at_ms >= cutoff;
                if !keep {
                    files.remove(&it.id);
                }
                keep
            });
        }
        Arc::new(Self {
            config,
            config_path,
            inner: RwLock::new(Inner {
                items,
                files,
                auto_open_links,
                auto_sync_clipboard,
                retention_hours,
            }),
            echo_hashes: std::sync::Mutex::new(HashMap::new()),
            tx,
        })
    }

    pub async fn push_item(&self, item: FeedItem, local_path: Option<PathBuf>) {
        let mut inner = self.inner.write().await;
        if let Some(path) = local_path {
            let name = item
                .file_name
                .clone()
                .unwrap_or_else(|| "file.bin".to_string());
            let mime = item
                .mime_type
                .clone()
                .unwrap_or_else(|| "application/octet-stream".to_string());
            inner.files.insert(item.id.clone(), (path, name, mime));
        }
        if inner.items.len() == RING_CAPACITY {
            if let Some(evicted) = inner.items.pop_back() {
                inner.files.remove(&evicted.id);
            }
        }
        inner.items.push_front(item.clone());
        save_persisted_feed(&feed_path_for(&self.config_path), &inner.items, &inner.files);
        drop(inner);
        let _ = self.tx.send(FeedEvent::Added(item));
    }

    pub async fn delete_item(&self, id: &str) -> bool {
        let mut inner = self.inner.write().await;
        let before = inner.items.len();
        inner.items.retain(|it| it.id != id);
        let removed = inner.items.len() != before;
        if removed {
            inner.files.remove(id);
            save_persisted_feed(&feed_path_for(&self.config_path), &inner.items, &inner.files);
        }
        drop(inner);
        if removed {
            let _ = self.tx.send(FeedEvent::Deleted(id.to_string()));
        }
        removed
    }

    pub async fn recent_items(&self) -> Vec<FeedItem> {
        self.inner.read().await.items.iter().cloned().collect()
    }

    pub async fn resolve_file_path(&self, id: &str) -> Option<(PathBuf, String, String)> {
        self.inner.read().await.files.get(id).cloned()
    }

    pub fn mark_incoming_hash_sync(&self, bytes: &[u8]) {
        let hash = sha256(bytes);
        let now = Instant::now();
        let mut hashes = self.echo_hashes.lock().unwrap_or_else(|e| e.into_inner());
        hashes.retain(|_, ts| now.duration_since(*ts) < ECHO_TTL);
        hashes.insert(hash, now);
    }

    pub fn should_suppress_echo_sync(&self, bytes: &[u8]) -> bool {
        let hash = sha256(bytes);
        let now = Instant::now();
        let mut hashes = self.echo_hashes.lock().unwrap_or_else(|e| e.into_inner());
        hashes.retain(|_, ts| now.duration_since(*ts) < ECHO_TTL);
        hashes.remove(&hash).is_some()
    }

    pub async fn mark_incoming_hash(&self, bytes: &[u8]) {
        self.mark_incoming_hash_sync(bytes);
    }

    pub async fn should_suppress_echo(&self, bytes: &[u8]) -> bool {
        self.should_suppress_echo_sync(bytes)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<FeedEvent> {
        self.tx.subscribe()
    }

    pub fn token(&self) -> &str {
        &self.config.token
    }

    pub fn port(&self) -> u16 {
        self.config.port
    }

    pub async fn clear_items(&self) {
        let mut inner = self.inner.write().await;
        inner.items.clear();
        inner.files.clear();
        save_persisted_feed(&feed_path_for(&self.config_path), &inner.items, &inner.files);
        drop(inner);
        let _ = self.tx.send(FeedEvent::Cleared);
    }

    pub async fn auto_open_links(&self) -> bool {
        self.inner.read().await.auto_open_links
    }

    fn persist_config_snapshot(&self, inner: &Inner) -> Result<()> {
        let mut updated = self.config.clone();
        updated.auto_open_links = inner.auto_open_links;
        updated.auto_sync_clipboard = inner.auto_sync_clipboard;
        updated.retention_hours = inner.retention_hours;
        config::save(&self.config_path, &updated)
    }

    pub async fn set_auto_open_links(&self, enabled: bool) -> Result<()> {
        let mut inner = self.inner.write().await;
        inner.auto_open_links = enabled;
        self.persist_config_snapshot(&inner)
    }

    pub async fn auto_sync_clipboard(&self) -> bool {
        self.inner.read().await.auto_sync_clipboard
    }

    pub async fn set_auto_sync_clipboard(&self, enabled: bool) -> Result<()> {
        let mut inner = self.inner.write().await;
        inner.auto_sync_clipboard = enabled;
        self.persist_config_snapshot(&inner)
    }

    pub async fn retention_hours(&self) -> Option<u32> {
        self.inner.read().await.retention_hours
    }

    pub async fn set_retention_hours(&self, hours: Option<u32>) -> Result<usize> {
        {
            let mut inner = self.inner.write().await;
            inner.retention_hours = hours;
            self.persist_config_snapshot(&inner)?;
        }
        Ok(self.prune_expired().await)
    }

    pub async fn prune_expired(&self) -> usize {
        let removed_ids: Vec<String> = {
            let mut inner = self.inner.write().await;
            let Some(hours) = inner.retention_hours else {
                return 0;
            };
            let cutoff = now_ms() - (hours as i64) * 3_600_000;
            let mut removed = Vec::new();
            inner.items.retain(|it| {
                let keep = it.created_at_ms >= cutoff;
                if !keep {
                    removed.push(it.id.clone());
                }
                keep
            });
            if !removed.is_empty() {
                for id in &removed {
                    inner.files.remove(id);
                }
                save_persisted_feed(&feed_path_for(&self.config_path), &inner.items, &inner.files);
            }
            removed
        };
        let count = removed_ids.len();
        for id in removed_ids {
            let _ = self.tx.send(FeedEvent::Deleted(id));
        }
        count
    }

    pub fn received_dir(&self) -> &Path {
        &self.config.received_dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn ring_buffer_keeps_latest_50_newest_first() {
        let dir = tempdir().unwrap();
        let cfg = Config {
            port: 7878,
            token: "t".into(),
            auto_open_links: false,
            auto_sync_clipboard: false,
            retention_hours: None,
            received_dir: dir.path().into(),
        };
        let state = AppState::new(cfg, dir.path().join("config.json"));
        for i in 0..55 {
            state
                .push_item(FeedItem::text(ItemSource::Pc, format!("msg-{i}")), None)
                .await;
        }
        let items = state.recent_items().await;
        assert_eq!(items.len(), 50);
        assert_eq!(items[0].content, "msg-54");
        assert_eq!(items[49].content, "msg-5");
    }

    #[tokio::test]
    async fn echo_dedup_suppresses_once_and_allows_subsequent_copy() {
        let dir = tempdir().unwrap();
        let cfg = Config {
            port: 7878,
            token: "t".into(),
            auto_open_links: false,
            auto_sync_clipboard: false,
            retention_hours: None,
            received_dir: dir.path().into(),
        };
        let state = AppState::new(cfg, dir.path().join("config.json"));
        state.mark_incoming_hash(b"hello from iphone").await;
        assert!(state.should_suppress_echo(b"hello from iphone").await);
        assert!(!state.should_suppress_echo(b"hello from iphone").await);
        assert!(!state.should_suppress_echo(b"different text").await);
    }

    #[tokio::test]
    async fn feed_persists_across_restart() {
        let dir = tempdir().unwrap();
        let cfg = Config {
            port: 7878,
            token: "t".into(),
            auto_open_links: false,
            auto_sync_clipboard: false,
            retention_hours: None,
            received_dir: dir.path().into(),
        };
        let cfg_path = dir.path().join("config.json");
        let file_path = dir.path().join("draft.pdf");
        std::fs::write(&file_path, b"pdf-bytes").unwrap();

        let state1 = AppState::new(cfg.clone(), cfg_path.clone());
        state1
            .push_item(FeedItem::text(ItemSource::Pc, "offline draft".into()), None)
            .await;
        let file_item = FeedItem::file(
            ItemSource::Pc,
            ItemKind::File,
            "draft.pdf".into(),
            "application/pdf".into(),
            9,
        );
        let file_id = file_item.id.clone();
        state1.push_item(file_item, Some(file_path.clone())).await;
        drop(state1);

        let state2 = AppState::new(cfg, cfg_path);
        let items = state2.recent_items().await;
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].file_name.as_deref(), Some("draft.pdf"));
        assert_eq!(items[1].content, "offline draft");
        let resolved = state2.resolve_file_path(&file_id).await;
        assert_eq!(resolved.map(|(p, _, _)| p), Some(file_path));
    }

    #[tokio::test]
    async fn clear_items_empties_feed_and_persists() {
        let dir = tempdir().unwrap();
        let cfg = Config {
            port: 7878,
            token: "t".into(),
            auto_open_links: false,
            auto_sync_clipboard: false,
            retention_hours: None,
            received_dir: dir.path().into(),
        };
        let cfg_path = dir.path().join("config.json");
        let state = AppState::new(cfg.clone(), cfg_path.clone());
        state
            .push_item(FeedItem::text(ItemSource::Pc, "junk".into()), None)
            .await;
        assert_eq!(state.recent_items().await.len(), 1);

        state.clear_items().await;
        assert!(state.recent_items().await.is_empty());

        let reloaded = AppState::new(cfg, cfg_path);
        assert!(reloaded.recent_items().await.is_empty());
    }

    #[tokio::test]
    async fn delete_item_removes_single_entry_and_persists() {
        let dir = tempdir().unwrap();
        let cfg = Config {
            port: 7878,
            token: "t".into(),
            auto_open_links: false,
            auto_sync_clipboard: false,
            retention_hours: None,
            received_dir: dir.path().into(),
        };
        let cfg_path = dir.path().join("config.json");
        let state = AppState::new(cfg.clone(), cfg_path.clone());
        let a = FeedItem::text(ItemSource::Pc, "keep".into());
        let b = FeedItem::text(ItemSource::Pc, "remove-me".into());
        let b_id = b.id.clone();
        state.push_item(a, None).await;
        state.push_item(b, None).await;

        assert!(state.delete_item(&b_id).await);
        assert!(!state.delete_item(&b_id).await);
        let remaining = state.recent_items().await;
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].content, "keep");

        let reloaded = AppState::new(cfg, cfg_path);
        assert_eq!(reloaded.recent_items().await.len(), 1);
    }

    #[tokio::test]
    async fn prune_expired_removes_items_older_than_retention_hours() {
        let dir = tempdir().unwrap();
        let cfg = Config {
            port: 7878,
            token: "t".into(),
            auto_open_links: false,
            auto_sync_clipboard: false,
            retention_hours: Some(24),
            received_dir: dir.path().into(),
        };
        let state = AppState::new(cfg, dir.path().join("config.json"));
        let mut old = FeedItem::text(ItemSource::Pc, "stale".into());
        old.created_at_ms -= 48 * 3_600_000;
        let fresh = FeedItem::text(ItemSource::Pc, "fresh".into());
        state.push_item(old, None).await;
        state.push_item(fresh, None).await;

        let pruned = state.prune_expired().await;
        assert_eq!(pruned, 1);
        let remaining = state.recent_items().await;
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].content, "fresh");
    }
}
