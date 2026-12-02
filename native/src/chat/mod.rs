//! Chat: conversations, message history and a send box. `init` also runs the new-message alert
//! (Settings → chat alerts): a Windows notification while KRYPTIX is not the focused window.
use crate::{
    background::{api, shared},
    content::content,
    rt::{Remote, every, load, load_app},
    store::settings,
    theme::pal,
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{button::{Button, ButtonVariants}, h_flex, input::{Input, InputEvent, InputState}, v_flex};
use serde_json::Value;
use std::{collections::HashMap, time::Duration};

/// Friend pid ("puuid@region…") and puuid → game name.
fn friend_names(cx: &App) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for f in shared(cx).friends.ready().and_then(|f| f["friends"].as_array()).into_iter().flatten() {
        let Some(n) = f["game_name"].as_str() else { continue };
        for k in ["pid", "puuid"] { if let Some(id) = f[k].as_str() { m.insert(id.to_string(), n.to_string()); } }
    }
    m
}

fn is_game_chat(cid: &str) -> bool { cid.contains("ares-pregame") || cid.contains("ares-coregame") }

/// Readable name: the friend for direct messages, the room for group chats.
fn conversation_name(c: &Value, friends: &HashMap<String, String>) -> String {
    let cid = c["cid"].as_str().unwrap_or("");
    if c["type"] == "chat" {
        return friends.get(cid).or_else(|| friends.get(cid.split('@').next().unwrap_or(""))).cloned()
            .or_else(|| c["game_name"].as_str().filter(|s| !s.is_empty()).map(String::from))
            .unwrap_or_else(|| "Direct message".into());
    }
    if cid.contains("ares-parties") { "Party".into() }
    else if cid.contains("ares-pregame") { "Agent select".into() }
    else if cid.contains("ares-coregame") { if cid.contains("team") { "Team".into() } else { "Match".into() } }
    else { "Group chat".into() }
}

/// Who wrote a message. In match chats a player with "hide my name" is shown by agent, never by name;
/// without live match data to prove a name is public, it is not shown.
fn sender(m: &Value, me: &str, cid: &str, friends: &HashMap<String, String>, live: Option<&Value>, agent_name: impl Fn(&str) -> Option<String>) -> String {
    let id = m["puuid"].as_str().unwrap_or("");
    if id == me { return "You".into() }
    if let Some(n) = friends.get(id) { return n.clone() }
    let name = m["game_name"].as_str().unwrap_or("").to_string();
    if !is_game_chat(cid) { return if name.is_empty() { "Player".into() } else { name } }
    let player = live.and_then(|l| l["players"].as_array()).and_then(|ps| ps.iter().find(|p| p["Subject"] == id));
    match player {
        Some(p) if p["PlayerIdentity"]["Incognito"] != true && !name.is_empty() => name,
        Some(p) => p["CharacterID"].as_str().and_then(agent_name).unwrap_or_else(|| "Hidden player".into()),
        None => "Player".into(),
    }
}

fn clock(ms: i64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_millis_opt(ms).single().map(|t| t.format("%H:%M").to_string()).unwrap_or_default()
}

fn time_of(m: &Value) -> i64 { m["time"].as_str().and_then(|t| t.parse().ok()).or(m["time"].as_i64()).unwrap_or(0) }

pub fn view(arg: Option<String>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Write a message"));
        let sub = cx.subscribe_in(&input, window, |this: &mut Chat, _, e: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = e { this.send(window, cx); }
        });
        let mut c = Chat { convs: Remote::Loading, cid: None, msgs: Remote::Loading, live: None, input, scroll: ScrollHandle::new(), seen: 0,
            _sub: sub, _ticks: vec![], _convs: None, _msgs: None, _live: None };
        c._ticks.push(every(cx, Duration::from_secs(8), |this: &mut Chat, cx| this.reload_convs(cx)));
        c._ticks.push(every(cx, Duration::from_secs(3), |this: &mut Chat, cx| this.reload_msgs(cx)));
        if let Some(cid) = arg { c.open(cid, cx); }
        c
    }).into()
}

pub struct Chat {
    convs: Remote<Value>,
    cid: Option<String>,
    msgs: Remote<Value>,
    /// Live match, for match chats (to keep hidden names hidden).
    live: Option<Value>,
    input: Entity<InputState>,
    scroll: ScrollHandle,
    /// Message count last scrolled to.
    seen: usize,
    _sub: Subscription,
    _ticks: Vec<Task<()>>,
    _convs: Option<Task<()>>,
    _msgs: Option<Task<()>>,
    _live: Option<Task<()>>,
}

