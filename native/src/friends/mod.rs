//! Friends: who is playing and what they're doing (match with map and score, queue, agent select, menus,
//! offline), friend requests, add by Name#TAG, join / invite, and per-friend match reminders.
use crate::{
    api::{R, decode_presence},
    background::{api, my_presence, shared},
    content::content,
    rt::{self, Remote, every},
    theme::pal,
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, button::{Button, ButtonVariants}, h_flex, input::{Input, InputEvent, InputState}, v_flex};
use serde_json::Value;
use std::{future::Future, time::Duration};

pub mod reminders;

/// Runs a Riot action, shows `ok` (or the error) as a toast, then calls `after` on the view.
pub(crate) fn act<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    fut: impl Future<Output = R> + Send + 'static,
    ok: impl Into<SharedString>,
    after: impl FnOnce(&mut V, &mut Context<V>) + 'static,
) {
    let ok = ok.into();
    let h = rt::rt().spawn(fut);
    cx.spawn_in(window, async move |this, cx| {
        let r = h.await.unwrap_or_else(|e| Err(e.to_string()));
        this.update_in(cx, |v, window, cx| {
            ui::toast(window, cx, match r { Ok(_) => ok, Err(e) => e.into() });
            after(v, cx);
            cx.notify();
        }).ok();
    }).detach();
}

/// "Name#TAG" → (name, tag).
pub(crate) fn split_riot_id(s: &str) -> Option<(String, String)> {
    let (n, t) = s.trim().rsplit_once('#')?;
    let (n, t) = (n.trim(), t.trim());
    (!n.is_empty() && !t.is_empty()).then(|| (n.to_string(), t.to_string()))
}

pub(crate) fn queue_name(q: &str) -> String {
    match q {
        "" => "Custom".into(),
        "competitive" => "Competitive".into(),
        "unrated" => "Unrated".into(),
        "swiftplay" => "Swiftplay".into(),
        "spikerush" => "Spike Rush".into(),
        "deathmatch" => "Deathmatch".into(),
        "hurm" => "Team Deathmatch".into(),
        "ggteam" => "Escalation".into(),
        "onefa" => "Replication".into(),
        "premier" => "Premier".into(),
        q => crate::content::title_case(q),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Status { InMatch, Queue, AgentSelect, Menus, Offline }

impl Status {
    fn title(self) -> &'static str {
        match self { Status::InMatch => "In a match", Status::Queue => "In queue", Status::AgentSelect => "Agent select", Status::Menus => "In menus", Status::Offline => "Offline" }
    }
}

/// What a presence says beyond `decode_presence`: party state and the live score.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Extra { pub party_state: String, pub score: Option<(i64, i64)>, pub card: String }

pub(crate) fn extra(p: &Value) -> Extra {
    use base64::Engine;
    let Some(j) = p["private"].as_str()
        .and_then(|raw| base64::engine::general_purpose::STANDARD.decode(raw).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return Extra::default() };
    let pick = |k: &str| if j[k].is_null() { j["partyPresenceData"][k].clone() } else { j[k].clone() };
    let (a, e) = (pick("partyOwnerMatchScoreAllyTeam").as_i64(), pick("partyOwnerMatchScoreEnemyTeam").as_i64());
    let card = j["playerCardId"].as_str().or(j["playerPresenceData"]["playerCardId"].as_str()).unwrap_or("").to_string();
    Extra { party_state: pick("partyState").as_str().unwrap_or("").to_string(), score: a.zip(e), card }
}

pub(crate) fn status(loop_state: Option<&str>, party_state: &str) -> Status {
    match loop_state {
        None => Status::Offline,
        Some("INGAME") => Status::InMatch,
        Some("PREGAME") => Status::AgentSelect,
        _ if party_state == "MATCHMAKING" => Status::Queue,
        _ => Status::Menus,
    }
}

/// One friend with their VALORANT presence, if any.
#[derive(Clone)]
pub(crate) struct Row { pub puuid: String, pub name: String, pub tag: String, pub status: Status, pub map: String, pub queue: String, pub party: String, pub score: Option<(i64, i64)>, pub card: String }

pub(crate) fn rows(f: &Value) -> Vec<Row> {
    let pres: std::collections::HashMap<&str, &Value> = f["presences"].as_array().into_iter().flatten()
        .filter(|p| p["product"] == "valorant").filter_map(|p| Some((p["puuid"].as_str()?, p))).collect();
    let mut out: Vec<Row> = f["friends"].as_array().into_iter().flatten().filter_map(|x| {
        let puuid = x["puuid"].as_str()?.to_string();
        let mut r = Row { name: x["game_name"].as_str().unwrap_or("").to_string(), tag: x["game_tag"].as_str().unwrap_or("").to_string(),
            status: Status::Offline, map: String::new(), queue: String::new(), party: String::new(), score: None, card: String::new(), puuid };
        if let Some(p) = pres.get(r.puuid.as_str()) {
            let d = decode_presence(p);
            let e = extra(p);
            r.status = status(Some(&d.loop_state), &e.party_state);
            (r.map, r.queue, r.party, r.score, r.card) = (d.map, d.queue, d.party_id, e.score, e.card);
        }
        Some(r)
    }).collect();
    out.sort_by_key(|r| r.name.to_lowercase());
    out
}

pub fn view(_arg: Option<String>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search friends"));
        let add = cx.new(|cx| InputState::new(window, cx).placeholder("Add a friend: Name#TAG"));
        let subs = vec![
            cx.subscribe_in(&search, window, |_, _, _: &InputEvent, _, cx| cx.notify()),
            cx.subscribe_in(&add, window, |this: &mut Friends, _, e: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = e { this.send_request(window, cx); }
            }),
        ];
        let tick = every(cx, Duration::from_secs(30), |this: &mut Friends, cx| this.reload(cx));
        Friends { search, add, requests: Remote::Loading, _subs: subs, _tasks: vec![tick] }
    }).into()
}

