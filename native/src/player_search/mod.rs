//! Players: find someone by Name#TAG (or part of a name among your recent matches), then their rank,
//! peak, recent matches, your private memo, and optional HenrikDev career stats.
mod henrik;

use crate::{
    api::{rank_of, urlencode},
    background::api,
    content::content,
    games::{self, Game},
    pages::{PageId, navigate},
    rt::{Remote, load},
    store::{notes, settings, update_notes},
    theme::pal,
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, button::{Button, ButtonVariants}, h_flex, input::{Input, InputEvent, InputState, Textarea, TextareaState}, v_flex};
use serde_json::Value;

pub fn view(arg: Option<String>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Players::new(arg, window, cx)).into()
}

enum Found { One(String), Many(Vec<Value>), Nobody }

pub struct Players {
    input: Entity<InputState>,
    memo: Entity<TextareaState>,
    searching: Remote<()>,
    hits: Vec<Value>,
    puuid: Option<String>,
    profile: Remote<Value>,
    games: Remote<Vec<Game>>,
    stats: Option<Remote<henrik::Stats>>,
    /// Riot ID of the open profile; memos are keyed by it.
    riot_id: Option<String>,
    memo_pending: Option<String>,
    _tasks: Vec<Task<()>>,
    _subs: Vec<Subscription>,
}

/// "Name#TAG" → (name, tag) when both are present.
pub fn split_id(q: &str) -> Option<(String, String)> {
    let (n, t) = q.trim().split_once('#')?;
    let (n, t) = (n.trim(), t.trim());
    (!n.is_empty() && !t.is_empty()).then(|| (n.to_string(), t.to_string()))
}

/// The alias lookup answers with an object or a list, depending on the client version.
fn lookup_puuid(v: &Value) -> Option<String> {
    let one = if v.is_array() { &v[0] } else { v };
    one["puuid"].as_str().filter(|s| !s.is_empty()).map(String::from)
}

pub fn tracker_url(riot_id: &str) -> String { format!("https://tracker.gg/valorant/profile/riot/{}/overview", urlencode(riot_id)) }

impl Players {
    fn new(arg: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Name#TAG, or part of a name from your recent matches"));
        let memo = cx.new(|cx| TextareaState::new(window, cx).rows(3).placeholder("Private memo about this player…"));
        let _subs = vec![
            cx.subscribe(&input, |this: &mut Self, s, e: &InputEvent, cx| if let InputEvent::PressEnter { .. } = e {
                let q = s.read(cx).value().to_string();
                this.search(q, cx);
            }),
            cx.subscribe(&memo, |this: &mut Self, s, e: &InputEvent, cx| {
                let (InputEvent::Change, Some(id)) = (e, this.riot_id.clone()) else { return };
                let v = s.read(cx).value().to_string();
                if notes(cx).memos.get(&id).map(String::as_str).unwrap_or("") == v { return; }
                // An emptied memo is removed rather than kept as a blank entry.
                update_notes(cx, |n| { if v.trim().is_empty() { n.memos.remove(&id); } else { n.memos.insert(id, v); } });
            }),
        ];
        let mut p = Players {
            input, memo, searching: Remote::Ready(()), hits: vec![], puuid: None, profile: Remote::Loading, games: Remote::Loading,
            stats: None, riot_id: None, memo_pending: None, _tasks: vec![], _subs,
        };
        if let Some(q) = arg.filter(|q| !q.trim().is_empty()) {
            p.input.update(cx, |s, cx| s.set_value(q.clone(), window, cx));
            p.search(q, cx);
        }
        p
    }

    fn search(&mut self, q: String, cx: &mut Context<Self>) {
        let q = q.trim().to_string();
        if q.is_empty() { return; }
        self.hits.clear();
        self.puuid = None;
        self.searching = Remote::Loading;
        let a = api(cx);
        self._tasks = vec![load(cx, async move {
            if let Some((name, tag)) = split_id(&q) {
                if let Some(id) = a.search_player(name, tag).await.ok().as_ref().and_then(lookup_puuid) { return Ok(Found::One(id)); }
            }
            let found = a.deep_search(q).await?;
            let list = found.as_array().cloned().unwrap_or_default();
            Ok(match list.len() {
                0 => Found::Nobody,
                1 => Found::One(list[0]["puuid"].as_str().unwrap_or("").to_string()),
                _ => Found::Many(list),
            })
        }, |this, r, cx| match r {
            Ok(Found::One(id)) => { this.searching = Remote::Ready(()); this.open(id, cx); }
            Ok(Found::Many(list)) => { this.searching = Remote::Ready(()); this.hits = list; }
            Ok(Found::Nobody) => this.searching = Remote::Failed("Player not found, including in your last 10 matches.".into()),
            Err(e) => this.searching = Remote::Failed(e),
        })];
        cx.notify();
    }

