//! Stats: your competitive rank over the last 20 ranked games, and how you do per agent, map and weapon
//! over your last 20 matches.
use crate::{
    background::api,
    content::content,
    games::{self, Game},
    history::{agent_name, analysis, map_name},
    rt::{Remote, load},
    theme::pal,
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{h_flex, v_flex};
use serde_json::Value;
use std::collections::HashMap;

const GAMES: u32 = 20;

pub fn view(_arg: Option<String>, _window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut s = Stats { games: Remote::Loading, updates: Remote::Loading, _tasks: vec![] };
        s.reload(cx);
        s
    }).into()
}

pub struct Stats {
    games: Remote<Vec<Game>>,
    updates: Remote<Value>,
    _tasks: Vec<Task<()>>,
}

impl Stats {
    fn reload(&mut self, cx: &mut Context<Self>) {
        let a = api(cx);
        let a2 = a.clone();
        self._tasks = vec![
            load(cx, games::recent(a, None, 0, GAMES, None), |this, r, _| this.games.set(r)),
            load(cx, async move { a2.competitive_updates(None, 0, 20).await }, |this, r, _| this.updates.set(r)),
        ];
    }
}

impl Render for Stats {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let retry = move |_: &mut Window, cx: &mut App| { this.update(cx, |v, cx| v.reload(cx)).ok(); };
        let rank = ui::remote(&self.updates, retry.clone(), cx, |u, cx| rank_history(u, cx));
        let n = self.games.ready().map(Vec::len).unwrap_or(0);
        let by = |key: fn(&Game) -> &str, agent: bool| move |g: &Vec<Game>, cx: &mut App| breakdown(&group(g, key), agent, cx);
        let agents = ui::remote(&self.games, retry.clone(), cx, by(Game::agent, true));
        let maps = ui::remote(&self.games, retry.clone(), cx, by(Game::map_id, false));
        let weapons = ui::remote(&self.games, retry, cx, |g, cx| weapons(g, cx));
        let hero = hero(self.games.ready().map(Vec::as_slice), self.updates.ready(), cx);
        let kpis = self.games.ready().filter(|g| !g.is_empty()).map(|g| {
            let wins = g.iter().filter(|g| g.won).count();
            let kd = g.iter().map(Game::kills).sum::<i64>() as f64 / g.iter().map(Game::deaths).sum::<i64>().max(1) as f64;
            let acs = crate::games::avg_acs(g.iter());
            ui::kpis(vec![
                (g.len().to_string().into(), "Matches".into()),
                (format!("{:.0}%", wins as f64 * 100. / g.len() as f64).into(), "Win rate".into()),
                (format!("{kd:.2}").into(), "K/D".into()),
                (format!("{acs:.0}").into(), "ACS".into()),
            ], cx)
        });
        let sec = |name: &str, end: Option<String>, body: AnyElement, cx: &App| v_flex().gap(px(14.))
            .child(ui::section_head(name.to_string(), end.map(Into::into), px(15.), cx)).child(body);
        let sub = Some("Your competitive rank over time, and how you play each agent, map and weapon.".into());
        ui::scroll("stats", ui::page_head(Some("Your numbers"), "Stats", sub, kpis, cx)
            .children(hero)
            .child(sec("Rank history", None, rank, cx))
            .child(sec("By agent", Some(format!("last {n} matches")), agents, cx))
            .child(sec("By map", Some(format!("last {n} matches")), maps, cx))
            .child(sec("Kills by weapon", None, weapons, cx)))
    }
}

// ---------- hero ----------

