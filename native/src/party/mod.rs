//! Party: members (card, name, rank), queue and mode, invite online friends, kick (leader), leave.
use crate::{
    api::rank_of,
    background::{api, shared},
    friends::{Status, act, queue_name, rows},
    rt::{Remote, every, load},
    theme::pal,
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, button::{Button, ButtonVariants}, h_flex, v_flex};
use serde_json::Value;
use std::{collections::HashMap, time::Duration};

pub fn view(_arg: Option<String>, _window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let tick = every(cx, Duration::from_secs(5), |this: &mut Party, cx| this.reload(cx));
        Party { party: Remote::Loading, names: HashMap::new(), ranks: HashMap::new(), _tick: tick, _load: None, _tasks: vec![] }
    }).into()
}

pub struct Party {
    party: Remote<Value>,
    /// puuid → "Name#TAG" (never requested for hidden players).
    names: HashMap<String, String>,
    /// puuid → competitive tier.
    ranks: HashMap<String, i64>,
    _tick: Task<()>,
    _load: Option<Task<()>>,
    /// Name and rank lookups; kept apart from `_load` so a party refresh never cancels them.
    _tasks: Vec<Task<()>>,
}

fn me(cx: &App) -> String { shared(cx).overview.ready().and_then(|o| o["puuid"].as_str()).unwrap_or("").to_string() }

/// Party members whose name may be shown: you, and everyone without "hide my name".
fn visible(members: &[Value], me: &str) -> Vec<String> {
    members.iter().filter(|m| m["Subject"] == me || m["PlayerIdentity"]["Incognito"] != true)
        .filter_map(|m| m["Subject"].as_str().map(String::from)).collect()
}

impl Party {
    fn reload(&mut self, cx: &mut Context<Self>) {
        let a = api(cx);
        self._load = Some(load(cx, async move { a.party().await }, |this, r, cx| {
            this.party.set(r);
            this.fill(cx);
        }));
    }

    /// Fetches names and ranks for members not seen yet.
    fn fill(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.party.ready() else { return };
        let members = p["Members"].as_array().cloned().unwrap_or_default();
        let want: Vec<String> = visible(&members, &me(cx)).into_iter().filter(|id| !self.names.contains_key(id)).collect();
        if !want.is_empty() {
            let a = api(cx);
            for id in &want { self.names.insert(id.clone(), String::new()); }
            self._tasks.push(load(cx, async move { a.names(want).await }, |this, r, _| {
                for n in r.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default() {
                    if let Some(id) = n["Subject"].as_str() {
                        this.names.insert(id.into(), format!("{}#{}", n["GameName"].as_str().unwrap_or(""), n["TagLine"].as_str().unwrap_or("")));
                    }
                }
            }));
        }
        for id in members.iter().filter_map(|m| m["Subject"].as_str()) {
            if self.ranks.contains_key(id) { continue }
            self.ranks.insert(id.into(), 0);
            let (a, id) = (api(cx), id.to_string());
            self._tasks.push(load(cx, { let id = id.clone(); async move { a.scout_player(id).await } }, move |this, r, _| {
                if let Ok(m) = r { this.ranks.insert(id, rank_of(&m).0); }
            }));
        }
    }
}

impl Render for Party {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = me(cx);
        let sub = self.party.ready().map(|p| {
            let n = p["Members"].as_array().map_or(0, |m| m.len());
            let open = if p["Accessibility"] == "OPEN" { "Open party" } else { "Invite only" };
            let q = queue_name(p["MatchmakingData"]["QueueID"].as_str().unwrap_or(""));
            let state = if p["State"] == "MATCHMAKING" { " · In queue" } else { "" };
            SharedString::from(format!("{n} of 5 · {open} · {q}{state}"))
        });
        let leave = self.party.ready().filter(|p| p["Members"].as_array().is_some_and(|m| m.len() > 1)).map(|_| {
            let (a, id) = (api(cx), me.clone());
            Button::new("leave").label("Leave party").on_click(cx.listener(move |_, _, w, cx| {
                let (a, id) = (a.clone(), id.clone());
                act(w, cx, async move { a.party_kick(id).await }, "Left the party", |this: &mut Party, cx| this.reload(cx));
            })).into_any_element()
        });
        let party = self.party.clone();
        let body = match &party {
            Remote::Ready(p) => {
            let members = p["Members"].as_array().cloned().unwrap_or_default();
            let owner = members.iter().any(|m| m["Subject"] == me.as_str() && m["IsOwner"] == true);
            let in_party: Vec<&str> = members.iter().filter_map(|m| m["Subject"].as_str()).collect();
            let cards = h_flex().gap(px(14.))
                .children(members.iter().map(|m| self.member(m, &me, owner, cx)))
                .children((members.len()..5).map(|_| empty_slot(cx)));
            let invite = (members.len() < 5).then(|| invite_picker(p["ID"].as_str().unwrap_or("").to_string(), &in_party, cx));
            v_flex().gap(px(16.)).child(ui::section_head("Members", Some(format!("{} / 5", members.len()).into()), px(15.), cx)).child(cards).children(invite).into_any_element()
            }
            r => ui::remote(r, |_, _| {}, cx, |_, _| div().into_any_element()),
        };
        ui::scroll("party", ui::page_head(Some("Squad up"), "Party", sub, leave, cx).child(body))
    }
}

