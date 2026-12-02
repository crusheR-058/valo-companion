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
    let id = g.id().to_string();
    match_row(g, i, false, cx)
        .on_click(move |_, _, cx| crate::pages::navigate(cx, crate::pages::PageId::History, Some(id.clone())))
        .into_any_element()
}

/// Match line shared by Dashboard, History and Players: result bar, the map's art as a faded strip, agent,
/// result word, rank, K/D/A (and ACS when `acs`), score and age. The caller adds `on_click`.
pub fn match_row(g: &Game, i: usize, acs: bool, cx: &mut App) -> Stateful<Div> {
    let p = pal(cx);
    let c = content(cx);
    let map = c.map(g.map_id());
    let name = map.and_then(|m| m["displayName"].as_str()).unwrap_or("Unknown map").to_string();
    let strip = map.and_then(|m| m["listViewIcon"].as_str()).unwrap_or_default().to_string();
    let res = if g.won { p.win } else { p.loss };
    let num = |v: String, l: &'static str, w: f32, size: f32, cx: &App| v_flex().w(px(w)).flex_none().items_end()
        .child(ui::title(v, px(size)).text_color(p.text)).child(ui::label(l, cx));
    h_flex().id(("match", i)).relative().overflow_hidden().h(px(64.)).gap_4().items_center().pl(px(16.)).pr_4()
        .bg(p.surface.opacity(0.92)).border_1().border_color(p.line).rounded(px(2.))
        .cursor_pointer().hover(|s| s.bg(p.surface2).border_color(p.line2))
        .child(div().absolute().top_0().bottom_0().right_0().w(relative(0.6)).opacity(0.3).child(ui::net_img_cover(&strip, cx)))
        .child(div().absolute().inset_0().bg(linear_gradient(90., linear_color_stop(p.surface, 0.4), linear_color_stop(p.surface.opacity(0.), 1.))))
        .child(div().absolute().inset_0().bg(linear_gradient(90., linear_color_stop(res.opacity(0.18), 0.), linear_color_stop(res.opacity(0.), 0.35))))
        .child(div().absolute().left_0().top_0().bottom_0().w(px(4.)).bg(res))
        .child(ui::agent_icon(g.agent(), px(44.), cx))
        .child(v_flex().flex_1().min_w_0().gap(px(2.))
            .child(ui::title(if g.won { "Victory" } else { "Defeat" }, px(24.)).text_color(res))
            .child(ui::label(format!("{name} · {}", crate::history::analysis::queue_label(g.queue())), cx)))
        .child(div().w(px(150.)).flex_none().child(ui::rank_chip(g.p["competitiveTier"].as_i64().unwrap_or(0), None, cx)))
        .child(num(format!("{} / {} / {}", g.kills(), g.deaths(), g.assists()), "K / D / A", 110., 22., cx))
        .when(acs, |d| d.child(num(format!("{:.0}", g.acs()), "ACS", 56., 22., cx)))
        .child(div().w(px(80.)).flex_none().flex().justify_end().child(ui::title(g.score(), px(30.)).text_color(p.text)))
        .child(div().w(px(64.)).flex_none().text_right().text_sm().text_color(p.muted).child(ui::ago(g.started_ms())))
}

// ---------- art shared by the match pages ----------

/// An agent's art: full portrait, the large word art, and its gradient colours.
pub struct AgentArt { pub portrait: String, pub background: String, pub colors: Vec<Hsla> }

pub fn agent_art(id: &str, cx: &App) -> AgentArt {
    let c = content(cx);
    let a = c.agent(id);
    let s = |k: &str| a.and_then(|a| a[k].as_str()).unwrap_or_default().to_string();
    let colors = a.and_then(|a| a["backgroundGradientColors"].as_array()).into_iter().flatten()
        .filter_map(|v| v.as_str().and_then(hex_rgba)).collect();
    AgentArt { portrait: s("fullPortrait"), background: s("background"), colors }
}

/// The agent's first gradient colour (vivid), or `fallback`.
pub fn agent_tint(id: &str, fallback: Hsla, cx: &App) -> Hsla { agent_art(id, cx).colors.first().copied().unwrap_or(fallback) }

