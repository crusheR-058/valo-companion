//! Live match: agent select and the running match with ranks, peaks, win rates, form, skins and parties,
//! a career drawer per player, and everyone you played with recently.
//! The match is polled app-wide (see `init`) so the overlay and Discord share it with this page.
pub mod model;
pub mod recent;

use crate::{
    api::decode_presence,
    background::{api, my_presence, shared},
    content::{content, title_case},
    games::{self, Game},
    pages::{PageId, navigate},
    paths,
    rt::{Remote, load, load_app},
    store::settings,
    theme::pal,
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, button::{Button, ButtonVariants}, h_flex, v_flex};
use model::{Lobby, Phase, Player, Scout};
use recent::Seen;
use serde_json::Value;
use std::{collections::{HashMap, HashSet}, time::{Duration, Instant}};

// ---------- app-wide state ----------

/// The current lobby, shared by the Live page, the overlay and Discord.
#[derive(Default)]
pub struct LiveState {
    pub lobby: Lobby,
    /// A first answer arrived (idle or not).
    pub loaded: bool,
    pub error: Option<String>,
    fetched: Option<Instant>,
    busy: bool,
    pub scout: HashMap<String, Remote<Scout>>,
    pub blocked: HashSet<String>,
    blocked_for: String,
    pub recent: Vec<Seen>,
    page: Option<WeakEntity<LivePage>>,
    /// Set by the overlay while it is on screen, so the match keeps polling.
    pub overlay_open: bool,
}
impl Global for LiveState {}

pub fn state(cx: &App) -> &LiveState { cx.global::<LiveState>() }

/// Seconds left in agent select, counted down locally between polls.
pub fn phase_left(cx: &App) -> Option<f64> {
    let s = state(cx);
    Some((s.lobby.phase_left? - s.fetched?.elapsed().as_secs_f64()).max(0.))
}

/// Safe mode keeps opponents and hidden players unscouted (no rank, skins or level lookups).
pub fn restricted(p: &Player, safe: bool) -> bool { safe && !p.me && (!p.ally || p.hidden) }

/// Your loop state, map and score from your own presence (friends poll).
#[derive(Clone, Debug, Default)]
pub struct Status { pub loop_state: String, pub map: String, pub score: Option<(i64, i64)> }

pub fn my_status(cx: &App) -> Option<Status> {
    let me = shared(cx).overview.ready()?["puuid"].as_str()?.to_string();
    let raw = shared(cx).friends.ready()?["presences"].as_array()?.iter()
        .find(|p| p["puuid"] == me.as_str() && p["product"] == "valorant")?.clone();
    let p = decode_presence(&raw);
    Some(Status { loop_state: p.loop_state, map: p.map, score: model::presence_score(&raw) })
}

/// Starts the app-wide poll: every 5 s (15 s in safe mode) while you are in agent select or a match,
/// or while the Live page or the overlay is open.
pub fn init(cx: &mut App) {
    cx.set_global(LiveState { recent: paths::load_json(recent::FILE), ..Default::default() });
    cx.spawn(async move |cx| loop {
        let secs = cx.update(|cx| { tick(cx); if settings(cx).safe_mode { 15 } else { 5 } });
        cx.background_executor().timer(Duration::from_secs(secs)).await;
    }).detach();
}

fn tick(cx: &mut App) {
    if !matches!(shared(cx).overview, Remote::Ready(_)) { return; }
    let s = state(cx);
    let in_match = my_presence(cx).is_some_and(|p| p.loop_state == "PREGAME" || p.loop_state == "INGAME");
    let page = s.page.as_ref().is_some_and(|w| w.upgrade().is_some());
    if in_match || page || s.overlay_open || s.lobby.phase != Phase::Idle { refresh(cx); }
}

/// Fetches the live match now (no-op while a fetch is running).
pub fn refresh(cx: &mut App) {
    if state(cx).busy { return; }
    cx.global_mut::<LiveState>().busy = true;
    let a = api(cx);
    load_app(cx, async move { a.live_match().await }, |r, cx| {
        let s = cx.global_mut::<LiveState>();
        s.busy = false;
        s.loaded = true;
        match r {
            Ok(v) => {
                s.error = None;
                let lobby = model::parse(&v);
                s.fetched = Some(Instant::now());
                if recent::record(&mut s.recent, &lobby, ui::now_ms()) { paths::save_json(recent::FILE, &s.recent); }
                let ids: HashSet<String> = lobby.players.iter().map(|p| p.puuid.clone()).collect();
                s.scout.retain(|k, _| ids.contains(k));
                let new_match = lobby.phase != Phase::Idle && s.blocked_for != lobby.match_id;
                if new_match { s.blocked_for = lobby.match_id.clone(); }
                s.lobby = lobby;
                if new_match { fetch_blocked(cx); }
                scout_missing(cx);
            }
            Err(e) => s.error = Some(e),
        }
        cx.refresh_windows();
    }).detach();
}