impl Chat {
    fn reload_convs(&mut self, cx: &mut Context<Self>) {
        let a = api(cx);
        self._convs = Some(load(cx, async move { a.chat_conversations().await }, |this, r, _| this.convs.set(r)));
    }

    fn reload_msgs(&mut self, cx: &mut Context<Self>) {
        let Some(cid) = self.cid.clone() else { return };
        let a = api(cx);
        self._msgs = Some(load(cx, { let cid = cid.clone(); async move { a.chat_history(cid).await } }, move |this, r, _| {
            if this.cid.as_deref() == Some(cid.as_str()) { this.msgs.set(r); }
        }));
    }

    fn open(&mut self, cid: String, cx: &mut Context<Self>) {
        let game = is_game_chat(&cid);
        self.cid = Some(cid);
        self.msgs = Remote::Loading;
        self.seen = 0;
        self.live = None;
        self.reload_msgs(cx);
        if game {
            let a = api(cx);
            self._live = Some(load(cx, async move { a.live_match().await }, |this, r, _| this.live = r.ok()));
        }
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cid) = self.cid.clone() else { return };
        let text = self.input.read(cx).value().trim().to_string();
        if text.is_empty() { return }
        self.input.update(cx, |s, cx| s.set_value("", window, cx));
        let a = api(cx);
        let msg = text.clone();
        let h = crate::rt::rt().spawn(async move { a.send_message(cid, msg, None).await });
        cx.spawn_in(window, async move |this, cx| {
            let r = h.await.unwrap_or_else(|e| Err(e.to_string()));
            this.update_in(cx, |this, window, cx| match r {
                Ok(_) => this.reload_msgs(cx),
                Err(e) => {
                    this.input.update(cx, |s, cx| s.set_value(text, window, cx));
                    ui::toast(window, cx, e);
                }
            }).ok();
        }).detach();
    }
}

impl Render for Chat {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let friends = friend_names(cx);
        let mut list: Vec<Value> = self.convs.ready().and_then(|c| c["conversations"].as_array().cloned()).unwrap_or_default();
        list.sort_by_key(|c| std::cmp::Reverse(c["unread_count"].as_i64().unwrap_or(0) > 0));
        let title = self.cid.as_ref().and_then(|cid| list.iter().find(|c| c["cid"] == cid.as_str())).map(|c| conversation_name(c, &friends));

        let sel = self.cid.clone();
        let side = match &self.convs {
            Remote::Loading => ui::muted("Loading…", cx).into_any_element(),
            Remote::Failed(e) => ui::muted(e.clone(), cx).into_any_element(),
            Remote::Ready(_) if list.is_empty() => ui::muted("No conversations yet.", cx).into_any_element(),
            Remote::Ready(_) =>
            v_flex().gap(px(2.)).children(list.iter().enumerate().map(|(i, c)| {
                let cid = c["cid"].as_str().unwrap_or("").to_string();
                let unread = c["unread_count"].as_i64().unwrap_or(0);
                let active = sel.as_deref() == Some(cid.as_str());
                let name = conversation_name(c, &friends);
                let kind = if c["type"] == "chat" { "Direct message" } else { "Group" };
                h_flex().id(("conv", i)).gap(px(12.)).items_center().px(px(8.)).py(px(8.)).rounded(px(8.)).cursor_pointer()
                    .when(active, |d| d.bg(p.surface2))
                    .when(!active, |d| d.hover(|s| s.bg(p.surface2.opacity(0.5))))
                    .on_click(cx.listener(move |this, _, _, cx| this.open(cid.clone(), cx)))
                    .child(initial(&name, active, cx))
                    .child(v_flex().flex_1().min_w_0().gap(px(1.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).text_color(p.text).truncate().child(name))
                        .child(div().text_size(px(12.)).text_color(p.muted).child(kind)))
                    .when(unread > 0, |d| d.child(div().px(px(7.)).py(px(1.)).rounded_full().bg(p.accent).text_color(p.accent_ink)
                        .font_weight(FontWeight::BOLD).text_size(px(11.)).child(unread.to_string())))
            })).into_any_element(),
        };