pub struct Friends {
    search: Entity<InputState>,
    add: Entity<InputState>,
    requests: Remote<Value>,
    _subs: Vec<Subscription>,
    _tasks: Vec<Task<()>>,
}

impl Friends {
    fn reload(&mut self, cx: &mut Context<Self>) {
        let a = api(cx);
        self._tasks.truncate(1);
        self._tasks.push(rt::load(cx, async move { a.friend_requests().await }, |this, r, _| this.requests.set(r)));
    }

    fn send_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.add.read(cx).value().to_string();
        let Some((name, tag)) = split_riot_id(&text) else { return ui::toast(window, cx, "Use the format Name#TAG") };
        let a = api(cx);
        self.add.update(cx, |s, cx| s.set_value("", window, cx));
        act(window, cx, async move { a.send_friend_request(name, tag).await }, "Friend request sent", |_, _| {});
    }
}

impl Render for Friends {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = reminders::get(cx).clone();
        let toggle = |id: &'static str, on: bool, label: &str, f: fn(&mut reminders::Reminders)| {
            let b = Button::new(id).small().label(format!("{label} {}", if on { "on" } else { "off" }))
                .on_click(move |_, _, cx| reminders::update(cx, f));
            if on { b.primary() } else { b.ghost() }
        };
        let toggles = h_flex().gap_2()
            .child(toggle("notif", rem.friend_notifications, "Reminders", |r| r.friend_notifications = !r.friend_notifications))
            .child(toggle("sound", rem.friend_notification_sound, "Sound", |r| r.friend_notification_sound = !r.friend_notification_sound));

        let p = pal(cx);
        let add = ui::card(cx).p(px(22.)).gap(px(14.))
            .child(v_flex().gap(px(4.))
                .child(ui::title("Add a friend", px(20.)).text_color(p.text))
                .child(div().text_size(px(13.)).text_color(p.muted).child("Send a request with their full Riot ID.")))
            .child(h_flex().gap_2()
                .child(div().flex_1().child(Input::new(&self.add)))
                .child(Button::new("send").label("Send request").primary().on_click(cx.listener(|this, _, w, cx| this.send_request(w, cx)))));

        let requests = self.requests_card(cx);
        let friends = shared(cx).friends.clone();
        let q = self.search.read(cx).value().to_lowercase();
        let search = Input::new(&self.search).cleanable(true);
        let body = ui::remote(&friends, |_, _| {}, cx, move |f, cx| {
            // Two panes: the friend list on the left, add / requests / who is playing on the right.
            let p = pal(cx);
            let all = rows(f);
            let online = all.iter().filter(|r| r.status != Status::Offline).count();
            let list = ui::card(cx).w(px(360.)).flex_none().p_0().gap_0()
                .child(v_flex().p(px(14.)).gap(px(10.)).child(search)
                    .child(div().px_1().font_family(ui::MONO).text_size(px(12.)).text_color(p.muted).child(format!("{online} ONLINE · {} FRIENDS", all.len()))))
                .child(ui::rule(cx))
                .child(list_pane(&all, &q, cx));
            h_flex().gap(px(16.)).items_start()
                .child(list)
                .child(v_flex().flex_1().min_w_0().gap(px(16.)).child(add).children(requests).child(playing(&all, cx)))
                .into_any_element()
        });
        let sub = shared(cx).friends.ready().map(|f| {
            let r = rows(f);
            SharedString::from(format!("{} of {} playing VALORANT right now.", r.iter().filter(|r| r.status != Status::Offline).count(), r.len()))
        });
        ui::scroll("friends", ui::page_col("Friends", sub, Some(toggles.into_any_element()), cx).child(body))
    }
}

