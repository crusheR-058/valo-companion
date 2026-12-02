//! Dashboard: who you are and your rank, today's ranked session, wallet, form over the last 10 games,
//! recent matches. This is the reference page: other pages follow the same shape
//! (state struct + `Remote` fields, `reload` that fires `rt::load`, `render` built from `ui::` helpers).
use crate::{
    api::{KC, RADIANITE, VP, rank_of},
    background::{api, refresh_overview, shared},
    content::content,
    games::{self, Game, Session},
    pages::{PageId, navigate},
    rt::{Remote, load},
    theme::pal,
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{Icon, IconName, Sizable, button::Button, h_flex, v_flex};
use serde_json::Value;

pub fn view(_arg: Option<String>, _window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut d = Dashboard { wallet: Remote::Loading, games: Remote::Loading, session: None, _tasks: vec![] };
        d.reload(cx);
        d
    }).into()
}

pub struct Dashboard {
    wallet: Remote<Value>,
    games: Remote<Vec<Game>>,
    session: Option<Session>,
    _tasks: Vec<Task<()>>,
}

impl Dashboard {
    fn reload(&mut self, cx: &mut Context<Self>) {
        let a = api(cx);
        let (a1, a2, a3) = (a.clone(), a.clone(), a);
        self._tasks = vec![
            load(cx, async move { a1.wallet().await }, |this, r, _| this.wallet.set(r)),
            load(cx, games::recent(a2, None, 0, 10, None), |this, r, _| this.games.set(r)),
            load(cx, async move { a3.competitive_updates(None, 0, 20).await }, |this, r, _| {
                this.session = r.ok().map(|u| games::session(&u, games::local_midnight_ms()));
            }),
        ];
    }
}

impl Render for Dashboard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let actions = Button::new("reconnect").label("Reconnect").on_click(cx.listener(|this, _, _, cx| {
            refresh_overview(cx);
            this.reload(cx);
        }));
        let top = self.games.ready().and_then(|g| games::top_agent(g)).map(|t| t.0);
        let hero = hero(self.session.clone(), top, cx);
        let wallet = ui::remote(&self.wallet, |_, cx| refresh_overview(cx), cx, |w, cx| wallet_row(w, cx).into_any_element());
        let form = match &self.games {
            Remote::Ready(g) if !g.is_empty() => performance(g, cx),
            _ => div().into_any_element(),
        };
        let recent = ui::remote(&self.games, |_, _| {}, cx, |g, cx| {
            v_flex().gap(px(14.)).children(g.iter().take(5).enumerate().map(|(i, g)| games::summary_row(g, i, cx))).into_any_element()
        });
        let p = pal(cx);
        let sub = Some("Your rank, today's ranked session and recent form.".into());
        ui::scroll("dashboard", ui::page_head(Some("Overview"), "Dashboard", sub, Some(actions.into_any_element()), cx)
            .child(hero)
            .child(wallet)
            .child(form)
            .child(v_flex().gap(px(14.))
                .child(h_flex().gap_4().items_center()
                    .child(ui::section_head("Recent matches", None, px(15.), cx).flex_1())
                    .child(h_flex().id("full").gap_1().items_center().text_size(px(13.)).text_color(p.muted).cursor_pointer()
                        .hover(|s| s.text_color(p.text))
                        .on_click(|_, _, cx| navigate(cx, PageId::History, None))
                        .child("Full history").child(Icon::new(IconName::ChevronRight).xsmall())))
                .child(recent)))
    }
}

/// Caption over a value, for strips of cells split by thin rules.
fn cell(caption: &str, value: impl IntoElement, first: bool, cx: &App) -> Div {
    let p = pal(cx);
    v_flex().gap_1().px(px(18.)).py(px(10.)).justify_center().when(!first, |d| d.border_l_1().border_color(p.line))
        .child(div().font_family(ui::MONO).font_weight(FontWeight::BOLD).text_size(px(10.)).text_color(p.muted).child(caption.to_uppercase()))
        .child(value)
}

