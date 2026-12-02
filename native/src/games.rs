//! Your recent matches with your own player row, shared by Dashboard, History and Stats.
use crate::{api::Api, content::content, theme::pal, ui};
use gpui::{prelude::*, *};
use gpui_component::{h_flex, v_flex};
use serde_json::Value;

#[derive(Clone)]
pub struct Game {
    /// Full match details (`/match-details/v1/matches/{id}`).
    pub m: Value,
    /// Your row in `m["players"]`.
    pub p: Value,
    pub won: bool,
}

impl Game {
    pub fn kills(&self) -> i64 { self.p["stats"]["kills"].as_i64().unwrap_or(0) }
    pub fn deaths(&self) -> i64 { self.p["stats"]["deaths"].as_i64().unwrap_or(0) }
    pub fn assists(&self) -> i64 { self.p["stats"]["assists"].as_i64().unwrap_or(0) }
    /// Average combat score.
    pub fn acs(&self) -> f64 {
        self.p["stats"]["score"].as_f64().unwrap_or(0.) / self.p["stats"]["roundsPlayed"].as_f64().unwrap_or(1.).max(1.)
    }
    pub fn agent(&self) -> &str { self.p["characterId"].as_str().unwrap_or("") }
    pub fn map_id(&self) -> &str { self.m["matchInfo"]["mapId"].as_str().unwrap_or("") }
    pub fn queue(&self) -> &str { self.m["matchInfo"]["queueID"].as_str().unwrap_or("") }
    pub fn started_ms(&self) -> i64 { self.m["matchInfo"]["gameStartMillis"].as_i64().unwrap_or(0) }
    pub fn id(&self) -> &str { self.m["matchInfo"]["matchId"].as_str().unwrap_or("") }
    /// "13 – 7" with your team first.
    pub fn score(&self) -> String {
        let team = self.p["teamId"].as_str().unwrap_or("");
        let teams = self.m["teams"].as_array().cloned().unwrap_or_default();
        let mine = teams.iter().find(|t| t["teamId"] == team).and_then(|t| t["roundsWon"].as_i64()).unwrap_or(0);
        let theirs = teams.iter().find(|t| t["teamId"] != team).and_then(|t| t["roundsWon"].as_i64()).unwrap_or(0);
        format!("{mine} – {theirs}")
    }
}

/// Builds a Game from match details for `puuid`.
pub fn game_of(m: Value, puuid: &str) -> Option<Game> {
    let p = m["players"].as_array()?.iter().find(|x| x["subject"] == puuid)?.clone();
    let won = m["teams"].as_array().into_iter().flatten().any(|t| t["teamId"] == p["teamId"] && t["won"] == true);
    Some(Game { m, p, won })
}

/// Last `n` matches of `puuid` (you when None), newest first, queue optional.
/// Details come from the disk cache after the first load, so this is cheap to call again.
pub async fn recent(api: Api, puuid: Option<String>, start: u32, n: u32, queue: Option<String>) -> Result<Vec<Game>, String> {
    let h = api.match_history(puuid, start, start + n, queue).await?;
    let who = h["Subject"].as_str().unwrap_or_default().to_string();
    let mut out = vec![];
    for m in h["History"].as_array().into_iter().flatten() {
        let id = m["MatchID"].as_str().unwrap_or_default().to_string();
        if let Ok(d) = api.match_details(id).await { out.extend(game_of(d, &who)); }
    }
    Ok(out)
}

/// Today's ranked games, RR change and streak, from `/competitiveupdates`.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Session { pub games: usize, pub rr: i64, pub streak: String }

pub fn session(updates: &Value, midnight_ms: i64) -> Session {
    let all = updates["Matches"].as_array().cloned().unwrap_or_default();
    let today: Vec<&Value> = all.iter().filter(|m| m["MatchStartTime"].as_i64().unwrap_or(0) >= midnight_ms).collect();
    let earned = |m: &Value| m["RankedRatingEarned"].as_i64().unwrap_or(0);
    let sign = all.first().map(|m| earned(m).signum()).unwrap_or(0);
    let streak = all.iter().take_while(|m| sign != 0 && earned(m).signum() == sign).count();
    Session {
        games: today.len(),
        rr: today.iter().map(|m| earned(m)).sum(),
        streak: if sign == 0 { String::new() } else { format!("{}{streak}", if sign > 0 { "W" } else { "L" }) },
    }
}

/// Local midnight today as unix ms.
pub fn local_midnight_ms() -> i64 {
    use chrono::{Local, TimeZone};
    let today = Local::now().date_naive().and_hms_opt(0, 0, 0).expect("midnight");
    Local.from_local_datetime(&today).earliest().map(|d| d.timestamp_millis()).unwrap_or(0)
}

/// Compact one-line match summary (agent, result, map, K/D/A, score, when). Clicking opens History on that match.
pub fn summary_row(g: &Game, i: usize, cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let c = content(cx);
    let map = c.map(g.map_id()).and_then(|m| m["displayName"].as_str().map(String::from)).unwrap_or("Unknown".into());
    let id = g.id().to_string();
    h_flex().id(("match", i)).gap_3().items_center().px_3().py_2().rounded(px(10.)).bg(p.surface).border_1().border_color(p.line)
        .border_l_2().border_color(if g.won { p.win } else { p.loss })
        .cursor_pointer().hover(|s| s.bg(p.surface2))
        .on_click(move |_, _, cx| crate::pages::navigate(cx, crate::pages::PageId::History, Some(id.clone())))
        .child(ui::agent_icon(g.agent(), px(36.), cx))
        .child(v_flex().flex_1()
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(if g.won { p.win } else { p.loss }).child(if g.won { "Victory" } else { "Defeat" }))
            .child(ui::muted(format!("{map} · {}", if g.queue().is_empty() { "custom" } else { g.queue() }), cx)))
        .child(ui::rank_chip(g.p["competitiveTier"].as_i64().unwrap_or(0), None, cx))
        .child(div().w(px(110.)).text_right().child(format!("{} / {} / {}", g.kills(), g.deaths(), g.assists())))
        .child(div().w(px(70.)).text_right().font_weight(FontWeight::SEMIBOLD).child(g.score()))
        .child(div().w(px(70.)).text_right().text_sm().text_color(p.muted).child(ui::ago(g.started_ms())))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui::*` above also exports a `test` macro; this keeps `#[test]` the built-in one.
    use std::prelude::v1::test;
    use serde_json::json;
    #[test]
    fn session_counts_today_and_streak() {
        let u = json!({ "Matches": [
            { "MatchStartTime": 2000, "RankedRatingEarned": 18 },
            { "MatchStartTime": 1500, "RankedRatingEarned": 21 },
            { "MatchStartTime": 500, "RankedRatingEarned": -15 },
        ]});
        assert_eq!(session(&u, 1000), Session { games: 2, rr: 39, streak: "W2".into() });
        assert_eq!(session(&json!({}), 0), Session::default());
    }
    #[test]
    fn game_of_finds_me_and_result() {
        let m = json!({ "players": [{ "subject": "me", "teamId": "Red", "stats": { "kills": 20, "deaths": 10, "score": 5000, "roundsPlayed": 20 } }],
            "teams": [{ "teamId": "Red", "won": true, "roundsWon": 13 }, { "teamId": "Blue", "won": false, "roundsWon": 9 }] });
        let g = game_of(m, "me").unwrap();
        assert!(g.won);
        assert_eq!(g.score(), "13 – 9");
        assert_eq!(g.acs(), 250.);
    }
}