impl Friends {
    fn requests_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let incoming: Vec<Value> = self.requests.ready()?["requests"].as_array()?.iter().filter(|r| r["subscription"] == "pending_in").cloned().collect();
        if incoming.is_empty() { return None }
        let a = api(cx);
        let p = pal(cx);
        Some(ui::card(cx).p(px(22.)).gap_0()
            .child(div().pb(px(12.)).child(ui::section_head("Friend requests", Some(incoming.len().to_string().into()), px(15.), cx)))
            .children(incoming.into_iter().enumerate().map(|(i, r)| {
                let name = r["game_name"].as_str().unwrap_or("").to_string();
                let tag = r["game_tag"].as_str().unwrap_or("").to_string();
                let puuid = r["puuid"].as_str().unwrap_or("").to_string();
                let (a1, a2, n1, t1) = (a.clone(), a.clone(), name.clone(), tag.clone());
                h_flex().items_center().gap_3().py(px(12.)).border_t_1().border_color(p.line)
                    .child(avatar(&name, p.gilt, cx))
                    .child(h_flex().flex_1().gap_1().items_baseline()
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).text_color(p.text).child(name.clone()))
                        .child(div().text_size(px(12.)).text_color(p.muted).child(format!("#{tag}"))))
                    .child(Button::new(("accept", i)).small().primary().label("Accept").on_click(cx.listener(move |_, _, w, cx| {
                        let (a, n, t) = (a1.clone(), n1.clone(), t1.clone());
                        act(w, cx, async move { a.send_friend_request(n, t).await }, "Friend added", |this, cx| this.reload(cx));
                    })))
                    .child(Button::new(("decline", i)).small().ghost().label("Decline").on_click(cx.listener(move |_, _, w, cx| {
                        let (a, id) = (a2.clone(), puuid.clone());
                        act(w, cx, async move { a.decline_friend_request(id).await }, "Request declined", |this, cx| this.reload(cx));
                    })))
            })).into_any_element())
    }
}