    fn open(&mut self, puuid: String, cx: &mut Context<Self>) {
        self.hits.clear();
        self.puuid = Some(puuid.clone());
        self.profile = Remote::Loading;
        self.games = Remote::Loading;
        self.riot_id = None;
        let a = api(cx);
        let (a1, a2) = (a.clone(), a);
        let (p1, p2) = (puuid.clone(), puuid.clone());
        self._tasks.push(load(cx, async move { a1.player_profile(p1).await }, |this, r, cx| {
            if let Ok(v) = &r {
                let id = format!("{}#{}", v["name"]["GameName"].as_str().unwrap_or(""), v["name"]["TagLine"].as_str().unwrap_or(""));
                if id.len() > 1 { this.riot_id = Some(id); }
            }
            this.profile.set(r);
            this.load_memo(cx);
        }));
        self._tasks.push(load(cx, games::recent(a2, Some(p2), 0, 10, None), |this, r, _| this.games.set(r)));
        self.load_stats(puuid, cx);
        cx.notify();
    }

    fn load_stats(&mut self, puuid: String, cx: &mut Context<Self>) {
        let key = settings(cx).henrik_key.trim().to_string();
        if key.is_empty() { self.stats = None; return; }
        self.stats = Some(Remote::Loading);
        self._tasks.push(load(cx, henrik::fetch(key, puuid), |this, r, _| this.stats = Some(match r { Ok(s) => Remote::Ready(s), Err(e) => Remote::Failed(e) })));
    }

    /// Queues the open player's memo for the text box; `render` sets it (that needs the window).
    fn load_memo(&mut self, cx: &mut Context<Self>) {
        self.memo_pending = Some(self.riot_id.as_ref().and_then(|id| notes(cx).memos.get(id).cloned()).unwrap_or_default());
    }

    /// Their player card (wide art behind, tall art on the left), name, peak and level, and the rank dial.
    fn hero(&self, v: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let (tier, rr, peak) = rank_of(&v["mmr"]);
        let c = content(cx);
        let id = self.riot_id.clone().unwrap_or_default();
        // The card they had on in their latest match; HenrikDev's wide art when that is unknown.
        let card_id = self.games.ready().and_then(|g| g.first()).and_then(|g| g.p["playerCard"].as_str()).filter(|s| !s.is_empty()).map(String::from);
        let art = |kind: &str| card_id.as_ref().map(|c| format!("https://media.valorant-api.com/playercards/{c}/{kind}.png"));
        let wide = art("wideart").or_else(|| self.stats.as_ref().and_then(|s| s.ready()).map(|s| s.card.clone())).unwrap_or_default();
        let tall = art("largeart");
        let level = self.stats.as_ref().and_then(|s| s.ready()).map(|s| s.level).filter(|l| *l > 0);
        let (tracker, memo_page) = (tracker_url(&id), id.clone());
        let (name, tag) = id.split_once('#').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
        let h = px(240.);
        let body = h_flex().size_full().pr(px(28.)).gap(px(24.)).items_center()
            .child(div().w(h * 0.42).h_full().flex_none().bg(p.bg2).overflow_hidden().border_r_1().border_color(p.line2)
                .children(tall.map(|u| ui::net_img_cover(&u, cx))))
            .child(v_flex().flex_1().min_w_0().gap_1()
                .child(ui::label("Player", cx))
                .child(ui::title(name, px(60.)).text_color(p.text))
                .child(h_flex().gap_3().font_family(ui::LABEL).text_color(p.muted)
                    .child(format!("#{tag}"))
                    .child(format!("PEAK {}", c.tier_name(peak).to_uppercase()))
                    .children(level.map(|l| format!("LEVEL {l}"))))
                .child(h_flex().gap_2().mt_2()
                    .child(Button::new("tracker").label("Open on tracker.gg").small().on_click(move |_, _, cx| cx.open_url(&tracker)))
                    .child(Button::new("memos").label("All memos").small().ghost().on_click(move |_, _, cx| navigate(cx, PageId::Memos, Some(memo_page.clone()))))))
            .child(v_flex().items_center().gap_1().flex_none()
                .child(ui::dial(tier, rr, px(150.), cx))
                .child(ui::title(c.tier_name(tier), px(22.)).text_color(p.text))
                .child(div().font_family(ui::LABEL).text_size(px(12.)).text_color(p.accent).child(format!("{rr} RR"))));
        games::hero(h, Some(&wide), None, body, cx).into_any_element()
    }

