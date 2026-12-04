//! Embedded assets: KRYPTIX icons and brand mark first, then gpui-component's icon set.
use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

macro_rules! own {
    ($($path:literal),* $(,)?) => { &[$(($path, include_bytes!(concat!("../assets/", $path)) as &[u8])),*] };
}

const OWN: &[(&str, &[u8])] = own!(
    "brand/kryptix-mark.png",
    "icons/k-activity.svg", "icons/k-bell.svg", "icons/k-chat.svg", "icons/k-collection.svg", "icons/k-dashboard.svg",
    "icons/k-friends.svg", "icons/k-history.svg", "icons/k-journal.svg", "icons/k-leaderboard.svg", "icons/k-live.svg",
    "icons/k-loadout.svg", "icons/k-memo.svg", "icons/k-party.svg", "icons/k-players.svg", "icons/k-progression.svg",
    "icons/k-settings.svg", "icons/k-shop.svg", "icons/k-stats.svg", "icons/k-strategies.svg", "icons/k-weapons.svg",
);

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, b)) = OWN.iter().find(|(p, _)| *p == path) { return Ok(Some(Cow::Borrowed(b))); }
        gpui_kit_assets::Assets.load(path)
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut v: Vec<SharedString> = OWN.iter().filter(|(p, _)| p.starts_with(path)).map(|(p, _)| (*p).into()).collect();
        v.extend(gpui_kit_assets::Assets.list(path)?);
        Ok(v)
    }
}
