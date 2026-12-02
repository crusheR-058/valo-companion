//! Runs after every friends poll (15 s). Each feature that reacts to friends' presences hooks in here.
use crate::{api::decode_presence, background::{friend_names, shared}, store::settings, ui};
use gpui::{App, Global};
use std::collections::HashMap;

/// Last seen loop state per friend, to spot "just finished a match".
#[derive(Default)]
struct LastLoop(HashMap<String, String>);
impl Global for LastLoop {}

pub fn on_friends(cx: &mut App) {
    friend_finished(cx);
    crate::friends::reminders::on_friends(cx);
    crate::activity::on_friends(cx);
    crate::discord::on_friends(cx);
}

/// "X just finished a match" (Settings → friend alerts).
fn friend_finished(cx: &mut App) {
    let names = friend_names(cx);
    let Some(f) = shared(cx).friends.ready() else { return };
    let now: Vec<(String, String)> = f["presences"].as_array().into_iter().flatten()
        .filter(|p| p["product"] == "valorant")
        .filter_map(|p| Some((p["puuid"].as_str()?.to_string(), decode_presence(p).loop_state))).collect();
    let on = settings(cx).friend_notify;
    let prev = std::mem::take(&mut cx.default_global::<LastLoop>().0);
    let mut next = HashMap::new();
    for (puuid, state) in now {
        if on && prev.get(&puuid).is_some_and(|s| s == "INGAME") && state != "INGAME" {
            if let Some(n) = names.get(&puuid) { ui::system_notify(cx, "KRYPTIX", format!("{n} just finished a match")); }
        }
        next.insert(puuid, state);
    }
    cx.global_mut::<LastLoop>().0 = next;
}
