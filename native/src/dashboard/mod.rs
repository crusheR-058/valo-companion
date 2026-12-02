//! Dashboard: who you are and your rank (dial), today's ranked session, wallet, form over the last 10 games,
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
use gpui_component::{button::Button, h_flex, v_flex};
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
        let hero = hero(self.session.clone(), cx);
        let wallet = ui::remote(&self.wallet, |_, cx| refresh_overview(cx), cx, |w, cx| wallet_row(w, cx).into_any_element());
        let form = match &self.games {
            Remote::Ready(g) if !g.is_empty() => performance(g, cx),
            _ => div().into_any_element(),
        };
        let recent = ui::remote(&self.games, |_, _| {}, cx, |g, cx| {
            v_flex().gap_2().children(g.iter().take(5).enumerate().map(|(i, g)| games::summary_row(g, i, cx))).into_any_element()
        });
        let p = pal(cx);
        ui::scroll("dashboard", ui::page_col("Dashboard", None, Some(actions.into_any_element()), cx)
            .child(hero)
            .child(wallet)
            .child(form)
            .child(h_flex().justify_between().items_center()
                .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child("Recent matches"))
                .child(div().id("full").text_sm().text_color(p.accent).cursor_pointer()
                    .on_click(|_, _, cx| navigate(cx, PageId::History, None)).child("Full history →")))
            .child(recent))
    }
}

/// Player card art behind your name, tag, peak, today's session, and the rank dial.
fn hero(session: Option<Session>, cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let s = shared(cx);
    let Some(ov) = s.overview.ready().cloned() else { return ui::remote(&s.overview.clone(), |_, cx| refresh_overview(cx), cx, |_, _| div().into_any_element()) };
    let (tier, rr, peak) = rank_of(&ov["mmr"]);
    let card = s.loadout.ready().and_then(|l| l["Identity"]["PlayerCardID"].as_str().map(String::from));
    let art = card.map(|c| format!("https://media.valorant-api.com/playercards/{c}/wideart.png")).unwrap_or_default();
    let peak_name = content(cx).tier_name(peak);
    h_flex().relative().h(px(210.)).rounded(px(16.)).overflow_hidden().bg(p.surface).border_1().border_color(p.line)
        .child(div().absolute().inset_0().opacity(0.35).child(ui::net_img_cover(&art, cx)))
        .child(div().absolute().inset_0().bg(linear_gradient(90., linear_color_stop(p.bg.opacity(0.95), 0.35), linear_color_stop(p.bg.opacity(0.2), 1.))))
        .child(v_flex().relative().flex_1().p(px(28.)).gap_1().justify_center()
            .child(ui::label("Signed in", cx))
            .child(div().text_size(px(38.)).font_weight(FontWeight::BOLD).child(ov["session"]["game_name"].as_str().unwrap_or("").to_string()))
            .child(h_flex().gap_3().text_color(p.muted)
                .child(format!("#{}", ov["session"]["game_tag"].as_str().unwrap_or("")))
                .child(format!("Peak {peak_name}")))
            .children(session.filter(|s| s.games > 0).map(|s| {
                h_flex().gap_3().mt_2().items_center().text_sm()
                    .child(ui::label("Today", cx))
                    .child(format!("{} ranked", s.games))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(if s.rr >= 0 { p.win } else { p.loss })
                        .child(format!("{}{} RR", if s.rr >= 0 { "+" } else { "−" }, s.rr.abs())))
                    .when(!s.streak.is_empty(), |d| d.child(ui::pill(s.streak.clone(), if s.streak.starts_with('W') { p.win } else { p.loss })))
            })))
        .child(v_flex().relative().items_center().justify_center().pr(px(28.)).gap_1()
            .child(ui::dial(tier, rr, px(150.), cx))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(content(cx).tier_name(tier)))
            .child(div().text_color(p.accent).child(format!("{rr} RR"))))
        .into_any_element()
}

fn wallet_row(w: &Value, cx: &mut App) -> impl IntoElement {
    let icon = |id: &str| format!("https://media.valorant-api.com/currencies/{id}/displayicon.png");
    h_flex().gap_3().children([(VP, "Valorant Points"), (RADIANITE, "Radianite"), (KC, "Kingdom Credits")].map(|(id, label)| {
        let n = w["Balances"][id].as_i64().unwrap_or(0);
        ui::card(cx).flex_1().flex_row().items_center().gap_3()
            .child(ui::net_img(&icon(id), px(28.), px(28.), cx))
            .child(v_flex().child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child(ui::thousands(n))).child(ui::muted(label, cx)))
    }))
}

/// Win rate with the last results, K/D, ACS and most played agent.
fn performance(games: &[Game], cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let n = games.len();
    let wins = games.iter().filter(|g| g.won).count();
    let kills: i64 = games.iter().map(Game::kills).sum();
    let deaths: i64 = games.iter().map(Game::deaths).sum();
    let kd = kills as f64 / deaths.max(1) as f64;
    let acs = games.iter().map(Game::acs).sum::<f64>() / n as f64;
    let mut counts: Vec<(String, usize)> = vec![];
    for g in games {
        match counts.iter_mut().find(|(a, _)| a == g.agent()) { Some(c) => c.1 += 1, None => counts.push((g.agent().to_string(), 1)) }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1));
    let c = content(cx);
    let top = counts.first().and_then(|(id, k)| c.agent(id).map(|a| (a.clone(), *k)));

    v_flex().gap_3()
        .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(format!("Last {n} matches")))
        .child(h_flex().gap_3()
            .child(ui::card(cx).flex_1()
                .child(ui::label("Win rate", cx))
                .child(div().text_size(px(26.)).font_weight(FontWeight::SEMIBOLD).child(format!("{:.0}%", wins as f64 * 100. / n as f64)))
                .child(h_flex().gap_1().children(games.iter().map(|g| div().w(px(10.)).h(px(18.)).rounded(px(3.)).bg(if g.won { p.win } else { p.loss.opacity(0.7) })))))
            .child(ui::card(cx).flex_1()
                .child(ui::label("K / D", cx))
                .child(div().text_size(px(26.)).font_weight(FontWeight::SEMIBOLD).text_color(if kd >= 1. { p.win } else { p.loss }).child(format!("{kd:.2}")))
                .child(ui::muted(format!("{kills} kills"), cx)))
            .child(ui::card(cx).flex_1()
                .child(ui::label("Avg combat score", cx))
                .child(div().text_size(px(26.)).font_weight(FontWeight::SEMIBOLD).child(format!("{acs:.0}")))
                .child(ui::muted("per round", cx)))
            .children(top.map(|(a, k)| {
                let portrait = a["displayIcon"].as_str().unwrap_or("").to_string();
                ui::card(cx).flex_1().flex_row().items_center().gap_3()
                    .child(ui::net_img(&portrait, px(56.), px(56.), cx))
                    .child(v_flex()
                        .child(ui::label("Most played", cx))
                        .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(a["displayName"].as_str().unwrap_or("").to_string()))
                        .child(ui::muted(format!("{k} of {n} games"), cx)))
            })))
        .into_any_element()
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}
