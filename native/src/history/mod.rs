//! Match history: your matches with a queue filter and "load more" paging; a match opens into a breakdown
//! (scoreboard, rounds, fights, timeline, economy). `view(Some(match_id))` opens that match directly.
pub mod analysis;
mod detail;

pub use detail::date;

use crate::{
    background::api,
    content::Content,
    games::{self, Game},
    rt::{Remote, load},
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, button::{Button, ButtonVariants}, h_flex, v_flex};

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
            return ui::scroll("history-detail", ui::page_head(Some("Match log"), "Match breakdown", None, Some(back.into_any_element()), cx).child(body)).into_any_element();
        }

        let this = cx.entity().downgrade();
        let filter = ui::segmented("queue", &QUEUES.map(|q| q.0), self.queue, move |i, _, cx| {
            this.update(cx, |v, cx| { if v.queue != i { v.queue = i; v.reload(cx); } cx.notify(); }).ok();
        });
        let refresh = Button::new("refresh").label("Refresh").small().ghost().on_click(cx.listener(|this, _, _, cx| { this.reload(cx); cx.notify(); }));
        let totals = self.games.ready().filter(|g| !g.is_empty()).map(|g| {
            let n = g.len();
            let wins = g.iter().filter(|g| g.won).count();
            let kd = g.iter().map(Game::kills).sum::<i64>() as f64 / g.iter().map(Game::deaths).sum::<i64>().max(1) as f64;
            let acs = g.iter().map(Game::acs).sum::<f64>() / n as f64;
            (n, wins, kd, acs)
        });
        let strip = match totals {
            Some((n, w, kd, acs)) => vec![format!("{n} MATCHES"), format!("{w}W · {}L", n - w), format!("K/D {kd:.2}"), format!("ACS {acs:.0}")],
            None => vec!["NO MATCHES LOADED".to_string()],
        };
        let toolbar = ui::card(cx).gap_3()
            .child(h_flex().gap_3().items_center().child(div().flex_1().child(filter)).child(refresh))
            .child(ui::rule(cx))
            .child(games::summary_strip(strip, cx));
        let kpis = totals.map(|(n, w, _, _)| ui::kpis(vec![(n.to_string().into(), "Matches in view".into()), (format!("{:.0}%", w as f64 * 100. / n as f64).into(), "Win rate".into())], cx));
        let entity = cx.entity().downgrade();
        let list = ui::remote(&self.games, |_, _| {}, cx, move |g, cx| {
            if g.is_empty() { return ui::muted("No matches in this mode yet.", cx).into_any_element(); }
            v_flex().gap(px(14.)).children(g.iter().enumerate().map(|(i, g)| {
                let (e, game) = (entity.clone(), g.clone());
                row(g, i, cx).on_click(move |_, _, cx| { e.update(cx, |v, cx| { v.open_game(game.clone()); cx.notify(); }).ok(); })
            })).into_any_element()
        });
        let more = (self.more && self.games.ready().is_some()).then(|| {
            h_flex().justify_center().child(Button::new("more").label(if self.loading_more { "Loading…" } else { "Load more" }).small()
                .on_click(cx.listener(|this, _, _, cx| { this.load_more(cx); cx.notify(); })))
        });
        let sub = Some("Open a match for the scoreboard, rounds, fights, timeline and economy.".into());
        ui::scroll("history", ui::page_head(Some("Match log"), "Match history", sub, kpis, cx)
            .child(toolbar)
            .child(list)
            .children(more)
            .children(self.more_err.clone().map(|e| ui::muted(format!("Couldn't load more: {e}"), cx))))
            .into_any_element()
    }
}

/// One clickable match line: agent, result, map and mode, rank, K/D/A, ACS, score, when.
fn row(g: &Game, i: usize, cx: &mut App) -> Stateful<Div> { games::match_row(g, i, true, cx) }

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
