//! Collection: owned skins grouped by weapon (or your wishlist, or every skin), buddies, cards, sprays and titles,
//! with search, counts and the store value of your skins. Star an unowned skin to be told when it's in your shop.
use crate::{
    api::VP,
    background::api,
    content::content,
    loadouts::owned::{self, Owned},
    rt::{Remote, load},
    store::{notes, update_notes},
    theme::pal,
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{h_flex, input::{Input, InputEvent, InputState}, v_flex};
use serde_json::Value;
use std::{collections::HashMap, rc::Rc};

const MAX_TILES: usize = 150;
const TABS: [&str; 5] = ["Skins", "Buddies", "Cards", "Sprays", "Titles"];

pub fn view(_arg: Option<String>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let sub = cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify());
        let mut c = Collection { tab: 0, filter: 0, owned: Remote::Loading, prices: Rc::default(), search, _sub: sub, _tasks: vec![] };
        c.reload(cx);
        c
    }).into()
}

pub struct Collection {
    tab: usize,
    /// Skins: 0 owned, 1 wishlist, 2 all.
    filter: usize,
    owned: Remote<Rc<Owned>>,
    /// First skin level id → VP price in the store.
    prices: Rc<HashMap<String, i64>>,
    search: Entity<InputState>,
    _sub: Subscription,
    _tasks: Vec<Task<()>>,
}

/// Star that adds or removes a skin (uuid) from the wishlist.
pub fn wish_star(skin: &str, cx: &mut App) -> AnyElement {
    let skin = skin.to_lowercase();
    let on = notes(cx).wishlist.contains(&skin);
    let p = pal(cx);
    div().id(SharedString::from(format!("wish-{skin}"))).cursor_pointer().p_1()
        .child(svg().path(if on { "icons/star-fill.svg" } else { "icons/star.svg" }).size(px(16.)).text_color(if on { p.accent } else { p.muted }))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            update_notes(cx, |n| { if !n.wishlist.remove(&skin) { n.wishlist.insert(skin.clone()); } });
        })
        .into_any_element()
}

/// Section header: bold name, thin rule, optional count or note at the end.
pub fn section(t: impl Into<SharedString>, sub: Option<String>, cx: &App) -> Div {
    ui::section_head(t, sub.map(Into::into), px(15.), cx)
}

/// Area a skin or weapon render sits on, centred, inside a `tile`.
pub fn art_panel(h: Pixels, _cx: &App) -> Div {
    div().relative().w_full().h(h).flex().items_center().justify_center().px(px(16.))
}

/// Tile frame used by skin, gun and item grids: a card that fills its grid cell.
pub fn tile(cx: &App) -> Div {
    let p = pal(cx);
    v_flex().relative().w_full().min_w_0().rounded(px(12.)).overflow_hidden().bg(p.surface).border_1().border_color(p.line)
}

/// Bottom strip of a tile: name on the left, price or tag on the right, over a thin rule.
pub fn tile_foot(cx: &App) -> Div {
    h_flex().w_full().min_w_0().justify_between().items_center().gap_2().px(px(12.)).py(px(10.)).border_t_1().border_color(pal(cx).line)
}

/// Network image that fills the width it is given (object-fit: contain), `h` tall.
pub fn fit_img(url: &str, h: Pixels, cx: &mut App) -> AnyElement {
    match crate::asset_cache::image(url, cx) {
        Some(path) => img(path).w_full().h(h).object_fit(ObjectFit::Contain).into_any_element(),
        None => div().w_full().h(h).into_any_element(),
    }
}

/// Equal-width grid with the page's standard gap.
pub fn grid(cols: u16) -> Div { div().w_full().grid().grid_cols(cols).gap(px(12.)) }

/// Store prices are listed against a skin's first level.
fn prices(offers: &Value) -> HashMap<String, i64> {
    offers["Offers"].as_array().into_iter().flatten().filter_map(|o| {
        Some((o["Rewards"][0]["ItemID"].as_str()?.to_lowercase(), o["Cost"][VP].as_i64()?))
    }).collect()
}

fn s(v: &Value) -> &str { v.as_str().unwrap_or("") }

impl Collection {
    fn reload(&mut self, cx: &mut Context<Self>) {
        let (a1, a2) = (api(cx), api(cx));
        self._tasks = vec![
            load(cx, owned::fetch(a1), |this, r, _| this.owned.set(r.map(Rc::new))),
            load(cx, async move { a2.offers().await }, |this, r, _| if let Ok(v) = r { this.prices = Rc::new(prices(&v)); }),
        ];
    }

