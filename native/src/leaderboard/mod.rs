//! Ranked leaderboard per region and act, 50 per page, with name search. Players who chose to be
//! anonymous on the leaderboard stay "Secret agent": no name, no card, no link.
use crate::{
    api::urlencode,
    background::{api, shared},
    content::title_case,
    pages::{PageId, navigate},
    riot::Base,
    rt::{Remote, load},
    theme::pal,
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, Sizable, button::{Button, ButtonVariants}, h_flex, input::{Input, InputEvent, InputState}, v_flex};
use reqwest::Method;
use serde_json::Value;

const PAGE: u32 = 50;

pub fn view(_arg: Option<String>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Leaderboard::new(window, cx)).into()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Act { pub id: String, pub label: String, pub active: bool }

pub struct Leaderboard {
    acts: Remote<Vec<Act>>,
    act: Option<String>,
    region: Option<String>,
    page: u32,
    query: String,
    search: Entity<InputState>,
    board: Remote<Value>,
    requested: bool,
    _tasks: Vec<Task<()>>,
    _sub: Subscription,
}

/// Acts that have started, newest first, labelled "Episode 9 · Act III" from the content service.
pub fn acts(content: &Value, now: &str) -> Vec<Act> {
    let seasons = content["Seasons"].as_array().cloned().unwrap_or_default();
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let episodes: Vec<&Value> = seasons.iter().filter(|x| x["Type"] == "episode").collect();
    let mut v: Vec<(String, Act)> = seasons.iter()
        .filter(|x| x["Type"] == "act" && s(x, "StartTime").as_str() <= now)
        .map(|a| {
            let start = s(a, "StartTime");
            let ep = episodes.iter().find(|e| s(e, "StartTime") <= start && start < s(e, "EndTime")).map(|e| title_case(&s(e, "Name")));
            // "ACT III" → "Act III": title case, Roman numerals kept upper-case.
            let name = title_case(&s(a, "Name")).split(' ')
                .map(|w| if !w.is_empty() && w.chars().all(|c| "IiVvXx".contains(c)) { w.to_uppercase() } else { w.to_string() })
                .collect::<Vec<_>>().join(" ");
            let label = match ep { Some(e) => format!("{e} · {name}"), None => name };
            (start, Act { id: s(a, "ID"), label, active: a["IsActive"] == true })
        }).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|(_, a)| a).collect()
}

/// Leaderboard regions served by the same Riot shard as yours (the API only answers for those).
pub fn sibling_regions(region: &str) -> Vec<&'static str> {
    match region {
        "na" | "latam" | "br" => vec!["na", "latam", "br"],
        "eu" => vec!["eu"],
        "ap" => vec!["ap"],
        "kr" => vec!["kr"],
        _ => vec![],
    }
}

fn now_iso() -> String { chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string() }

