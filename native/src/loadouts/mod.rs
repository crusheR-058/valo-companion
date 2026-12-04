//! Loadout: what you have equipped on every gun (skin, chroma, buddy), your card, title and sprays;
//! saved presets; a randomiser. Click a gun to change it in the Weapons inspector.
pub mod owned;

use crate::{
    background::{api, refresh_loadout, shared},
    collection::{art_panel, fit_img, grid, tile, tile_foot},
    content::content,
    pages::{PageId, navigate},
    rt::{Remote, load},
    store::{notes, update_notes},
    theme::pal,
    ui,
    weapons::{by_column, columns},
};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, button::{Button, ButtonVariants}, h_flex, input::{Input, InputEvent, InputState}, v_flex};
use owned::Owned;
use serde_json::{Value, json};
use std::rc::Rc;

pub fn view(_arg: Option<String>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Name this loadout"));
        let sub = cx.subscribe(&name, |_, _, _: &InputEvent, cx| cx.notify());
        let mut l = Loadouts { owned: Remote::Loading, name, _sub: sub, _tasks: vec![] };
        l.reload(cx);
        l
    }).into()
}

pub struct Loadouts {
    owned: Remote<Rc<Owned>>,
    name: Entity<InputState>,
    _sub: Subscription,
    _tasks: Vec<Task<()>>,
}

impl Loadouts {
    fn reload(&mut self, cx: &mut Context<Self>) {
        refresh_loadout(cx);
        let a = api(cx);
        self._tasks = vec![load(cx, owned::fetch(a), |this, r, _| this.owned.set(r.map(Rc::new)))];
    }

    /// Header card: name and save the current loadout, then the saved ones as chips under a rule.
    fn presets(&self, lo: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let subject = lo["Subject"].as_str().unwrap_or_default().to_string();
        let mine: Vec<(String, Value)> = notes(cx).presets.iter()
            .filter(|(_, v)| v["Subject"] == subject.as_str()).map(|(k, v)| (k.clone(), v.clone())).collect();
        let name = self.name.read(cx).value().trim().to_string();
        let count = mine.len();
        let lo2 = lo.clone();
        ui::card(cx).gap_0()
            .child(h_flex().justify_between().items_center().gap_4().pb(px(14.))
                .child(v_flex().gap(px(2.))
                    .child(ui::title("Saved loadouts", px(20.)).text_color(p.text))
                    .child(ui::muted("Save what you have on now and switch back to it in one click.", cx)))
                .child(h_flex().gap_2().items_center()
                    .child(div().w(px(220.)).child(Input::new(&self.name).small()))
                    .child(Button::new("save-preset").label("Save current").small().primary().when(name.is_empty(), |b| b.ghost())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let n = this.name.read(cx).value().trim().to_string();
                            if n.is_empty() { return }
                            let s = lo2["Subject"].as_str().unwrap_or_default().to_string();
                            let v = json!({ "Subject": s, "Name": n, "Guns": lo2["Guns"], "Sprays": lo2["Sprays"], "Identity": lo2["Identity"] });
                            update_notes(cx, |nt| { nt.presets.insert(format!("{s}:{n}"), v); });
                            this.name.update(cx, |st, cx| st.set_value("", window, cx));
                        })))))
            .child(ui::rule(cx))
            .child(h_flex().pt(px(12.)).gap_3().items_center().flex_wrap()
                .child(div().font_family(ui::MONO).text_size(px(11.)).text_color(p.muted).child(format!("SAVED {count}")))
                .when(mine.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(p.muted).child("None yet.")))
                .children(mine.into_iter().enumerate().map(|(i, (key, preset))| {
                    let cur = lo.clone();
                    h_flex().gap_1().items_center().pl_3().pr_1().rounded(px(8.)).bg(p.surface2).border_1().border_color(p.line)
                        .child(div().text_sm().child(preset["Name"].as_str().unwrap_or("").to_string()))
                        .child(Button::new(("apply-preset", i)).label("Apply").small().ghost().on_click(move |_, window, cx| {
                            let mut l = cur.clone();
                            for k in ["Guns", "Sprays", "Identity"] { if !preset[k].is_null() { l[k] = preset[k].clone(); } }
                            owned::put(l, window, cx);
                        }))
                        .child(Button::new(("del-preset", i)).label("×").small().ghost().on_click(move |_, _, cx| {
                            update_notes(cx, |nt| { nt.presets.remove(&key); });
                        }))
                })))
            .into_any_element()
    }
}

impl Render for Loadouts {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lo = shared(cx).loadout.clone();
        let owned = self.owned.ready().cloned();
        let actions = h_flex().gap_2()
            .child(Button::new("refresh").label("Refresh").on_click(cx.listener(|this, _, _, cx| this.reload(cx))))
            .when_some(lo.ready().cloned().zip(owned.clone()), |d, (l, o)| d.child(Button::new("random").label("Randomise").primary()
                .on_click(move |_, window, cx| { let r = owned::randomise(&l, &o, &content(cx), owned::seed()); owned::put(r, window, cx); })));
        let actions = actions.into_any_element();
        let page = ui::page_head(Some("Equipped now"), "Loadout", Some("Your skins, buddies, card and sprays. Click a gun to change it.".into()), Some(actions), cx);
        let Some(l) = lo.ready().cloned() else {
            let h = cx.entity().downgrade();
            let body = ui::remote(&lo, move |_, cx| { h.update(cx, |t, cx| t.reload(cx)).ok(); }, cx, |_, _| div().into_any_element());
            return ui::scroll("loadouts", page.child(body)).into_any_element();
        };
        let presets = self.presets(&l, cx);
        let body = v_flex().gap(px(22.))
            .child(presets)
            .child(v_flex().gap(px(14.))
                .child(ui::section_head("Weapon collection", Some("Click a gun to change its skin".into()), px(20.), cx))
                .child(guns(&l, cx)))
            .child(v_flex().gap(px(14.))
                .child(ui::section_head("Identity", Some("Card, title and spray wheel".into()), px(20.), cx))
                .child(identity(&l, cx)));
        ui::scroll("loadouts", page.child(body)).into_any_element()
    }
}

