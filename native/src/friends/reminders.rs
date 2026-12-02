//! Match reminders: watch a friend and get a Windows notification when they finish a match, return to
//! the menus or come online. Each watch lasts 6 hours. Also the "any friend finished a match" alert
//! (Settings → friend alerts) for friends you don't watch, so both share one presence tracker.
//! Saved in `friend-reminders.json`.
use crate::{api::decode_presence, background::shared, store::settings, ui};
use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const WATCH_MS: i64 = 6 * 3600 * 1000;
const FILE: &str = "friend-reminders.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind { MatchEnd, Menus, Online }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Watch { pub puuid: String, pub name: String, pub kinds: Vec<Kind>, pub created_ms: i64 }

impl Watch {
    pub fn expired(&self, now: i64) -> bool { now - self.created_ms >= WATCH_MS }
    pub fn left_ms(&self, now: i64) -> i64 { (self.created_ms + WATCH_MS - now).max(0) }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Reminders { pub friend_notifications: bool, pub friend_notification_sound: bool, pub watches: Vec<Watch> }

impl Default for Reminders {
    fn default() -> Self { Reminders { friend_notifications: true, friend_notification_sound: true, watches: vec![] } }
}
impl Global for Reminders {}

impl Reminders {
    /// Drops expired watches; true when something changed.
    fn prune(&mut self, now: i64) -> bool {
        let n = self.watches.len();
        self.watches.retain(|w| !w.expired(now));
        n != self.watches.len()
    }
}

/// Last seen loop state per friend (`None` = not in VALORANT). `None` overall until the first poll.
#[derive(Default)]
struct Seen(Option<HashMap<String, Option<String>>>);
impl Global for Seen {}

pub fn init(cx: &mut App) {
    let mut r: Reminders = crate::paths::load_json(FILE);
    if r.prune(ui::now_ms()) { crate::paths::save_json(FILE, &r); }
    cx.set_global(r);
}

pub fn get(cx: &App) -> &Reminders { cx.global::<Reminders>() }

/// Changes the reminders, saves them and refreshes every window.
pub fn update(cx: &mut App, f: impl FnOnce(&mut Reminders)) {
    let r = cx.global_mut::<Reminders>();
    f(r);
    r.prune(ui::now_ms());
    crate::paths::save_json(FILE, r);
    cx.refresh_windows();
}

pub fn watch_of<'a>(cx: &'a App, puuid: &str) -> Option<&'a Watch> {
    let now = ui::now_ms();
    get(cx).watches.iter().find(|w| w.puuid == puuid && !w.expired(now))
}

/// Starts or stops watching a friend.
pub fn toggle(cx: &mut App, puuid: &str, name: &str) {
    let on = watch_of(cx, puuid).is_some();
    let (puuid, name) = (puuid.to_string(), name.to_string());
    update(cx, move |r| {
        r.watches.retain(|w| w.puuid != puuid);
        if !on { r.watches.push(Watch { puuid, name, kinds: vec![Kind::MatchEnd, Kind::Menus, Kind::Online], created_ms: ui::now_ms() }); }
    });
}

/// What changed between two polls for one friend. Ordered by importance; the first one that a watch wants is shown.
pub fn transitions(before: Option<&str>, after: Option<&str>) -> Vec<Kind> {
    let mut out = vec![];
    if before == Some("INGAME") && after != Some("INGAME") { out.push(Kind::MatchEnd); }
    if before.is_none() && after.is_some() { out.push(Kind::Online); }
    if after == Some("MENUS") && before != Some("MENUS") { out.push(Kind::Menus); }
    out
}

pub fn message(name: &str, k: Kind) -> String {
    match k {
        Kind::MatchEnd => format!("{name} just finished a match"),
        Kind::Menus => format!("{name} is back in the menus"),
        Kind::Online => format!("{name} is online"),
    }
}

