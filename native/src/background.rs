//! App-wide data and jobs that outlive any page: connection state, friends and presences, your own loadout.
//! Pages read `shared(cx)` instead of fetching the same things again. Other jobs (alerts, reminders,
//! friend activity, Discord) hook in through `on_friends` in `init`.
use crate::{api::{Api, Presence, decode_presence}, rt::{Remote, load_app}};
use gpui::{App, Global};
use serde_json::Value;
use std::time::Duration;

#[derive(Default)]
pub struct Shared {
    /// `{puuid, region, session, mmr}`; Failed means the Riot Client is not reachable (the shell shows the gate).
    pub overview: Remote<Value>,
    /// `{friends, presences}` from the Riot Client, refreshed every 15 s.
    pub friends: Remote<Value>,
    /// Your equipped loadout (player card for the account chip).
    pub loadout: Remote<Value>,
}
impl Global for Shared {}

pub fn shared(cx: &App) -> &Shared { cx.global::<Shared>() }

pub fn api(cx: &App) -> Api { cx.global::<Api>().clone() }

/// Your own VALORANT presence (menus / pregame / in game), from the friends poll.
pub fn my_presence(cx: &App) -> Option<Presence> {
    let me = shared(cx).overview.ready()?["puuid"].as_str()?.to_string();
    let f = shared(cx).friends.ready()?;
    f["presences"].as_array()?.iter().find(|p| p["puuid"] == me.as_str() && p["product"] == "valorant").map(decode_presence)
}

/// Friend puuid → game name, from the friends poll.
pub fn friend_names(cx: &App) -> std::collections::HashMap<String, String> {
    shared(cx).friends.ready().and_then(|f| f["friends"].as_array().cloned()).unwrap_or_default().iter()
        .filter_map(|f| Some((f["puuid"].as_str()?.to_string(), f["game_name"].as_str()?.to_string()))).collect()
}

pub fn refresh_overview(cx: &mut App) {
    let a = api(cx);
    load_app(cx, async move { a.overview().await }, |r, cx| {
        let ok = r.is_ok();
        // A failure always replaces old data here: the gate must show when the client goes away.
        cx.global_mut::<Shared>().overview = match r { Ok(v) => Remote::Ready(v), Err(e) => Remote::Failed(e) };
        if ok { refresh_loadout(cx); }
        cx.refresh_windows();
    }).detach();
}

pub fn refresh_loadout(cx: &mut App) {
    let a = api(cx);
    load_app(cx, async move { a.loadout().await }, |r, cx| { cx.global_mut::<Shared>().loadout.set(r); cx.refresh_windows(); }).detach();
}

/// Starts the polls. Friends: every 15 s. Connection: every 5 s while down, every 60 s while up.
pub fn init(cx: &mut App) {
    cx.set_global(Shared::default());
    let a = api(cx);
    load_app(cx, async move { a.warmup().await }, |_, _| {}).detach();
    refresh_overview(cx);

    cx.spawn(async move |cx| loop {
        let down = cx.update(|cx| matches!(shared(cx).overview, Remote::Failed(_)));
        cx.background_executor().timer(Duration::from_secs(if down { 5 } else { 60 })).await;
        cx.update(refresh_overview);
    }).detach();

    cx.spawn(async move |cx| loop {
        cx.update(|cx| {
            let a = api(cx);
            load_app(cx, async move { a.friends().await }, |r, cx| {
                cx.global_mut::<Shared>().friends.set(r);
                crate::jobs::on_friends(cx);
                cx.refresh_windows();
            }).detach();
        });
        cx.background_executor().timer(Duration::from_secs(15)).await;
    }).detach();
}