/// "ff4655ff" (RRGGBBAA, as valorant-api sends it) → colour.
fn hex_rgba(s: &str) -> Option<Hsla> {
    if s.len() != 8 { return None; }
    u32::from_str_radix(s, 16).ok().map(|n| rgba(n).into())
}

/// Most played agent in `games`, with its count.
pub fn top_agent(games: &[Game]) -> Option<(String, usize)> {
    let mut counts: Vec<(String, usize)> = vec![];
    for g in games {
        match counts.iter_mut().find(|(a, _)| a == g.agent()) { Some(c) => c.1 += 1, None => counts.push((g.agent().to_string(), 1)) }
    }
    // Stable sort keeps the most recent agent first on ties.
    counts.sort_by(|a, b| b.1.cmp(&a.1));
    counts.into_iter().find(|(a, _)| !a.is_empty())
}

/// Hero band: `cover` art faint across it, `agent`'s colours, word art and full portrait on the right
/// (cut off by the band's edge), and `body` on the left over a fade.
pub fn hero(height: Pixels, cover: Option<&str>, agent: Option<&str>, body: impl IntoElement, cx: &mut App) -> Div {
    let p = pal(cx);
    let art = agent.filter(|a| !a.is_empty()).map(|a| agent_art(a, cx));
    let tint = art.as_ref().and_then(|a| a.colors.first().copied()).unwrap_or(p.accent);
    let mut d = div().relative().h(height).w_full().flex_none().overflow_hidden().bg(p.surface.opacity(0.9)).border_1().border_color(p.line2).rounded(px(2.));
    if let Some(u) = cover.filter(|u| !u.is_empty()) {
        d = d.child(div().absolute().inset_0().opacity(0.4).child(ui::net_img_cover(u, cx)));
    }
    d = d.child(div().absolute().inset_0().bg(linear_gradient(90., linear_color_stop(tint.opacity(0.), 0.3), linear_color_stop(tint.opacity(0.4), 1.))));
    if let Some(a) = &art {
        if !a.background.is_empty() {
            d = d.child(div().absolute().top_0().right(px(24.)).opacity(0.3).child(ui::net_img(&a.background, height * 1.2, height, cx)));
        }
        if !a.portrait.is_empty() {
            let s = height * 1.9;
            d = d.child(div().absolute().right(px(-40.)).top(-(height * 0.22)).child(ui::net_img(&a.portrait, s, s, cx)));
        }
    }
    d.child(div().absolute().inset_0().bg(linear_gradient(90., linear_color_stop(p.bg.opacity(0.94), 0.32), linear_color_stop(p.bg.opacity(0.), 0.72))))
        .child(div().absolute().inset_0().bg(linear_gradient(180., linear_color_stop(p.bg.opacity(0.), 0.6), linear_color_stop(p.bg.opacity(0.5), 1.))))
        .child(div().absolute().left_0().top_0().bottom_0().w(px(4.)).bg(p.accent))
        .child(ui::notch(p.accent, px(16.)))
        .child(div().relative().size_full().child(body))
}

/// Section header: short red bar and a display title.
pub fn section(text: impl Into<SharedString>, cx: &App) -> Div {
    let p = pal(cx);
    h_flex().gap_2().items_center().child(div().w(px(3.)).h(px(18.)).bg(p.accent)).child(ui::title(text, px(24.)).text_color(p.text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test; // gpui::* exports its own `test` macro, which shadows the std one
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
    fn hex_colours_and_top_agent() {
        assert_eq!(hex_rgba("ff000000").map(|c| c.a), Some(0.));
        assert!(hex_rgba("ff00").is_none() && hex_rgba("zz000000").is_none());
        let g = |a: &str| game_of(json!({ "players": [{ "subject": "me", "characterId": a }] }), "me").unwrap();
        assert_eq!(top_agent(&[g("sova"), g("jett"), g("jett")]), Some(("jett".into(), 2)));
        assert_eq!(top_agent(&[]), None);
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
