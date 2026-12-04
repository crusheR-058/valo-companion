//! One match, broken down: scoreboard, rounds, fights (kill matrix and your duels), timeline, economy.
use super::{agent_name, analysis::{self as an, Buy, Kill}, map_name, weapon_name};
use crate::{content::content, games::{self, Game}, pages::{PageId, navigate}, store, theme::pal, ui};
use gpui::{prelude::*, *};
use gpui_component::{button::{Button, ButtonVariants}, h_flex, v_flex};
use std::{collections::HashMap, rc::Rc};

const TABS: [&str; 5] = ["Scoreboard", "Rounds", "Fights", "Timeline", "Economy"];

/// Lookups shared by every tab.
struct Ctx {
    me: String,
    team: String,
    /// puuid → what to call them (Riot ID, or the agent when the name must stay hidden).
    names: HashMap<String, String>,
    agents: HashMap<String, String>,
    teams: HashMap<String, String>,
}

impl Ctx {
    fn new(g: &Game, cx: &App) -> Self {
        let c = content(cx);
        let s = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
        let (me, team, party) = (s(&g.p["subject"]), s(&g.p["teamId"]), s(&g.p["partyId"]));
        let safe = store::settings(cx).safe_mode;
        let (mut names, mut agents) = (HashMap::new(), HashMap::new());
        for p in g.m["players"].as_array().into_iter().flatten() {
            let (id, agent) = (s(&p["subject"]), s(&p["characterId"]));
            names.insert(id.clone(), an::shown_name(p, &me, &party, safe).unwrap_or_else(|| agent_name(&c, &agent)));
            agents.insert(id, agent);
        }
        Ctx { teams: an::teams_by_player(&g.m), me, team, names, agents }
    }
    fn name(&self, id: &str) -> String { self.names.get(id).cloned().unwrap_or_else(|| "Unknown".into()) }
    fn agent(&self, id: &str) -> &str { self.agents.get(id).map(String::as_str).unwrap_or_default() }
    fn ally(&self, id: &str) -> bool { self.teams.get(id) == Some(&self.team) }
}

pub fn render(
    g: &Game, tab: usize, round: usize,
    on_tab: impl Fn(usize, &mut Window, &mut App) + 'static,
    on_round: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &mut App,
) -> AnyElement {
    let x = Ctx::new(g, cx);
    let has_rounds = g.m["roundResults"].as_array().is_some_and(|r| !r.is_empty());
    let body = match if has_rounds { tab } else { 0 } {
        0 => scoreboard(g, &x, cx),
        1 => rounds(g, &x, cx),
        2 => fights(g, &x, cx),
        3 => timeline(g, &x, round, on_round, cx),
        _ => economy(g, &x, cx),
    };
    v_flex().gap_4()
        .child(header(g, cx))
        .when(has_rounds, |d| d.child(ui::segmented("match-tab", &TABS, tab, on_tab)))
        .child(body)
        .into_any_element()
}

/// Map splash with your agent, the result word, the score big, mode, date and your line; "Add to journal".
fn header(g: &Game, cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let c = content(cx);
    let art = c.map(g.map_id()).and_then(|m| m["splash"].as_str().or(m["listViewIcon"].as_str()).map(String::from)).unwrap_or_default();
    let info = &g.m["matchInfo"];
    let when = date(g.started_ms());
    let mins = info["gameLengthMillis"].as_i64().unwrap_or(0) / 60000;
    let id = g.id().to_string();
    let res = if g.won { p.win } else { p.loss };
    let body = h_flex().size_full().pl(px(32.)).pr(px(28.)).gap(px(24.)).items_center()
        .child(v_flex().gap_1().min_w_0()
            .child(ui::label(format!("{} · {} · {when} · {mins} min", map_name(&c, g.map_id()), an::queue_label(g.queue())), cx))
            .child(h_flex().gap(px(20.)).items_end()
                .child(ui::title(if g.won { "Victory" } else { "Defeat" }, px(64.)).text_color(res))
                .child(ui::title(g.score(), px(64.)).text_color(p.text)))
            .child(h_flex().gap(px(24.)).mt_1()
                .child(ui::stat("K / D / A", format!("{} / {} / {}", g.kills(), g.deaths(), g.assists()), cx))
                .child(ui::stat("ACS", format!("{:.0}", g.acs()), cx))
                .child(v_flex().justify_end().child(Button::new("to-journal").label("Add to journal").primary()
                    .on_click(move |_, _, cx| navigate(cx, PageId::Journal, Some(id.clone())))))));
    games::hero(px(230.), Some(&art), Some(g.agent()), body, cx).into_any_element()
}

