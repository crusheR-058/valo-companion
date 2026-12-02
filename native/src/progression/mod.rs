//! Progression: account level and XP, the daily ticket, weekly/daily missions, the battle pass and your agent
//! contract with their next rewards, and every contract you've started.
use crate::{
    api::{KC, RADIANITE, SKIN_TYPE, VP},
    background::api,
    collection::{art_panel, fit_img, grid, tile},
    content::{Content, content},
    loadouts::owned::{BUDDY_TYPE, CARD_TYPE, SPRAY_TYPE, TITLE_TYPE},
    rt::{Remote, load},
    theme::pal,
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{button::Button, h_flex, v_flex};
use serde_json::Value;
use std::rc::Rc;

const XP_PER_LEVEL: i64 = 5000;
const TICKET_STEPS: i64 = 4;
const AGENT_TYPE: &str = "01bb38e1-da47-4e6a-9b3d-945fe4655707";

pub fn view(_arg: Option<String>, _window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut p = Progression { xp: Remote::Loading, contracts: Remote::Loading, ticket: Remote::Loading, missions: Rc::default(), _tasks: vec![] };
        p.reload(cx);
        p
    }).into()
}

pub struct Progression {
    xp: Remote<Value>,
    contracts: Remote<Value>,
    ticket: Remote<Value>,
    /// Mission definitions from valorant-api.com (titles and targets).
    missions: Rc<Vec<Value>>,
    _tasks: Vec<Task<()>>,
}

/// Name and icon of a reward or store item. `kind` is a contract reward type ("EquippableSkinLevel") or a store item type uuid.
pub fn item_info(kind: &str, id: &str, amount: i64, c: &Content) -> (String, String) {
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let k = kind.to_lowercase();
    if k == "equippableskinlevel" || k == SKIN_TYPE {
        if let Some((sk, _)) = c.skin(id) {
            let lvl = sk["levels"].as_array().into_iter().flatten().find(|l| l["uuid"].as_str().is_some_and(|u| u.eq_ignore_ascii_case(id)));
            let icon = lvl.and_then(|l| l["displayIcon"].as_str()).or(sk["displayIcon"].as_str()).or(sk["chromas"][0]["fullRender"].as_str()).unwrap_or("");
            return (s(sk, "displayName"), icon.into());
        }
    } else if k == "equippablecharmlevel" || k == BUDDY_TYPE {
        if let Some(b) = c.buddy(id) { return (s(b, "displayName"), s(b, "displayIcon")) }
    } else if k == "playercard" || k == CARD_TYPE {
        if let Some(v) = c.cards.get(id) { return (s(v, "displayName"), s(v, "smallArt")) }
    } else if k == "spray" || k == SPRAY_TYPE {
        if let Some(v) = c.sprays.get(id) { return (s(v, "displayName"), v["fullTransparentIcon"].as_str().unwrap_or(&s(v, "displayIcon")).into()) }
    } else if k == "title" || k == TITLE_TYPE {
        if let Some(v) = c.titles.get(id) { return (format!("Title: {}", s(v, "titleText")), String::new()) }
    } else if k == "character" || k == AGENT_TYPE {
        if let Some(v) = c.agent(id) { return (format!("Agent: {}", s(v, "displayName")), s(v, "displayIcon")) }
    } else if k == "currency" {
        let name = match id.to_lowercase().as_str() { VP => "VP", RADIANITE => "Radianite", KC => "Kingdom Credits", _ => "Currency" };
        return (format!("{amount} {name}"), format!("https://media.valorant-api.com/currencies/{id}/displayicon.png"));
    }
    ("Reward".into(), String::new())
}

/// Total levels of a contract and the next `n` levels after `reached`: (level number, reward, xp to earn it).
pub fn next_rewards(def: &Value, reached: i64, n: usize) -> (usize, Vec<(usize, Value, i64)>) {
    let levels: Vec<&Value> = def["content"]["chapters"].as_array().into_iter().flatten()
        .flat_map(|ch| ch["levels"].as_array().into_iter().flatten()).collect();
    let next = levels.iter().enumerate().skip(reached.max(0) as usize).take(n)
        .map(|(i, l)| (i + 1, l["reward"].clone(), l["xp"].as_i64().unwrap_or(0))).collect();
    (levels.len(), next)
}