impl Leaderboard {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search a name, then Enter"));
        let _sub = cx.subscribe(&search, |this: &mut Self, s, e: &InputEvent, cx| if let InputEvent::PressEnter { .. } = e {
            this.query = s.read(cx).value().trim().to_string();
            this.page = 0;
            this.reload(cx);
        });
        let a = api(cx);
        let mut lb = Leaderboard { acts: Remote::Loading, act: None, region: None, page: 0, query: String::new(), search, board: Remote::Loading, requested: false, _tasks: vec![], _sub };
        lb._tasks.push(load(cx, async move { a.content().await }, |this, r, cx| {
            this.acts.set(r.map(|c| acts(&c, &now_iso())));
            if let Some(list) = this.acts.ready() {
                this.act = list.iter().find(|a| a.active).or(list.first()).map(|a| a.id.clone());
            }
            this.reload(cx);
        }));
        lb
    }

    fn my_region(cx: &App) -> Option<String> { shared(cx).overview.ready().and_then(|o| o["region"].as_str().map(String::from)) }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(act) = self.act.clone() else { return };
        let Some(region) = self.region.clone().or_else(|| Self::my_region(cx)) else { return };
        self.requested = true;
        let q = if self.query.is_empty() { String::new() } else { format!("&query={}", urlencode(&self.query)) };
        let path = format!("/mmr/v1/leaderboards/affinity/{region}/queue/competitive/season/{act}?startIndex={}&size={PAGE}{q}", self.page * PAGE);
        let a = api(cx);
        self.board = Remote::Loading;
        // Replacing the task drops a slower, older page request.
        self._tasks.truncate(1);
        self._tasks.push(load(cx, async move { a.call(Base::Pd, Method::GET, &path, None).await }, |this, r, _| this.board = match r {
            Ok(v) => Remote::Ready(v),
            Err(e) => Remote::Failed(e),
        }));
        cx.notify();
    }

    fn rows(&self, d: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let players = d["Players"].as_array().cloned().unwrap_or_default();
        if players.is_empty() {
            return ui::card(cx).child(ui::muted(if self.query.is_empty() { "No ranked players on this leaderboard yet." } else { "No one by that name on this leaderboard." }, cx)).into_any_element();
        }
        // Top three as podium cards on the first unfiltered page; everyone else in the table.
        let podium = self.page == 0 && self.query.is_empty() && players.len() >= 3;
        let (top, rest) = players.split_at(if podium { 3 } else { 0 });
        let header = h_flex().gap_3().px(px(8.)).pb(px(10.))
            .child(div().w(px(64.)).child(ui::label("Rank", cx)))
            .child(div().w(px(32.)))
            .child(div().flex_1().child(ui::label("Player", cx)))
            .child(div().w(px(170.)).child(ui::label("Tier", cx)))
            .child(div().w(px(90.)).flex().justify_end().child(ui::label("RR", cx)))
            .child(div().w(px(70.)).flex().justify_end().child(ui::label("Wins", cx)));
        let table = v_flex().children(rest.iter().enumerate().map(|(i, pl)| {
            let (anon, id) = who(pl);
            let card = pl["PlayerCardID"].as_str().filter(|_| !anon).map(|c| format!("https://media.valorant-api.com/playercards/{c}/smallart.png")).unwrap_or_default();
            let (name, tag) = id.rsplit_once('#').map(|(n, t)| (n.to_string(), t.to_string())).unwrap_or_default();
            h_flex().id(("lb", i)).gap_3().items_center().px(px(8.)).py(px(10.)).rounded(px(8.)).border_t_1().border_color(p.line)
                .when(!anon, |d| d.cursor_pointer().hover(|s| s.bg(p.surface2)).on_click({
                    let id = id.clone();
                    move |_, _, cx| navigate(cx, PageId::Players, Some(id.clone()))
                }))
                .child(div().w(px(64.)).font_weight(FontWeight::BOLD).text_size(px(15.)).text_color(p.text).child(format!("#{}", pl["leaderboardRank"].as_i64().unwrap_or(0))))
                .child(div().size(px(32.)).flex_none().rounded(px(6.)).overflow_hidden().bg(p.surface2).child(ui::net_img(&card, px(32.), px(32.), cx)))
                .child(h_flex().flex_1().min_w_0().gap_2().items_baseline()
                    .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).text_size(px(15.)).text_color(if anon { p.muted } else { p.text })
                        .child(if anon { "Secret agent".to_string() } else { name }))
                    .when(!anon && !tag.is_empty(), |d| d.child(div().flex_none().text_size(px(12.)).text_color(p.muted).child(format!("#{tag}")))))
                .child(div().w(px(170.)).child(ui::rank_chip(pl["competitiveTier"].as_i64().unwrap_or(0), None, cx)))
                .child(div().w(px(90.)).text_right().font_weight(FontWeight::BOLD).text_size(px(15.)).text_color(p.text).child(ui::thousands(pl["rankedRating"].as_i64().unwrap_or(0))))
                .child(div().w(px(70.)).text_right().text_size(px(13.)).text_color(p.muted).child(pl["numberOfWins"].as_i64().unwrap_or(0).to_string()))
        }));
        v_flex().gap(px(16.))
            .when(podium, |d| d.child(h_flex().gap(px(14.)).items_end().children([1usize, 0, 2].map(|k| podium_card(&top[k], k, cx)))))
            .when(!rest.is_empty(), |d| d.child(ui::card(cx).gap_0().child(header).child(table)))
            .into_any_element()
    }
}