/// "2 Dec 2026, 21:40" in local time.
pub fn date(ms: i64) -> String {
    use chrono::{Local, TimeZone};
    Local.timestamp_millis_opt(ms).single().map(|d| d.format("%-d %b %Y, %H:%M").to_string()).unwrap_or_default()
}

fn cell(w: f32, child: impl IntoElement) -> Div { div().w(px(w)).flex_none().text_right().child(child) }

// ---------- scoreboard ----------

fn scoreboard(g: &Game, x: &Ctx, cx: &mut App) -> AnyElement {
    let lines = an::scoreboard(&g.m);
    let mut teams: Vec<String> = vec![];
    for l in &lines { if !teams.contains(&l.team) { teams.push(l.team.clone()); } }
    teams.sort_by_key(|t| *t != x.team);
    let won = |t: &str| g.m["teams"].as_array().into_iter().flatten().find(|x| x["teamId"] == t).and_then(|x| x["roundsWon"].as_i64());
    // Deathmatch: everyone is their own team, so show one table.
    let groups: Vec<(String, Vec<&an::Line>)> = if teams.len() > 2 {
        vec![("Players".into(), { let mut v: Vec<_> = lines.iter().collect(); v.sort_by(|a, b| b.score.cmp(&a.score)); v })]
    } else {
        teams.iter().map(|t| {
            let title = format!("{}{}", if *t == x.team { "Your team" } else { "Enemy team" }, won(t).map(|n| format!(" · {n}")).unwrap_or_default());
            (title, lines.iter().filter(|l| l.team == *t).collect())
        }).collect()
    };
    let p = pal(cx);
    let multi = teams.len() > 2;
    v_flex().gap_3().children(groups.into_iter().map(|(title, ls)| {
        let side = if multi { p.line2 } else if title.starts_with("Your") { p.win } else { p.loss };
        ui::card(cx).gap_0().p_0().pb_2().overflow_hidden().border_l(px(3.)).border_color(side)
            .child(h_flex().gap_3().px_3().py_2().mb_1().bg(linear_gradient(90., linear_color_stop(side.opacity(0.16), 0.), linear_color_stop(side.opacity(0.), 0.6))).text_xs().text_color(p.muted)
                .child(div().flex_1().child(ui::title(title, px(22.)).text_color(if multi { p.text } else { side })))
                .child(div().w(px(150.)).flex_none().child(ui::label("Rank", cx)))
                .child(cell(90., ui::label("K / D / A", cx))).child(cell(50., ui::label("ACS", cx))).child(cell(50., ui::label("ADR", cx))).child(cell(50., ui::label("HS%", cx)))
                .child(cell(40., ui::label("FB", cx))).child(cell(50., ui::label("Plants", cx))).child(cell(60., ui::label("Defuses", cx))))
            .children(ls.into_iter().enumerate().map(|(i, l)| {
                let mine = l.subject == x.me;
                h_flex().relative().gap_3().items_center().py(px(5.)).px_3()
                    .when(i % 2 == 1, |d| d.bg(p.bg2.opacity(0.6)))
                    .when(mine, |d| d.bg(linear_gradient(90., linear_color_stop(p.accent.opacity(0.2), 0.), linear_color_stop(p.accent.opacity(0.04), 1.)))
                        .child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(p.accent)))
                    .child(h_flex().flex_1().min_w_0().gap_2().items_center()
                        .child(ui::agent_icon(&l.agent, px(32.), cx))
                        .child(v_flex().min_w_0()
                            .child(div().truncate().font_weight(if mine { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                                .text_color(if mine { p.accent } else { p.text }).child(x.name(&l.subject)))
                            .child(ui::title(agent_name(&content(cx), &l.agent), px(13.)).text_color(p.faint))))
                    .child(div().w(px(150.)).flex_none().child(ui::rank_chip(l.tier, None, cx)))
                    .child(cell(90., format!("{} / {} / {}", l.kills, l.deaths, l.assists)))
                    .child(cell(50., ui::title(format!("{:.0}", l.acs), px(20.))))
                    .child(cell(50., format!("{:.0}", l.adr)))
                    .child(cell(50., l.hs.map(|h| format!("{h:.0}%")).unwrap_or("—".into())))
                    .child(cell(40., l.first_bloods.to_string()))
                    .child(cell(50., l.plants.to_string()))
                    .child(cell(60., l.defuses.to_string()))
            }))
    })).into_any_element()
}

// ---------- rounds ----------

fn rounds(g: &Game, x: &Ctx, cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let rs = an::rounds(&g.m, &x.me, &x.team);
    let multi = |n: usize| rs.iter().filter(|r| if n == 5 { r.my_kills >= 5 } else { r.my_kills == n }).count();
    let impact = ui::card(cx).flex_row().justify_between()
        .child(ui::stat("First kills", rs.iter().filter(|r| r.first_kill).count().to_string(), cx))
        .child(ui::stat("First deaths", rs.iter().filter(|r| r.first_death).count().to_string(), cx))
        .child(ui::stat("3K", multi(3).to_string(), cx))
        .child(ui::stat("4K", multi(4).to_string(), cx))
        .child(ui::stat("Aces", multi(5).to_string(), cx))
        .child(ui::stat("Rounds won", format!("{} / {}", rs.iter().filter(|r| r.won).count(), rs.len()), cx));
    v_flex().gap_3().child(impact).child(ui::card(cx).gap_1().children(rs.iter().map(|r| {
        h_flex().gap_3().items_center().py_1()
            .when(r.n > 0 && an::is_pistol(&g.m, r.n), |d| d.mt_2().pt_2().border_t_1().border_color(p.line))
            .child(div().w(px(36.)).flex_none().text_color(p.muted).text_sm().child(format!("R{}", r.n + 1)))
            .child(div().w(px(56.)).flex_none().child(ui::pill(if r.won { "Won" } else { "Lost" }, if r.won { p.win } else { p.loss })))
            .child(div().w(px(130.)).flex_none().text_sm().child(r.reason))
            .child(h_flex().flex_1().gap_1().items_center()
                .children((0..r.my_kills.min(5)).map(|_| ui::dot(p.accent)))
                .child(ui::muted(match r.my_kills { 0 => String::new(), 1 => "1 kill".into(), n => format!("{n} kills") }, cx)))
            .when(r.first_kill, |d| d.child(ui::pill("First kill", p.gilt)))
            .when(r.first_death, |d| d.child(ui::pill("First death", p.loss)))
    }))).into_any_element()
}

// ---------- fights ----------

fn fights(g: &Game, x: &Ctx, cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let kills = an::kills_of(&g.m);
    let m = an::matrix(&kills);
    let count = |a: &str, b: &str| m.get(&(a.to_string(), b.to_string())).copied().unwrap_or(0);
    let lines = an::scoreboard(&g.m);
    let allies: Vec<&an::Line> = lines.iter().filter(|l| x.ally(&l.subject)).collect();
    let enemies: Vec<&an::Line> = lines.iter().filter(|l| !x.ally(&l.subject)).collect();
    if enemies.is_empty() { return ui::muted("No opponents in this match.", cx).into_any_element(); }

    let matrix = ui::card(cx).gap_1()
        .child(ui::label("Kill matrix · row killed column – column killed row", cx))
        .child(h_flex().gap_1().child(div().w(px(180.)).flex_none())
            .children(enemies.iter().map(|e| v_flex().w(px(64.)).flex_none().items_center().gap_1()
                .child(ui::agent_icon(&e.agent, px(26.), cx))
                .child(div().w_full().truncate().text_xs().text_center().text_color(p.muted).child(x.name(&e.subject))))))
        .children(allies.iter().map(|a| {
            h_flex().gap_1().items_center().py_0p5()
                .child(h_flex().w(px(180.)).flex_none().gap_2().items_center()
                    .child(ui::agent_icon(&a.agent, px(24.), cx))
                    .child(div().truncate().text_sm().text_color(if a.subject == x.me { p.accent } else { p.text }).child(x.name(&a.subject))))
                .children(enemies.iter().map(|e| {
                    let (k, d) = (count(&a.subject, &e.subject), count(&e.subject, &a.subject));
                    let col = if k > d { p.win } else if k < d { p.loss } else { p.muted };
                    div().w(px(64.)).flex_none().py_1().rounded(px(2.)).bg(col.opacity(if k + d == 0 { 0. } else { 0.12 }))
                        .text_center().text_sm().text_color(col).child(format!("{k} – {d}"))
                }))
        }));

    let mut duels: Vec<(&an::Line, u32, u32)> = enemies.iter().map(|e| (*e, count(&x.me, &e.subject), count(&e.subject, &x.me))).collect();
    duels.sort_by_key(|(_, k, d)| -(*k as i64 - *d as i64));
    let duels = ui::card(cx).gap_2().child(ui::label("Your duels", cx)).children(duels.into_iter().map(|(e, k, d)| {
        let net = k as i64 - d as i64;
        h_flex().gap_3().items_center()
            .child(ui::agent_icon(&e.agent, px(28.), cx))
            .child(div().flex_1().truncate().child(x.name(&e.subject)))
            .child(ui::muted(format!("killed {k} · died {d}"), cx))
            .child(div().w(px(110.)).flex_none().child(ui::bar(if k + d == 0 { 0. } else { k as f32 / (k + d) as f32 }, p.win, cx)))
            .child(div().w(px(36.)).flex_none().flex().justify_end().font_family(ui::HEAD).text_size(px(22.))
                .text_color(if net > 0 { p.win } else if net < 0 { p.loss } else { p.muted })
                .child(format!("{}{net}", if net > 0 { "+" } else { "" })))
    }));
    v_flex().gap_3().child(matrix).child(duels).into_any_element()
}

// ---------- timeline ----------

enum Ev<'a> { Kill(&'a Kill), Plant(String), Defuse }