/// Player card with its title, then the sprays on the wheel, as tiles in one grid.
fn identity(l: &Value, cx: &mut App) -> AnyElement {
    let c = content(cx);
    let id = &l["Identity"];
    let card = c.cards.get(id["PlayerCardID"].as_str().unwrap_or_default());
    let title = c.titles.get(id["PlayerTitleID"].as_str().unwrap_or_default()).and_then(|t| t["titleText"].as_str()).unwrap_or("No title").to_string();
    let card_art = card.and_then(|k| k["wideArt"].as_str().or(k["largeArt"].as_str())).unwrap_or_default().to_string();
    let card_name = card.and_then(|k| k["displayName"].as_str()).unwrap_or("Player card").to_string();
    let sprays: Vec<(String, String)> = l["Sprays"].as_array().into_iter().flatten().filter_map(|s| {
        let sp = c.sprays.get(s["SprayID"].as_str()?)?;
        Some((sp["displayName"].as_str()?.to_string(), sp["fullTransparentIcon"].as_str().or(sp["displayIcon"].as_str()).unwrap_or_default().to_string()))
    }).collect();
    let p = pal(cx);
    let name = |t: String| div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(t);
    let card_tile = tile(cx)
        .child(div().w_full().h(px(126.)).bg(p.bg2).child(ui::net_img_cover(&card_art, cx)))
        .child(tile_foot(cx).child(name(card_name)).child(div().flex_none().text_size(px(12.)).text_color(p.accent).child(title)));
    grid(4).child(card_tile).children(sprays.into_iter().map(|(n, icon)| {
        tile(cx)
            .child(art_panel(px(126.), cx).child(ui::net_img(&icon, px(96.), px(96.), cx)))
            .child(tile_foot(cx).child(name(n)).child(div().flex_none().text_size(px(12.)).text_color(p.muted).child("Spray")))
    })).into_any_element()
}

/// One tile per gun, grouped like the Weapons page: gun name, equipped render, skin and chroma, buddy in the corner.
fn guns(l: &Value, cx: &mut App) -> AnyElement {
    let c = content(cx);
    let p = pal(cx);
    let cols = by_column(&c.weapons.list).into_iter().map(|groups| groups.into_iter().map(|(cat, ws)| {
        let tiles = ws.iter().filter_map(|w| {
            let wid = w["uuid"].as_str().unwrap_or_default().to_lowercase();
            let g = l["Guns"].as_array().into_iter().flatten().find(|g| g["ID"].as_str().is_some_and(|i| i.to_lowercase() == wid))?;
            let skin = c.skin(g["SkinID"].as_str().unwrap_or_default()).map(|(s, _)| s.clone());
            let chroma = skin.as_ref().and_then(|s| s["chromas"].as_array()?.iter().find(|ch| ch["uuid"] == g["ChromaID"]).cloned());
            let img = chroma.as_ref().and_then(|ch| ch["fullRender"].as_str())
                .or(skin.as_ref().and_then(|s| s["displayIcon"].as_str()))
                .or(w["displayIcon"].as_str()).unwrap_or_default().to_string();
            let skin_name = skin.as_ref().and_then(|s| s["displayName"].as_str()).unwrap_or("Standard").to_string();
            let chroma_name = chroma.filter(|ch| ch["uuid"] != skin.as_ref().map_or(Value::Null, |s| s["chromas"][0]["uuid"].clone()))
                .and_then(|ch| ch["displayName"].as_str().map(|n| n.rsplit('(').next().unwrap_or(n).trim_end_matches(')').trim().to_string()));
            let buddy = g["CharmID"].as_str().and_then(|b| c.buddy(b)).and_then(|b| b["displayIcon"].as_str()).map(String::from);
            let id = wid.clone();
            Some(tile(cx).id(SharedString::from(format!("gun-{wid}"))).cursor_pointer()
                .hover(|s| s.bg(p.surface2).border_color(p.line2))
                .on_click(move |_, _, cx| navigate(cx, PageId::Weapons, Some(id.clone())))
                .child(h_flex().h(px(30.)).px(px(12.)).pt(px(10.)).justify_between().items_center()
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(w["displayName"].as_str().unwrap_or("").to_string()))
                    .children(buddy.map(|b| ui::net_img(&b, px(24.), px(24.), cx))))
                .child(art_panel(px(84.), cx).child(fit_img(&img, px(60.), cx)))
                .child(tile_foot(cx)
                    .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(skin_name))
                    .children(chroma_name.map(|n| div().flex_none().text_size(px(12.)).text_color(p.muted).child(n))))
                .into_any_element())
        }).collect();
        (cat, tiles)
    }).collect()).collect();
    columns(cols, cx)
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}
