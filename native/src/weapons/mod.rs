//! Weapons: every gun with its stats, and an inspector for one gun: damage by range, its skins with levels and
//! chromas (what you own, what an upgrade costs, preview videos), and equipping a skin, chroma or buddy.
//! Works offline; ownership and equipping need the Riot Client.
use crate::{
    background::{api, shared},
    collection::{art_panel, fit_img, grid, section, tile, tile_foot, wish_star},
    content::content,
    loadouts::owned::{self, Owned},
    rt::{Remote, load},
    theme::pal,
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, button::{Button, ButtonVariants}, h_flex, v_flex};
use serde_json::Value;
use std::{collections::HashMap, rc::Rc};

pub fn view(arg: Option<String>, _window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut w = Weapons { weapon: arg.map(|a| a.to_lowercase()), skin: None, buddies: false, owned: Remote::Loading, costs: Rc::default(), _tasks: vec![] };
        w.reload(cx);
        w
    }).into()
}

pub struct Weapons {
    weapon: Option<String>,
    skin: Option<String>,
    buddies: bool,
    owned: Remote<Rc<Owned>>,
    /// Item id (skin level / chroma) → Radianite to unlock it.
    costs: Rc<HashMap<String, i64>>,
    _tasks: Vec<Task<()>>,
}

/// Unlock price of every skin level and chroma, keyed by the item the upgrade gives.
pub fn upgrade_costs(v: &Value) -> HashMap<String, i64> {
    let mut m = HashMap::new();
    for d in v["Definitions"].as_array().into_iter().flatten() {
        for sg in d["Sidegrades"].as_array().into_iter().flatten() {
            for o in sg["Options"].as_array().into_iter().flatten() {
                let Some(cost) = o["Cost"]["Amount"].as_i64().filter(|c| *c > 0) else { continue };
                for r in o["Rewards"].as_array().into_iter().flatten() {
                    if let Some(id) = r["ItemID"].as_str() { m.insert(id.to_lowercase(), cost); }
                }
            }
        }
    }
    m
}

/// "EWallPenetrationDisplayType::Medium" → "Medium".
fn tail(s: &Value) -> String { s.as_str().unwrap_or("").rsplit("::").next().unwrap_or("").to_string() }

/// Reading order of a weapon category ("Sidearm", "SMG", …); unknown ones go last.
fn order(kind: &str) -> usize {
    ["Sidearm", "SMG", "Shotgun", "Melee", "Rifle", "Sniper", "Heavy"].iter().position(|k| *k == kind).unwrap_or(7)
}

/// Four equal columns of category groups, each headed by its name and count.
pub fn columns(cols: Vec<Vec<(String, Vec<AnyElement>)>>, cx: &App) -> AnyElement {
    h_flex().w_full().items_start().gap(px(14.)).children(cols.into_iter().map(|groups| {
        v_flex().flex_1().min_w_0().gap(px(18.)).children(groups.into_iter().map(|(cat, tiles)| {
            let n = tiles.len().to_string();
            v_flex().gap(px(10.)).child(section(cat, Some(n), cx)).children(tiles)
        }))
    })).into_any_element()
}

/// Weapons grouped by category (cheapest first) and laid out in four columns, as in the buy menu:
/// sidearms | SMGs, shotguns, melee | rifles | snipers, machine guns.
pub fn by_column(list: &[Value]) -> [Vec<(String, Vec<Value>)>; 4] {
    let mut groups: Vec<(usize, String, Vec<Value>)> = vec![];
    for w in list {
        let kind = tail(&w["category"]);
        let cat = w["shopData"]["categoryText"].as_str().map(String::from).unwrap_or_else(|| kind.clone());
        match groups.iter_mut().find(|(_, g, _)| *g == cat) {
            Some(g) => g.2.push(w.clone()),
            None => groups.push((order(&kind), cat, vec![w.clone()])),
        }
    }
    groups.sort_by_key(|g| g.0);
    let mut cols: [Vec<(String, Vec<Value>)>; 4] = Default::default();
    for (o, cat, mut ws) in groups {
        ws.sort_by_key(|w| w["shopData"]["cost"].as_i64().unwrap_or(0));
        cols[[0, 1, 1, 1, 2, 3, 3, 3][o]].push((cat, ws));
    }
    cols
}