fn timeline(g: &Game, x: &Ctx, sel: usize, on_round: impl Fn(usize, &mut Window, &mut App) + 'static, cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let c = content(cx);
    let rs = an::rounds(&g.m, &x.me, &x.team);
    let kills = an::kills_of(&g.m);
    let on_round = Rc::new(on_round);
    let sel = sel.min(rs.len().saturating_sub(1));
    let strip = h_flex().flex_wrap().gap_1().children(rs.iter().enumerate().map(|(i, r)| {
        let f = on_round.clone();
        let col = if r.won { p.win } else { p.loss };
        div().id(("round", i)).size(px(34.)).rounded(px(2.)).flex().items_center().justify_center().text_sm().cursor_pointer()
            .bg(col.opacity(0.18)).text_color(col).border_1().border_color(if i == sel { p.accent } else { col.opacity(0.0) })
            .when(r.n > 0 && an::is_pistol(&g.m, r.n), |d| d.ml_3())
            .hover(|s| s.bg(col.opacity(0.3)))
            .on_click(move |_, w, cx| f(i, w, cx))
            .child((r.n + 1).to_string())
    }));
    let Some(r) = rs.get(sel) else { return strip.into_any_element() };

    let mut evs: Vec<(i64, Ev)> = kills.iter().filter(|k| k.round == r.n).map(|k| (k.time, Ev::Kill(k))).collect();
    if let Some(t) = r.plant_ms { evs.push((t, Ev::Plant(r.site.clone()))); }
    if let Some(t) = r.defuse_ms { evs.push((t, Ev::Defuse)); }
    evs.sort_by_key(|e| e.0);
    let who = |id: &str, cx: &mut App| h_flex().gap_1p5().items_center()
        .child(ui::agent_icon(x.agent(id), px(22.), cx))
        .child(div().text_color(if x.ally(id) { p.win } else { p.loss }).child(x.name(id)));
    let card = ui::card(cx)
        .child(h_flex().justify_between().items_center()
            .child(ui::title(format!("Round {}", r.n + 1), px(28.)).text_color(p.text))
            .child(ui::pill(format!("{} · {}", if r.won { "Won" } else { "Lost" }, r.reason), if r.won { p.win } else { p.loss })))
        .when(evs.is_empty(), |d| d.child(ui::muted("No kills this round.", cx)))
        .children(evs.iter().map(|(t, e)| {
            let row = h_flex().gap_3().items_center().py_0p5().child(div().w(px(44.)).flex_none().text_sm().text_color(p.muted).child(an::clock(*t)));
            match e {
                Ev::Kill(k) => row
                    .child(who(&k.killer, cx))
                    .child(div().text_color(p.faint).child("→"))
                    .child(who(&k.victim, cx))
                    .child(div().flex_1())
                    .child(ui::muted(weapon_name(&c, x.agent(&k.killer), &k.kind, &k.item), cx)),
                Ev::Plant(site) => row.child(ui::dot(p.gilt)).child(div().text_color(p.gilt)
                    .child(format!("Spike planted{} by {}", if site.is_empty() { String::new() } else { format!(" on {site}") }, x.name(&r.planter)))),
                Ev::Defuse => row.child(ui::dot(p.accent)).child(div().text_color(p.accent).child(format!("Spike defused by {}", x.name(&r.defuser)))),
            }
        }));
    v_flex().gap_3().child(strip).child(card).into_any_element()
}