/// Seconds until an RFC 3339 time ("2026-12-08T00:00:00Z"); None if it can't be read.
fn secs_until(t: &str) -> Option<i64> {
    let at = chrono::DateTime::parse_from_rfc3339(t).ok()?;
    Some(at.timestamp() - ui::now_ms() / 1000)
}

/// "2d 4h", "3h 12m", "8m".
pub fn left(secs: i64) -> String {
    let s = secs.max(0);
    let (d, h, m) = (s / 86400, s % 86400 / 3600, s % 3600 / 60);
    if d > 0 { format!("{d}d {h}h") } else if h > 0 { format!("{h}h {m}m") } else { format!("{m}m") }
}

fn now_iso() -> String { chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string() }

impl Progression {
    fn reload(&mut self, cx: &mut Context<Self>) {
        let (a1, a2, a3) = (api(cx), api(cx), api(cx));
        let file = crate::paths::cache_dir().join("progression").join("missions.json");
        if let Some(v) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Vec<Value>>(&t).ok()) { self.missions = Rc::new(v); }
        self._tasks = vec![
            load(cx, async move { a1.account_xp().await }, |this, r, _| this.xp.set(r)),
            load(cx, async move { a2.contracts().await }, |this, r, _| this.contracts.set(r)),
            load(cx, async move { a3.daily_ticket().await }, |this, r, _| this.ticket.set(r)),
            load(cx, async move {
                let v: Value = reqwest::get("https://valorant-api.com/v1/missions").await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
                let list = v["data"].as_array().cloned().unwrap_or_default();
                if let Some(d) = file.parent() { let _ = std::fs::create_dir_all(d); }
                let _ = std::fs::write(&file, Value::Array(list.clone()).to_string());
                Ok(list)
            }, |this, r, _| if let Ok(v) = r { this.missions = Rc::new(v); }),
        ];
    }

    fn missions(&self, d: &Value, cx: &mut App) -> AnyElement {
        let p = pal(cx);
        let list: Vec<&Value> = d["Missions"].as_array().into_iter().flatten().collect();
        if list.is_empty() { return div().into_any_element() }
        let refill = d["MissionMetadata"]["WeeklyRefillTime"].as_str().and_then(secs_until).filter(|s| *s > 0);
        let done = list.iter().filter(|m| m["Complete"] == true).count();
        let note = match refill { Some(s) => format!("{done}/{} done · new weeklies in {}", list.len(), left(s)), None => format!("{done}/{} done", list.len()) };
        ui::card(cx).gap_0()
            .child(div().pb_2().child(ui::section_head("Missions", Some(note.into()), px(15.), cx)))
            .children(list.into_iter().enumerate().map(|(i, m)| {
                let id = m["ID"].as_str().unwrap_or("");
                let def = self.missions.iter().find(|x| x["uuid"].as_str().is_some_and(|u| u.eq_ignore_ascii_case(id)));
                let title = def.and_then(|x| x["title"].as_str().or(x["displayName"].as_str())).unwrap_or("Mission").to_string();
                let kind = def.and_then(|x| x["type"].as_str()).map(|t| t.rsplit("::").next().unwrap_or(t).to_string()).unwrap_or_default();
                let xp = def.and_then(|x| x["xpGrant"].as_i64()).unwrap_or(0);
                let (have, need) = m["Objectives"].as_object().and_then(|o| o.iter().next()).map(|(oid, v)| {
                    let need = def.and_then(|x| x["objectives"].as_array()?.iter().find(|o| o["objectiveUuid"].as_str().is_some_and(|u| u.eq_ignore_ascii_case(oid)))?["value"].as_i64())
                        .or(def.and_then(|x| x["progressToComplete"].as_i64())).unwrap_or(0);
                    (v.as_i64().unwrap_or(0), need)
                }).unwrap_or((0, 0));
                let complete = m["Complete"] == true;
                let frac = if complete { 1. } else if need > 0 { have as f32 / need as f32 } else { 0. };
                let color = if complete { p.win } else { p.accent };
                v_flex().gap(px(6.)).py(px(10.)).when(i > 0, |d| d.border_t_1().border_color(p.line))
                    .child(h_flex().gap_2().items_center()
                        .child(div().flex_1().text_sm().when(complete, |d| d.text_color(p.muted)).child(title))
                        .when(!kind.is_empty(), |d| d.child(ui::pill(kind, p.muted)))
                        .when(xp > 0, |d| d.child(ui::muted(format!("{} XP", ui::thousands(xp)), cx)))
                        .child(ui::title(if complete { "Done".to_string() } else if need > 0 { format!("{}/{}", ui::thousands(have), ui::thousands(need)) } else { String::new() }, px(15.))
                            .w(px(110.)).text_right().text_color(if complete { p.win } else { p.text })))
                    .child(div().h(px(3.)).w_full().rounded_full().bg(p.line).child(div().h_full().rounded_full().bg(color).w(relative(frac.clamp(0., 1.)))))
            }))
            .into_any_element()
    }

    /// A contract hero: art on the right (the agent for agent contracts, the next reward otherwise),
    /// level in display type, a thin XP meter and the next rewards.
    fn contract(&self, label: &str, def: &Value, mine: Option<&Value>, cx: &mut App) -> AnyElement {
        let p = pal(cx);
        let c = content(cx);
        let reached = mine.and_then(|m| m["ProgressionLevelReached"].as_i64()).unwrap_or(0);
        let into = mine.and_then(|m| m["ProgressionTowardsNextLevel"].as_i64()).unwrap_or(0);
        let (total, next) = next_rewards(def, reached, 4);
        let need = next.first().map(|n| n.2).unwrap_or(0);
        let agent = (def["content"]["relationType"] == "Agent").then(|| def["content"]["relationUuid"].as_str().and_then(|id| c.agent(id))).flatten();
        let tint = agent.and_then(|a| a["backgroundGradientColors"][0].as_str()).and_then(hex_rgba).unwrap_or(p.accent);
        let art = match agent {
            Some(a) => {
                let u = a["fullPortrait"].as_str().unwrap_or("").to_string();
                div().absolute().inset_0().child(ui::net_img_cover(&u, cx)).into_any_element()
            }
            None => {
                let (_, icon) = next.first().map(|(_, r, _)| item_info(r["type"].as_str().unwrap_or(""), r["uuid"].as_str().unwrap_or(""), 1, &c)).unwrap_or_default();
                // Player card rewards look best as their wide art.
                let icon = icon.replace("/smallart.png", "/wideart.png");
                div().absolute().inset_0().flex().items_center().justify_center().px(px(28.)).child(fit_img(&icon, px(150.), cx)).into_any_element()
            }
        };
        let frac = if need > 0 { (into as f32 / need as f32).clamp(0., 1.) } else { 1. };
        let progress = v_flex().flex_1().min_w_0().p(px(22.)).gap_1().border_r_1().border_color(p.line)
            .child(h_flex().gap_2().items_center()
                .child(ui::net_img(def["displayIcon"].as_str().unwrap_or(""), px(18.), px(18.), cx))
                .child(ui::label(label.to_string(), cx)))
            .child(ui::title(def["displayName"].as_str().unwrap_or("").to_string(), px(20.)).text_color(p.text))
            .child(h_flex().gap_2().items_baseline().pt_2()
                .child(ui::title(reached.to_string(), px(48.)).text_color(p.text))
                .child(ui::label(format!("of {total} levels"), cx)))
            .child(div().flex_1())
            .child(div().h(px(4.)).w_full().rounded_full().bg(p.line2).child(div().h_full().rounded_full().bg(p.accent).w(relative(frac))))
            .child(h_flex().justify_between().text_size(px(12.)).text_color(p.muted)
                .child(if need > 0 { format!("{} / {} XP to level {}", ui::thousands(into), ui::thousands(need), reached + 1) } else { "Complete".into() })
                .child(format!("{:.0}%", frac * 100.)));
        let hero = h_flex().h(px(250.)).items_stretch()
            .child(progress)
            .child(div().relative().w(relative(0.45)).flex_none().overflow_hidden()
                .child(div().absolute().inset_0().bg(linear_gradient(90., linear_color_stop(p.surface, 0.), linear_color_stop(tint.opacity(0.22), 1.))))
                .child(art));
        let rewards = (!next.is_empty()).then(|| v_flex().p(px(18.)).gap(px(12.)).border_t_1().border_color(p.line)
            .child(ui::section_head("Next rewards", Some(format!("{} of {total}", next.len()).into()), px(15.), cx))
            .child(grid(4).children(next.into_iter().enumerate().map(|(i, (lv, r, _))| {
                let (name, icon) = item_info(r["type"].as_str().unwrap_or(""), r["uuid"].as_str().unwrap_or(""), r["amount"].as_i64().unwrap_or(1), &c);
                tile(cx).when(i == 0, |d| d.border_color(p.accent.opacity(0.6)))
                    .child(h_flex().px(px(12.)).pt(px(10.)).justify_between().text_size(px(12.)).text_color(p.muted)
                        .child(format!("Level {lv}")).when(i == 0, |d| d.child("Next")))
                    .child(art_panel(px(76.), cx).child(fit_img(&icon, px(56.), cx)))
                    .child(div().px(px(12.)).pb(px(10.)).min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(name))
            }))));
        ui::card_hot(cx).p_0().gap_0().overflow_hidden().child(hero).children(rewards).into_any_element()
    }
}

