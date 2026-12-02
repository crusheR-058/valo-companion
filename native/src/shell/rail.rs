//! Sidebar: brand, search button, grouped page links, friends online now, your account chip.
use crate::{
    api::decode_presence, background::{friend_names, my_presence, shared}, content::content,
    pages::{self, NAV, PageId, navigate}, theme::pal, ui,
};
use gpui::{prelude::*, *};
use gpui_component::{h_flex, v_flex};

pub fn loop_label(state: &str) -> &'static str {
    match state { "INGAME" => "In match", "PREGAME" => "Agent select", "MENUS" => "In menus", _ => "Online" }
}

pub fn render(current: PageId, cx: &mut App) -> impl IntoElement {
    let p = pal(cx);
    let me = my_presence(cx);
    let in_match = me.as_ref().is_some_and(|m| m.loop_state != "MENUS" && !m.loop_state.is_empty());

    let mut col = v_flex().w(px(232.)).h_full().flex_none().bg(p.bg2).border_r_1().border_color(p.line).p(px(14.)).gap(px(14.))
        .child(h_flex().gap_2().items_center().px_1()
            .child(img("brand/kryptix-mark.png").size(px(26.)))
            .child(ui::title("KRYPTIX", px(22.)).text_color(p.text)))
        .child(h_flex().id("search").gap_2().px_2().py_1p5().rounded(px(2.)).bg(p.bg).border_1().border_color(p.line).text_color(p.muted).text_sm()
            .cursor_pointer().hover(|s| s.bg(p.surface))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(super::OpenPalette), cx))
            .child(svg().path("icons/k-players.svg").size(px(15.)).text_color(p.muted))
            .child(div().flex_1().child("Search…"))
            .child(div().text_xs().text_color(p.faint).child("Ctrl K")));

    let mut links = v_flex().gap(px(12.));
    for (group, items) in NAV {
        let mut g = v_flex().gap(px(1.)).child(div().px_2().pb_1().child(ui::label(*group, cx)));
        for it in items.iter() {
            let active = it.id == current;
            let id = it.id;
            g = g.child(h_flex().id(it.label).gap_2().px_2().py(px(6.)).cursor_pointer()
                .font_family(ui::LABEL).font_weight(FontWeight::SEMIBOLD).text_size(px(13.))
                .when(active, |d| d.bg(linear_gradient(90., linear_color_stop(p.accent.opacity(0.22), 0.), linear_color_stop(p.accent.opacity(0.), 1.)))
                    .border_l(px(3.)).border_color(p.accent).text_color(p.text))
                .when(!active, |d| d.text_color(p.muted).hover(|s| s.bg(p.surface).text_color(p.text)))
                .on_click(move |_, _, cx| navigate(cx, id, None))
                .child(svg().path(format!("icons/k-{}.svg", it.icon)).size(px(16.)).text_color(if active { p.accent } else { p.muted }))
                .child(div().flex_1().child(it.label.to_uppercase()))
                .when(id == PageId::Live && in_match, |d| d.child(ui::dot(p.accent))));
        }
        links = links.child(g);
    }
    col = col.child(div().id("nav").flex_1().overflow_y_scroll().child(links.child(online_now(cx))));
    col.child(account(me.map(|m| m.loop_state), cx))
}

/// Friends currently in VALORANT, in-match first, up to five.
fn online_now(cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let names = friend_names(cx);
    let c = content(cx);
    let Some(f) = shared(cx).friends.ready() else { return div().into_any_element() };
    let mut online: Vec<(String, crate::api::Presence)> = f["presences"].as_array().into_iter().flatten()
        .filter(|x| x["product"] == "valorant")
        .filter_map(|x| Some((names.get(x["puuid"].as_str()?)?.clone(), decode_presence(x))))
        .collect();
    online.sort_by_key(|(_, pr)| pr.loop_state != "INGAME");
    online.truncate(5);
    if online.is_empty() { return div().into_any_element(); }
    v_flex().gap(px(2.)).child(div().px_2().pb_1().child(ui::label("Online now", cx)))
        .children(online.into_iter().enumerate().map(|(i, (name, pr))| {
            let busy = pr.loop_state == "INGAME";
            let where_ = match pr.loop_state.as_str() {
                "INGAME" => c.map(&pr.map).and_then(|m| m["displayName"].as_str().map(String::from)).unwrap_or("In match".into()),
                "PREGAME" => "Selecting".into(),
                _ => "Menus".into(),
            };
            h_flex().id(("online", i)).gap_2().px_2().py_1().text_xs().cursor_pointer().hover(|s| s.bg(p.surface))
                .on_click(|_, _, cx| navigate(cx, PageId::Friends, None))
                .child(ui::dot(if busy { p.accent } else { p.win }))
                .child(div().flex_1().text_color(p.text).truncate().child(name))
                .child(div().text_color(p.muted).child(where_))
        }))
        .into_any_element()
}

fn account(loop_state: Option<String>, cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let s = shared(cx);
    let Some(ov) = s.overview.ready() else {
        let t = match &s.overview { crate::rt::Remote::Failed(e) => super::gate::explain(e).0, _ => "Connecting…" };
        return div().px_2().text_sm().text_color(p.muted).child(t).into_any_element();
    };
    let name = ov["session"]["game_name"].as_str().unwrap_or("").to_string();
    let card = s.loadout.ready().and_then(|l| l["Identity"]["PlayerCardID"].as_str().map(String::from));
    let url = card.map(|c| format!("https://media.valorant-api.com/playercards/{c}/smallart.png")).unwrap_or_default();
    h_flex().gap_2().items_center().p_2().rounded(px(2.)).bg(p.surface).border_1().border_color(p.line)
        .child(div().size(px(34.)).rounded(px(2.)).overflow_hidden().bg(p.surface2).child(ui::net_img(&url, px(34.), px(34.), cx)))
        .child(v_flex().flex_1().min_w_0()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(name))
            .child(h_flex().gap_1().items_center().text_xs().text_color(p.muted)
                .child(ui::dot(if loop_state.is_some() { p.win } else { p.faint }))
                .child(loop_label(loop_state.as_deref().unwrap_or("")))))
        .into_any_element()
}

#[allow(dead_code)]
fn _all_pages_have_icons() { let _ = pages::all(); }