/// Your player card on the left, name and tag, then a strip with rank, peak and today's ranked session;
/// your most played agent's art on the right.
fn hero(session: Option<Session>, top: Option<String>, cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let s = shared(cx);
    let Some(ov) = s.overview.ready().cloned() else { return ui::remote(&s.overview.clone(), |_, cx| refresh_overview(cx), cx, |_, _| div().into_any_element()) };
    let (tier, rr, peak) = rank_of(&ov["mmr"]);
    let card = s.loadout.ready().and_then(|l| l["Identity"]["PlayerCardID"].as_str().map(String::from));
    let art = |kind: &str| card.as_ref().map(|c| format!("https://media.valorant-api.com/playercards/{c}/{kind}.png")).unwrap_or_default();
    let (wide, tall) = (art("wideart"), art("largeart"));
    let value = |v: String, color: Hsla| ui::title(v, px(18.)).text_color(color);
    let mut strip = h_flex().items_stretch().rounded(px(10.)).border_1().border_color(p.line).bg(p.bg.opacity(0.7))
        .child(cell("Current rank", ui::rank_chip(tier, Some(rr), cx), true, cx))
        .child(cell("Peak", ui::rank_chip(peak, None, cx), false, cx));
    if let Some(s) = session.filter(|s| s.games > 0) {
        let streak = (!s.streak.is_empty()).then(|| cell("Streak", value(s.streak.clone(), if s.streak.starts_with('W') { p.win } else { p.loss }), false, cx));
        strip = strip
            .child(cell("Today", value(format!("{} ranked", s.games), p.text), false, cx))
            .child(cell("RR", value(format!("{}{}", if s.rr >= 0 { "+" } else { "−" }, s.rr.abs()), if s.rr >= 0 { p.win } else { p.loss }), false, cx))
            .children(streak);
    }
    let body = h_flex().size_full().p(px(22.)).gap(px(22.)).items_center()
        .child(div().w(px(84.)).h_full().flex_none().rounded(px(8.)).overflow_hidden().bg(p.bg2).border_1().border_color(p.line)
            .child(ui::net_img_cover(&tall, cx)))
        .child(v_flex().flex_1().min_w_0().gap_2()
            .child(div().text_size(px(13.)).text_color(p.muted).child("Signed in"))
            .child(h_flex().items_baseline()
                .child(ui::title(ov["session"]["game_name"].as_str().unwrap_or("").to_string(), px(40.)).text_color(p.text))
                .child(ui::title(format!("#{}", ov["session"]["game_tag"].as_str().unwrap_or("")), px(40.)).text_color(p.accent)))
            .child(h_flex().mt_1().child(strip)));
    games::hero(px(220.), Some(&wide), top.as_deref(), body, cx).into_any_element()
}

fn wallet_row(w: &Value, cx: &mut App) -> impl IntoElement {
    let p = pal(cx);
    let icon = |id: &str| format!("https://media.valorant-api.com/currencies/{id}/displayicon.png");
    let cells: Vec<_> = [(VP, "Valorant Points"), (RADIANITE, "Radianite"), (KC, "Kingdom Credits")].into_iter().enumerate().map(|(i, (id, label))| {
        let n = w["Balances"][id].as_i64().unwrap_or(0);
        h_flex().flex_1().items_center().gap_4().px(px(22.)).py(px(16.)).when(i > 0, |d| d.border_l_1().border_color(p.line))
            .child(div().size(px(40.)).flex_none().flex().items_center().justify_center().rounded(px(8.)).bg(p.bg2).border_1().border_color(p.line)
                .child(ui::net_img(&icon(id), px(22.), px(22.), cx)))
            .child(v_flex().child(ui::title(ui::thousands(n), px(24.)).text_color(p.text)).child(div().text_size(px(12.)).text_color(p.muted).child(label)))
    }).collect();
    ui::card(cx).flex_row().p_0().gap_0().children(cells)
}

/// Win rate with the last results, K/D, ACS and most played agent, as columns of one card.
fn performance(games: &[Game], cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let n = games.len();
    let wins = games.iter().filter(|g| g.won).count();
    let kills: i64 = games.iter().map(Game::kills).sum();
    let deaths: i64 = games.iter().map(Game::deaths).sum();
    let kd = kills as f64 / deaths.max(1) as f64;
    let acs = games.iter().map(Game::acs).sum::<f64>() / n as f64;
    let c = content(cx);
    let top = games::top_agent(games).and_then(|(id, k)| c.agent(&id).map(|a| (id, a.clone(), k)));
    let big = |v: String, color: Hsla| ui::title(v, px(32.)).text_color(color);
    let col = |first: bool| v_flex().flex_1().min_w_0().gap_1().px(px(22.)).py(px(18.)).when(!first, |d| d.border_l_1().border_color(p.line));
    let most = top.map(|(id, a, k)| col(false).flex_row().items_center().gap_3()
        .child(ui::agent_icon(&id, px(52.), cx))
        .child(v_flex().min_w_0()
            .child(ui::label("Most played", cx))
            .child(ui::title(a["displayName"].as_str().unwrap_or("").to_string(), px(24.)).text_color(p.text))
            .child(ui::muted(format!("{k} of {n} games"), cx))));

    v_flex().gap(px(14.))
        .child(ui::section_head(format!("Last {n} matches"), Some(format!("{wins}W · {}L", n - wins).into()), px(15.), cx))
        .child(ui::card(cx).flex_row().p_0().gap_0()
            .child(col(true)
                .child(ui::label("Win rate", cx))
                .child(big(format!("{:.0}%", wins as f64 * 100. / n as f64), p.text))
                .child(h_flex().gap_1().children(games.iter().map(|g| div().w(px(8.)).h(px(16.)).rounded(px(2.)).bg(if g.won { p.win } else { p.loss.opacity(0.7) })))))
            .child(col(false)
                .child(ui::label("K / D", cx))
                .child(big(format!("{kd:.2}"), if kd >= 1. { p.win } else { p.loss }))
                .child(ui::muted(format!("{kills} kills"), cx)))
            .child(col(false)
                .child(ui::label("Avg combat score", cx))
                .child(big(format!("{acs:.0}"), p.text))
                .child(ui::muted("per round", cx)))
            .children(most))
        .into_any_element()
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}