/// Section heading for a list: a small status dot tinted `color`, then the bold name.
pub(crate) fn section(text: &str, color: Hsla, cx: &App) -> Div {
    h_flex().gap_2().items_center()
        .child(ui::dot(color))
        .child(div().font_weight(FontWeight::BOLD).text_size(px(15.)).text_color(pal(cx).text).child(text.to_string()))
}

/// Round initial with a status dot on its corner.
fn avatar(name: &str, color: Hsla, cx: &App) -> Div {
    let p = pal(cx);
    div().relative().size(px(36.)).flex_none().rounded_full().bg(p.surface2).border_1().border_color(p.line2)
        .flex().items_center().justify_center().font_weight(FontWeight::BOLD).text_size(px(14.)).text_color(p.text)
        .child(name.chars().next().unwrap_or('?').to_uppercase().to_string())
        .child(div().absolute().right(px(-1.)).bottom(px(-1.)).size(px(11.)).rounded_full().bg(color).border_2().border_color(p.surface))
}

fn status_color(st: Status, p: &crate::theme::Palette) -> Hsla {
    match st { Status::InMatch => p.accent, Status::Queue | Status::AgentSelect => p.gilt, Status::Menus => p.win, Status::Offline => p.faint }
}

/// What a friend is doing, as one short line: "Ascent · Competitive · 7 – 5", "In queue · Unrated", "Offline".
fn status_text(r: &Row, cx: &App) -> String {
    let q = queue_name(&r.queue);
    match r.status {
        Status::InMatch => {
            let map = content(cx).map(&r.map).and_then(|m| m["displayName"].as_str().map(String::from)).unwrap_or_else(|| "Match".into());
            match r.score { Some((a, e)) => format!("{map} · {q} · {a} – {e}"), None => format!("{map} · {q}") }
        }
        Status::Queue | Status::AgentSelect => format!("{} · {q}", r.status.title()),
        s => s.title().into(),
    }
}

/// Remind toggle, with the time left while a watch runs.
fn remind_button(r: &Row, cx: &App) -> Button {
    let watch = reminders::watch_of(cx, &r.puuid).map(|w| w.left_ms(ui::now_ms()));
    let (id, nm) = (r.puuid.clone(), r.name.clone());
    let b = Button::new(SharedString::from(format!("rem-{id}"))).small()
        .label(match watch { Some(ms) => format!("Reminding · {}h {}m", ms / 3_600_000, ms / 60_000 % 60), None => "Remind me".into() })
        .on_click(move |_, _, cx| reminders::toggle(cx, &id, &nm));
    if watch.is_some() { b.primary() } else { b.ghost() }
}

/// Left pane: every friend matching the search, grouped by status, each group headed by its count.
fn list_pane(all: &[Row], q: &str, cx: &mut App) -> Div {
    let p = pal(cx);
    let shown: Vec<&Row> = all.iter().filter(|r| q.is_empty() || format!("{}#{}", r.name, r.tag).to_lowercase().contains(q)).collect();
    let order = [Status::InMatch, Status::Queue, Status::AgentSelect, Status::Menus, Status::Offline];
    let mut col = v_flex().px(px(8.)).pb(px(8.));
    for st in order {
        let rows: Vec<&Row> = shown.iter().copied().filter(|r| r.status == st).collect();
        if rows.is_empty() { continue }
        let color = status_color(st, &p);
        col = col.child(h_flex().justify_between().px(px(8.)).pt(px(14.)).pb(px(6.)).text_size(px(12.)).text_color(p.muted)
                .child(st.title()).child(div().font_family(ui::MONO).child(rows.len().to_string())))
            .children(rows.into_iter().map(|r| {
                let line = status_text(r, cx);
                h_flex().gap(px(12.)).items_center().px(px(8.)).py(px(8.)).rounded(px(8.)).hover(|s| s.bg(p.surface2.opacity(0.5)))
                    .when(st == Status::Offline, |d| d.opacity(0.7))
                    .child(avatar(&r.name, color, cx))
                    .child(v_flex().flex_1().min_w_0().gap(px(1.))
                        .child(h_flex().gap_1().items_baseline().min_w_0()
                            .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).text_color(p.text).truncate().child(r.name.clone()))
                            .child(div().flex_none().text_size(px(12.)).text_color(p.muted).child(format!("#{}", r.tag))))
                        .child(div().text_size(px(12.)).text_color(p.muted).truncate().child(line)))
                    // Online friends have the button on their card in the right pane.
                    .when(st == Status::Offline, |d| d.child(remind_button(r, cx)))
            }));
    }
    if shown.is_empty() {
        col = col.child(div().px(px(8.)).py(px(18.)).child(ui::muted(if all.is_empty() { "No friends yet." } else { "No friend matches that search." }, cx)));
    }
    col
}