/// Whether a player chose to be anonymous, and their "Name#TAG".
fn who(pl: &Value) -> (bool, String) {
    let anon = pl["IsAnonymized"] == true || pl["gameName"].as_str().unwrap_or("").is_empty();
    (anon, format!("{}#{}", pl["gameName"].as_str().unwrap_or(""), pl["tagLine"].as_str().unwrap_or("")))
}

/// A podium card for rank 1–3 (`place` 0–2): player card art, big rank number, name and rating. First place stands tallest.
fn podium_card(pl: &Value, place: usize, cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let (anon, id) = who(pl);
    let art = pl["PlayerCardID"].as_str().filter(|_| !anon).map(|c| format!("https://media.valorant-api.com/playercards/{c}/largeart.png"));
    let color = [p.gilt, p.text, p.accent][place];
    let (name, tag) = id.rsplit_once('#').map(|(n, t)| (n.to_string(), t.to_string())).unwrap_or_default();
    div().id(("podium", place)).flex_1().min_w_0().h(px([290., 250., 230.][place])).relative().overflow_hidden().rounded(px(12.)).bg(p.surface).border_1().border_color(p.line)
        .when(!anon, |d| d.cursor_pointer().hover(|s| s.border_color(p.line2)).on_click(move |_, _, cx| navigate(cx, PageId::Players, Some(id.clone()))))
        .children(art.map(|u| div().absolute().inset_0().opacity(0.6).child(ui::net_img_cover(&u, cx))))
        .child(div().absolute().inset_0().bg(linear_gradient(180., linear_color_stop(p.bg.opacity(0.), 0.25), linear_color_stop(p.surface, 0.8))))
        .child(v_flex().absolute().inset_0().p(px(18.)).gap_1().justify_between()
            .child(ui::title(format!("#{}", pl["leaderboardRank"].as_i64().unwrap_or(0)), px(38.)).text_color(color))
            .child(v_flex().gap(px(10.))
                .child(v_flex()
                    .child(ui::title(if anon { "Secret agent".to_string() } else { name }, px(22.)).truncate().text_color(if anon { p.muted } else { p.text }))
                    .when(!anon && !tag.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(p.muted).child(format!("#{tag}")))))
                .child(h_flex().justify_between().items_center().pt(px(10.)).border_t_1().border_color(p.line)
                    .child(ui::rank_chip(pl["competitiveTier"].as_i64().unwrap_or(0), None, cx))
                    .child(h_flex()
                        .child(ui::stat_cell("RR", ui::thousands(pl["rankedRating"].as_i64().unwrap_or(0)), p.text, cx))
                        .child(ui::stat_cell("Wins", pl["numberOfWins"].as_i64().unwrap_or(0).to_string(), p.muted, cx).border_l_1().border_color(p.line))))))
        .into_any_element()
}