fn fetch_blocked(cx: &mut App) {
    let a = api(cx);
    load_app(cx, async move { a.blocked_puuids().await }, |r, cx| {
        if let Ok(v) = r {
            cx.global_mut::<LiveState>().blocked = v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        }
    }).detach();
}

/// Rank, peak, win rate and form for each player not scouted yet (and allowed by safe mode).
fn scout_missing(cx: &mut App) {
    let safe = settings(cx).safe_mode;
    let s = state(cx);
    let todo: Vec<String> = s.lobby.players.iter().filter(|p| !restricted(p, safe) && !s.scout.contains_key(&p.puuid)).map(|p| p.puuid.clone()).collect();
    for puuid in todo {
        cx.global_mut::<LiveState>().scout.insert(puuid.clone(), Remote::Loading);
        let a = api(cx);
        let id = puuid.clone();
        load_app(cx, async move {
            let mmr = a.scout_player(id.clone()).await?;
            let upd = a.competitive_updates(Some(id), 0, 10).await.unwrap_or(Value::Null);
            Ok(model::scout(&mmr, &upd))
        }, move |r, cx| {
            if let Some(e) = cx.global_mut::<LiveState>().scout.get_mut(&puuid) { e.set(r); }
            cx.refresh_windows();
        }).detach();
    }
}

/// Puuid → party colour index, from the presences in the friends poll.
fn party_groups(players: &[Player], cx: &App) -> HashMap<String, usize> {
    let of: HashMap<String, String> = shared(cx).friends.ready().and_then(|f| f["presences"].as_array().cloned()).unwrap_or_default().iter()
        .filter(|p| p["product"] == "valorant")
        .filter_map(|p| Some((p["puuid"].as_str()?.to_string(), decode_presence(p).party_id))).collect();
    model::parties(players, &of)
}

/// A palette-derived colour per party (accent hue rotated).
fn party_color(i: usize, cx: &App) -> Hsla {
    let a = pal(cx).accent;
    Hsla { h: (a.h + 0.17 + i as f32 * 0.29).fract(), s: a.s.max(0.55), ..a }
}

pub fn agent_name(id: &str, cx: &App) -> String {
    content(cx).agent(id).and_then(|a| a["displayName"].as_str().map(String::from)).unwrap_or_else(|| "Unknown agent".into())
}

pub fn map_name(id: &str, cx: &App) -> String {
    content(cx).map(id).and_then(|m| m["displayName"].as_str().map(String::from)).unwrap_or_else(|| "Unknown map".into())
}

/// "Name#TAG", or "Hidden · Agent" for hidden players.
fn shown_name(p: &Player, cx: &App) -> String {
    match &p.name {
        Some(n) => n.clone(),
        None if p.agent.is_empty() => "Hidden player".into(),
        None => format!("Hidden · {}", agent_name(&p.agent, cx)),
    }
}

fn clock(secs: f64) -> String { let s = secs.ceil() as i64; format!("{}:{:02}", s / 60, s % 60) }

// ---------- page ----------

pub fn view(_arg: Option<String>, _window: &mut Window, cx: &mut App) -> AnyView {
    let page = cx.new(|cx| LivePage {
        drawer: None,
        // Agent select timer: redraw every second while it runs.
        _tasks: vec![crate::rt::every(cx, Duration::from_secs(1), |_, cx| if state(cx).lobby.phase == Phase::Pregame { cx.notify() })],
    });
    cx.global_mut::<LiveState>().page = Some(page.downgrade());
    refresh(cx);
    page.into()
}

pub struct LivePage {
    drawer: Option<Drawer>,
    _tasks: Vec<Task<()>>,
}

/// Career side panel for one player.
struct Drawer { player: Player, games: Remote<Vec<Game>>, _task: Task<()> }