/// Right pane: friends playing now, two cards per row with their player card, join / invite / remind.
fn playing(all: &[Row], cx: &mut App) -> Div {
    let p = pal(cx);
    let mine = my_presence(cx).map(|m| m.party_id).unwrap_or_default();
    let on: Vec<&Row> = all.iter().filter(|r| r.status != Status::Offline).collect();
    let head = h_flex().gap_2().items_center()
        .child(ui::dot(p.win))
        .child(div().font_weight(FontWeight::BOLD).text_size(px(16.)).text_color(p.text).child("Playing now"))
        .child(div().font_family(ui::MONO).text_size(px(12.)).text_color(p.muted).child(on.len().to_string()));
    let cards: Vec<AnyElement> = on.into_iter().map(|r| {
        let color = status_color(r.status, &p);
        let id = r.puuid.clone();
        let can_join = !r.party.is_empty() && r.party != mine;
        let can_invite = !mine.is_empty() && r.party != mine;
        let a = api(cx);
        let (join_party, inv) = (r.party.clone(), (mine.clone(), r.name.clone(), r.tag.clone()));
        let (a1, a2) = (a.clone(), a);
        let jn = r.name.clone();
        let art = (!r.card.is_empty()).then(|| format!("https://media.valorant-api.com/playercards/{}/smallart.png", r.card));
        let line = status_text(r, cx);
        h_flex().w(relative(0.5)).p(px(6.)).child(
            h_flex().w_full().h(px(92.)).rounded(px(10.)).overflow_hidden().bg(p.surface).border_1().border_color(p.line)
                .child(div().size(px(92.)).flex_none().bg(p.surface2).children(art.map(|u| ui::net_img_cover(&u, cx))))
                .child(v_flex().flex_1().min_w_0().px(px(14.)).gap(px(4.))
                    .child(h_flex().gap_1().items_baseline().min_w_0()
                        .child(div().font_weight(FontWeight::BOLD).text_size(px(15.)).text_color(p.text).truncate().child(r.name.clone()))
                        .child(div().flex_none().text_size(px(12.)).text_color(p.muted).child(format!("#{}", r.tag))))
                    .child(h_flex().gap_1p5().items_center().min_w_0().child(ui::dot(color))
                        .child(div().text_size(px(12.)).text_color(p.muted).truncate().child(line)))
                    .child(h_flex().gap_1().pt_1()
                        .when(can_join, |d| d.child(Button::new(SharedString::from(format!("join-{id}"))).small().ghost().label("Join").on_click(move |_, w, cx| {
                            let (a, pid, n) = (a1.clone(), join_party.clone(), jn.clone());
                            crate::friends::act_app(w, cx, async move { a.party_request_join(pid).await }, format!("Asked to join {n}"));
                        })))
                        .when(can_invite, |d| d.child(Button::new(SharedString::from(format!("inv-{id}"))).small().ghost().label("Invite").on_click(move |_, w, cx| {
                            let (a, (pid, n, t)) = (a2.clone(), inv.clone());
                            let msg = format!("Invited {n}");
                            crate::friends::act_app(w, cx, async move { a.invite_to_party(pid, n, t).await }, msg);
                        })))
                        .child(remind_button(r, cx)))))
            .into_any_element()
    }).collect();
    let empty = cards.is_empty();
    ui::card(cx).p(px(16.)).gap(px(6.))
        .child(div().px(px(6.)).pt_1().child(head))
        .when(empty, |d| d.child(div().px(px(6.)).py(px(12.)).child(ui::muted("Nobody is playing right now.", cx))))
        .child(h_flex().flex_wrap().children(cards))
}

