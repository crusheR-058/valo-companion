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

    let mut col = v_flex().w(px(248.)).h_full().flex_none().bg(p.bg2).border_r_1().border_color(p.line).px(px(12.)).pt(px(18.)).pb(px(12.)).gap(px(14.))
        .child(h_flex().gap(px(10.)).items_center().px_2()
            .child(img("brand/kryptix-mark.png").size(px(30.)))
            .child(v_flex()
                .child(ui::title("KRYPTIX", px(20.)).text_color(p.text))
                .child(div().text_size(px(11.)).text_color(p.muted).mt(px(-3.)).child("Companion"))))
        .child(h_flex().id("search").gap_2().px(px(10.)).py(px(7.)).rounded(px(8.)).bg(p.surface).border_1().border_color(p.line).text_color(p.muted).text_size(px(13.))
            .cursor_pointer().hover(|s| s.border_color(p.line2))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(super::OpenPalette), cx))
            .child(svg().path("icons/k-players.svg").size(px(15.)).text_color(p.muted))
            .child(div().flex_1().child("Search"))
            .child(div().font_family(ui::MONO).text_size(px(11.)).text_color(p.faint).child("Ctrl K")));

    let mut links = v_flex().gap(px(14.));
    for (group, items) in NAV {
        let mut g = v_flex().gap(px(2.)).child(group_head(group, cx));
        for it in items.iter() {
            let active = it.id == current;
            let id = it.id;
            g = g.child(h_flex().id(it.label).relative().gap(px(12.)).px(px(12.)).h(px(38.)).items_center().rounded(px(8.)).cursor_pointer()
                .border_1().text_size(px(14.))
                .when(active, |d| d.bg(p.surface2).border_color(p.line2).text_color(p.text).font_weight(FontWeight::SEMIBOLD)
                    .child(div().absolute().left(px(3.)).top(px(11.)).w(px(3.)).h(px(14.)).rounded_full().bg(p.accent)))
                .when(!active, |d| d.border_color(transparent_black()).text_color(p.muted).hover(|s| s.bg(p.surface).text_color(p.text)))
                .on_click(move |_, _, cx| navigate(cx, id, None))
                .child(svg().path(format!("icons/k-{}.svg", it.icon)).size(px(18.)).text_color(if active { p.accent } else { p.muted }))
                .child(div().flex_1().child(it.label))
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
    v_flex().gap(px(2.)).child(group_head("Online now", cx))
        .children(online.into_iter().enumerate().map(|(i, (name, pr))| {
            let busy = pr.loop_state == "INGAME";
            let where_ = match pr.loop_state.as_str() {
                "INGAME" => c.map(&pr.map).and_then(|m| m["displayName"].as_str().map(String::from)).unwrap_or("In match".into()),
                "PREGAME" => "Selecting".into(),
                _ => "Menus".into(),
            };
            h_flex().id(("online", i)).gap_2().px(px(12.)).py(px(5.)).rounded(px(8.)).text_xs().cursor_pointer().hover(|s| s.bg(p.surface))
                .on_click(|_, _, cx| navigate(cx, PageId::Friends, None))
                .child(ui::dot(if busy { p.accent } else { p.win }))
                .child(div().flex_1().text_color(p.text).truncate().child(name))
                .child(div().text_color(p.muted).child(where_))
        }))
        .into_any_element()
}

/// Group caption with a thin rule running to the right edge.
fn group_head(name: &str, cx: &App) -> Div {
    let p = pal(cx);
    h_flex().gap_3().items_center().px(px(12.)).pb(px(4.))
        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(p.muted).child(name.to_string()))
        .child(div().flex_1().h(px(1.)).bg(p.line))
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
    h_flex().gap(px(10.)).items_center().p(px(10.)).rounded(px(12.)).bg(p.surface).border_1().border_color(p.line)
        .child(div().size(px(38.)).rounded(px(8.)).overflow_hidden().bg(p.surface2).child(ui::net_img(&url, px(38.), px(38.), cx)))
        .child(v_flex().flex_1().min_w_0()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(name))
            .child(h_flex().gap_1().items_center().text_xs().text_color(p.muted)
                .child(ui::dot(if loop_state.is_some() { p.win } else { p.faint }))
                .child(loop_label(loop_state.as_deref().unwrap_or("")))))
        .into_any_element()
}

#[allow(dead_code)]
fn _all_pages_have_icons() { let _ = pages::all(); }
