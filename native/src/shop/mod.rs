//! Shop: wallet, featured bundles (art, items, prices, skin preview videos), the daily offers with time left, and the
//! Night Market with face-down cards. `init` watches the daily store once per rotation for wishlisted skins.
use crate::{
    api::VP,
    background::{api, shared},
    collection::{art_panel, section, tile, wish_star},
    content::{Content, content},
    progression::{item_info, left},
    rt::{self, Remote, load},
    store::{notes, settings, update_notes},
    theme::pal,
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, button::{Button, ButtonVariants}, h_flex, v_flex};
use serde_json::Value;
use std::{collections::BTreeSet, time::{Duration, Instant}};

pub fn view(_arg: Option<String>, _window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut s = Shop { store: Remote::Loading, wallet: Remote::Loading, fetched: Instant::now(), _tick: Task::ready(()), _tasks: vec![] };
        s.reload(cx);
        // Countdowns move every minute; a finished one means a new rotation, so fetch again.
        s._tick = rt::every(cx, Duration::from_secs(60), |this: &mut Shop, cx| {
            if this.store.ready().is_some_and(|st| rotations(st).into_iter().any(|r| this.secs(r) <= 0)) { this.reload(cx); }
            cx.notify();
        });
        s
    }).into()
}

pub struct Shop {
    store: Remote<Value>,
    wallet: Remote<Value>,
    fetched: Instant,
    _tick: Task<()>,
    _tasks: Vec<Task<()>>,
}

/// Remaining seconds of the daily offers, bundles and Night Market, as sent.
fn rotations(st: &Value) -> Vec<i64> {
    let mut v = vec![st["SkinsPanelLayout"]["SingleItemOffersRemainingDurationInSeconds"].as_i64()];
    v.push(st["BonusStore"]["BonusStoreRemainingDurationInSeconds"].as_i64());
    v.extend(bundles(st).iter().map(|b| b["DurationRemainingInSeconds"].as_i64()));
    v.into_iter().flatten().collect()
}

fn bundles(st: &Value) -> Vec<Value> {
    let fb = &st["FeaturedBundle"];
    fb["Bundles"].as_array().cloned().filter(|b| !b.is_empty()).or_else(|| fb["Bundle"].is_object().then(|| vec![fb["Bundle"].clone()])).unwrap_or_default()
}

/// Items of a bundle as (item type, item id, amount, base price, price). Handles both store layouts.
pub fn bundle_items(b: &Value) -> Vec<(String, String, i64, i64, i64)> {
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    if let Some(items) = b["Items"].as_array().filter(|i| !i.is_empty()) {
        return items.iter().map(|i| (s(&i["Item"]["ItemTypeID"]), s(&i["Item"]["ItemID"]), i["Item"]["Amount"].as_i64().unwrap_or(1),
            i["BasePrice"].as_i64().unwrap_or(0), i["DiscountedPrice"].as_i64().unwrap_or(0))).collect();
    }
    b["ItemOffers"].as_array().into_iter().flatten().filter_map(|o| {
        let r = o["Offer"]["Rewards"].get(0)?;
        let base = o["Offer"]["Cost"][VP].as_i64().unwrap_or(0);
        Some((s(&r["ItemTypeID"]), s(&r["ItemID"]), r["Quantity"].as_i64().unwrap_or(1), base, o["DiscountedCost"][VP].as_i64().unwrap_or(base)))
    }).collect()
}

/// (base, price) of a whole bundle: Riot's totals, else the sum of its items.
fn bundle_total(b: &Value) -> (i64, i64) {
    match (b["TotalBaseCost"][VP].as_i64(), b["TotalDiscountedCost"][VP].as_i64()) {
        (Some(base), Some(now)) => (base, now),
        _ => bundle_items(b).iter().fold((0, 0), |(a, c), i| (a + i.3, c + i.4)),
    }
}