/// "ff4655ff" (RRGGBBAA, the form valorant-api.com uses for agent colours) to a colour.
fn hex_rgba(s: &str) -> Option<Hsla> {
    let h = s.trim_start_matches('#');
    if h.len() != 8 { return None }
    Some(rgba(u32::from_str_radix(h, 16).ok()?).into())
}

impl Render for Progression {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let c = content(cx);
        let actions = Button::new("refresh").label("Refresh").on_click(cx.listener(|this, _, _, cx| this.reload(cx))).into_any_element();
        let page = ui::page_head(Some("Season progress"), "Progression", Some("Account level, missions, the battle pass and your contracts.".into()), Some(actions), cx);
        let h = cx.entity().downgrade();
        let retry = move |_: &mut Window, cx: &mut App| { h.update(cx, |t, cx| t.reload(cx)).ok(); };

        let level = ui::remote(&self.xp, retry.clone(), cx, |x, cx| {
            let lv = x["Progress"]["Level"].as_i64().unwrap_or(0);
            let xp = x["Progress"]["XP"].as_i64().unwrap_or(0);
            let first_win = x["NextTimeFirstWinAvailable"].as_str().and_then(secs_until);
            ui::card(cx).flex_1()
                .child(ui::label("Account level", cx))
                .child(ui::title(lv.to_string(), px(38.)).text_color(p.text))
                .child(div().h(px(4.)).w_full().rounded_full().bg(p.line2).child(div().h_full().rounded_full().bg(p.accent).w(relative((xp as f32 / XP_PER_LEVEL as f32).clamp(0., 1.)))))
                .child(ui::muted(format!("{} / {} XP to level {}", ui::thousands(xp), ui::thousands(XP_PER_LEVEL), lv + 1), cx))
                .children(first_win.map(|s| if s <= 0 { ui::pill("First win bonus ready", p.win) } else { ui::pill(format!("First win bonus in {}", left(s)), p.muted) }))
                .into_any_element()
        });
        let ticket = match &self.ticket {
            Remote::Ready(t) => {
                let ms: Vec<&Value> = t["DailyRewards"]["Milestones"].as_array().into_iter().flatten().collect();
                let done = ms.iter().filter(|m| m["Progress"].as_i64().unwrap_or(0) >= TICKET_STEPS).count();
                let ends = t["DailyRewards"]["RemainingLifetimeSeconds"].as_i64();
                ui::card(cx).flex_1()
                    .child(ui::label("Daily ticket", cx))
                    .child(ui::title(format!("{done}/{}", ms.len()), px(38.)).text_color(p.text))
                    .child(h_flex().gap_2().children(ms.iter().map(|m| {
                        let n = m["Progress"].as_i64().unwrap_or(0).min(TICKET_STEPS);
                        div().flex_1().child(ui::bar(n as f32 / TICKET_STEPS as f32, if n >= TICKET_STEPS { p.win } else { p.accent }, cx))
                    })))
                    .child(ui::muted(match ends { Some(s) if s > 0 => format!("Checkpoints today · resets in {}", left(s)), _ => "Checkpoints today".into() }, cx))
                    .into_any_element()
            }
            _ => div().into_any_element(),
        };
        let top = h_flex().gap(px(16.)).items_stretch().child(level).child(ticket);