impl Party {
    fn member(&self, m: &Value, me: &str, owner: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let id = m["Subject"].as_str().unwrap_or("").to_string();
        let hidden = id != me && m["PlayerIdentity"]["Incognito"] == true;
        let full = if hidden { String::new() } else { self.names.get(&id).cloned().unwrap_or_default() };
        let (name, tag) = full.rsplit_once('#').map(|(n, t)| (n.to_string(), t.to_string())).unwrap_or_default();
        let name = if hidden { "Hidden player".to_string() } else if name.is_empty() { "Player".into() } else { name };
        let card = m["PlayerIdentity"]["PlayerCardID"].as_str().unwrap_or("");
        let art = format!("https://media.valorant-api.com/playercards/{card}/largeart.png");
        let level = m["PlayerIdentity"]["AccountLevel"].as_i64();
        let role = if m["IsOwner"] == true { "Leader" } else if m["IsReady"] == true { "Ready" } else { "Not ready" };
        let tier = self.ranks.get(&id).copied().unwrap_or(0);
        let kick = (owner && id != me).then(|| {
            let a = api(cx);
            Button::new(SharedString::from(format!("kick-{id}"))).small().ghost().label("Remove").on_click(cx.listener(move |_, _, w, cx| {
                let (a, id) = (a.clone(), id.clone());
                act(w, cx, async move { a.party_kick(id).await }, "Removed from party", |this: &mut Party, cx| this.reload(cx));
            }))
        });
        let leader = m["IsOwner"] == true;
        let ready = leader || m["IsReady"] == true;
        div().flex_1().min_w_0().h(px(340.)).relative().overflow_hidden().rounded(px(12.)).bg(p.surface).border_1().border_color(if leader { p.line2 } else { p.line })
            .when(!card.is_empty(), |d| d.child(div().absolute().inset_0().opacity(0.8).child(ui::net_img_cover(&art, cx))))
            .child(div().absolute().inset_0().bg(linear_gradient(180., linear_color_stop(p.bg.opacity(0.), 0.3), linear_color_stop(p.bg.opacity(0.96), 0.75))))
            // Ready strip along the top, like the lobby.
            .child(div().absolute().top_0().left_0().right_0().h(px(2.)).bg(if ready { p.win } else { p.line2 }))
            .child(v_flex().absolute().inset_0().p(px(14.)).gap(px(6.)).justify_end()
                .child(h_flex().child(ui::pill(role, if leader { p.accent } else if ready { p.win } else { p.muted })))
                .child(v_flex()
                    .child(ui::title(name, px(20.)).text_color(p.text).truncate())
                    .child(div().text_size(px(12.)).text_color(p.muted).child(if tag.is_empty() { " ".to_string() } else { format!("#{tag}") })))
                .child(h_flex().items_center().justify_between().pt(px(8.)).border_t_1().border_color(p.line)
                    .child(ui::rank_chip(tier, None, cx))
                    .child(ui::stat_cell("Level", level.map_or("?".into(), |l| l.to_string()), p.text, cx).min_w(px(0.))))
                .children(kick))
            .into_any_element()
    }
}

/// An open slot: dashed outline with "Invite".
fn empty_slot(cx: &App) -> Div {
    let p = pal(cx);
    v_flex().flex_1().min_w_0().h(px(340.)).rounded(px(12.)).items_center().justify_center().gap_2().border_1().border_dashed().border_color(p.line2)
        .child(div().size(px(40.)).rounded_full().border_1().border_color(p.line2).flex().items_center().justify_center()
            .child(svg().path("icons/plus.svg").size(px(18.)).text_color(p.faint)))
        .child(div().text_size(px(13.)).text_color(p.faint).child("Open slot"))
}

/// Online friends not already in the party, each with an Invite button.
fn invite_picker(party_id: String, in_party: &[&str], cx: &mut App) -> AnyElement {
    let online: Vec<_> = shared(cx).friends.ready().map(rows).unwrap_or_default().into_iter()
        .filter(|r| r.status != Status::Offline && !in_party.contains(&r.puuid.as_str())).collect();
    let p = pal(cx);
    let n_online = online.len();
    let list = if online.is_empty() {
        ui::muted("No friends online to invite.", cx).into_any_element()
    } else {
        h_flex().flex_wrap().gap(px(10.)).children(online.into_iter().map(|r| {
            let (a, pid, n, t) = (api(cx), party_id.clone(), r.name.clone(), r.tag.clone());
            let color = if r.status == Status::Menus { p.win } else { p.gilt };
            h_flex().gap(px(10.)).items_center().pl(px(12.)).pr(px(6.)).py(px(6.)).rounded(px(8.)).bg(p.surface2).border_1().border_color(p.line)
                .child(ui::dot(color))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).text_color(p.text).child(r.name.clone()))
                .child(Button::new(SharedString::from(format!("invite-{}", r.puuid))).small().primary().label("Invite").on_click(move |_, w, cx| {
                    let (a, pid, n, t) = (a.clone(), pid.clone(), n.clone(), t.clone());
                    let msg = format!("Invited {n}");
                    crate::friends::act_app(w, cx, async move { a.invite_to_party(pid, n, t).await }, msg);
                }))
        })).into_any_element()
    };
    ui::card(cx).p(px(22.)).gap(px(14.))
        .child(ui::section_head("Invite friends", Some(format!("{n_online} online").into()), px(15.), cx))
        .child(list).into_any_element()
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}

#[cfg(test)]
mod tests {
    use serde_json::json;
    #[test]
    fn hidden_members_are_never_looked_up() {
        let m = [json!({ "Subject": "me", "PlayerIdentity": { "Incognito": true } }),
            json!({ "Subject": "a", "PlayerIdentity": { "Incognito": true } }),
            json!({ "Subject": "b", "PlayerIdentity": { "Incognito": false } })];
        assert_eq!(super::visible(&m, "me"), vec!["me".to_string(), "b".to_string()]);
    }
}
