use anyhow::{Context, Result};
use directories::UserDirs;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Config {
    pub port: u16,
    pub token: String,
    pub auto_open_links: bool,
    #[serde(default)]
    pub auto_sync_clipboard: bool,
    #[serde(default)]
    pub retention_hours: Option<u32>,
    pub received_dir: PathBuf,
}

pub fn default_config_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata).join("PCBridge").join("config.json");
    }
    PathBuf::from("PCBridge").join("config.json")
}

pub fn default_received_dir() -> PathBuf {
    if let Some(dirs) = UserDirs::new() {
        if let Some(downloads) = dirs.download_dir() {
            return downloads.join("PCBridge");
        }
        return dirs.home_dir().join("Downloads").join("PCBridge");
    }
    PathBuf::from("PCBridgeReceived")
}

pub fn load_or_create(path: &Path) -> Result<Config> {
    if path.exists() {
        let data = fs::read_to_string(path)
            .with_context(|| format!("failed to read config at {}", path.display()))?;
        let cfg: Config = serde_json::from_str(&data)
            .with_context(|| format!("failed to parse config at {}", path.display()))?;
        return Ok(cfg);
    }

    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    let cfg = Config {
        port: 7878,
        token: hex::encode(bytes),
        auto_open_links: false,
        auto_sync_clipboard: false,
        retention_hours: None,
        received_dir: default_received_dir(),
    };
    save(path, &cfg)?;
    Ok(cfg)
}

pub fn save(path: &Path, cfg: &Config) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create config dir {}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(cfg)?;
    fs::write(path, json).with_context(|| format!("failed to write config at {}", path.display()))?;
    Ok(())
}

fn is_windows_reserved(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

pub fn sanitize_filename(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .find(|seg| !seg.trim().is_empty())
        .unwrap_or("");

    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        .collect();

    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return "file.bin".to_string();
    }

    let stem = trimmed.split('.').next().unwrap_or(trimmed).trim_end();

    if is_windows_reserved(stem) {
        format!("_{trimmed}")
    } else {
        trimmed.to_string()
    }
}

pub fn allocate_unique_path(dir: &Path, raw_name: &str) -> PathBuf {
    let safe = sanitize_filename(raw_name);
    let candidate = dir.join(&safe);
    if !candidate.exists() {
        return candidate;
    }

    let path = Path::new(&safe);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let ext = path.extension().and_then(|e| e.to_str());

    for n in 1u32.. {
        let next_name = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({n}).{e}"),
            _ => format!("{stem} ({n})"),
        };
        let next_path = dir.join(next_name);
        if !next_path.exists() {
            return next_path;
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn load_or_create_generates_64_char_hex_token_and_persists() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        let cfg1 = load_or_create(&path).unwrap();
        assert_eq!(cfg1.port, 7878);
        assert_eq!(cfg1.token.len(), 64);
        assert!(!cfg1.auto_open_links);
        let cfg2 = load_or_create(&path).unwrap();
        assert_eq!(cfg1.token, cfg2.token);
    }

    #[test]
    fn sanitize_filename_blocks_traversal_and_reserved_names() {
        assert_eq!(sanitize_filename("../../evil.exe"), "evil.exe");
        assert_eq!(sanitize_filename("C:\\Windows\\system32\\cmd.exe"), "cmd.exe");
        assert_eq!(sanitize_filename("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_filename("CON.tar.gz"), "_CON.tar.gz");
        assert_eq!(sanitize_filename("CON .txt"), "_CON .txt");
        assert_eq!(sanitize_filename("   "), "file.bin");
        assert_eq!(sanitize_filename("report 2026.pdf"), "report 2026.pdf");
    }

    #[test]
    fn allocate_unique_path_appends_counter_on_collision() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("doc.pdf"), b"a").unwrap();
        let p = allocate_unique_path(dir.path(), "doc.pdf");
        assert_eq!(p.file_name().unwrap(), "doc (1).pdf");
    }
}