        let main = match (&self.cid, title) {
            (None, _) => ui::card(cx).flex_1().h_full().items_center().justify_center().gap(px(10.))
                .child(svg().path("icons/k-chat.svg").size(px(24.)).text_color(p.faint))
                .child(ui::title("Pick a conversation", px(20.)).text_color(p.text))
                .child(ui::muted("Read and reply to friends, your party and match chat.", cx)).into_any_element(),
            (Some(cid), title) => {
                let cid = cid.clone();
                let me = shared(cx).overview.ready().and_then(|o| o["puuid"].as_str()).unwrap_or("").to_string();
                let mut msgs: Vec<Value> = self.msgs.ready().and_then(|m| m["messages"].as_array().cloned()).unwrap_or_default();
                msgs.sort_by_key(time_of);
                if msgs.len() != self.seen { self.seen = msgs.len(); self.scroll.scroll_to_bottom(); }
                let live = self.live.clone();
                let c = content(cx);
                let agent_name = |a: &str| c.agent(a).and_then(|a| a["displayName"].as_str().map(String::from));
                let history = match &self.msgs {
                    Remote::Ready(_) => v_flex().gap_1().children(msgs.iter().enumerate().map(|(i, m)| {
                        let prev = i.checked_sub(1).map(|j| &msgs[j]);
                        // Messages from the same person within 5 minutes form one group.
                        let first = prev.is_none_or(|q| q["puuid"] != m["puuid"] || time_of(m) - time_of(q) > 300_000);
                        let mine = m["puuid"] == me.as_str();
                        // Rounded bubble, yours on the right with a red tint. Consecutive lines of a group share one look.
                        v_flex().max_w(relative(0.75)).px(px(12.)).py(px(7.)).rounded(px(10.)).border_1()
                            .when(mine, |d| d.self_end().border_color(p.accent.opacity(0.3)).bg(p.accent.opacity(0.12)))
                            .when(!mine, |d| d.self_start().border_color(p.line).bg(p.surface2))
                            .when(first, |d| d.mt_2().child(h_flex().gap_2().items_baseline().pb(px(2.))
                                .child(div().text_size(px(12.)).font_weight(FontWeight::BOLD).text_color(if mine { p.accent } else { p.text })
                                    .child(sender(m, &me, &cid, &friends, live.as_ref(), agent_name)))
                                .child(div().font_family(ui::MONO).text_size(px(11.)).text_color(p.faint).child(clock(time_of(m))))))
                            .child(div().text_size(px(14.)).text_color(p.text).child(m["body"].as_str().unwrap_or("").to_string()))
                    })).into_any_element(),
                    Remote::Loading => ui::muted("Loading…", cx).into_any_element(),
                    Remote::Failed(e) => ui::muted(e.clone(), cx).into_any_element(),
                };
                let name = title.unwrap_or_else(|| "Conversation".into());
                let kind = if is_game_chat(&cid) { "Match chat · players who hide their name show as their agent" } else { "Conversation" };
                ui::card(cx).flex_1().h_full().p_0().gap_0()
                    .child(h_flex().gap(px(12.)).items_center().px(px(20.)).py(px(14.))
                        .child(initial(&name, true, cx))
                        .child(v_flex().gap(px(1.))
                            .child(ui::title(name, px(18.)).text_color(p.text))
                            .child(div().text_size(px(12.)).text_color(p.muted).child(kind))))
                    .child(ui::rule(cx))
                    .child(div().id("chat-history").flex_1().min_h_0().px(px(20.)).py(px(12.)).overflow_y_scroll().track_scroll(&self.scroll).child(history))
                    .child(ui::rule(cx))
                    .child(h_flex().gap_2().px(px(16.)).py(px(12.))
                        .child(div().flex_1().child(Input::new(&self.input)))
                        .child(Button::new("send").primary().label("Send").on_click(cx.listener(|this, _, w, cx| this.send(w, cx)))))
                    .into_any_element()
            }
        };

        let count = list.len();
        ui::page_col("Chat", Some("Messages from the Riot Client, read and sent from here.".into()), None, cx).size_full()
            .child(h_flex().flex_1().min_h_0().gap(px(16.)).items_start()
                .child(ui::card(cx).w(px(360.)).h_full().p_0().gap_0()
                    .child(h_flex().justify_between().px(px(16.)).py(px(14.)).text_size(px(12.)).text_color(p.muted)
                        .child(div().font_weight(FontWeight::BOLD).text_size(px(15.)).text_color(p.text).child("Conversations"))
                        .child(div().font_family(ui::MONO).child(count.to_string())))
                    .child(ui::rule(cx))
                    .child(div().id("convs").flex_1().min_h_0().p(px(8.)).overflow_y_scroll().child(side)))
                .child(div().flex_1().h_full().flex().child(main)))
    }
}