/// Daily and Night Market offers whose skin is wished and not yet announced today: (key, message).
pub fn wish_hits(st: &Value, wishlist: &BTreeSet<String>, notified: &BTreeSet<String>, day: &str, skin_of: impl Fn(&str) -> Option<(String, String)>) -> Vec<(String, String)> {
    let daily = st["SkinsPanelLayout"]["SingleItemStoreOffers"].as_array().into_iter().flatten()
        .map(|o| (o["OfferID"].clone(), o["Rewards"][0]["ItemID"].clone(), o["Cost"][VP].as_i64(), "daily shop"));
    let night = st["BonusStore"]["BonusStoreOffers"].as_array().into_iter().flatten()
        .map(|o| (o["BonusOfferID"].clone(), o["Offer"]["Rewards"][0]["ItemID"].clone(), o["DiscountCosts"][VP].as_i64(), "Night Market"));
    daily.chain(night).filter_map(|(id, item, cost, place)| {
        let (skin, name) = skin_of(item.as_str()?)?;
        // Offer ids repeat across days, so the day is part of the key.
        let key = format!("{}:{day}", id.as_str()?);
        (wishlist.contains(&skin) && !notified.contains(&key))
            .then(|| (key, format!("{name} is in your {place} for {} VP", ui::thousands(cost.unwrap_or(0)))))
    }).collect()
}

fn vp_icon(size: Pixels, cx: &mut App) -> AnyElement {
    ui::net_img(&format!("https://media.valorant-api.com/currencies/{VP}/displayicon.png"), size, size, cx)
}

fn skin_of(c: &Content) -> impl Fn(&str) -> Option<(String, String)> + '_ {
    |id| c.skin(id).map(|(s, _)| (s["uuid"].as_str().unwrap_or("").to_lowercase(), s["displayName"].as_str().unwrap_or("").to_string()))
}

impl Shop {
    fn reload(&mut self, cx: &mut Context<Self>) {
        let (a1, a2) = (api(cx), api(cx));
        self._tasks = vec![
            load(cx, async move { a1.storefront().await }, |this, r, _| { this.fetched = Instant::now(); this.store.set(r); }),
            load(cx, async move { a2.wallet().await }, |this, r, _| this.wallet.set(r)),
        ];
    }
    fn secs(&self, sent: i64) -> i64 { sent - self.fetched.elapsed().as_secs() as i64 }

    fn bundle(&self, i: usize, b: &Value, cx: &mut App) -> AnyElement {
        let c = content(cx);
        let p = pal(cx);
        let info = c.bundles.get(b["DataAssetID"].as_str().unwrap_or(""));
        let name = info.and_then(|x| x["displayName"].as_str()).unwrap_or("Featured bundle").to_string();
        let art = info.and_then(|x| x["displayIcon2"].as_str().or(x["displayIcon"].as_str())).unwrap_or("").to_string();
        let (base, now) = bundle_total(b);
        let secs = self.secs(b["DurationRemainingInSeconds"].as_i64().unwrap_or(0));
        let items = bundle_items(b);
        let hero = div().relative().h(px(300.)).w_full().rounded(px(2.)).overflow_hidden().bg(p.bg2).border_1().border_color(p.line2)
            .child(div().absolute().inset_0().child(ui::net_img_cover(&art, cx)))
            .child(div().absolute().inset_0().bg(linear_gradient(90., linear_color_stop(p.bg.opacity(0.92), 0.), linear_color_stop(p.bg.opacity(0.), 0.6))))
            .child(div().absolute().inset_0().bg(linear_gradient(0., linear_color_stop(p.bg.opacity(0.85), 0.), linear_color_stop(p.bg.opacity(0.), 0.5))))
            .child(ui::notch(p.accent, px(26.)))
            .child(v_flex().absolute().bottom_0().left_0().p(px(28.)).gap_2()
                .child(h_flex().gap_2().child(ui::pill("Featured bundle", p.accent)).child(ui::pill(format!("{} left", left(secs)), p.text)))
                .child(ui::title(name, px(68.)).text_color(p.text))
                .child(h_flex().gap_3().items_center()
                    .child(vp_icon(px(24.), cx))
                    .child(ui::title(ui::thousands(now), px(40.)).text_color(p.text))
                    .when(base > now, |d| d.child(ui::title(ui::thousands(base), px(26.)).text_color(p.muted).line_through())
                        .child(ui::pill(format!("−{}%", (base - now) * 100 / base.max(1)), p.win)))));
        let rows: Vec<_> = items.into_iter().enumerate().map(|(j, (kind, id, amount, base, now))| {
            let (iname, icon) = item_info(&kind, &id, amount, &c);
            let videos = previews(&c, &id);
            h_flex().gap_3().items_center().py_1p5().border_b_1().border_color(p.line)
                .child(div().w(px(120.)).flex_none().child(art_panel(px(52.), cx).child(ui::net_img(&icon, px(108.), px(42.), cx))))
                .child(v_flex().flex_1().min_w_0().gap_1()
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(iname))
                    .when(!videos.is_empty(), |d| d.child(h_flex().flex_wrap().gap_1().children(videos.into_iter().enumerate().map(|(k, (label, url))| {
                        Button::new(SharedString::from(format!("bv-{i}-{j}-{k}"))).label(format!("▶ {label}")).xsmall().ghost()
                            .on_click(move |_, _, cx| cx.open_url(&url))
                    })))))
                .child(h_flex().gap_2().items_center()
                    .when(base > now, |d| d.child(div().text_sm().text_color(p.muted).line_through().child(ui::thousands(base))))
                    .child(if now == 0 { ui::title("Free", px(22.)).text_color(p.win) } else { ui::title(format!("{} VP", ui::thousands(now)), px(22.)).text_color(p.text) }))
        }).collect();
        v_flex().gap_3().child(hero).child(ui::card(cx).child(ui::label("In this bundle", cx)).children(rows)).into_any_element()
    }
}

