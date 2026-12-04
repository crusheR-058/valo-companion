//! Settings that touch the system: Windows start-up entry, cache folder, update check, hotkey format.
use std::{path::Path, process::Command};

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "KRYPTIX";
/// Same feed the Tauri updater used.
const LATEST_JSON: &str = "https://github.com/crusheR-058/valo-companion/releases/latest/download/latest.json";
pub const RELEASES: &str = "https://github.com/crusheR-058/valo-companion/releases/latest";

fn reg(args: &[&str]) -> std::io::Result<std::process::Output> {
    let mut c = Command::new("reg");
    c.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c.output()
}

pub fn autostart_enabled() -> bool {
    reg(&["query", RUN_KEY, "/v", RUN_VALUE]).map(|o| o.status.success()).unwrap_or(false)
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let out = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        reg(&["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &format!("\"{}\"", exe.display()), "/f"])
    } else {
        if !autostart_enabled() { return Ok(()); }
        reg(&["delete", RUN_KEY, "/v", RUN_VALUE, "/f"])
    }.map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

/// Folders under the cache that are safe to delete (they download again).
const CACHED: &[&str] = &["images", "matches"];

fn dir_size(p: &Path) -> u64 {
    std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| match e.metadata() {
        Ok(m) if m.is_dir() => dir_size(&e.path()),
        Ok(m) => m.len(),
        Err(_) => 0,
    }).sum()
}

pub fn cache_size() -> u64 { CACHED.iter().map(|d| dir_size(&crate::paths::cache_dir().join(d))).sum() }

/// Deletes the image and match caches; returns the bytes freed.
pub fn clear_cache() -> u64 {
    let before = cache_size();
    for d in CACHED { let _ = std::fs::remove_dir_all(crate::paths::cache_dir().join(d)); }
    before.saturating_sub(cache_size())
}

pub fn mb(bytes: u64) -> String { format!("{:.1} MB", bytes as f64 / 1_048_576.) }

pub async fn latest_version() -> Result<String, String> {
    let v: serde_json::Value = reqwest::Client::new().get(LATEST_JSON).header("User-Agent", "KRYPTIX").send().await
        .map_err(|e| e.to_string())?.error_for_status().map_err(|e| e.to_string())?
        .json().await.map_err(|e| e.to_string())?;
    v["version"].as_str().map(String::from).ok_or_else(|| "No version in the release feed.".into())
}

fn parts(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next().unwrap_or("")
        .split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// Whether `latest` is a higher x.y.z than `current` ("v" prefix and pre-release suffix ignored).
pub fn newer(latest: &str, current: &str) -> bool {
    let (mut a, mut b) = (parts(latest), parts(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// "Ctrl+Alt+F" from a key press; None without Ctrl/Alt/Shift (a bare key would fire while typing in game chat).
pub fn hotkey(ctrl: bool, alt: bool, shift: bool, key: &str) -> Option<String> {
    if !(ctrl || alt || shift) || key.is_empty() || matches!(key, "control" | "alt" | "shift" | "platform" | "escape") { return None; }
    let key = if key.chars().count() <= 3 { key.to_uppercase() } else {
        let mut c = key.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    };
    let mods = [(ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift")];
    Some(mods.iter().filter(|m| m.0).map(|m| m.1).chain([key.as_str()]).collect::<Vec<_>>().join("+"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(newer("v0.3.0", "0.2.0"));
        assert!(newer("0.2.10", "0.2.9"));
        assert!(newer("1.0", "0.9.9"));
        assert!(!newer("0.2.0", "0.2.0"));
        assert!(!newer("0.1.9", "0.2.0"));
        assert!(!newer("0.2.0-beta", "0.2.0"));
    }
    #[test]
    fn hotkeys() {
        assert_eq!(hotkey(false, true, false, "f").as_deref(), Some("Alt+F"));
        assert_eq!(hotkey(true, false, true, "f9").as_deref(), Some("Ctrl+Shift+F9"));
        assert_eq!(hotkey(true, false, false, "space").as_deref(), Some("Ctrl+Space"));
        assert_eq!(hotkey(false, false, false, "f"), None);
        assert_eq!(hotkey(true, false, false, "control"), None);
    }
    #[test]
    fn sizes() { assert_eq!(mb(1_572_864), "1.5 MB"); }
}