impl Weapons {
    fn reload(&mut self, cx: &mut Context<Self>) {
        let (a1, a2) = (api(cx), api(cx));
        self._tasks = vec![
            load(cx, owned::fetch(a1), |this, r, _| this.owned.set(r.map(Rc::new))),
            load(cx, async move { a2.item_upgrades().await }, |this, r, _| if let Ok(v) = r { this.costs = Rc::new(upgrade_costs(&v)); }),
        ];
    }

    fn catalog(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = content(cx);
        let p = pal(cx);
        let cols = by_column(&c.weapons.list);
        if cols.iter().all(Vec::is_empty) { return ui::muted("Loading weapon data…", cx).into_any_element() }
        let cols: Vec<Vec<(String, Vec<AnyElement>)>> = cols.into_iter().map(|groups| groups.into_iter().map(|(cat, ws)| {
            let tiles: Vec<AnyElement> = ws.into_iter().map(|w| {
                let id = w["uuid"].as_str().unwrap_or_default().to_lowercase();
                let name = w["displayName"].as_str().unwrap_or("").to_string();
                let st = &w["weaponStats"];
                let line = if st.is_null() { "Close range".to_string() } else {
                    format!("{} mag · {} pen", st["magazineSize"], tail(&st["wallPenetration"]))
                };
                let cost = w["shopData"]["cost"].as_i64().unwrap_or(0);
                // Sidearms are drawn smaller, so guns keep roughly their in-game size against each other.
                let art = if tail(&w["category"]) == "Sidearm" { px(46.) } else { px(60.) };
                tile(cx).id(SharedString::from(format!("w-{id}"))).cursor_pointer()
                    .hover(|s| s.bg(p.surface2).border_color(p.line2))
                    .on_click(cx.listener(move |this, _, _, cx| { this.weapon = Some(id.clone()); this.skin = None; this.buddies = false; cx.notify(); }))
                    .child(h_flex().px(px(12.)).pt(px(10.)).justify_between().items_center().gap_2()
                        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(name.clone()))
                        .child(div().min_w_0().truncate().text_size(px(11.)).text_color(p.muted).child(line)))
                    .child(art_panel(px(84.), cx).child(fit_img(w["displayIcon"].as_str().unwrap_or(""), art, cx)))
                    .child(tile_foot(cx)
                        .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(name))
                        .child(div().flex_none().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(if cost > 0 { p.text } else { p.muted })
                            .child(if cost > 0 { format!("{} ¤", ui::thousands(cost)) } else { "Free".into() })))
                    .into_any_element()
            }).collect();
            (cat, tiles)
        }).collect()).collect();
        columns(cols, cx)
    }

    fn inspector(&self, w: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let st = &w["weaponStats"];
        let c = content(cx);
        // Largest value of a stat across all guns, so bars compare guns with each other.
        let top = |k: &str| c.weapons.list.iter().filter_map(|x| x["weaponStats"][k].as_f64()).fold(0f64, f64::max).max(0.001);
        let top_cost = c.weapons.list.iter().filter_map(|x| x["shopData"]["cost"].as_f64()).fold(0f64, f64::max).max(1.);
        let cost = w["shopData"]["cost"].as_i64().unwrap_or(0);
        // (name, value, bar fill 0..1)
        let mut stats: Vec<(&str, String, Option<f64>)> = vec![("Cost", format!("{cost}"), Some(cost as f64 / top_cost))];
        if !st.is_null() {
            let f = |k: &str| st[k].as_f64().unwrap_or(0.);
            stats.extend([
                ("Fire rate /s", format!("{:.2}", f("fireRate")), Some(f("fireRate") / top("fireRate"))),
                ("Magazine", format!("{}", st["magazineSize"].as_i64().unwrap_or(0)), Some(f("magazineSize") / top("magazineSize"))),
                ("Reload s", format!("{:.2}", f("reloadTimeSeconds")), Some(f("reloadTimeSeconds") / top("reloadTimeSeconds"))),
                ("Equip s", format!("{:.2}", f("equipTimeSeconds")), Some(f("equipTimeSeconds") / top("equipTimeSeconds"))),
                ("Run speed", format!("{:.0}%", f("runSpeedMultiplier") * 100.), Some(f("runSpeedMultiplier"))),
                ("Wall penetration", tail(&st["wallPenetration"]), None),
                ("First shot spread", format!("{:.2}°", f("firstBulletAccuracy")), None),
            ]);
            if st["shotgunPelletCount"].as_i64().unwrap_or(1) > 1 { stats.push(("Pellets", st["shotgunPelletCount"].to_string(), None)); }
            if let Some(z) = st["adsStats"]["zoomMultiplier"].as_f64() { stats.push(("Zoom", format!("{z:.2}×"), None)); }
        }
        let ranges = st["damageRanges"].as_array().cloned().unwrap_or_default();
        // Hero: the selected skin (or the base gun) centred in a card, over the skin's wallpaper when it has one.
        let sel = self.skin.as_ref().and_then(|s| c.skins.get(s).map(|(_, v)| v.clone()));
        let render = sel.as_ref().and_then(|s| s["chromas"][0]["fullRender"].as_str().or(s["displayIcon"].as_str()))
            .or(w["displayIcon"].as_str()).unwrap_or("").to_string();
        let wall = sel.as_ref().and_then(|s| s["wallpaper"].as_str()).unwrap_or("").to_string();
        let hero = ui::card(cx).h(px(260.)).overflow_hidden().items_center().justify_center()
            .when(!wall.is_empty(), |d| d.child(div().absolute().inset_0().opacity(0.22).child(ui::net_img_cover(&wall, cx))))
            .child(div().w(relative(0.7)).child(fit_img(&render, px(200.), cx)));
        let stat_card = ui::card(cx).flex_1().min_w_0().gap_3()
            .child(section("Stats", None, cx))
            .child(grid(3).gap_y(px(18.)).children(stats.into_iter().map(|(k, v, fill)| {
                v_flex().min_w_0().gap_1().child(ui::label(k, cx)).child(ui::title(v, px(22.)).text_color(p.text))
                    .children(fill.map(|f| ui::bar(f as f32, p.accent, cx)))
            })));
        let damage = (!ranges.is_empty()).then(|| {
            let row = |a: AnyElement, b: AnyElement, c: AnyElement, d: AnyElement| h_flex().py(px(10.)).items_center()
                .child(div().flex_1().child(a)).child(div().w(px(80.)).flex().justify_end().child(b))
                .child(div().w(px(80.)).flex().justify_end().child(c)).child(div().w(px(80.)).flex().justify_end().child(d));
            let num = |n: String, col: Hsla| ui::title(n, px(19.)).text_color(col).into_any_element();
            ui::card(cx).flex_1().min_w_0().gap_0().child(div().pb_2().child(section("Damage by range", Some(if ranges.len() == 1 { "1 band".into() } else { format!("{} bands", ranges.len()) }), cx)))
                .child(row(ui::label("Range", cx).into_any_element(), ui::label("Head", cx).into_any_element(), ui::label("Body", cx).into_any_element(), ui::label("Legs", cx).into_any_element()))
                .children(ranges.iter().map(|r| {
                    let n = |k: &str| format!("{:.0}", r[k].as_f64().unwrap_or(0.));
                    v_flex().child(ui::rule(cx)).child(row(div().text_sm().text_color(p.muted).child(format!("{}–{} m", n("rangeStartMeters"), n("rangeEndMeters"))).into_any_element(),
                        num(n("headDamage"), p.accent), num(n("bodyDamage"), p.text), num(n("legDamage"), p.muted)))
                }))
        });
        let equipped = self.equipped(w, cx);
        let skins = self.skins(w, cx);
        let detail = self.skin.as_ref().and_then(|s| content(cx).skins.get(s).map(|(_, v)| v.clone())).map(|s| self.skin_detail(w, &s, cx));
        v_flex().gap(px(16.)).child(hero)
            .child(h_flex().gap(px(16.)).items_stretch().child(stat_card).children(damage))
            .children(equipped).children(detail).child(skins).into_any_element()
    }

    /// Your current skin and buddy on this gun, with the buddy picker.
    fn equipped(&self, w: &Value, cx: &mut Context<Self>) -> Option<AnyElement> {
        let lo = shared(cx).loadout.ready()?.clone();
        let owned = self.owned.ready()?.clone();
        let wid = w["uuid"].as_str()?.to_lowercase();
        let g = lo["Guns"].as_array()?.iter().find(|g| g["ID"].as_str().is_some_and(|i| i.to_lowercase() == wid))?.clone();
        let c = content(cx);
        let p = pal(cx);
        let skin = c.skin(g["SkinID"].as_str().unwrap_or_default()).and_then(|(s, _)| s["displayName"].as_str()).unwrap_or("Standard").to_string();
        let buddy = g["CharmID"].as_str().and_then(|b| c.buddy(b)).cloned();
        let open = self.buddies;
        let mut card = ui::card(cx)
            .child(h_flex().justify_between().items_center()
                .child(v_flex().gap_1().child(ui::label("Equipped", cx)).child(ui::title(skin, px(20.)).text_color(p.text)))
                .child(h_flex().gap_2().items_center()
                    .children(buddy.as_ref().map(|b| h_flex().gap_2().items_center()
                        .child(ui::net_img(b["displayIcon"].as_str().unwrap_or(""), px(32.), px(32.), cx))
                        .child(ui::muted(b["displayName"].as_str().unwrap_or("").to_string(), cx))))
                    .child(Button::new("buddy-toggle").label(if open { "Close" } else if buddy.is_some() { "Change buddy" } else { "Add buddy" }).small()
                        .on_click(cx.listener(|this, _, _, cx| { this.buddies = !this.buddies; cx.notify(); })))
                    .when(buddy.is_some(), |d| {
                        let (lo, o, wid) = (lo.clone(), owned.clone(), wid.clone());
                        d.child(Button::new("buddy-remove").label("Remove").small().ghost().on_click(move |_, window, cx| {
                            if let Some(l) = owned::equip_buddy(&lo, &wid, None, &o) { owned::put(l, window, cx); }
                        }))
                    })));
        if open {
            let mut seen = std::collections::HashSet::new();
            let mine: Vec<(Value, String)> = owned.buddies.iter().filter(|(lv, _)| seen.insert(lv.clone()))
                .filter_map(|(lv, _)| Some((c.buddy(lv)?.clone(), lv.clone()))).collect();
            card = card.child(if mine.is_empty() { ui::muted("You don't own any buddies yet.", cx).into_any_element() } else {
                h_flex().flex_wrap().gap_2().children(mine.into_iter().enumerate().map(|(i, (b, lv))| {
                    let (lo, o, wid) = (lo.clone(), owned.clone(), wid.clone());
                    let bid = b["uuid"].as_str().unwrap_or_default().to_string();
                    v_flex().id(("buddy", i)).w(px(96.)).items_center().gap_1().p_2().rounded(px(8.)).cursor_pointer()
                        .border_1().border_color(p.line).hover(|s| s.bg(p.surface2))
                        .child(ui::net_img(b["displayIcon"].as_str().unwrap_or(""), px(48.), px(48.), cx))
                        .child(div().text_xs().text_center().text_color(p.muted).child(b["displayName"].as_str().unwrap_or("").to_string()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            match owned::equip_buddy(&lo, &wid, Some((&bid, &lv)), &o) {
                                Some(l) => { owned::put(l, window, cx); this.buddies = false; }
                                None => ui::toast(window, cx, "Every copy of that buddy is already on another gun."),
                            }
                            cx.notify();
                        }))
                })).into_any_element()
            });
        }
        Some(card.into_any_element())
    }

    fn skins(&self, w: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let owned = self.owned.ready().cloned();
        let mut list: Vec<(Value, bool)> = w["skins"].as_array().into_iter().flatten().filter(|s| !owned::is_random(s))
            .map(|s| (s.clone(), owned.as_ref().is_some_and(|o| o.skin(s, w)))).collect();
        list.sort_by_key(|(_, mine)| !*mine);
        let have = list.iter().filter(|(_, m)| *m).count();
        let sub = if owned.is_some() { format!("{} skins · you own {have}", list.len()) } else { format!("{} skins", list.len()) };
        let sel = self.skin.clone();
        v_flex().gap(px(12.))
            .child(section("Skins", Some(sub), cx))
            .child(grid(4).children(list.into_iter().map(|(s, mine)| {
                let id = s["uuid"].as_str().unwrap_or_default().to_lowercase();
                let img = s["chromas"][0]["fullRender"].as_str().or(s["displayIcon"].as_str()).unwrap_or("").to_string();
                let tier = s["contentTierUuid"].as_str().map(|t| format!("https://media.valorant-api.com/contenttiers/{t}/displayicon.png"));
                let on = sel.as_deref() == Some(id.as_str());
                let pick = id.clone();
                tile(cx).id(SharedString::from(format!("s-{id}"))).cursor_pointer()
                    .when(on, |d| d.border_color(p.accent)).hover(|st| st.bg(p.surface2).border_color(p.line2))
                    .when(owned.is_some() && !mine, |d| d.opacity(0.6))
                    .on_click(cx.listener(move |this, _, _, cx| { this.skin = Some(pick.clone()); cx.notify(); }))
                    .child(h_flex().h(px(30.)).px(px(10.)).pt(px(8.)).justify_between().items_center()
                        .child(match tier { Some(t) => ui::net_img(&t, px(18.), px(18.), cx), None => div().into_any_element() })
                        .child(if mine { ui::pill("Owned", p.win).into_any_element() } else { wish_star(&id, cx) }))
                    .child(art_panel(px(80.), cx).child(fit_img(&img, px(60.), cx)))
                    .child(tile_foot(cx).child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(s["displayName"].as_str().unwrap_or("").to_string())))
            }))).into_any_element()
    }

    /// Levels and chromas of one skin: owned, upgrade cost, preview video, equip.
    fn skin_detail(&self, w: &Value, s: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let owned = self.owned.ready().cloned();
        let lo = shared(cx).loadout.ready().cloned();
        let wid = w["uuid"].as_str().unwrap_or_default().to_lowercase();
        let mine = owned.as_ref().is_some_and(|o| o.skin(s, w));
        let costs = self.costs.clone();
        let status = |id: &str, have: bool, cx: &App| -> AnyElement {
            if have { return ui::pill("Owned", p.win).into_any_element() }
            match costs.get(&id.to_lowercase()) {
                Some(n) => ui::pill(format!("{n} Radianite"), p.gilt).into_any_element(),
                None => ui::muted(if owned.is_some() { "Locked" } else { "" }, cx).into_any_element(),
            }
        };
        let video = |key: String, url: Option<&str>| url.map(|u| {
            let u = u.to_string();
            Button::new(SharedString::from(key)).label("▶ Play preview").small().ghost().on_click(move |_, _, cx| cx.open_url(&u))
        });
        let levels = s["levels"].as_array().cloned().unwrap_or_default();
        let chromas = s["chromas"].as_array().cloned().unwrap_or_default();
        let equip = |key: String, chroma: Option<String>| {
            let (lo, o, s, wid) = (lo.clone(), owned.clone(), s.clone(), wid.clone());
            lo.clone().zip(o.clone()).map(|_| Button::new(SharedString::from(key)).label("Equip").small().primary().on_click(move |_, window, cx| {
                if let (Some(l), Some(o)) = (&lo, &o) { owned::put(owned::equip_skin(l, &wid, &s, chroma.as_deref(), o), window, cx); }
            }))
        };
        let row = || h_flex().gap_3().items_center().py(px(10.)).border_t_1().border_color(p.line);
        ui::card_hot(cx).gap_0()
            .child(h_flex().justify_between().items_center().pb_3()
                .child(ui::title(s["displayName"].as_str().unwrap_or("").to_string(), px(22.)).text_color(p.text))
                .children(mine.then(|| equip("equip-skin".into(), None)).flatten()))
            .when(levels.len() > 1 || levels.iter().any(|l| l["streamedVideo"].is_string()), |d| d.child(div().py_2().child(section("Levels", Some(levels.len().to_string()), cx)))
                .children(levels.iter().enumerate().map(|(i, l)| {
                    let id = l["uuid"].as_str().unwrap_or_default().to_string();
                    let have = owned.as_ref().is_some_and(|o| o.has(&id)) || (i == 0 && mine);
                    let kind = l["levelItem"].as_str().map(|k| k.rsplit("::").next().unwrap_or(k).to_string()).unwrap_or_else(|| "Base".into());
                    row().child(div().w(px(70.)).child(ui::title(format!("Lv {}", i + 1), px(16.)).text_color(p.text)))
                        .child(div().flex_1().text_sm().text_color(p.muted).child(kind))
                        .child(status(&id, have, cx))
                        .children(video(format!("lv-{i}"), l["streamedVideo"].as_str()))
                })))
            .when(chromas.len() > 1, |d| d.child(div().pt_4().pb_2().child(section("Chromas", Some(chromas.len().to_string()), cx)))
                .children(chromas.iter().enumerate().map(|(i, ch)| {
                    let id = ch["uuid"].as_str().unwrap_or_default().to_string();
                    let have = owned.as_ref().is_some_and(|o| o.chroma(s, w, i));
                    let name = ch["displayName"].as_str().unwrap_or("").to_string();
                    let swatch = ch["swatch"].as_str().unwrap_or("").to_string();
                    row().child(div().size(px(34.)).rounded(px(6.)).overflow_hidden().border_1().border_color(if have { p.win } else { p.line2 }).child(ui::net_img(&swatch, px(32.), px(32.), cx)))
                        .child(div().flex_1().text_sm().child(name))
                        .child(status(&id, have, cx))
                        .children(video(format!("ch-{i}"), ch["streamedVideo"].as_str()))
                        .children(have.then(|| equip(format!("equip-ch-{i}"), Some(id.clone()))).flatten())
                })))
            .into_any_element()
    }
}