/// "Play preview" targets for a skin (from any of its level/chroma ids): (label, video url).
fn previews(c: &Content, id: &str) -> Vec<(String, String)> {
    let Some((s, _)) = c.skin(id) else { return vec![] };
    let lv = s["levels"].as_array().into_iter().flatten().enumerate()
        .filter_map(|(i, l)| Some((format!("Level {}", i + 1), l["streamedVideo"].as_str()?.to_string())));
    let ch = s["chromas"].as_array().into_iter().flatten().skip(1)
        .filter_map(|c| Some((c["displayName"].as_str()?.rsplit('(').next()?.trim_end_matches(')').trim().to_string(), c["streamedVideo"].as_str()?.to_string())));
    lv.chain(ch).collect()
}

/// A skin offer tile: art, tier, name, price (with the old price and discount for the Night Market), wishlist star.
fn skin_tile(key: String, level: &str, cost: i64, was: Option<(i64, i64)>, cx: &mut App) -> AnyElement {
    let c = content(cx);
    let p = pal(cx);
    let (skin, _) = match c.skin(level) { Some(s) => s, None => return ui::card(cx).w(px(240.)).child(ui::muted("Unknown item", cx)).into_any_element() };
    let lvl = skin["levels"].as_array().into_iter().flatten().find(|l| l["uuid"].as_str().is_some_and(|u| u.eq_ignore_ascii_case(level)));
    let img = lvl.and_then(|l| l["displayIcon"].as_str()).or(skin["displayIcon"].as_str()).or(skin["chromas"][0]["fullRender"].as_str()).unwrap_or("").to_string();
    let tier = skin["contentTierUuid"].as_str().map(|t| format!("https://media.valorant-api.com/contenttiers/{t}/displayicon.png"));
    let sid = skin["uuid"].as_str().unwrap_or("").to_string();
    let video = previews(&c, level).pop();
    let name = skin["displayName"].as_str().unwrap_or("").to_string();
    tile(px(250.), cx)
        .child(art_panel(px(150.), cx)
            .child(ui::net_img(&img, px(222.), px(96.), cx))
            .children(tier.map(|t| div().absolute().top(px(8.)).left(px(8.)).child(ui::net_img(&t, px(22.), px(22.), cx))))
            .child(div().absolute().top(px(4.)).right(px(4.)).child(wish_star(&sid, cx))))
        .child(v_flex().p(px(14.)).gap_2()
            .child(ui::title(name, px(24.)).text_color(p.text).truncate())
            .child(h_flex().gap_2().items_center()
                .child(vp_icon(px(18.), cx))
                .child(ui::title(ui::thousands(cost), px(30.)).text_color(p.text))
                .children(was.map(|(old, pct)| h_flex().gap_2().items_center().child(div().text_sm().text_color(p.muted).line_through().child(ui::thousands(old))).child(ui::pill(format!("−{pct}%"), p.win))))
                .child(div().flex_1())
                .children(video.map(|(_, url)| Button::new(SharedString::from(key)).label("▶ Preview").xsmall().ghost().on_click(move |_, _, cx| cx.open_url(&url))))))
        .into_any_element()
}