/// Called after every friends poll (see `jobs.rs`).
pub fn on_friends(cx: &mut App) {
    let Some(f) = shared(cx).friends.ready() else { return };
    let mut now: HashMap<String, Option<String>> = f["friends"].as_array().into_iter().flatten()
        .filter_map(|x| Some((x["puuid"].as_str()?.to_string(), None))).collect();
    let mut names: HashMap<String, String> = f["friends"].as_array().into_iter().flatten()
        .filter_map(|x| Some((x["puuid"].as_str()?.to_string(), x["game_name"].as_str()?.to_string()))).collect();
    for p in f["presences"].as_array().into_iter().flatten().filter(|p| p["product"] == "valorant") {
        let Some(id) = p["puuid"].as_str() else { continue };
        if let Some(slot) = now.get_mut(id) { *slot = Some(decode_presence(p).loop_state); }
    }
    let Some(prev) = cx.default_global::<Seen>().0.replace(now.clone()) else { return };

    let t = ui::now_ms();
    if get(cx).watches.iter().any(|w| w.expired(t)) { update(cx, |_| {}); }
    let r = get(cx).clone();
    let all_finished = settings(cx).friend_notify;
    let watches_on = r.friend_notifications && settings(cx).match_reminders;
    let mut out = vec![];
    for (id, after) in &now {
        let Some(before) = prev.get(id) else { continue };
        let kinds = transitions(before.as_deref(), after.as_deref());
        if kinds.is_empty() { continue }
        let name = names.remove(id).unwrap_or_default();
        match r.watches.iter().find(|w| &w.puuid == id) {
            Some(w) => if watches_on {
                if let Some(k) = kinds.iter().find(|k| w.kinds.contains(k)) { out.push(message(if name.is_empty() { &w.name } else { &name }, *k)); }
            },
            None => if all_finished && kinds.contains(&Kind::MatchEnd) && !name.is_empty() { out.push(message(&name, Kind::MatchEnd)); },
        }
    }
    let sound = r.friend_notification_sound && !out.is_empty();
    for m in out { ui::system_notify(cx, "KRYPTIX", m); }
    if sound { chime(); }
}

/// Windows toasts from gpui are silent, so the sound is played separately.
// shortcut: plays a system wav through PowerShell; switch to PlaySound if a `windows` dependency is added.
fn chime() {
    #[cfg(windows)]
    std::thread::spawn(|| {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", "(New-Object Media.SoundPlayer \"$env:WINDIR\\Media\\Windows Notify System Generic.wav\").PlaySync()"])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_transitions() {
        assert_eq!(transitions(Some("INGAME"), Some("MENUS")), vec![Kind::MatchEnd, Kind::Menus]);
        assert_eq!(transitions(Some("INGAME"), None), vec![Kind::MatchEnd]);
        assert_eq!(transitions(None, Some("MENUS")), vec![Kind::Online, Kind::Menus]);
        assert_eq!(transitions(None, Some("INGAME")), vec![Kind::Online]);
        assert_eq!(transitions(Some("PREGAME"), Some("MENUS")), vec![Kind::Menus]);
        assert!(transitions(Some("INGAME"), Some("INGAME")).is_empty());
        assert!(transitions(Some("MENUS"), Some("PREGAME")).is_empty());
        assert!(transitions(None, None).is_empty());
    }

    #[test]
    fn watches_expire_after_six_hours() {
        let w = Watch { puuid: "a".into(), name: "A".into(), kinds: vec![Kind::Online], created_ms: 1_000 };
        assert!(!w.expired(1_000 + WATCH_MS - 1));
        assert!(w.expired(1_000 + WATCH_MS));
        assert_eq!(w.left_ms(1_000 + WATCH_MS - 60_000), 60_000);
        let mut r = Reminders { watches: vec![w.clone(), Watch { created_ms: 5_000_000, ..w }], ..Default::default() };
        assert!(r.prune(1_000 + WATCH_MS));
        assert_eq!(r.watches.len(), 1);
        assert!(!r.prune(1_000 + WATCH_MS));
    }

    #[test]
    fn file_format() {
        let r: Reminders = serde_json::from_str(r#"{"friendNotificationSound":false,"watches":[{"puuid":"p","name":"N","kinds":["match_end","online"],"created_ms":7}]}"#).unwrap();
        assert!(r.friend_notifications && !r.friend_notification_sound);
        assert_eq!(r.watches[0].kinds, vec![Kind::MatchEnd, Kind::Online]);
        assert!(serde_json::to_string(&r).unwrap().contains("\"friendNotifications\":true"));
    }
}