impl Render for Weapons {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = content(cx);
        let w = self.weapon.as_ref().and_then(|id| c.weapons.get(id).cloned());
        let page = match &w {
            Some(w) => {
                let cat = w["shopData"]["categoryText"].as_str().map(String::from).unwrap_or_else(|| tail(&w["category"]));
                let skin = self.skin.as_ref().and_then(|s| c.skins.get(s)).and_then(|(_, v)| v["displayName"].as_str()).unwrap_or("Base model").to_string();
                let back = Button::new("back").label("← All weapons").ghost()
                    .on_click(cx.listener(|this, _, _, cx| { this.weapon = None; this.skin = None; cx.notify(); }));
                ui::page_head(Some(&cat), w["displayName"].as_str().unwrap_or("").to_string(), Some(skin.into()), Some(back.into_any_element()), cx)
            }
            None => {
                let sub = if self.owned.ready().is_some() { "Pick a gun for its stats, damage and skins, and to equip one." }
                    else { "Pick a gun for its stats, damage and skins. Open the Riot Client to equip what you own." };
                let skins = c.weapons.list.iter().flat_map(|w| w["skins"].as_array().into_iter().flatten()).filter(|s| !owned::is_random(s)).count();
                let kpis = ui::kpis(vec![(c.weapons.list.len().to_string().into(), "Weapons".into()), (ui::thousands(skins as i64).into(), "Skins".into())], cx);
                ui::page_head(Some("Arsenal"), "Weapons", Some(sub.into()), Some(kpis), cx)
            }
        };
        let body = match w { Some(w) => self.inspector(&w, cx), None => self.catalog(cx) };
        ui::scroll("weapons", page.child(body))
    }
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}

#[cfg(test)]
mod tests {
    use serde_json::json;
    #[test]
    fn upgrade_costs_by_reward() {
        let v = json!({ "Definitions": [{ "Sidegrades": [{ "Options": [
            { "Cost": { "Amount": 10 }, "Rewards": [{ "ItemID": "LV2" }] },
            { "Cost": { "Amount": 0 }, "Rewards": [{ "ItemID": "free" }] },
        ] }] }] });
        let m = super::upgrade_costs(&v);
        assert_eq!(m.get("lv2"), Some(&10));
        assert!(!m.contains_key("free"));
    }
}