impl LivePage {
    fn open(&mut self, player: Player, cx: &mut Context<Self>) {
        let a = api(cx);
        let id = player.puuid.clone();
        let task = load(cx, games::recent(a, Some(id), 0, 8, None), |this, r, _| {
            if let Some(d) = this.drawer.as_mut() { d.games.set(r); }
        });
        self.drawer = Some(Drawer { player, games: Remote::Loading, _task: task });
        cx.notify();
    }
}

impl Render for LivePage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = state(cx);
        let safe = settings(cx).safe_mode;
        let (lobby, loaded, error) = (s.lobby.clone(), s.loaded, s.error.clone());
        let sub = safe.then(|| SharedString::from("Safe mode is on: opponents and hidden players are not looked up. Change it in Settings."));
        let actions = Button::new("live-refresh").label("Refresh").small().ghost().on_click(|_, _, cx| refresh(cx));
        let status: Remote<()> = match (loaded, error) {
            (false, _) => Remote::Loading,
            (true, Some(e)) if lobby.phase == Phase::Idle => Remote::Failed(e),
            _ => Remote::Ready(()),
        };
        let body = ui::remote(&status, |_, cx| refresh(cx), cx, |_, _| div().into_any_element());
        let mut col = ui::page_col("Live match", sub, Some(actions.into_any_element()), cx);
        col = if !matches!(status, Remote::Ready(_)) { col.child(body) }
            else if lobby.phase == Phase::Idle { col.child(idle(cx)) }
            else { col.child(header(&lobby, cx)).child(teams(&lobby, safe, cx)) };
        let p = pal(cx);
        let splash = content(cx).map(&lobby.map).and_then(|m| m["splash"].as_str().map(String::from)).filter(|_| lobby.phase != Phase::Idle);
        let page = match splash {
            Some(u) => ui::with_backdrop(ui::backdrop(&u, 0.35, cx), ui::scroll("live", col)).into_any_element(),
            None => ui::scroll("live", col).into_any_element(),
        };
        div().relative().size_full()
            .child(page)
            .when_some(self.drawer.as_ref().map(|d| (d.player.clone(), d.games.clone())), |el, (pl, g)| {
                el.child(div().id("live-scrim").absolute().inset_0().bg(p.bg.opacity(0.4))
                        .on_click(cx.listener(|this, _, _, cx| { this.drawer = None; cx.notify(); })))
                    .child(drawer(&pl, &g, cx))
            })
    }
}

/// Idle: waiting for a match, and the people you played with lately.
fn idle(cx: &mut Context<LivePage>) -> AnyElement {
    let p = pal(cx);
    let list: Vec<Seen> = recent::latest(&state(cx).recent, 25).into_iter().cloned().collect();
    let counts: HashMap<String, usize> = list.iter().map(|s| (s.puuid.clone(), recent::times(&state(cx).recent, &s.puuid, ""))).collect();
    v_flex().gap_4()
        .child(ui::card_hot(cx).items_center().py(px(40.)).gap_2()
            .child(ui::title("Waiting for a match", px(44.)).text_color(p.text))
            .child(ui::muted("Queue up in VALORANT. Agent select and the match show up here on their own.", cx)))
        .child(games::section("Recently played with", cx))
        .child(if list.is_empty() {
            ui::muted("Nobody yet. Players from your lobbies are remembered here.", cx).into_any_element()
        } else {
            v_flex().gap_2().children(list.iter().map(|s| {
                let name = s.name.clone().unwrap_or_else(|| format!("Hidden · {}", agent_name(&s.agent, cx)));
                let n = counts.get(&s.puuid).copied().unwrap_or(1);
                let side = if s.teammate { p.win } else { p.loss };
                h_flex().relative().gap_3().items_center().pl(px(14.)).pr_3().py_2().rounded(px(2.)).bg(p.surface).border_1().border_color(p.line)
                    .child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(side))
                    .child(ui::agent_icon(&s.agent, px(36.), cx))
                    .child(v_flex().flex_1().min_w_0()
                        .child(div().font_weight(FontWeight::MEDIUM).truncate().child(name))
                        .child(ui::muted(format!("{} · {}", map_name(&s.map, cx), ui::ago(s.time)), cx)))
                    .when(n > 1, |d| d.child(ui::pill(format!("{n} matches"), p.gilt)))
                    .child(ui::pill(if s.teammate { "Teammate" } else { "Enemy" }, if s.teammate { p.win } else { p.loss }))
            })).into_any_element()
        })
        .into_any_element()
}

