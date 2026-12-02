//! Shop: wallet, featured bundles (art, items, prices, skin preview videos), the daily offers with time left, and the
//! Night Market with face-down cards. `init` watches the daily store once per rotation for wishlisted skins.
use crate::{
    api::VP,
    background::{api, shared},
    collection::wish_star,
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
        let art = info.and_then(|x| x["displayIcon"].as_str()).unwrap_or("").to_string();
        let (base, now) = bundle_total(b);
        let secs = self.secs(b["DurationRemainingInSeconds"].as_i64().unwrap_or(0));
        let items = bundle_items(b);
        let hero = div().relative().h(px(220.)).rounded(px(16.)).overflow_hidden().bg(p.surface).border_1().border_color(p.line)
            .child(div().absolute().inset_0().child(ui::net_img_cover(&art, cx)))
            .child(div().absolute().inset_0().bg(linear_gradient(0., linear_color_stop(p.bg.opacity(0.92), 0.), linear_color_stop(p.bg.opacity(0.), 0.6))))
            .child(v_flex().absolute().bottom_0().left_0().p(px(22.)).gap_1()
                .child(ui::label(format!("Featured bundle · {} left", left(secs)), cx))
                .child(div().text_size(px(30.)).font_weight(FontWeight::BOLD).child(name))
                .child(h_flex().gap_2().items_center()
                    .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).text_color(p.gilt).child(format!("{} VP", ui::thousands(now))))
                    .when(base > now, |d| d.child(div().text_color(p.muted).line_through().child(ui::thousands(base)))
                        .child(ui::pill(format!("−{}%", (base - now) * 100 / base.max(1)), p.win)))));
        let rows: Vec<_> = items.into_iter().enumerate().map(|(j, (kind, id, amount, base, now))| {
            let (iname, icon) = item_info(&kind, &id, amount, &c);
            let videos = previews(&c, &id);
            h_flex().gap_3().items_center().py_1p5().border_b_1().border_color(p.line)
                .child(div().w(px(90.)).h(px(40.)).flex().items_center().justify_center().child(ui::net_img(&icon, px(86.), px(38.), cx)))
                .child(v_flex().flex_1().min_w_0()
                    .child(div().text_sm().child(iname))
                    .when(!videos.is_empty(), |d| d.child(h_flex().flex_wrap().gap_1().children(videos.into_iter().enumerate().map(|(k, (label, url))| {
                        Button::new(SharedString::from(format!("bv-{i}-{j}-{k}"))).label(format!("▶ {label}")).xsmall().ghost()
                            .on_click(move |_, _, cx| cx.open_url(&url))
                    })))))
                .child(h_flex().gap_2().text_sm()
                    .when(base > now, |d| d.child(div().text_color(p.muted).line_through().child(ui::thousands(base))))
                    .child(div().text_color(if now == 0 { p.win } else { p.text }).child(if now == 0 { "Free".to_string() } else { format!("{} VP", ui::thousands(now)) })))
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
    v_flex().w(px(240.)).gap_2().p(px(14.)).rounded(px(12.)).bg(p.surface).border_1().border_color(p.line)
        .child(h_flex().justify_between().items_center()
            .child(tier.map(|t| ui::net_img(&t, px(20.), px(20.), cx)).unwrap_or_else(|| div().into_any_element()))
            .child(wish_star(&sid, cx)))
        .child(div().h(px(76.)).flex().items_center().justify_center().child(ui::net_img(&img, px(210.), px(70.), cx)))
        .child(div().font_weight(FontWeight::MEDIUM).child(skin["displayName"].as_str().unwrap_or("").to_string()))
        .child(h_flex().gap_2().items_center()
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.gilt).child(format!("{} VP", ui::thousands(cost))))
            .children(was.map(|(old, pct)| h_flex().gap_2().child(div().text_sm().text_color(p.muted).line_through().child(ui::thousands(old))).child(ui::pill(format!("−{pct}%"), p.win))))
            .child(div().flex_1())
            .children(video.map(|(_, url)| Button::new(SharedString::from(key)).label("▶ Preview").xsmall().ghost().on_click(move |_, _, cx| cx.open_url(&url)))))
        .into_any_element()
}

impl Render for Shop {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let actions = Button::new("refresh").label("Refresh").on_click(cx.listener(|this, _, _, cx| this.reload(cx))).into_any_element();
        let page = ui::page_col("Shop", None, Some(actions), cx);
        let wallet = match &self.wallet {
            Remote::Ready(w) => h_flex().gap_3().children([(VP, "VP"), (crate::api::RADIANITE, "Radianite"), (crate::api::KC, "Kingdom Credits")].map(|(id, label)| {
                h_flex().gap_2().items_center().px_3().py_1p5().rounded(px(10.)).bg(p.surface).border_1().border_color(p.line)
                    .child(ui::net_img(&format!("https://media.valorant-api.com/currencies/{id}/displayicon.png"), px(18.), px(18.), cx))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(ui::thousands(w["Balances"][id].as_i64().unwrap_or(0))))
                    .child(ui::muted(label, cx))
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
        let head = |t: &str, sub: String, cx: &App| h_flex().gap_3().items_end().child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(t.to_string())).child(ui::muted(sub, cx));
        let mut body = page.child(wallet).children(bundles)
            .child(head("Daily offers", format!("refreshes in {}", left(daily_left)), cx))
            .child(h_flex().flex_wrap().gap_3().children(offers));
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
                    v_flex().id(("night", i)).w(px(240.)).h(px(206.)).items_center().justify_center().gap_2().rounded(px(12.)).cursor_pointer()
                        .bg(p.surface2).border_1().border_color(p.accent.opacity(0.35)).hover(|s| s.border_color(p.accent))
                        .child(div().text_size(px(44.)).font_weight(FontWeight::BOLD).text_color(p.accent).child("?"))
                        .child(ui::muted("Click to reveal", cx))
                        .on_click(move |_, _, cx| update_notes(cx, |n| { n.revealed.insert(id.clone()); }))
                        .into_any_element()
                }
            }).collect();
            body = body.child(head("Night Market", format!("ends in {}", left(ends)), cx)).child(h_flex().flex_wrap().gap_3().children(cards));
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
