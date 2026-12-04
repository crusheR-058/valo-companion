//! Settings and small notes saved on this device (`%APPDATA%\KRYPTIX`). Never sent anywhere.
//! Features with their own data (journal, strategies, friend activity…) use `paths::load_json` / `save_json` directly.
use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub overlay: bool,
    pub hotkey: String,
    pub overlay_corner: String,
    pub overlay_opacity: f32,
    pub discord: bool,
    pub discord_id: String,
    pub close_to_tray: bool,
    pub start_with_windows: bool,
    /// Hides opponent and hidden-player details and polls the live match less often.
    pub safe_mode: bool,
    pub friend_notify: bool,
    pub wishlist_notify: bool,
    pub chat_notify: bool,
    /// Windows notification when a watched friend's match ends.
    pub match_reminders: bool,
    /// Optional HenrikDev API key for the player statistics view (https://docs.henrikdev.xyz).
    pub henrik_key: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "kryptix".into(), overlay: true, hotkey: "Alt+F".into(), overlay_corner: "top-right".into(), overlay_opacity: 0.92,
            discord: false, discord_id: String::new(), close_to_tray: false, start_with_windows: false, safe_mode: true,
            friend_notify: true, wishlist_notify: true, chat_notify: true, match_reminders: true, henrik_key: String::new(),
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    /// Memo id → text.
    pub memos: BTreeMap<String, String>,
    /// Loadout preset name → loadout JSON.
    pub presets: BTreeMap<String, Value>,
    /// Night Market offer ids already revealed.
    pub revealed: BTreeSet<String>,
    /// Wished skin uuids.
    pub wishlist: BTreeSet<String>,
    /// "offerId:day" keys already announced, so each wishlist alert fires once.
    pub notified: BTreeSet<String>,
}

#[derive(Clone)]
pub struct Store { pub settings: Settings, pub notes: Notes }
impl Global for Store {}

pub fn init(cx: &mut App) {
    cx.set_global(Store { settings: crate::paths::load_json("settings.json"), notes: crate::paths::load_json("notes.json") });
}

pub fn settings(cx: &App) -> &Settings { &cx.global::<Store>().settings }
pub fn notes(cx: &App) -> &Notes { &cx.global::<Store>().notes }

/// Changes settings, saves them and refreshes every window.
pub fn update_settings(cx: &mut App, f: impl FnOnce(&mut Settings)) {
    let s = &mut cx.global_mut::<Store>().settings;
    f(s);
    crate::paths::save_json("settings.json", s);
    cx.refresh_windows();
}

pub fn update_notes(cx: &mut App, f: impl FnOnce(&mut Notes)) {
    let n = &mut cx.global_mut::<Store>().notes;
    f(n);
    crate::paths::save_json("notes.json", n);
    cx.refresh_windows();
}
