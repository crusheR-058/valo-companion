//! Discord Rich Presence: menus / agent select / in a match on <map> with the score, your rank, and since when.
//! On only when Settings → Discord is on and an Application ID is set. The IPC lives on its own thread,
//! so a missing or slow Discord never blocks the UI; it reconnects quietly every 15 s while wanted.
use crate::{api::rank_of, background::shared, content::content, live, store::settings};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient, activity::{Activity, Timestamps}};
use gpui::{App, Global};
use std::{sync::mpsc, time::Duration};

#[derive(Clone, Debug, PartialEq)]
struct Want { client_id: String, details: String, state: String, start: i64 }

struct Discord {
    tx: mpsc::Sender<Option<Want>>,
    last: Option<Want>,
    /// Loop state and when it began, for the "elapsed" timer.
    since: (String, i64),
}
impl Global for Discord {}

pub fn init(cx: &mut App) {
    let (tx, rx) = mpsc::channel::<Option<Want>>();
    std::thread::Builder::new().name("discord-ipc".into()).spawn(move || ipc_loop(rx)).ok();
    cx.set_global(Discord { tx, last: None, since: (String::new(), 0) });
}

/// Runs after each friends poll (15 s): works out the activity and sends it when it changed.
pub fn on_friends(cx: &mut App) {
    let s = settings(cx);
    let id = s.discord_id.trim().to_string();
    let status = live::my_status(cx);
    let want = if s.discord && valid_id(&id) {
        status.as_ref().filter(|st| !st.loop_state.is_empty()).map(|st| {
            let c = content(cx);
            let map = c.map(&st.map).and_then(|m| m["displayName"].as_str().map(String::from)).unwrap_or_default();
            let rank = shared(cx).overview.ready().map(|ov| { let (t, rr, _) = rank_of(&ov["mmr"]); if t > 0 { format!("{} · {rr} RR", c.tier_name(t)) } else { "Unrated".into() } }).unwrap_or_default();
            let (details, state) = text(&st.loop_state, &map, st.score, &rank);
            (st.loop_state.clone(), details, state)
        })
    } else { None };
    let d = cx.global_mut::<Discord>();
    let want = want.map(|(loop_state, details, state)| {
        if d.since.0 != loop_state { d.since = (loop_state, chrono::Utc::now().timestamp()); }
        Want { client_id: id, details, state, start: d.since.1 }
    });
    if want != d.last {
        d.last = want.clone();
        let _ = d.tx.send(want);
    }
}

/// Discord application ids are 17–20 digit snowflakes.
fn valid_id(id: &str) -> bool { (17..=20).contains(&id.len()) && id.chars().all(|c| c.is_ascii_digit()) }

/// (details, state) lines.
fn text(loop_state: &str, map: &str, score: Option<(i64, i64)>, rank: &str) -> (String, String) {
    let on = |what: &str| if map.is_empty() { what.to_string() } else { format!("{what} on {map}") };
    let details = match loop_state {
        "PREGAME" => on("Agent select"),
        "INGAME" => match score { Some((a, b)) => format!("{} · {a}–{b}", on("In a match")), None => on("In a match") },
        _ => "In the menus".into(),
    };
    (details, if rank.is_empty() { "VALORANT".into() } else { rank.to_string() })
}

fn ipc_loop(rx: mpsc::Receiver<Option<Want>>) {
    let mut want: Option<Want> = None;
    let mut client: Option<(String, DiscordIpcClient)> = None;
    let mut applied = true;
    loop {
        match rx.recv_timeout(Duration::from_secs(15)) {
            Ok(w) => { want = w; applied = false; }
            // Re-send every 15 s: notices a restarted Discord and reconnects to it.
            Err(mpsc::RecvTimeoutError::Timeout) => if want.is_some() { applied = false },
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if applied { continue; }
        let Some(w) = &want else {
            if let Some((_, mut c)) = client.take() { let _ = c.clear_activity(); let _ = c.close(); }
            applied = true;
            continue;
        };
        if client.as_ref().is_some_and(|(id, _)| *id != w.client_id) {
            if let Some((_, mut c)) = client.take() { let _ = c.close(); }
        }
        if client.is_none() {
            // Discord not running: stay quiet and try again on the next tick.
            let Ok(mut c) = DiscordIpcClient::new(&w.client_id) else { continue };
            if c.connect().is_err() { continue; }
            client = Some((w.client_id.clone(), c));
        }
        let Some((_, c)) = client.as_mut() else { continue };
        let a = Activity::new().details(&w.details).state(&w.state).timestamps(Timestamps::new().start(w.start));
        if c.set_activity(a).is_ok() { applied = true; } else { let _ = c.close(); client = None; }
    }
    if let Some((_, mut c)) = client { let _ = c.close(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn activity_text() {
        assert_eq!(text("MENUS", "", None, ""), ("In the menus".into(), "VALORANT".into()));
        assert_eq!(text("PREGAME", "Ascent", None, "Gold 2 · 40 RR").0, "Agent select on Ascent");
        assert_eq!(text("INGAME", "Bind", Some((7, 5)), "").0, "In a match on Bind · 7–5");
        assert!(valid_id("123456789012345678") && !valid_id("abc") && !valid_id("123"));
    }
}
