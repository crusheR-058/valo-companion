//! Match history: your matches with a queue filter and "load more" paging; a match opens into a breakdown
//! (scoreboard, rounds, fights, timeline, economy). `view(Some(match_id))` opens that match directly.
pub mod analysis;
mod detail;

pub use detail::date;

use crate::{
    background::api,
    content::{Content, content},
    games::{self, Game},
    rt::{Remote, load},
    theme::pal,
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, button::Button, h_flex, v_flex};

const QUEUES: [(&str, Option<&str>); 5] = [
    ("All", None), ("Competitive", Some("competitive")), ("Unrated", Some("unrated")), ("Swiftplay", Some("swiftplay")), ("Deathmatch", Some("deathmatch")),
];
const PAGE: u32 = 10;

pub fn view(arg: Option<String>, _window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut h = History { queue: 0, games: Remote::Loading, next: 0, more: false, loading_more: false, more_err: None, open: None, _tasks: vec![], _open_task: None };
        h.reload(cx);
        if let Some(id) = arg { h.open_id(id, cx); }
        h
    }).into()
}

pub struct History {
    queue: usize,
    games: Remote<Vec<Game>>,
    /// History index of the next page.
    next: u32,
    more: bool,
    loading_more: bool,
    more_err: Option<String>,
    open: Option<Open>,
    _tasks: Vec<Task<()>>,
    _open_task: Option<Task<()>>,
}

/// The match being looked at.
pub struct Open {
    pub game: Remote<Game>,
    pub tab: usize,
    /// Selected round on the Timeline tab.
    pub round: usize,
}

impl History {
    fn queue_id(&self) -> Option<String> { QUEUES[self.queue].1.map(String::from) }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.games = Remote::Loading;
        self.next = PAGE;
        self.more_err = None;
        self.loading_more = false;
        let fut = games::recent(api(cx), None, 0, PAGE, self.queue_id());
        self._tasks = vec![load(cx, fut, |this, r, _| {
            this.more = r.as_ref().is_ok_and(|g| !g.is_empty());
            this.games.set(r);
        })];
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.loading_more { return; }
        self.loading_more = true;
        self.more_err = None;
        let fut = games::recent(api(cx), None, self.next, PAGE, self.queue_id());
        self.next += PAGE;
        self._tasks.push(load(cx, fut, |this, r, _| {
            this.loading_more = false;
            match r {
                Ok(more) => {
                    this.more = !more.is_empty();
                    if let Remote::Ready(g) = &mut this.games { g.extend(more); }
                }
                Err(e) => { this.next -= PAGE; this.more_err = Some(e); }
            }
        }));
    }

    fn open_id(&mut self, id: String, cx: &mut Context<Self>) {
        let a = api(cx);
        self.open = Some(Open { game: Remote::Loading, tab: 0, round: 0 });
        self._open_task = Some(load(cx, async move {
            let me = a.me().await?;
            let m = a.match_details(id).await?;
            games::game_of(m, &me).ok_or_else(|| "You did not play in this match.".to_string())
        }, |this, r, _| if let Some(o) = &mut this.open { o.game.set(r) }));
    }

    fn open_game(&mut self, g: Game) {
        self._open_task = None;
        self.open = Some(Open { game: Remote::Ready(g), tab: 0, round: 0 });
    }

    /// Callback for `ui::segmented` and friends that changes the open match's view state.
    fn on_open(cx: &Context<Self>, f: impl Fn(&mut Open, usize) + 'static) -> impl Fn(usize, &mut Window, &mut App) + 'static {
        let this = cx.entity().downgrade();
        move |i, _, cx| { this.update(cx, |v, cx| { if let Some(o) = &mut v.open { f(o, i); } cx.notify(); }).ok(); }
    }
}

impl Render for History {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(o) = &self.open {
            let back = Button::new("back").label("← All matches").small().on_click(cx.listener(|this, _, _, cx| { this.open = None; this._open_task = None; cx.notify(); }));
            let (tab, round) = (o.tab, o.round);
            let on_tab = Self::on_open(cx, |o, i| o.tab = i);
            let on_round = Self::on_open(cx, |o, i| o.round = i);
            let body = ui::remote(&o.game, |_, _| {}, cx, move |g, cx| detail::render(g, tab, round, on_tab, on_round, cx));
            return ui::scroll("history-detail", ui::page_col("Match", None, Some(back.into_any_element()), cx).child(body)).into_any_element();
        }

