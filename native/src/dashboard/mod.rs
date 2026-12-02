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
        let top = self.games.ready().and_then(|g| games::top_agent(g)).map(|t| t.0);
        let hero = hero(self.session.clone(), top, cx);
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
                .child(games::section("Recent matches", cx))
                .child(div().id("full").font_family(ui::LABEL).font_weight(FontWeight::SEMIBOLD).text_size(px(12.)).text_color(p.accent).cursor_pointer()
                    .hover(|s| s.text_color(p.text))
                    .on_click(|_, _, cx| navigate(cx, PageId::History, None)).child("FULL HISTORY →")))
            .child(recent))
    }
}

/// Your most played agent's portrait over its colours, player card faint behind; name, rank dial and
/// today's session in display type.
fn hero(session: Option<Session>, top: Option<String>, cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let s = shared(cx);
    let Some(ov) = s.overview.ready().cloned() else { return ui::remote(&s.overview.clone(), |_, cx| refresh_overview(cx), cx, |_, _| div().into_any_element()) };
    let (tier, rr, peak) = rank_of(&ov["mmr"]);
    let card = s.loadout.ready().and_then(|l| l["Identity"]["PlayerCardID"].as_str().map(String::from));
    let art = card.map(|c| format!("https://media.valorant-api.com/playercards/{c}/wideart.png")).unwrap_or_default();
    let c = content(cx);
    let big = |label: &str, value: String, color: Hsla, cx: &App| v_flex().child(ui::label(label.to_string(), cx)).child(ui::title(value, px(40.)).text_color(color));
    let body = h_flex().size_full().pl(px(32.)).pr(px(28.)).gap(px(28.)).items_center()
        .child(v_flex().items_center().gap_1().flex_none()
            .child(ui::dial(tier, rr, px(150.), cx))
            .child(ui::title(c.tier_name(tier), px(22.)).text_color(p.text))
            .child(div().font_family(ui::LABEL).text_size(px(12.)).text_color(p.accent).child(format!("{rr} RR"))))
        .child(v_flex().gap_1().min_w_0()
            .child(ui::label("Signed in", cx))
            .child(ui::title(ov["session"]["game_name"].as_str().unwrap_or("").to_string(), px(64.)).text_color(p.text))
            .child(h_flex().gap_3().font_family(ui::LABEL).text_color(p.muted)
                .child(format!("#{}", ov["session"]["game_tag"].as_str().unwrap_or("")))
                .child(format!("PEAK {}", c.tier_name(peak).to_uppercase())))
            .children(session.filter(|s| s.games > 0).map(|s| {
                h_flex().gap(px(28.)).mt_2().items_end()
                    .child(big("Today", format!("{} ranked", s.games), p.text, cx))
                    .child(big("RR", format!("{}{}", if s.rr >= 0 { "+" } else { "−" }, s.rr.abs()), if s.rr >= 0 { p.win } else { p.loss }, cx))
                    .when(!s.streak.is_empty(), |d| d.child(big("Streak", s.streak.clone(), if s.streak.starts_with('W') { p.win } else { p.loss }, cx)))
            })));
    games::hero(px(250.), Some(&art), top.as_deref(), body, cx).into_any_element()
}

fn wallet_row(w: &Value, cx: &mut App) -> impl IntoElement {
    let p = pal(cx);
    let icon = |id: &str| format!("https://media.valorant-api.com/currencies/{id}/displayicon.png");
    h_flex().gap_3().children([(VP, "Valorant Points"), (RADIANITE, "Radianite"), (KC, "Kingdom Credits")].map(|(id, label)| {
        let n = w["Balances"][id].as_i64().unwrap_or(0);
        ui::card(cx).flex_1().flex_row().items_center().gap_4()
            .child(div().size(px(44.)).flex_none().flex().items_center().justify_center().bg(p.bg2).border_1().border_color(p.line)
                .child(ui::net_img(&icon(id), px(26.), px(26.), cx)))
            .child(v_flex().child(ui::title(ui::thousands(n), px(32.)).text_color(p.text)).child(ui::label(label, cx)))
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
    let c = content(cx);
    let top = games::top_agent(games).and_then(|(id, k)| c.agent(&id).map(|a| (id, a.clone(), k)));
    let big = |v: String, color: Hsla| ui::title(v, px(44.)).text_color(color);

    v_flex().gap_3()
        .child(games::section(format!("Last {n} matches"), cx))
        .child(h_flex().gap_3()
            .child(ui::card(cx).flex_1()
                .child(ui::label("Win rate", cx))
                .child(big(format!("{:.0}%", wins as f64 * 100. / n as f64), p.text))
                .child(h_flex().gap_1().children(games.iter().map(|g| div().w(px(10.)).h(px(18.)).bg(if g.won { p.win } else { p.loss.opacity(0.7) })))))
            .child(ui::card(cx).flex_1()
                .child(ui::label("K / D", cx))
                .child(big(format!("{kd:.2}"), if kd >= 1. { p.win } else { p.loss }))
                .child(ui::muted(format!("{kills} kills"), cx)))
            .child(ui::card(cx).flex_1()
                .child(ui::label("Avg combat score", cx))
                .child(big(format!("{acs:.0}"), p.text))
                .child(ui::muted("per round", cx)))
            .children(top.map(|(id, a, k)| {
                let tint = games::agent_tint(&id, p.accent, cx);
                ui::card(cx).flex_1().flex_row().items_center().gap_3().overflow_hidden()
                    .bg(linear_gradient(90., linear_color_stop(tint.opacity(0.28), 0.), linear_color_stop(p.surface.opacity(0.88), 0.7)))
                    .border_l(px(3.)).border_color(tint)
                    .child(ui::agent_icon(&id, px(56.), cx))
                    .child(v_flex()
                        .child(ui::label("Most played", cx))
                        .child(ui::title(a["displayName"].as_str().unwrap_or("").to_string(), px(30.)).text_color(p.text))
                        .child(ui::muted(format!("{k} of {n} games"), cx)))
            })))
        .into_any_element()
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}