/// Map art with phase, queue and the agent-select timer or the score; your agent's portrait on the right.
fn header(l: &Lobby, cx: &mut Context<LivePage>) -> AnyElement {
    let p = pal(cx);
    let art = content(cx).map(&l.map).and_then(|m| m["listViewIcon"].as_str().map(String::from)).unwrap_or_default();
    let mine = l.players.iter().find(|pl| pl.me).map(|pl| pl.agent.clone()).filter(|a| !a.is_empty());
    let right = match l.phase {
        Phase::Pregame => phase_left(cx).map(|t| v_flex().child(ui::label("Agent select ends in", cx))
            .child(ui::title(clock(t), px(64.)).text_color(if t < 10. { p.loss } else { p.text }))),
        _ => my_status(cx).and_then(|s| s.score).map(|(a, b)| v_flex().child(ui::label("Score", cx))
            .child(ui::title(format!("{a} – {b}"), px(64.)).text_color(p.text))),
    };
    let body = h_flex().size_full().pl(px(32.)).pr(px(28.)).gap(px(48.)).items_center()
        .child(v_flex().gap_1().min_w_0()
            .child(h_flex().gap_2().child(ui::pill(if l.phase == Phase::Pregame { "Agent select" } else { "Live" }, p.accent))
                .when_some(mine.clone(), |d, a| d.child(ui::pill(agent_name(&a, cx), p.text))))
            .child(ui::title(map_name(&l.map, cx), px(64.)).text_color(p.text))
            .when(!l.queue.is_empty(), |d| d.child(ui::label(title_case(&l.queue.replace('_', " ")), cx))))
        .children(right);
    games::hero(px(200.), Some(&art), mine.as_deref(), body, cx).into_any_element()
}

fn teams(l: &Lobby, safe: bool, cx: &mut Context<LivePage>) -> AnyElement {
    let groups = party_groups(&l.players, cx);
    let allies: Vec<Player> = l.allies().cloned().collect();
    let enemies: Vec<Player> = l.enemies().cloned().collect();
    let mut row = h_flex().gap_3().items_start().child(team("Your team", &allies, l, &groups, safe, cx));
    if l.phase == Phase::Ingame { row = row.child(team("Enemy team", &enemies, l, &groups, safe, cx)); }
    row.into_any_element()
}

fn team(title: &str, players: &[Player], l: &Lobby, groups: &HashMap<String, usize>, safe: bool, cx: &mut Context<LivePage>) -> AnyElement {
    let p = pal(cx);
    let side = if title == "Your team" { p.win } else { p.loss };
    ui::card(cx).flex_1().min_w_0().gap_2().border_l(px(3.)).border_color(side)
        .bg(linear_gradient(180., linear_color_stop(side.opacity(0.1), 0.), linear_color_stop(p.surface.opacity(0.88), 0.25)))
        .child(h_flex().gap_2().items_baseline()
            .child(ui::title(title.to_string(), px(26.)).text_color(side))
            .child(ui::label(format!("{} players", players.len()), cx)))
        .children(players.iter().map(|p| player_row(p, l, groups, safe, cx)))
        .into_any_element()
}

