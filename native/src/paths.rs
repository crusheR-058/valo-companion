//! Where KRYPTIX keeps files, and small JSON load/save helpers. Everything stays on this device.
use serde::{Serialize, de::DeserializeOwned};
use std::path::PathBuf;

fn env_dir(var: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("KRYPTIX")
}

/// Settings, notes, journals, boards: `%APPDATA%\KRYPTIX`.
pub fn data_dir() -> PathBuf { env_dir("APPDATA") }
/// Re-downloadable things (match details, images, game content): `%LOCALAPPDATA%\KRYPTIX\cache`.
pub fn cache_dir() -> PathBuf { env_dir("LOCALAPPDATA").join("cache") }

/// Reads `data_dir()/name`; a missing or unreadable file gives the default.
pub fn load_json<T: DeserializeOwned + Default>(name: &str) -> T {
    std::fs::read_to_string(data_dir().join(name)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Writes `data_dir()/name` through a temp file so a crash mid-write never leaves half a file.
pub fn save_json<T: Serialize>(name: &str, value: &T) {
    let path = data_dir().join(name);
    if let Some(d) = path.parent() { let _ = std::fs::create_dir_all(d); }
    let tmp = path.with_extension("tmp");
    if let Ok(text) = serde_json::to_string_pretty(value) {
        if std::fs::write(&tmp, text).is_ok() { let _ = std::fs::rename(&tmp, &path); }
    }
}