        let body = ui::remote(&self.contracts, retry, cx, |_, _| div().into_any_element());
        let Some(d) = self.contracts.ready().cloned() else { return ui::scroll("progression", page.child(v_flex().gap(px(16.)).child(top).child(body))) };
        let mine = |id: &str| d["Contracts"].as_array().into_iter().flatten().find(|x| x["ContractDefinitionID"].as_str().is_some_and(|i| i.eq_ignore_ascii_case(id))).cloned();
        let now = now_iso();
        let active_acts: Vec<String> = c.seasons.list.iter()
            .filter(|s| s["startTime"].as_str().is_some_and(|t| t <= now.as_str()) && s["endTime"].as_str().is_some_and(|t| t >= now.as_str()))
            .filter_map(|s| s["uuid"].as_str().map(str::to_lowercase)).collect();
        let pass = c.contracts.list.iter().find(|x| x["content"]["relationType"] == "Season"
            && x["content"]["relationUuid"].as_str().is_some_and(|u| active_acts.contains(&u.to_lowercase()))).cloned();
        let agent = d["ActiveSpecialContract"].as_str().and_then(|id| c.contracts.get(id)).cloned();
        let mut cards = v_flex().gap(px(16.));
        if let Some(def) = &pass { let m = mine(def["uuid"].as_str().unwrap_or("")); cards = cards.child(self.contract("Battle pass", def, m.as_ref(), cx)); }
        if let Some(def) = &agent { let m = mine(def["uuid"].as_str().unwrap_or("")); cards = cards.child(self.contract("Agent contract", def, m.as_ref(), cx)); }
        let missions = self.missions(&d, cx);
        let started: Vec<(String, i64)> = d["Contracts"].as_array().into_iter().flatten()
            .filter(|x| x["ProgressionLevelReached"].as_i64().unwrap_or(0) > 0)
            .filter_map(|x| {
                let def = c.contracts.get(x["ContractDefinitionID"].as_str()?)?;
                Some((def["displayName"].as_str()?.to_string(), x["ProgressionLevelReached"].as_i64()?))
            }).collect();
        let all = ui::card(cx).gap_0().child(div().pb_2().child(ui::section_head("All contracts", Some(started.len().to_string().into()), px(15.), cx)))
            .children(started.into_iter().enumerate().map(|(i, (n, lv))| h_flex().justify_between().items_center().py(px(10.)).text_sm()
                .when(i > 0, |d| d.border_t_1().border_color(p.line))
                .child(n).child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(p.muted).child(format!("Lv {lv}")))));
        ui::scroll("progression", page.child(v_flex().gap(px(16.)).child(cards).child(top).child(missions).child(all)))
    }
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}

#[cfg(test)]
mod tests {
    use super::{left, next_rewards};
    use serde_json::json;

    #[test]
    fn next_rewards_span_chapters() {
        let def = json!({ "content": { "chapters": [
            { "levels": [{ "xp": 100, "reward": { "uuid": "a" } }, { "xp": 200, "reward": { "uuid": "b" } }] },
            { "levels": [{ "xp": 300, "reward": { "uuid": "c" } }] },
        ] } });
        let (total, next) = next_rewards(&def, 1, 4);
        assert_eq!(total, 3);
        assert_eq!(next.len(), 2);
        assert_eq!((next[0].0, next[0].2), (2, 200));
        assert_eq!(next[1].1["uuid"], "c");
        assert!(next_rewards(&def, 3, 4).1.is_empty());
    }

    #[test]
    fn time_left() {
        assert_eq!(left(2 * 86400 + 4 * 3600 + 59), "2d 4h");
        assert_eq!(left(3 * 3600 + 12 * 60), "3h 12m");
        assert_eq!(left(-5), "0m");
    }
}