impl Render for Shop {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let actions = Button::new("refresh").label("Refresh").on_click(cx.listener(|this, _, _, cx| this.reload(cx))).into_any_element();
        let page = ui::page_col("Shop", None, Some(actions), cx);
        let wallet = match &self.wallet {
            Remote::Ready(w) => h_flex().gap_3().children([(VP, "VP"), (crate::api::RADIANITE, "Radianite"), (crate::api::KC, "Kingdom Credits")].map(|(id, label)| {
                h_flex().gap_2().items_center().px_3().py_1p5().rounded(px(2.)).bg(p.surface.opacity(0.88)).border_1().border_color(p.line)
                    .child(ui::net_img(&format!("https://media.valorant-api.com/currencies/{id}/displayicon.png"), px(18.), px(18.), cx))
                    .child(ui::title(ui::thousands(w["Balances"][id].as_i64().unwrap_or(0)), px(24.)).text_color(p.text))
                    .child(ui::label(label, cx))
            })).into_any_element(),
            _ => div().into_any_element(),
        };
        let Some(st) = self.store.ready().cloned() else {
            let h = cx.entity().downgrade();
            return ui::scroll("shop", page.child(wallet).child(ui::remote(&self.store, move |_, cx| { h.update(cx, |t, cx| t.reload(cx)).ok(); }, cx, |_, _| div().into_any_element())));
        };
        let bundles: Vec<AnyElement> = bundles(&st).iter().enumerate().map(|(i, b)| self.bundle(i, b, cx)).collect();
        let daily = &st["SkinsPanelLayout"];
        let daily_left = self.secs(daily["SingleItemOffersRemainingDurationInSeconds"].as_i64().unwrap_or(0));
        let offers: Vec<AnyElement> = daily["SingleItemStoreOffers"].as_array().into_iter().flatten().enumerate().map(|(i, o)| {
            skin_tile(format!("d-{i}"), o["Rewards"][0]["ItemID"].as_str().unwrap_or(""), o["Cost"][VP].as_i64().unwrap_or(0), None, cx)
        }).collect();
        let head = |t: &str, sub: String, cx: &App| section(t.to_string(), Some(sub), cx);
        let mut body = page.child(wallet).children(bundles)
            .child(head("Daily offers", format!("refreshes in {}", left(daily_left)), cx))
            .child(h_flex().flex_wrap().items_start().gap_3().children(offers));
        if let Some(night) = st["BonusStore"]["BonusStoreOffers"].as_array().filter(|n| !n.is_empty()) {
            let ends = self.secs(st["BonusStore"]["BonusStoreRemainingDurationInSeconds"].as_i64().unwrap_or(0));
            let revealed = notes(cx).revealed.clone();
            let cards: Vec<AnyElement> = night.iter().enumerate().map(|(i, o)| {
                let id = o["BonusOfferID"].as_str().unwrap_or("").to_string();
                if revealed.contains(&id) {
                    let was = o["Offer"]["Cost"][VP].as_i64().unwrap_or(0);
                    skin_tile(format!("n-{i}"), o["Offer"]["Rewards"][0]["ItemID"].as_str().unwrap_or(""), o["DiscountCosts"][VP].as_i64().unwrap_or(0),
                        Some((was, o["DiscountPercent"].as_i64().unwrap_or(0))), cx)
                } else {
                    // Sealed card: face-down until clicked.
                    v_flex().id(("night", i)).relative().w(px(250.)).h(px(260.)).overflow_hidden().items_center().justify_center().gap_2()
                        .rounded(px(2.)).cursor_pointer().border_1().border_color(p.accent.opacity(0.35))
                        .bg(linear_gradient(160., linear_color_stop(p.surface2, 0.), linear_color_stop(p.bg2, 1.)))
                        .hover(|s| s.border_color(p.accent))
                        .child(ui::notch(p.accent, px(26.)))
                        .child(ui::title("?", px(96.)).text_color(p.accent))
                        .child(ui::label("Sealed · click to reveal", cx))
                        .child(div().absolute().bottom_0().left_0().w_full().h(px(3.)).bg(p.accent))
                        .on_click(move |_, _, cx| update_notes(cx, |n| { n.revealed.insert(id.clone()); }))
                        .into_any_element()
                }
            }).collect();
            body = body.child(head("Night Market", format!("ends in {}", left(ends)), cx)).child(h_flex().flex_wrap().items_start().gap_3().children(cards));
        }
        ui::scroll("shop", body)
    }
}