fn player_row(pl: &Player, l: &Lobby, groups: &HashMap<String, usize>, safe: bool, cx: &mut Context<LivePage>) -> AnyElement {
    let p = pal(cx);
    let s = state(cx);
    let hidden_by_safe = restricted(pl, safe);
    let scout = s.scout.get(&pl.puuid).cloned().unwrap_or_default();
    let blocked = s.blocked.contains(&pl.puuid);
    let met = recent::times(&s.recent, &pl.puuid, &l.match_id);
    let party = groups.get(&pl.puuid).map(|&i| party_color(i, cx));
    let card = format!("https://media.valorant-api.com/playercards/{}/wideart.png", pl.card);
    let who = pl.clone();

    let mut sub: Vec<String> = vec![];
    if !hidden_by_safe {
        if let Some(lv) = pl.level { sub.push(format!("Lv {lv}")); }
        if let Remote::Ready(sc) = &scout {
            if sc.peak > 0 { sub.push(format!("Peak {}", content(cx).tier_name(sc.peak))); }
            if let Some(wr) = sc.win_rate() { sub.push(format!("{wr:.0}% WR ({} games)", sc.games)); }
        }
    }
    let pick = match (l.phase, pl.select.as_str(), pl.agent.is_empty()) {
        (Phase::Pregame, _, true) => Some(("Picking…", p.muted)),
        (Phase::Pregame, "locked", _) => Some(("Locked", p.accent)),
        (Phase::Pregame, _, _) => Some(("Hovering", p.muted)),
        _ => None,
    };

    let tint = games::agent_tint(&pl.agent, p.line2, cx);
    h_flex().id(SharedString::from(format!("pl-{}", pl.puuid))).relative().gap_3().items_center().pl(px(14.)).pr_3().py_2()
        .rounded(px(2.)).overflow_hidden().bg(p.surface2).border_1().border_color(if pl.me { p.accent.opacity(0.7) } else { p.line })
        .when(!pl.card.is_empty() && !hidden_by_safe, |d| d.child(div().absolute().inset_0().opacity(0.14).child(ui::net_img_cover(&card, cx))))
        .child(div().absolute().inset_0().bg(linear_gradient(90., linear_color_stop(tint.opacity(0.3), 0.), linear_color_stop(tint.opacity(0.), 0.45))))
        .when_some(party, |d, c| d.child(div().absolute().left_0().top_0().bottom_0().w(px(4.)).bg(c)))
        .when(!hidden_by_safe, |d| d.cursor_pointer().hover(|s| s.border_color(p.line2))
            .on_click(cx.listener(move |this, _, _, cx| this.open(who.clone(), cx))))
        .child(div().relative().child(ui::agent_icon(&pl.agent, px(44.), cx)))
        .child(v_flex().relative().flex_1().min_w_0().gap(px(2.))
            .child(h_flex().gap_1p5().items_center()
                .child(div().font_weight(FontWeight::SEMIBOLD).truncate().text_color(if pl.name.is_some() { p.text } else { p.muted }).child(shown_name(pl, cx)))
                .when(pl.me, |d| d.child(ui::pill("You", p.accent)))
                .when_some(pick, |d, (t, c)| d.child(ui::pill(t, c)))
                .when(blocked, |d| d.child(ui::pill("Blocked", p.loss)))
                .when(met > 0, |d| d.child(ui::pill(format!("Played with ×{met}"), p.gilt))))
            .child(h_flex().gap_2().items_center().min_w_0()
                .when(!pl.agent.is_empty(), |d| d.child(ui::title(agent_name(&pl.agent, cx), px(16.)).text_color(p.text).flex_none()))
                .child(div().text_xs().text_color(p.muted).truncate().child(if hidden_by_safe { "Hidden by safe mode".to_string() } else { sub.join(" · ") }))))
        .when(!hidden_by_safe, |d| d.child(v_flex().relative().gap(px(2.)).items_end()
            .children([&pl.vandal, &pl.phantom].into_iter().flatten().map(|sk| skin_img(sk, px(72.), px(22.), cx)))))
        .child(v_flex().relative().items_end().gap_1().w(px(150.)).flex_none()
            .child(match &scout {
                Remote::Ready(sc) => ui::rank_chip(sc.tier, Some(sc.rr), cx),
                Remote::Loading if !hidden_by_safe => ui::muted("…", cx).into_any_element(),
                _ => ui::muted("·", cx).into_any_element(),
            })
            .children(scout.ready().filter(|sc| !sc.form.is_empty()).map(|sc| form_dots(&sc.form, cx))))
        .into_any_element()
}

/// Little W/L bars, newest on the left.
fn form_dots(form: &[bool], cx: &App) -> AnyElement {
    let p = pal(cx);
    h_flex().gap(px(3.)).children(form.iter().map(|&w| div().w(px(7.)).h(px(12.)).bg(if w { p.win } else { p.loss.opacity(0.75) }))).into_any_element()
}

/// Skin render (chroma when known).
fn skin_img(sk: &model::Skin, w: Pixels, h: Pixels, cx: &mut App) -> AnyElement {
    let c = content(cx);
    let url = c.skin(&sk.skin).map(|(skin, weapon)| {
        let chroma = skin["chromas"].as_array().into_iter().flatten().find(|ch| ch["uuid"].as_str().is_some_and(|u| u.eq_ignore_ascii_case(&sk.chroma)));
        [chroma.map(|ch| &ch["fullRender"]), Some(&skin["displayIcon"]), Some(&skin["chromas"][0]["fullRender"]), Some(&weapon["displayIcon"])]
            .into_iter().flatten().find_map(|v| v.as_str().map(String::from)).unwrap_or_default()
    }).unwrap_or_default();
    ui::net_img(&url, w, h, cx)
}

