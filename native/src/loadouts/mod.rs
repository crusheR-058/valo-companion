//! Loadout: what you have equipped on every gun (skin, chroma, buddy), your card, title and sprays;
//! saved presets; a randomiser. Click a gun to change it in the Weapons inspector.
pub mod owned;

use crate::{
    background::{api, refresh_loadout, shared},
    collection::{art_panel, section, tile},
    content::content,
    pages::{PageId, navigate},
    rt::{Remote, load},
    store::{notes, update_notes},
    theme::pal,
    ui,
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

    fn presets(&self, lo: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let subject = lo["Subject"].as_str().unwrap_or_default().to_string();
        let mine: Vec<(String, Value)> = notes(cx).presets.iter()
            .filter(|(_, v)| v["Subject"] == subject.as_str()).map(|(k, v)| (k.clone(), v.clone())).collect();
        let name = self.name.read(cx).value().trim().to_string();
        let lo2 = lo.clone();
        ui::card(cx)
            .child(h_flex().justify_between().items_center()
                .child(section("Presets", None, cx))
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
            .when(mine.is_empty(), |d| d.child(ui::muted("None saved yet. Save your current loadout to switch back to it later.", cx)))
            .child(h_flex().flex_wrap().gap_2().children(mine.into_iter().enumerate().map(|(i, (key, preset))| {
                let cur = lo.clone();
                h_flex().gap_1().items_center().pl_3().pr_1().py_1().rounded(px(2.)).bg(p.surface2).border_1().border_color(p.line2)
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
        let page = ui::page_col("Loadout", Some("What you have equipped. Click a gun to change its skin, chroma or buddy.".into()), Some(actions), cx);
        let Some(l) = lo.ready().cloned() else {
            let h = cx.entity().downgrade();
            let body = ui::remote(&lo, move |_, cx| { h.update(cx, |t, cx| t.reload(cx)).ok(); }, cx, |_, _| div().into_any_element());
            return ui::scroll("loadouts", page.child(body)).into_any_element();
        };
        let presets = self.presets(&l, cx);
        let card = l["Identity"]["PlayerCardID"].as_str().unwrap_or_default().to_lowercase();
        let art = ui::backdrop(&format!("https://media.valorant-api.com/playercards/{card}/wideart.png"), 0.22, cx);
        let body = h_flex().gap_4().items_start()
            .child(identity(&l, cx))
            .child(v_flex().flex_1().min_w_0().gap_4().child(section("Arsenal", None, cx)).child(guns(&l, cx)).child(presets));
        ui::with_backdrop(art, ui::scroll("loadouts", page.child(body))).into_any_element()
    }
}

/// Player card (tall art), title and the sprays on the wheel, as a side column.
fn identity(l: &Value, cx: &mut App) -> AnyElement {
    let c = content(cx);
    let id = &l["Identity"];
    let card = c.cards.get(id["PlayerCardID"].as_str().unwrap_or_default());
    let title = c.titles.get(id["PlayerTitleID"].as_str().unwrap_or_default()).and_then(|t| t["titleText"].as_str()).unwrap_or("No title").to_string();
    let card_art = card.and_then(|k| k["largeArt"].as_str().or(k["wideArt"].as_str())).unwrap_or_default().to_string();
    let card_name = card.and_then(|k| k["displayName"].as_str()).unwrap_or("Player card").to_string();
    let sprays: Vec<(String, String)> = l["Sprays"].as_array().into_iter().flatten().filter_map(|s| {
        let sp = c.sprays.get(s["SprayID"].as_str()?)?;
        Some((sp["displayName"].as_str()?.to_string(), sp["fullTransparentIcon"].as_str().or(sp["displayIcon"].as_str()).unwrap_or_default().to_string()))
    }).collect();
    let p = pal(cx);
    v_flex().w(px(220.)).flex_none().gap_3()
        .child(ui::card_hot(cx).p_0().gap_0().overflow_hidden()
            .child(div().w_full().h(px(500.)).bg(p.bg2).child(ui::net_img_cover(&card_art, cx)))
            .child(v_flex().p(px(14.)).gap_1()
                .child(ui::label("Card and title", cx))
                .child(div().text_sm().text_color(p.muted).truncate().child(card_name))
                .child(ui::title(title, px(26.)).text_color(p.accent))))
        .child(ui::card(cx)
            .child(ui::label("Sprays", cx))
            .child(h_flex().flex_wrap().gap_2().children(sprays.into_iter().map(|(n, icon)| {
                v_flex().items_center().gap_1().w(px(86.)).child(ui::net_img(&icon, px(60.), px(60.), cx))
                    .child(div().text_xs().text_color(p.muted).text_center().child(n))
            }))))
        .into_any_element()
}

/// One armory tile per gun, in the game's weapon order: equipped render, gun name, skin, buddy in the corner.
fn guns(l: &Value, cx: &mut App) -> AnyElement {
    let c = content(cx);
    let p = pal(cx);
    let mut tiles = vec![];
    for w in &c.weapons.list {
        let wid = w["uuid"].as_str().unwrap_or_default().to_lowercase();
        let Some(g) = l["Guns"].as_array().into_iter().flatten().find(|g| g["ID"].as_str().is_some_and(|i| i.to_lowercase() == wid)) else { continue };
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
        tiles.push(tile(px(220.), cx).id(SharedString::from(format!("gun-{wid}"))).cursor_pointer()
            .hover(|s| s.bg(p.surface2).border_color(p.accent.opacity(0.6)))
            .on_click(move |_, _, cx| navigate(cx, PageId::Weapons, Some(id.clone())))
            .child(art_panel(px(96.), cx).child(ui::net_img(&img, px(196.), px(70.), cx))
                .children(buddy.map(|b| div().absolute().top(px(6.)).right(px(6.)).child(ui::net_img(&b, px(28.), px(28.), cx)))))
            .child(v_flex().px(px(12.)).py(px(10.)).gap(px(2.))
                .child(ui::label(w["displayName"].as_str().unwrap_or("").to_string(), cx))
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(skin_name))
                .children(chroma_name.map(|n| div().text_xs().text_color(p.muted).child(n)))));
    }
    h_flex().flex_wrap().gap_3().children(tiles).into_any_element()
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}
