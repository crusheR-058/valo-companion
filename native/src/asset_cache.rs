//! Remote images (valorant-api.com media) downloaded once into the cache folder and shown from disk.
use gpui::{App, Global};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
};

#[derive(Default)]
struct Images(HashMap<String, Option<PathBuf>>);
impl Global for Images {}

fn file_for(url: &str) -> PathBuf {
    let mut h = DefaultHasher::new();
    url.hash(&mut h);
    let ext = url.rsplit('.').next().filter(|e| e.len() <= 4).unwrap_or("png");
    crate::paths::cache_dir().join("images").join(format!("{:016x}.{ext}", h.finish()))
}

/// Local path of `url` if it is already downloaded; otherwise starts the download and returns None.
/// Windows refresh when it lands, so callers just render a placeholder meanwhile.
pub fn image(url: &str, cx: &mut App) -> Option<PathBuf> {
    if url.is_empty() { return None; }
    if let Some(state) = cx.default_global::<Images>().0.get(url) { return state.clone(); }
    let file = file_for(url);
    if file.exists() {
        cx.global_mut::<Images>().0.insert(url.into(), Some(file.clone()));
        return Some(file);
    }
    cx.global_mut::<Images>().0.insert(url.into(), None);
    let u = url.to_string();
    crate::rt::load_app(cx, async move {
        let bytes = reqwest::get(&u).await.map_err(|e| e.to_string())?.error_for_status().map_err(|e| e.to_string())?
            .bytes().await.map_err(|e| e.to_string())?;
        if let Some(d) = file.parent() { let _ = std::fs::create_dir_all(d); }
        std::fs::write(&file, &bytes).map_err(|e| e.to_string())?;
        Ok((u, file))
    }, |r, cx| if let Ok((u, f)) = r {
        cx.global_mut::<Images>().0.insert(u, Some(f));
        cx.refresh_windows();
    }).detach();
    None
}