/// `act` for places without a view (row buttons): toast with the result.
pub(crate) fn act_app(window: &mut Window, cx: &mut App, fut: impl Future<Output = R> + Send + 'static, ok: impl Into<SharedString>) {
    let ok = ok.into();
    let h = rt::rt().spawn(fut);
    window.spawn(cx, async move |cx| {
        let r = h.await.unwrap_or_else(|e| Err(e.to_string()));
        cx.update(|window, cx| ui::toast(window, cx, match r { Ok(_) => ok, Err(e) => e.into() })).ok();
    }).detach();
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(cx: &mut App) { reminders::init(cx); }

#[cfg(test)]
mod tests {
    use super::{Extra, Status, extra, rows, split_riot_id, status};
    use base64::Engine;
    use serde_json::{Value, json};

    fn enc(v: Value) -> Value { json!({ "product": "valorant", "puuid": "p", "private": base64::engine::general_purpose::STANDARD.encode(v.to_string()) }) }

    #[test]
    fn reads_score_and_party_state_in_both_layouts() {
        let old = enc(json!({ "sessionLoopState": "INGAME", "partyOwnerMatchScoreAllyTeam": 7, "partyOwnerMatchScoreEnemyTeam": 5, "partyState": "DEFAULT" }));
        assert_eq!(extra(&old), Extra { party_state: "DEFAULT".into(), score: Some((7, 5)), card: String::new() });
        let new = enc(json!({ "partyPresenceData": { "partyOwnerMatchScoreAllyTeam": 1, "partyOwnerMatchScoreEnemyTeam": 0, "partyState": "MATCHMAKING" } }));
        assert_eq!(extra(&new), Extra { party_state: "MATCHMAKING".into(), score: Some((1, 0)), card: String::new() });
        let carded = enc(json!({ "playerPresenceData": { "playerCardId": "c1" } }));
        assert_eq!(extra(&carded).card, "c1");
        assert_eq!(extra(&json!({})), Extra::default());
    }

    #[test]
    fn groups_by_status() {
        assert_eq!(status(None, ""), Status::Offline);
        assert_eq!(status(Some("INGAME"), "MATCHMAKING"), Status::InMatch);
        assert_eq!(status(Some("PREGAME"), ""), Status::AgentSelect);
        assert_eq!(status(Some("MENUS"), "MATCHMAKING"), Status::Queue);
        assert_eq!(status(Some("MENUS"), "DEFAULT"), Status::Menus);
        let f = json!({ "friends": [{ "puuid": "p", "game_name": "Zed", "game_tag": "1" }, { "puuid": "q", "game_name": "amy", "game_tag": "2" }],
            "presences": [enc(json!({ "sessionLoopState": "PREGAME" })), { "product": "league_of_legends", "puuid": "q" }] });
        let r = rows(&f);
        assert_eq!((r[0].name.as_str(), r[0].status), ("amy", Status::Offline));
        assert_eq!((r[1].name.as_str(), r[1].status), ("Zed", Status::AgentSelect));
    }

    #[test]
    fn riot_ids() {
        assert_eq!(split_riot_id(" Some One #EUW "), Some(("Some One".into(), "EUW".into())));
        assert_eq!(split_riot_id("nohash"), None);
        assert_eq!(split_riot_id("#tag"), None);
    }
}