impl Render for Leaderboard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Your region comes from the overview, which can arrive after the acts.
        if !self.requested && self.act.is_some() && Self::my_region(cx).is_some() { self.reload(cx); }
        let mine = Self::my_region(cx).unwrap_or_default();
        let region = self.region.clone().unwrap_or(mine.clone());
        let total = self.board.ready().and_then(|d| d["totalPlayers"].as_u64()).unwrap_or(0) as u32;
        let pages = total.div_ceil(PAGE).max(1);

        let act_row = match &self.acts {
            Remote::Ready(list) => h_flex().flex_wrap().gap_1().children(list.iter().take(6).enumerate().map(|(i, a)| {
                let id = a.id.clone();
                let b = Button::new(("act", i)).label(a.label.clone()).small();
                (if self.act.as_ref() == Some(&a.id) { b.primary() } else { b.ghost() })
                    .on_click(cx.listener(move |this, _, _, cx| { this.act = Some(id.clone()); this.page = 0; this.reload(cx); }))
            })).into_any_element(),
            r => ui::remote(r, |_, _| {}, cx, |_, _| div().into_any_element()),
        };
        let region_row = h_flex().gap_1().children(sibling_regions(&mine).into_iter().enumerate().map(|(i, r)| {
            let b = Button::new(("region", i)).label(r.to_uppercase()).small();
            (if r == region { b.primary() } else { b.ghost() })
                .on_click(cx.listener(move |this, _, _, cx| { this.region = Some(r.to_string()); this.page = 0; this.reload(cx); }))
        }));
        let pager = h_flex().gap_2().items_center()
            .child(Button::new("prev").label("‹ Prev").small().ghost().disabled(self.page == 0).on_click(cx.listener(|this, _, _, cx| { this.page -= 1; this.reload(cx); })))
            .child(div().text_size(px(12.)).text_color(pal(cx).muted).child(format!("{} / {pages}", self.page + 1)))
            .child(Button::new("next").label("Next ›").small().ghost().disabled(self.page + 1 >= pages).on_click(cx.listener(|this, _, _, cx| { this.page += 1; this.reload(cx); })));

        let board = match &self.board {
            Remote::Ready(d) => { let d = d.clone(); self.rows(&d, cx) }
            r => ui::remote(r, |_, _| {}, cx, |_, _| div().into_any_element()),
        };
        let p = pal(cx);
        let first = self.page * PAGE + 1;
        let last = ((self.page + 1) * PAGE).min(total.max(first));
        let kpis = (total > 0).then(|| ui::kpis(vec![
            (ui::thousands(total as i64).into(), "Ranked players".into()),
            (format!("{first}–{last}").into(), "Ranks in view".into()),
            (region.to_uppercase().into(), "Region".into()),
        ], cx));
        let summary = if total > 0 { format!("RANKS {first}–{last} OF {}   ·   PAGE {} / {pages}", ui::thousands(total as i64), self.page + 1) } else { "LOADING".into() };
        let toolbar = ui::card(cx).gap_0()
            .child(h_flex().w_full().gap_3().items_center().pb(px(12.))
                .child(div().flex_1().min_w_0().child(Input::new(&self.search)))
                .when(!self.query.is_empty(), |d| d.child(Button::new("clear").label("Clear search").small().ghost().on_click(cx.listener(|this, _, window, cx| {
                    this.query.clear();
                    this.page = 0;
                    this.search.update(cx, |s, cx| s.set_value("", window, cx));
                    this.reload(cx);
                }))))
                .child(region_row))
            .child(h_flex().w_full().pb(px(12.)).child(act_row))
            .child(h_flex().w_full().justify_between().items_center().pt(px(10.)).border_t_1().border_color(p.line)
                .child(div().font_family(ui::MONO).text_size(px(11.)).text_color(p.muted).child(summary))
                .child(pager));

        ui::scroll("leaderboard", ui::page_head(Some("Ranked ladder"), "Leaderboard", Some("The top of competitive, by act and region.".into()), kpis, cx)
            .child(v_flex().gap(px(16.)).child(toolbar).child(board)))
    }
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}

#[cfg(test)]
mod tests {
    use super::{acts, sibling_regions};
    use serde_json::json;
    #[test]
    fn acts_are_labelled_newest_first_and_started_only() {
        let c = json!({ "Seasons": [
            { "ID": "e9", "Name": "EPISODE 9", "Type": "episode", "StartTime": "2024-06-01T00:00:00Z", "EndTime": "2025-01-01T00:00:00Z" },
            { "ID": "a1", "Name": "ACT I", "Type": "act", "StartTime": "2024-06-01T00:00:00Z", "EndTime": "2024-08-01T00:00:00Z" },
            { "ID": "a3", "Name": "ACT III", "Type": "act", "StartTime": "2024-10-01T00:00:00Z", "IsActive": true },
            { "ID": "future", "Name": "ACT I", "Type": "act", "StartTime": "2030-01-01T00:00:00Z" },
        ]});
        let a = acts(&c, "2024-11-01T00:00:00Z");
        assert_eq!(a.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["a3", "a1"]);
        assert_eq!(a[0].label, "Episode 9 · Act III");
        assert!(a[0].active);
    }
    #[test]
    fn regions_on_the_same_shard() {
        assert_eq!(sibling_regions("latam"), vec!["na", "latam", "br"]);
        assert_eq!(sibling_regions("eu"), vec!["eu"]);
        assert!(sibling_regions("x").is_empty());
    }
}