/// Your top agent's portrait, with its record and your current rank on a dial.
fn hero(games: Option<&[Game]>, updates: Option<&Value>, cx: &mut App) -> Option<AnyElement> {
    let games = games.filter(|g| !g.is_empty())?;
    let (agent, n) = games::top_agent(games)?;
    let p = pal(cx);
    let c = content(cx);
    let of: Vec<&Game> = games.iter().filter(|g| g.agent() == agent).collect();
    let wins = of.iter().filter(|g| g.won).count();
    let (k, d) = (of.iter().map(|g| g.kills()).sum::<i64>(), of.iter().map(|g| g.deaths()).sum::<i64>());
    let now = updates.map(ladder).and_then(|l| l.last().copied());
    let cells = vec![
        ui::stat_cell("Win rate", format!("{:.0}%", wins as f64 * 100. / n as f64), p.text, cx),
        ui::stat_cell("K/D", format!("{:.2}", k as f64 / d.max(1) as f64), p.text, cx),
        ui::stat_cell("ACS", format!("{:.0}", crate::games::avg_acs(of.iter().copied())), p.text, cx),
    ];
    let body = h_flex().size_full().p(px(22.)).gap(px(24.)).items_center()
        .children(now.map(|(_, _, tier, rr)| v_flex().items_center().gap_1().flex_none()
            .child(ui::dial(tier, rr, px(120.), cx))
            .child(div().font_weight(FontWeight::BOLD).text_size(px(15.)).text_color(p.text).child(c.tier_name(tier)))
            .child(div().text_size(px(12.)).text_color(p.muted).child(format!("{rr} RR")))))
        .child(v_flex().gap_2().min_w_0()
            .child(div().text_size(px(13.)).text_color(p.muted).child(format!("Top agent · {n} of {} matches", games.len())))
            .child(ui::title(agent_name(&c, &agent), px(40.)).text_color(p.text))
            .child(h_flex().mt_1().child(h_flex().py_2().rounded(px(10.)).border_1().border_color(p.line).bg(p.bg.opacity(0.7)).child(games::stat_cols(cells, cx)))));
    Some(games::hero(px(220.), None, Some(&agent), body, cx).into_any_element())
}

// ---------- rank history ----------

/// Ranked games oldest first as (tier * 100 + RR, RR earned, tier, RR), so promotions draw as a continuous line.
fn ladder(u: &Value) -> Vec<(i64, i64, i64, i64)> {
    let mut v: Vec<_> = u["Matches"].as_array().into_iter().flatten()
        .filter_map(|m| {
            let tier = m["TierAfterUpdate"].as_i64().filter(|t| *t > 0)?;
            let rr = m["RankedRatingAfterUpdate"].as_i64().unwrap_or(0);
            Some((tier * 100 + rr, m["RankedRatingEarned"].as_i64().unwrap_or(0), tier, rr))
        }).collect();
    v.reverse();
    v
}

fn rank_history(u: &Value, cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let pts = ladder(u);
    if pts.len() < 2 { return ui::muted("Play a few competitive matches and your rank history appears here.", cx).into_any_element(); }
    let c = content(cx);
    let lo = pts.iter().map(|x| x.0).min().unwrap_or(0).div_euclid(100) * 100;
    let hi = ((pts.iter().map(|x| x.0).max().unwrap_or(0) + 99).div_euclid(100) * 100).max(lo + 100);
    let last = pts[pts.len() - 1];
    let net = last.0 - pts[0].0;
    let bands: Vec<i64> = (lo / 100..hi / 100).collect();
    let (line, up, down, grid) = (p.accent, p.win, p.loss, p.line2);
    let vals: Vec<(i64, bool)> = pts.iter().map(|x| (x.0, x.1 >= 0)).collect();
    let frac = move |v: i64| 1. - (v - lo) as f32 / (hi - lo) as f32;
    let plot = div().relative().h(px(200.)).w_full()
        .children(bands.iter().map(|b| div().absolute().right_0().top(relative(frac(b * 100 + 100))).text_xs().text_color(p.faint).child(c.tier_name(*b))))
        .child(canvas(|_, _, _| {}, move |b, _, window, _| {
            let n = vals.len();
            let at = |i: usize, v: i64| point(b.origin.x + b.size.width * (i as f32 / (n - 1) as f32), b.origin.y + b.size.height * frac(v));
            for band in lo / 100..=hi / 100 {
                let y = b.origin.y + b.size.height * frac(band * 100);
                let mut g = PathBuilder::stroke(px(1.));
                g.move_to(point(b.origin.x, y));
                g.line_to(point(b.origin.x + b.size.width, y));
                if let Ok(path) = g.build() { window.paint_path(path, grid); }
            }
            let mut l = PathBuilder::stroke(px(2.));
            for (i, (v, _)) in vals.iter().enumerate() { if i == 0 { l.move_to(at(i, *v)) } else { l.line_to(at(i, *v)) } }
            if let Ok(path) = l.build() { window.paint_path(path, line); }
            for (i, (v, won)) in vals.iter().enumerate() {
                window.paint_quad(fill(Bounds::centered_at(at(i, *v), size(px(7.), px(7.))), if *won { up } else { down }).corner_radii(px(3.5)));
            }
        }).absolute().inset_0());
    ui::card(cx).gap_4()
        .child(h_flex().justify_between().items_end()
            .child(v_flex().gap_1().child(ui::label("Now", cx))
                .child(h_flex().gap_2().items_baseline()
                    .child(ui::title(c.tier_name(last.2), px(30.)).text_color(p.text))
                    .child(div().text_color(p.muted).child(format!("{} RR", last.3)))))
            .child(v_flex().items_end().gap_1().child(ui::label(format!("Last {} ranked", pts.len()), cx))
                .child(div().font_family(ui::HEAD).text_size(px(30.)).text_color(if net >= 0 { p.win } else { p.loss })
                    .child(format!("{}{} RR", if net >= 0 { "+" } else { "−" }, net.abs())))))
        .child(plot)
        .into_any_element()
}