// ---------- economy ----------

fn buy_color(b: Buy, cx: &App) -> Hsla {
    let p = pal(cx);
    match b { Buy::Pistol => p.gilt, Buy::Eco => p.muted, Buy::Force => p.accent, Buy::Full => p.win }
}

fn economy(g: &Game, x: &Ctx, cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let enemy = g.m["teams"].as_array().into_iter().flatten().filter_map(|t| t["teamId"].as_str()).find(|t| *t != x.team).unwrap_or_default().to_string();
    let rows: Vec<_> = g.m["roundResults"].as_array().into_iter().flatten().map(|r| {
        let mine = r["playerStats"].as_array().into_iter().flatten().find(|ps| ps["subject"] == x.me.as_str())
            .map(|ps| (ps["economy"]["loadoutValue"].as_i64().unwrap_or(0), ps["economy"]["spent"].as_i64().unwrap_or(0)));
        (r["roundNum"].as_i64().unwrap_or(0), r["winningTeam"] == x.team.as_str(), an::team_eco(&g.m, r, &x.team, &x.teams), an::team_eco(&g.m, r, &enemy, &x.teams), mine)
    }).collect();

    let record = [Buy::Pistol, Buy::Eco, Buy::Force, Buy::Full].map(|b| {
        let of: Vec<_> = rows.iter().filter(|r| r.2.buy == b).collect();
        let won = of.iter().filter(|r| r.1).count();
        ui::stat(b.label(), if of.is_empty() { "—".into() } else { format!("{won} / {}", of.len()) }, cx)
    });
    let spent: Vec<i64> = rows.iter().filter_map(|r| r.4.map(|m| m.1)).collect();
    let summary = ui::card(cx)
        .child(ui::label("Your team's rounds won by buy", cx))
        .child(h_flex().justify_between().children(record)
            .child(ui::stat("Your avg spend", ui::thousands(spent.iter().sum::<i64>() / (spent.len() as i64).max(1)), cx)))
        .child(ui::muted(format!(
            "Buy type is the team's average loadout per player: Eco under {}, Force under {}, Full buy from {}. The first round of each half is a pistol round.",
            ui::thousands(an::ECO_BELOW), ui::thousands(an::FULL_FROM), ui::thousands(an::FULL_FROM)), cx));

    let team_cell = |t: &an::TeamEco, cx: &mut App| h_flex().w(px(250.)).flex_none().gap_2().items_center()
        .child(div().w(px(72.)).flex_none().child(ui::pill(t.buy.label(), buy_color(t.buy, cx))))
        .child(div().text_sm().child(ui::thousands(t.loadout)))
        .child(ui::muted(format!("spent {}", ui::thousands(t.spent)), cx));
    let table = ui::card(cx).gap_1()
        .child(h_flex().gap_3().pb_1()
            .child(div().w(px(36.)).flex_none().child(ui::label("Rnd", cx)))
            .child(div().w(px(250.)).flex_none().child(ui::label("Your team", cx)))
            .child(div().w(px(250.)).flex_none().child(ui::label("Enemy team", cx)))
            .child(div().flex_1().child(ui::label("You · loadout / spent", cx))))
        .children(rows.iter().map(|(n, won, mine, theirs, me)| {
            h_flex().gap_3().items_center().py_0p5()
                .when(*n > 0 && an::is_pistol(&g.m, *n), |d| d.mt_2().pt_2().border_t_1().border_color(p.line))
                .child(h_flex().w(px(36.)).flex_none().gap_1p5().items_center().text_sm()
                    .child(ui::dot(if *won { p.win } else { p.loss })).child((n + 1).to_string()))
                .child(team_cell(mine, cx))
                .child(team_cell(theirs, cx))
                .child(div().flex_1().text_sm().child(me.map(|(l, s)| format!("{} / {}", ui::thousands(l), ui::thousands(s))).unwrap_or("—".into())))
        }));
    v_flex().gap_3().child(summary).child(table).into_any_element()
}
