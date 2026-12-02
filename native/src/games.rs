//! Your recent matches with your own player row, shared by Dashboard, History and Stats.
use crate::{api::Api, content::content, theme::pal, ui};
use gpui::{prelude::*, *};
use gpui_component::{Icon, IconName, Sizable, h_flex, v_flex};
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
    /// Deathmatch and similar modes report 0–1 rounds, so their score per round is meaningless.
    pub fn has_acs(&self) -> bool { self.p["stats"]["roundsPlayed"].as_i64().unwrap_or(0) >= 2 }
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

/// Mean ACS over the matches that have rounds (0 when none do).
pub fn avg_acs<'a>(games: impl IntoIterator<Item = &'a Game>) -> f64 {
    let (sum, n) = games.into_iter().filter(|g| g.has_acs()).fold((0., 0), |(s, n), g| (s + g.acs(), n + 1));
    if n == 0 { 0. } else { sum / n as f64 }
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

/// `match_row` without ACS. Clicking opens History on that match.
pub fn summary_row(g: &Game, i: usize, cx: &mut App) -> AnyElement {
    let id = g.id().to_string();
    match_row(g, i, false, cx)
        .on_click(move |_, _, cx| crate::pages::navigate(cx, crate::pages::PageId::History, Some(id.clone())))
        .into_any_element()
}

/// Match card shared by Dashboard, History and Players: 3px result edge, the map's art faded behind the left
/// half, result pill, mode and date, map name, agent · length · rank, then Score / KDA (/ ACS when `acs`)
/// columns and a thin footer. The caller adds `on_click`.
pub fn match_row(g: &Game, i: usize, acs: bool, cx: &mut App) -> Stateful<Div> {
    let p = pal(cx);
    let c = content(cx);
    let map = c.map(g.map_id());
    let name = map.and_then(|m| m["displayName"].as_str()).unwrap_or("Unknown map").to_string();
    let strip = map.and_then(|m| m["listViewIcon"].as_str()).unwrap_or_default().to_string();
    let agent = c.agent(g.agent()).and_then(|a| a["displayName"].as_str()).unwrap_or("Unknown agent").to_string();
    let mins = g.m["matchInfo"]["gameLengthMillis"].as_i64().unwrap_or(0) / 60000;
    let res = if g.won { p.win } else { p.loss };
    let mut cells = vec![
        ui::stat_cell("Score", g.score().replace(" – ", "-"), p.text, cx),
        ui::stat_cell("KDA", format!("{}/{}/{}", g.kills(), g.deaths(), g.assists()), p.text, cx),
    ];
    if acs { cells.push(ui::stat_cell("ACS", if g.has_acs() { format!("{:.0}", g.acs()) } else { "—".into() }, p.text, cx)); }
    v_flex().id(("match", i)).relative().overflow_hidden().flex_none().rounded(px(12.)).bg(p.surface).border_1().border_color(p.line)
        .cursor_pointer().hover(|s| s.border_color(p.line2))
        .child(h_flex().relative().h(px(96.)).px(px(18.)).gap_4().items_center()
            .child(div().absolute().top_0().bottom_0().left_0().w(relative(0.55)).overflow_hidden().opacity(0.35).child(ui::net_img_cover(&strip, cx)))
            .child(div().absolute().inset_0().bg(linear_gradient(90., linear_color_stop(p.surface.opacity(0.), 0.), linear_color_stop(p.surface, 0.55))))
            .child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(res))
            .child(v_flex().relative().flex_1().min_w_0().gap_1p5()
                .child(h_flex().gap_2().items_center()
                    .child(ui::pill(if g.won { "Victory" } else { "Defeat" }, res))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(crate::history::analysis::queue_label(g.queue())))
                    .child(div().text_size(px(13.)).text_color(p.muted).child(crate::history::date(g.started_ms()))))
                .child(h_flex().gap_3().items_center()
                    .child(ui::agent_icon(g.agent(), px(36.), cx))
                    .child(v_flex().min_w_0()
                        .child(ui::title(name, px(20.)).text_color(p.text))
                        .child(h_flex().gap_2().items_center().text_size(px(13.)).text_color(p.muted)
                            .child(if mins > 0 { format!("{agent} · {mins}m") } else { agent })
                            .child(ui::rank_chip(g.p["competitiveTier"].as_i64().unwrap_or(0), None, cx))))))
            .child(stat_cols(cells, cx).relative()))
        .child(h_flex().h(px(32.)).border_t_1().border_color(p.line).justify_center().gap_1().text_size(px(12.)).text_color(p.muted)
            .child("Open breakdown")
            .child(Icon::new(IconName::ChevronRight).xsmall().text_color(p.muted)))
}

/// `ui::stat_cell`s in a row, split by thin vertical rules.
pub fn stat_cols(cells: Vec<Div>, cx: &App) -> Div {
    let line = pal(cx).line;
    h_flex().items_center().flex_none().children(cells.into_iter().enumerate().map(|(i, c)| {
        h_flex().items_center().when(i > 0, |d| d.child(div().w(px(1.)).h(px(34.)).bg(line))).child(c.px(px(12.)))
    }))
}

/// Rows stacked inside a card, split by thin rules (no boxes).
pub fn ruled<E: IntoElement>(rows: impl IntoIterator<Item = E>, cx: &App) -> Div {
    let line = pal(cx).line;
    v_flex().w_full().children(rows.into_iter().enumerate().map(move |(i, r)| div().w_full().when(i > 0, |d| d.border_t_1().border_color(line)).child(r)))
}

/// Small mono caption strip under a toolbar ("13 MATCHES  6W · 4L  K/D 1.11").
pub fn summary_strip(parts: Vec<String>, cx: &App) -> Div {
    let p = pal(cx);
    h_flex().gap_4().font_family(ui::MONO).text_size(px(12.)).text_color(p.muted).children(parts)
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
    let mut d = div().relative().h(height).w_full().flex_none().overflow_hidden().bg(p.surface).border_1().border_color(p.line).rounded(px(12.));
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
        .child(div().relative().size_full().child(body))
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
        let dm = game_of(json!({ "players": [{ "subject": "me", "stats": { "score": 3000, "roundsPlayed": 1 } }] }), "me").unwrap();
        assert!(!dm.has_acs());
        assert_eq!(avg_acs([&g, &dm]), 250.);
    }
}