    fn skins(&self, o: &Owned, q: &str, cx: &mut Context<Self>) -> AnyElement {
        let c = content(cx);
        let p = pal(cx);
        let wish = notes(cx).wishlist.clone();
        let mut shown = 0;
        let mut total = 0;
        let mut groups = vec![];
        for w in &c.weapons.list {
            let tiles: Vec<(Value, bool)> = w["skins"].as_array().into_iter().flatten()
                .filter(|sk| sk["uuid"] != w["defaultSkinUuid"] && !owned::is_random(sk) && !s(&sk["displayName"]).starts_with("Standard"))
                .map(|sk| (sk.clone(), o.skin(sk, w)))
                .filter(|(sk, mine)| match self.filter { 0 => *mine, 1 => wish.contains(&s(&sk["uuid"]).to_lowercase()), _ => true })
                .filter(|(sk, _)| q.is_empty() || s(&sk["displayName"]).to_lowercase().contains(q))
                .collect();
            total += tiles.len();
            if tiles.is_empty() || shown >= MAX_TILES { continue }
            let take = tiles.len().min(MAX_TILES - shown);
            shown += take;
            let header = section(s(&w["displayName"]).to_string(), Some(tiles.len().to_string()), cx);
            let row = grid(5).children(tiles.into_iter().take(take).map(|(sk, mine)| {
                let id = s(&sk["uuid"]).to_lowercase();
                let first = sk["levels"][0]["uuid"].as_str().unwrap_or("").to_lowercase();
                let price = self.prices.get(&first).copied();
                let levels = sk["levels"].as_array().map_or(0, Vec::len);
                let lv = sk["levels"].as_array().into_iter().flatten().filter(|l| o.has(s(&l["uuid"]))).count();
                let chromas = sk["chromas"].as_array().map_or(0, Vec::len);
                let ch = (0..chromas).filter(|&i| o.chroma(&sk, w, i)).count();
                let img = sk["chromas"][0]["fullRender"].as_str().or(sk["displayIcon"].as_str()).unwrap_or("").to_string();
                let tier = sk["contentTierUuid"].as_str().map(|t| format!("https://media.valorant-api.com/contenttiers/{t}/displayicon.png"));
                let mut progress = vec![];
                if mine && levels > 1 { progress.push(format!("Lv {lv}/{levels}")); }
                if mine && chromas > 1 { progress.push(format!("Var {ch}/{chromas}")); }
                tile(cx)
                    .when(!mine, |d| d.opacity(0.6))
                    .child(h_flex().h(px(30.)).px(px(10.)).pt(px(8.)).justify_between().items_center()
                        .child(match tier { Some(t) => ui::net_img(&t, px(18.), px(18.), cx), None => div().into_any_element() })
                        .child(if mine { div().text_size(px(11.)).text_color(p.muted).child(progress.join(" · ")).into_any_element() } else { wish_star(&id, cx) }))
                    .child(art_panel(px(76.), cx).child(fit_img(&img, px(56.), cx)))
                    .child(tile_foot(cx)
                        .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(s(&sk["displayName"]).to_string()))
                        .child(div().flex_none().text_size(px(12.)).text_color(if price.is_some() { p.text } else { p.muted })
                            .child(match price { Some(n) => format!("{} VP", ui::thousands(n)), None => "Not sold".into() })))
            }));
            groups.push(v_flex().gap(px(10.)).child(header).child(row));
        }
        let empty = match self.filter {
            1 => "Star skins in All skins, the shop or the weapon inspector, and you'll get a notification when one is for sale.",
            _ => "Nothing matches.",
        };
        v_flex().gap(px(22.))
            .when(total == 0, |d| d.child(ui::card(cx).child(ui::muted(empty, cx))))
            .children(groups)
            .when(total > shown, |d| d.child(ui::muted(format!("Showing {shown} of {total}. Search to narrow it down."), cx)))
            .into_any_element()
    }

    /// Owned buddies, cards, sprays or titles as a grid.
    fn others(&self, o: &Owned, q: &str, cx: &mut Context<Self>) -> AnyElement {
        let c = content(cx);
        let p = pal(cx);
        // (name, image url)
        let items: Vec<(String, String)> = match self.tab {
            1 => c.buddies.list.iter().filter(|b| b["levels"].as_array().into_iter().flatten().any(|l| o.has(s(&l["uuid"]))))
                .map(|b| (s(&b["displayName"]).into(), s(&b["displayIcon"]).into())).collect(),
            2 => c.cards.list.iter().filter(|k| o.has(s(&k["uuid"]))).map(|k| (s(&k["displayName"]).into(), s(&k["smallArt"]).into())).collect(),
            3 => c.sprays.list.iter().filter(|k| o.has(s(&k["uuid"])))
                .map(|k| (s(&k["displayName"]).into(), k["fullTransparentIcon"].as_str().unwrap_or(s(&k["displayIcon"])).into())).collect(),
            _ => c.titles.list.iter().filter(|t| o.has(s(&t["uuid"])) && t["titleText"].is_string()).map(|t| (s(&t["titleText"]).into(), String::new())).collect(),
        };
        let items: Vec<_> = items.into_iter().filter(|(n, _)| q.is_empty() || n.to_lowercase().contains(q)).collect();
        let total = items.len();
        if total == 0 { return ui::card(cx).child(ui::muted("Nothing here yet.", cx)).into_any_element() }
        let grid = if self.tab == 4 {
            h_flex().flex_wrap().gap_2().children(items.into_iter().map(|(n, _)| ui::pill(n, p.text).px_3().py_1())).into_any_element()
        } else {
            let size = if self.tab == 2 { px(64.) } else { px(72.) };
            grid(6).children(items.into_iter().take(MAX_TILES).map(|(n, img)| {
                tile(cx)
                    .child(art_panel(px(100.), cx).child(ui::net_img(&img, size, size, cx)))
                    .child(tile_foot(cx).child(div().min_w_0().truncate().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).child(n)))
            })).into_any_element()
        };
        v_flex().gap_3().child(grid)
            .when(total > MAX_TILES, |d| d.child(ui::muted(format!("Showing {MAX_TILES} of {total}. Search to narrow it down."), cx)))
            .into_any_element()
    }
}