// ---------- per agent / per map ----------

#[derive(Debug, PartialEq)]
struct Row { key: String, n: usize, wins: usize, kills: i64, deaths: i64, acs: f64, acs_n: usize }

/// Matches grouped by `key` (agent or map), most played first.
fn group(games: &[Game], key: fn(&Game) -> &str) -> Vec<Row> {
    let mut rows: Vec<Row> = vec![];
    for g in games {
        let i = match rows.iter().position(|r| r.key == key(g)) {
            Some(i) => i,
            None => { rows.push(Row { key: key(g).to_string(), n: 0, wins: 0, kills: 0, deaths: 0, acs: 0., acs_n: 0 }); rows.len() - 1 }
        };
        let r = &mut rows[i];
        r.n += 1;
        r.wins += g.won as usize;
        r.kills += g.kills();
        r.deaths += g.deaths();
        if g.has_acs() { r.acs_n += 1; r.acs += (g.acs() - r.acs) / r.acs_n as f64; } // running mean
    }
    rows.sort_by(|a, b| b.n.cmp(&a.n));
    rows
}

fn breakdown(rows: &[Row], agent: bool, cx: &mut App) -> AnyElement {
    if rows.is_empty() { return ui::muted("No matches yet.", cx).into_any_element(); }
    let p = pal(cx);
    let c = content(cx);
    let lines: Vec<_> = rows.iter().map(|r| {
        let win = r.wins as f32 / r.n as f32;
        let kd = r.kills as f64 / r.deaths.max(1) as f64;
        // Agents: their icon. Maps: a small crop of the map's art.
        let (thumb, name) = if agent {
            (ui::agent_icon(&r.key, px(40.), cx), agent_name(&c, &r.key))
        } else {
            let art = c.map(&r.key).and_then(|m| m["listViewIcon"].as_str().map(String::from)).unwrap_or_default();
            (div().w(px(96.)).h(px(40.)).flex_none().rounded(px(6.)).overflow_hidden().bg(p.bg2).child(ui::net_img_cover(&art, cx)).into_any_element(), map_name(&c, &r.key))
        };
        let cells = vec![
            ui::stat_cell("Win", format!("{:.0}%", win * 100.), p.text, cx),
            ui::stat_cell("K/D", format!("{kd:.2}"), if kd >= 1. { p.win } else { p.loss }, cx),
            ui::stat_cell("ACS", format!("{:.0}", r.acs), p.text, cx),
        ];
        h_flex().py(px(12.)).items_center().gap_4()
            .child(thumb)
            .child(v_flex().w(px(170.)).flex_none()
                .child(div().font_weight(FontWeight::BOLD).text_size(px(17.)).text_color(p.text).child(name))
                .child(div().text_size(px(12.)).text_color(p.muted).child(format!("{} {}", r.n, if r.n == 1 { "match" } else { "matches" }))))
            .child(div().flex_1().child(ui::bar(win, p.win, cx)))
            .child(games::stat_cols(cells, cx))
    }).collect();
    ui::card(cx).py(px(6.)).child(games::ruled(lines, cx)).into_any_element()
}

// ---------- weapons ----------