/// Round initial for a conversation; red ring when it is the open one.
fn initial(name: &str, on: bool, cx: &App) -> Div {
    let p = pal(cx);
    div().size(px(36.)).flex_none().rounded_full().bg(p.bg2).border_1().border_color(if on { p.accent } else { p.line2 })
        .flex().items_center().justify_center().font_weight(FontWeight::BOLD).text_size(px(14.)).text_color(p.text)
        .child(name.chars().next().unwrap_or('?').to_uppercase().to_string())
}

/// Unread count per conversation from the last alert poll; `None` until the first one.
#[derive(Default)]
struct Unread(Option<HashMap<String, i64>>);
impl Global for Unread {}

/// Direct-message conversations whose unread count went up.
fn new_messages(prev: &HashMap<String, i64>, list: &[Value]) -> Vec<usize> {
    list.iter().enumerate().filter(|(_, c)| c["type"] == "chat").filter(|(_, c)| {
        let n = c["unread_count"].as_i64().unwrap_or(0);
        n > c["cid"].as_str().and_then(|id| prev.get(id)).copied().unwrap_or(0)
    }).map(|(i, _)| i).collect()
}

fn check_messages(cx: &mut App) {
    if !settings(cx).chat_notify || shared(cx).overview.ready().is_none() { cx.set_global(Unread(None)); return }
    let a = api(cx);
    load_app(cx, async move { a.chat_conversations().await }, |r, cx| {
        let Ok(v) = r else { return };
        let list = v["conversations"].as_array().cloned().unwrap_or_default();
        let now: HashMap<String, i64> = list.iter().filter_map(|c| Some((c["cid"].as_str()?.to_string(), c["unread_count"].as_i64().unwrap_or(0)))).collect();
        let Some(prev) = cx.default_global::<Unread>().0.replace(now) else { return };
        // While KRYPTIX is focused the Chat page and its unread badges are enough.
        if cx.active_window().is_some() { return }
        let friends = friend_names(cx);
        for i in new_messages(&prev, &list) {
            ui::system_notify(cx, "KRYPTIX", format!("New message from {}", conversation_name(&list[i], &friends)));
        }
    }).detach();
}

/// App-start hook: polls conversations every 10 s for the new-message alert.
pub fn init(cx: &mut App) {
    cx.spawn(async move |cx| loop {
        cx.background_executor().timer(Duration::from_secs(10)).await;
        cx.update(check_messages);
    }).detach();
}

#[cfg(test)]
mod tests {
    use super::{conversation_name, new_messages, sender};
    use serde_json::json;
    use std::collections::HashMap;

    #[test]
    fn names_conversations() {
        let f: HashMap<String, String> = [("abc".to_string(), "Ann".to_string())].into();
        let name = |t: &str, cid: &str, g: &str| conversation_name(&json!({ "type": t, "cid": cid, "game_name": g }), &f);
        assert_eq!(name("chat", "abc@eu1.pvp.net", ""), "Ann");
        assert_eq!(name("chat", "zzz@eu1.pvp.net", "Zed"), "Zed");
        assert_eq!(name("groupchat", "x@ares-parties.eu1", ""), "Party");
        assert_eq!(name("groupchat", "x-team@ares-coregame.eu1", ""), "Team");
    }

    #[test]
    fn hidden_players_stay_hidden_in_match_chat() {
        let f = HashMap::new();
        let agent = |_: &str| Some("Jett".to_string());
        let hidden = json!({ "Subject": "h", "CharacterID": "j", "PlayerIdentity": { "Incognito": true } });
        let shown = json!({ "Subject": "v", "PlayerIdentity": { "Incognito": false } });
        let live = json!({ "players": [hidden, shown] });
        let msg = |id: &str| json!({ "puuid": id, "game_name": "RealName" });
        let cid = "x-team@ares-coregame.eu1";
        assert_eq!(sender(&msg("h"), "me", cid, &f, Some(&live), agent), "Jett");
        assert_eq!(sender(&msg("v"), "me", cid, &f, Some(&live), agent), "RealName");
        assert_eq!(sender(&msg("h"), "me", cid, &f, None, agent), "Player");
        assert_eq!(sender(&msg("me"), "me", cid, &f, None, agent), "You");
    }

    #[test]
    fn only_new_direct_messages_alert() {
        let prev: HashMap<String, i64> = [("a".to_string(), 1), ("b".to_string(), 0)].into();
        let list = [json!({ "cid": "a", "type": "chat", "unread_count": 1 }), json!({ "cid": "b", "type": "chat", "unread_count": 2 }),
            json!({ "cid": "c", "type": "groupchat", "unread_count": 5 }), json!({ "cid": "d", "type": "chat", "unread_count": 1 })];
        assert_eq!(new_messages(&prev, &list), vec![1, 3]);
    }
}