impl Render for Collection {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sub = Some("Everything you own, what your skins cost, and the ones you're waiting for.".into());
        let Some(o) = self.owned.ready().cloned() else {
            let page = ui::page_head(Some("Your locker"), "Collection", sub, None, cx);
            let h = cx.entity().downgrade();
            return ui::scroll("collection", page.child(ui::remote(&self.owned, move |_, cx| { h.update(cx, |t, cx| t.reload(cx)).ok(); }, cx, |_, _| div().into_any_element())));
        };
        let c = content(cx);
        let skins_owned = c.weapons.list.iter().flat_map(|w| w["skins"].as_array().into_iter().flatten().map(move |sk| (w, sk)))
            .filter(|(w, sk)| sk["uuid"] != w["defaultSkinUuid"] && !owned::is_random(sk) && o.skin(sk, w)).collect::<Vec<_>>();
        let value: i64 = skins_owned.iter().filter_map(|(_, sk)| self.prices.get(&s(&sk["levels"][0]["uuid"]).to_lowercase())).sum();
        let count = |t: &crate::content::Table| t.list.iter().filter(|x| o.has(s(&x["uuid"]))).count();
        let buddies = c.buddies.list.iter().filter(|b| b["levels"].as_array().into_iter().flatten().any(|l| o.has(s(&l["uuid"])))).count();
        let wishlist = notes(cx).wishlist.len();
        let kpis = ui::kpis(vec![
            (skins_owned.len().to_string().into(), "Skins".into()),
            (format!("{} VP", ui::thousands(value)).into(), "Store value".into()),
            (wishlist.to_string().into(), "Wishlist".into()),
        ], cx);
        let page = ui::page_head(Some("Your locker"), "Collection", sub, Some(kpis), cx);
        let p = pal(cx);
        // Underline tab bar: red rule under the active tab.
        let tabs = h_flex().gap(px(22.)).children(TABS.iter().enumerate().map(|(i, t)| {
            let on = i == self.tab;
            div().id(("coll-tab", i)).py(px(6.)).cursor_pointer().font_family(ui::LABEL).font_weight(FontWeight::SEMIBOLD).text_size(px(14.))
                .border_b(px(2.)).border_color(if on { p.accent } else { transparent_black() })
                .text_color(if on { p.text } else { p.muted }).hover(|s| s.text_color(p.text))
                .on_click(cx.listener(move |this, _, _, cx| { this.tab = i; cx.notify(); }))
                .child(t.to_string())
        }));
        let h = cx.entity().downgrade();
        let filter = ui::segmented("coll-filter", &["Owned", "Wishlist", "All skins"], self.filter, move |i, _, cx| { h.update(cx, |t, cx| { t.filter = i; cx.notify(); }).ok(); });
        let summary = [("Skins", skins_owned.len()), ("Buddies", buddies), ("Cards", count(&c.cards)), ("Sprays", count(&c.sprays)), ("Titles", count(&c.titles))]
            .map(|(k, v)| format!("{} {v}", k.to_uppercase())).join("   ·   ");
        let toolbar = ui::card(cx).gap_0()
            .child(h_flex().w_full().gap_4().items_center().pb(px(12.))
                .child(div().flex_1().min_w_0().child(Input::new(&self.search)))
                .when(self.tab == 0, |d| d.child(filter)))
            .child(h_flex().w_full().justify_between().items_end().border_t_1().border_color(p.line).pt(px(6.))
                .child(tabs)
                .child(div().font_family(ui::MONO).text_size(px(11.)).text_color(p.muted).child(summary)));
        let q = self.search.read(cx).value().trim().to_lowercase();
        let body = if self.tab == 0 { self.skins(&o, &q, cx) } else { self.others(&o, &q, cx) };
        ui::scroll("collection", page.child(v_flex().gap(px(22.)).child(toolbar).child(body)))
    }
}

// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}

#[cfg(test)]
mod tests {
    use serde_json::json;
    #[test]
    fn prices_by_first_level() {
        let v = json!({ "Offers": [{ "Rewards": [{ "ItemID": "L1" }], "Cost": { super::VP: 1775 } }, { "Rewards": [] }] });
        let m = super::prices(&v);
        assert_eq!(m.get("l1"), Some(&1775));
        assert_eq!(m.len(), 1);
    }
}