/// Your kills per weapon uuid (lower case), most kills first. Ability and spike kills are left out.
fn weapon_kills(games: &[Game]) -> Vec<(String, usize)> {
    let mut by: HashMap<String, usize> = HashMap::new();
    for g in games {
        let me = g.p["subject"].as_str().unwrap_or_default();
        for k in analysis::kills_of(&g.m).iter().filter(|k| k.killer == me && k.kind == "Weapon" && !k.item.is_empty()) {
            *by.entry(k.item.to_lowercase()).or_default() += 1;
        }
    }
    let mut v: Vec<_> = by.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

fn weapons(games: &[Game], cx: &mut App) -> AnyElement {
    let rows = weapon_kills(games);
    if rows.is_empty() { return ui::muted("No weapon kills in these matches.", cx).into_any_element(); }
    let p = pal(cx);
    let c = content(cx);
    let total: usize = rows.iter().map(|r| r.1).sum();
    let lines: Vec<_> = rows.iter().take(10).map(|(id, k)| {
        let w = c.weapons.get(id);
        let icon = w.and_then(|w| w["killStreamIcon"].as_str().or(w["displayIcon"].as_str()).map(String::from)).unwrap_or_default();
        let name = w.and_then(|w| w["displayName"].as_str().map(String::from)).unwrap_or("Unknown weapon".into());
        let share = *k as f32 / total as f32;
        let cells = vec![
            ui::stat_cell("Kills", k.to_string(), p.text, cx),
            ui::stat_cell("Share", format!("{:.0}%", share * 100.), p.text, cx),
        ];
        h_flex().py(px(12.)).gap_4().items_center()
            .child(div().w(px(90.)).flex_none().child(ui::net_img(&icon, px(90.), px(28.), cx)))
            .child(div().w(px(150.)).flex_none().font_weight(FontWeight::BOLD).text_size(px(17.)).text_color(p.text).child(name))
            .child(div().flex_1().child(ui::bar(*k as f32 / rows[0].1 as f32, p.accent, cx)))
            .child(games::stat_cols(cells, cx))
    }).collect();
    ui::card(cx).py(px(6.)).child(games::ruled(lines, cx)).into_any_element()
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui::*` above also exports a `test` macro; this keeps `#[test]` the built-in one.
    use std::prelude::v1::test;
    use serde_json::json;

    fn game(agent: &str, map: &str, won: bool, k: i64, d: i64, score: i64) -> Game {
        let m = json!({ "matchInfo": { "mapId": map }, "players": [{ "subject": "me", "teamId": "Red", "characterId": agent,
            "stats": { "kills": k, "deaths": d, "score": score, "roundsPlayed": 10 } }],
            "teams": [{ "teamId": "Red", "won": won }],
            "roundResults": [{ "roundNum": 0, "playerStats": [{ "subject": "me", "kills": [
                { "roundTime": 1, "killer": "me", "victim": "x", "finishingDamage": { "damageType": "Weapon", "damageItem": "VANDAL" } },
                { "roundTime": 2, "killer": "me", "victim": "y", "finishingDamage": { "damageType": "Ability", "damageItem": "Ultimate" } } ] }] }] });
        games::game_of(m, "me").unwrap()
    }

    #[test]
    fn groups_by_agent_with_means() {
        let gs = [game("jett", "a", true, 20, 10, 3000), game("sova", "a", false, 5, 15, 1000), game("jett", "b", false, 10, 10, 2000)];
        let rows = group(&gs, Game::agent);
        assert_eq!(rows[0], Row { key: "jett".into(), n: 2, wins: 1, kills: 30, deaths: 20, acs: 250., acs_n: 2 });
        assert_eq!(rows[1].key, "sova");
        assert_eq!(group(&gs, Game::map_id)[0].n, 2);
    }

    #[test]
    fn counts_weapon_kills_only() {
        let gs = [game("jett", "a", true, 1, 1, 1), game("jett", "a", true, 1, 1, 1)];
        assert_eq!(weapon_kills(&gs), vec![("vandal".into(), 2)]);
    }

    #[test]
    fn ladder_is_oldest_first_and_skips_unrated() {
        let u = json!({ "Matches": [
            { "TierAfterUpdate": 15, "RankedRatingAfterUpdate": 10, "RankedRatingEarned": 20 },
            { "TierAfterUpdate": 14, "RankedRatingAfterUpdate": 90, "RankedRatingEarned": -15 },
            { "TierAfterUpdate": 0, "RankedRatingAfterUpdate": 0 } ] });
        assert_eq!(ladder(&u), vec![(1490, -15, 14, 90), (1510, 20, 15, 10)]);
    }
}