        let this = cx.entity().downgrade();
        let filter = ui::segmented("queue", &QUEUES.map(|q| q.0), self.queue, move |i, _, cx| {
            this.update(cx, |v, cx| { if v.queue != i { v.queue = i; v.reload(cx); } cx.notify(); }).ok();
        });
        let entity = cx.entity().downgrade();
        let list = ui::remote(&self.games, |_, _| {}, cx, move |g, cx| {
            if g.is_empty() { return ui::muted("No matches in this mode yet.", cx).into_any_element(); }
            v_flex().gap_2().children(g.iter().enumerate().map(|(i, g)| {
                let (e, game) = (entity.clone(), g.clone());
                row(g, i, cx).on_click(move |_, _, cx| { e.update(cx, |v, cx| { v.open_game(game.clone()); cx.notify(); }).ok(); })
            })).into_any_element()
        });
        let more = (self.more && self.games.ready().is_some()).then(|| {
            h_flex().justify_center().child(Button::new("more").label(if self.loading_more { "Loading…" } else { "Load more" }).small()
                .on_click(cx.listener(|this, _, _, cx| { this.load_more(cx); cx.notify(); })))
        });
        ui::scroll("history", ui::page_col("Match history", Some("Open a match for the scoreboard, rounds, fights, timeline and economy.".into()), Some(filter.into_any_element()), cx)
            .child(list)
            .children(more)
            .children(self.more_err.clone().map(|e| ui::muted(format!("Couldn't load more: {e}"), cx))))
            .into_any_element()
    }
}

/// One clickable match line: agent, result, map and mode, rank, K/D/A, score, when.
fn row(g: &Game, i: usize, cx: &mut App) -> Stateful<Div> {
    let p = pal(cx);
    let map = map_name(&content(cx), g.map_id());
    h_flex().id(("match", i)).gap_3().items_center().px_3().py_2().rounded(px(10.)).bg(p.surface).border_1().border_color(p.line)
        .border_l_2().border_color(if g.won { p.win } else { p.loss })
        .cursor_pointer().hover(|s| s.bg(p.surface2))
        .child(ui::agent_icon(g.agent(), px(36.), cx))
        .child(v_flex().flex_1()
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(if g.won { p.win } else { p.loss }).child(if g.won { "Victory" } else { "Defeat" }))
            .child(ui::muted(format!("{map} · {}", analysis::queue_label(g.queue())), cx)))
        .child(ui::rank_chip(g.p["competitiveTier"].as_i64().unwrap_or(0), None, cx))
        .child(div().w(px(110.)).text_right().child(format!("{} / {} / {}", g.kills(), g.deaths(), g.assists())))
        .child(div().w(px(70.)).text_right().child(format!("{:.0} ACS", g.acs())))
        .child(div().w(px(70.)).text_right().font_weight(FontWeight::SEMIBOLD).child(g.score()))
        .child(div().w(px(70.)).text_right().text_sm().text_color(p.muted).child(ui::ago(g.started_ms())))
}

pub fn map_name(c: &Content, id: &str) -> String {
    c.map(id).and_then(|m| m["displayName"].as_str().map(String::from)).unwrap_or("Unknown map".into())
}

pub fn agent_name(c: &Content, id: &str) -> String {
    c.agent(id).and_then(|a| a["displayName"].as_str().map(String::from)).unwrap_or("Unknown agent".into())
}

/// What finished a kill: weapon name, the killer agent's ability, the spike…
pub fn weapon_name(c: &Content, killer_agent: &str, kind: &str, item: &str) -> String {
    match kind {
        "Weapon" => c.weapons.get(item).and_then(|w| w["displayName"].as_str().map(String::from)).unwrap_or("Weapon".into()),
        "Ability" => c.agent(killer_agent).and_then(|a| a["abilities"].as_array()?.iter().find(|ab| ab["slot"] == item)?["displayName"].as_str().map(String::from))
            .unwrap_or(if item == "Ultimate" { "Ultimate".into() } else { "Ability".into() }),
        "Bomb" => "Spike".into(),
        "Melee" => "Melee".into(),
        "Fall" => "Fall".into(),
        "" => "—".into(),
        other => other.to_string(),
    }
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}