/// Checks the daily store once per rotation and sends a Windows notification for wishlisted skins (Settings → wishlist alerts).
pub fn init(cx: &mut App) {
    cx.spawn(async move |cx| loop {
        // Some(api) when a check is due; otherwise how long to wait.
        let job = cx.update(|cx| {
            let ready = matches!(shared(cx).overview, Remote::Ready(_)) && !content(cx).skins.is_empty();
            (ready && settings(cx).wishlist_notify && !notes(cx).wishlist.is_empty()).then(|| api(cx))
        });
        let mut wait = 60;
        if let Some(a) = job {
            let r = rt::rt().spawn(async move { a.storefront().await }).await.unwrap_or_else(|e| Err(e.to_string()));
            wait = match r {
                Ok(st) => cx.update(|cx| {
                    let c = content(cx);
                    let n = notes(cx);
                    let day = chrono::Local::now().format("%Y-%m-%d").to_string();
                    let hits = wish_hits(&st, &n.wishlist, &n.notified, &day, skin_of(&c));
                    for (_, msg) in &hits { ui::system_notify(cx, "Wishlist skin for sale", msg.clone()); }
                    if !hits.is_empty() { update_notes(cx, |n| n.notified.extend(hits.into_iter().map(|h| h.0))); }
                    // Next look just after the daily rotation.
                    st["SkinsPanelLayout"]["SingleItemOffersRemainingDurationInSeconds"].as_i64().unwrap_or(3600).clamp(60, 86400) as u64 + 60
                }),
                Err(_) => 600,
            };
        }
        cx.background_executor().timer(Duration::from_secs(wait)).await;
    }).detach();
}

#[cfg(test)]
mod tests {
    use super::{BTreeSet, bundle_items, bundle_total, wish_hits, VP};
    use serde_json::json;

    #[test]
    fn wishlist_hits_once_per_day() {
        let st = json!({
            "SkinsPanelLayout": { "SingleItemStoreOffers": [
                { "OfferID": "o1", "Rewards": [{ "ItemID": "lvl-a" }], "Cost": { VP: 1775 } },
                { "OfferID": "o2", "Rewards": [{ "ItemID": "lvl-b" }], "Cost": { VP: 875 } },
            ] },
            "BonusStore": { "BonusStoreOffers": [{ "BonusOfferID": "n1", "Offer": { "Rewards": [{ "ItemID": "lvl-b" }] }, "DiscountCosts": { VP: 500 } }] },
        });
        let skin = |id: &str| Some((id.trim_start_matches("lvl-").to_string(), format!("Skin {id}")));
        let wish: BTreeSet<String> = ["b".to_string()].into();
        let hits = wish_hits(&st, &wish, &BTreeSet::new(), "2026-12-02", skin);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].0, "o2:2026-12-02");
        assert!(hits[1].1.contains("Night Market for 500 VP"));
        let seen: BTreeSet<String> = hits.into_iter().map(|h| h.0).collect();
        assert!(wish_hits(&st, &wish, &seen, "2026-12-02", skin).is_empty());
        assert_eq!(wish_hits(&st, &wish, &seen, "2026-12-03", skin).len(), 2);
    }

    #[test]
    fn bundle_items_both_layouts() {
        let old = json!({ "Items": [{ "Item": { "ItemTypeID": "t", "ItemID": "i", "Amount": 1 }, "BasePrice": 1775, "DiscountedPrice": 1420 }] });
        assert_eq!(bundle_items(&old), vec![("t".into(), "i".into(), 1, 1775, 1420)]);
        assert_eq!(bundle_total(&old), (1775, 1420));
        let new = json!({ "ItemOffers": [{ "Offer": { "Rewards": [{ "ItemTypeID": "t", "ItemID": "j", "Quantity": 1 }], "Cost": { VP: 100 } }, "DiscountedCost": { VP: 80 } }],
            "TotalBaseCost": { VP: 100 }, "TotalDiscountedCost": { VP: 80 } });
        assert_eq!(bundle_items(&new)[0].4, 80);
        assert_eq!(bundle_total(&new), (100, 80));
    }
}