    fn stats_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let Some(stats) = &self.stats else {
            return ui::card(cx)
                .child(games::section("Career statistics", cx))
                .child(ui::muted("Add a free HenrikDev API key in Settings to see this player's rank history, win rate, K/D, headshot rate and favourite agents.", cx))
                .child(h_flex().child(Button::new("to-settings").label("Open Settings").small().primary().on_click(|_, _, cx| navigate(cx, PageId::Settings, None))))
                .into_any_element();
        };
        let puuid = self.puuid.clone();
        let retry = cx.entity().downgrade();
        ui::remote(stats, move |_, cx| {
            if let (Some(id), Some(e)) = (puuid.clone(), retry.upgrade()) { e.update(cx, |this, cx| { this.load_stats(id, cx); cx.notify(); }); }
        }, cx, |s, cx| {
            let c = &s.career;
            let tile = |name: &str, value: String, sub: String, cx: &App| ui::card(cx).flex_1()
                .child(ui::label(name.to_string(), cx))
                .child(ui::title(value, px(36.)).text_color(pal(cx).text))
                .child(ui::muted(sub, cx));
            v_flex().gap_3()
                .child(h_flex().justify_between().items_end()
                    .child(games::section("Career statistics", cx))
                    .child(ui::muted(format!("HenrikDev · {}", s.region.to_uppercase()), cx)))
                .child(ui::card(cx).child(ui::label("Rank rating history", cx)).child(henrik::chart(&s.history, cx)))
                .when(c.matches > 0, |d| d.child(h_flex().gap_3()
                    .child(tile("Win rate", format!("{:.0}%", c.win_pct()), format!("{} of {} matches", c.wins, c.matches), cx))
                    .child(tile("K / D", format!("{:.2}", c.kd()), format!("{} / {} / {}", c.kills, c.deaths, c.assists), cx))
                    .child(tile("Headshot %", format!("{:.1}%", c.hs_pct()), format!("{} headshots", c.headshots), cx))
                    .child(tile("ADR · ACS", format!("{:.0} · {:.0}", c.adr(), c.acs()), format!("{} rounds", c.rounds), cx))))
                .when(!c.agents.is_empty(), |d| d.child(ui::card(cx)
                    .child(ui::label("Most played agents", cx))
                    .child(h_flex().gap_2().flex_wrap().children(c.agents.iter().take(6).map(|(name, n)| ui::pill(format!("{name} · {n}"), p.accent))))))
                .into_any_element()
        })
    }
}

impl Render for Players {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(t) = self.memo_pending.take() { self.memo.update(cx, |s, cx| s.set_value(t, window, cx)); }
        let p = pal(cx);
        let search = h_flex().gap_2()
            .child(div().flex_1().child(Input::new(&self.input)))
            .child(Button::new("search").label("Search").primary().on_click(cx.listener(|this, _, _, cx| {
                let q = this.input.read(cx).value().to_string();
                this.search(q, cx);
            })));
        let mut body = ui::page_col("Players", Some("Look up anyone by Riot ID. Players who hide their name in your matches stay hidden.".into()), None, cx).child(search);

        match &self.searching {
            Remote::Loading => body = body.child(ui::remote(&Remote::<()>::Loading, |_, _| {}, cx, |_, _| div().into_any_element())),
            Remote::Failed(e) => body = body.child(ui::card(cx).child(ui::muted(e.clone(), cx))),
            Remote::Ready(()) => {}
        }
        if !self.hits.is_empty() {
            body = body.child(ui::label("Found in your recent matches", cx)).child(v_flex().gap_1().children(self.hits.iter().enumerate().map(|(i, h)| {
                let id = h["puuid"].as_str().unwrap_or("").to_string();
                h_flex().id(("hit", i)).px_3().py_2().rounded(px(2.)).bg(p.surface).border_1().border_color(p.line).cursor_pointer()
                    .border_l(px(3.)).hover(|s| s.bg(p.surface2).border_color(p.accent))
                    .on_click(cx.listener(move |this, _, _, cx| this.open(id.clone(), cx)))
                    .child(format!("{}#{}", h["gameName"].as_str().unwrap_or(""), h["tagLine"].as_str().unwrap_or("")))
            })));
        }
        if self.puuid.is_some() {
            let hero = match &self.profile {
                Remote::Ready(v) => { let v = v.clone(); self.hero(&v, cx) }
                r => ui::remote(r, |_, _| {}, cx, |_, _| div().into_any_element()),
            };
            let memo = self.riot_id.as_ref().map(|id| ui::card(cx)
                .child(h_flex().justify_between().child(ui::label("Your memo", cx)).child(ui::muted(format!("Shown next to {id} in live matches"), cx)))
                .child(Textarea::new(&self.memo)));
            let stats = self.stats_view(cx);
            let recent = ui::remote(&self.games, |_, _| {}, cx, |g, cx| {
                if g.is_empty() { return ui::muted("No recent matches.", cx).into_any_element(); }
                v_flex().gap_2().children(g.iter().enumerate().map(|(i, g)| games::summary_row(g, i, cx))).into_any_element()
            });
            body = body.child(hero).children(memo).child(stats)
                .child(games::section("Recent matches", cx))
                .child(recent);
        }
        ui::scroll("players", body)
    }
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}

#[cfg(test)]
mod tests {
    use super::{lookup_puuid, split_id, tracker_url};
    use serde_json::json;
    #[test]
    fn ids_and_lookup() {
        assert_eq!(split_id(" Ten Z # 05 "), Some(("Ten Z".into(), "05".into())));
        assert_eq!(split_id("tenz"), None);
        assert_eq!(lookup_puuid(&json!([{ "puuid": "x" }])).as_deref(), Some("x"));
        assert_eq!(lookup_puuid(&json!({ "puuid": "y" })).as_deref(), Some("y"));
        assert_eq!(lookup_puuid(&json!([])), None);
        assert_eq!(tracker_url("A b#1"), "https://tracker.gg/valorant/profile/riot/A%20b%231/overview");
    }
}