/// Career panel: rank, peak, win rate, form, equipped skins and last matches as small cards.
fn drawer(pl: &Player, games: &Remote<Vec<Game>>, cx: &mut Context<LivePage>) -> AnyElement {
    let p = pal(cx);
    let scout = state(cx).scout.get(&pl.puuid).cloned().unwrap_or_default();
    let named = pl.name.is_some();
    let close = Button::new("drawer-close").label("Close").small().ghost().on_click(cx.listener(|this, _, _, cx| { this.drawer = None; cx.notify(); }));
    let stats = scout.ready().map(|sc| h_flex().gap_4().flex_wrap()
        .child(v_flex().gap_1().child(ui::label("Rank", cx)).child(ui::rank_chip(sc.tier, Some(sc.rr), cx)))
        .child(v_flex().gap_1().child(ui::label("Peak", cx)).child(ui::rank_chip(sc.peak, None, cx)))
        .children(sc.win_rate().map(|wr| ui::stat("Win rate", format!("{wr:.0}%"), cx)))
        .when(!sc.form.is_empty(), |d| d.child(v_flex().gap_1().child(ui::label("Form", cx)).child(form_dots(&sc.form, cx)))));
    let list = ui::remote(games, |_, _| {}, cx, move |g, cx| {
        if g.is_empty() { return ui::muted("No recent matches.", cx).into_any_element(); }
        let p = pal(cx);
        div().flex().flex_wrap().gap_2().children(g.iter().enumerate().map(|(i, g)| {
            let id = g.id().to_string();
            v_flex().id(("career", i)).w(px(160.)).gap_1().p_2().rounded(px(2.)).bg(p.surface).border_1().border_color(p.line)
                .border_t_2().border_color(if g.won { p.win } else { p.loss })
                // Only named players open the full scoreboard; a hidden player's matches stay summaries.
                .when(named, |d| d.cursor_pointer().hover(|s| s.bg(p.surface2))
                    .on_click(move |_, _, cx| navigate(cx, PageId::History, Some(id.clone()))))
                .child(h_flex().gap_2().items_center()
                    .child(ui::agent_icon(g.agent(), px(28.), cx))
                    .child(v_flex()
                        .child(ui::title(g.score(), px(22.)).text_color(if g.won { p.win } else { p.loss }))
                        .child(div().text_xs().text_color(p.muted).child(map_name(g.map_id(), cx)))))
                .child(h_flex().justify_between().text_xs().text_color(p.muted)
                    .child(format!("{} / {} / {}", g.kills(), g.deaths(), g.assists()))
                    .child(ui::ago(g.started_ms())))
        })).into_any_element()
    });
    v_flex().id("live-drawer").absolute().top_0().right_0().bottom_0().w(px(400.)).bg(p.bg2).border_l(px(3.)).border_color(p.accent)
        .p(px(20.)).gap_4().overflow_y_scroll()
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(h_flex().justify_between().items_center()
            .child(h_flex().gap_3().items_center().min_w_0()
                .child(ui::agent_icon(&pl.agent, px(44.), cx))
                .child(v_flex().min_w_0()
                    .child(ui::title(shown_name(pl, cx), px(30.)).text_color(p.text).truncate())
                    .child(ui::muted(pl.level.map(|l| format!("Level {l}")).unwrap_or_else(|| agent_name(&pl.agent, cx)), cx))))
            .child(close))
        .children(stats)
        .when(pl.vandal.is_some() || pl.phantom.is_some(), |d| d.child(v_flex().gap_2().child(ui::label("Equipped", cx))
            .child(h_flex().gap_3().children([&pl.vandal, &pl.phantom].into_iter().flatten().map(|sk| {
                let name = content(cx).skin(&sk.skin).and_then(|(s, _)| s["displayName"].as_str().map(String::from)).unwrap_or_default();
                v_flex().flex_1().gap_1().p_2().rounded(px(2.)).bg(p.surface).border_1().border_color(p.line)
                    .child(skin_img(sk, px(160.), px(48.), cx)).child(div().text_xs().text_color(p.muted).truncate().child(name))
            })))))
        .child(v_flex().gap_2().child(ui::label("Last matches", cx)).child(list))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    #[test]
    fn clock_rounds_up() {
        assert_eq!(super::clock(42.1), "0:43");
        assert_eq!(super::clock(75.), "1:15");
    }
}
