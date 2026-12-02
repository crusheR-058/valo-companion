//! Friend activity: who was added to, removed from or renamed in your friend list, newest first.
//! Snapshots are compared after every friends poll; works offline from the saved file.
mod log;

use crate::{api::is_uuid, background::shared, paths, theme::pal, ui};
use gpui::{prelude::*, *};
use gpui_component::{h_flex, v_flex};
use log::{Kind, Log};

/// The log of the account currently shown / tracked.
#[derive(Default)]
struct Activity { account: Option<String>, log: Log }
impl Global for Activity {}

fn account(cx: &App) -> Option<String> {
    shared(cx).overview.ready()?["puuid"].as_str().filter(|p| is_uuid(p)).map(String::from)
}

/// Makes `account`'s log the current one, reading it from disk when it changes.
fn select(cx: &mut App, account: String) {
    if cx.global::<Activity>().account.as_deref() == Some(account.as_str()) { return }
    let log = paths::load_json(&log::file(&account));
    cx.set_global(Activity { account: Some(account), log });
}

/// Snapshots the friend list and records adds, removals and renames.
pub fn on_friends(cx: &mut App) {
    let Some(acc) = account(cx) else { return };
    let Some(list) = shared(cx).friends.ready().and_then(|f| f["friends"].as_array().cloned()) else { return };
    // An empty list is far more likely a Riot Client hiccup than every friend leaving at once.
    if list.is_empty() { return }
    select(cx, acc.clone());
    let a = cx.global_mut::<Activity>();
    let new = log::snapshot(&list, a.log.snapshot.as_ref());
    if a.log.apply(new, ui::now_ms()) { paths::save_json(&log::file(&acc), &a.log); }
}

/// Offline: the most recently updated account file.
fn newest_account() -> Option<String> {
    std::fs::read_dir(paths::data_dir().join("friend-activity")).ok()?.flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().strip_suffix(".json")?.to_string();
            Some((e.metadata().ok()?.modified().ok()?, name))
        })
        .filter(|(_, n)| is_uuid(n)).max().map(|(_, n)| n)
}

pub fn view(_arg: Option<String>, _window: &mut Window, cx: &mut App) -> AnyView {
    // The page can be built before `init` runs (debug start page), so make sure the log exists.
    cx.default_global::<Activity>();
    if let Some(acc) = account(cx).or_else(|| cx.global::<Activity>().account.clone()).or_else(newest_account) { select(cx, acc); }
    cx.new(|_| Page { filter: 0 }).into()
}

struct Page { filter: usize }

/// Filter tab: label, Lucide icon, kind shown.
const FILTERS: [(&str, &str, Option<Kind>); 4] = [
    ("All", "inbox", None), ("Added", "plus", Some(Kind::Added)),
    ("Removed", "minus", Some(Kind::Removed)), ("Renamed", "replace", Some(Kind::Renamed)),
];

fn when(ms: i64) -> String { if ui::now_ms() - ms < 60_000 { "just now".into() } else { ui::ago(ms) } }

fn icon(name: &str, size: Pixels, color: Hsla) -> Svg {
    svg().path(format!("icons/{name}.svg")).size(size).text_color(color).flex_none()
}

impl Render for Page {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let a = cx.global::<Activity>();
        let want = FILTERS[self.filter].2;
        let events: Vec<_> = a.log.events.iter().rev().filter(|e| want.is_none_or(|k| e.kind == k)).cloned().collect();
        let tracking = a.log.snapshot.as_ref().map(|s| s.len());
        let sub = match tracking {
            Some(n) => format!("Watching {n} friends on this account. Changes are saved on this PC."),
            None => "Sign in to the Riot Client once to start recording changes to your friend list.".into(),
        };
        let count = |k: Option<Kind>| a.log.events.iter().filter(|e| k.is_none_or(|k| e.kind == k)).count();
        let kpis = ui::kpis(vec![
            (count(Some(Kind::Added)).to_string().into(), "Added".into()),
            (count(Some(Kind::Removed)).to_string().into(), "Removed".into()),
            (count(Some(Kind::Renamed)).to_string().into(), "Renamed".into()),
            (tracking.map_or("–".into(), |n| n.to_string()).into(), "Watching".into()),
        ], cx);

        // Toolbar: filter tabs with counts.
        let tabs = h_flex().gap_1().p(px(4.)).rounded(px(10.)).bg(p.bg2).border_1().border_color(p.line)
            .children(FILTERS.iter().enumerate().map(|(i, (name, ic, k))| {
                let on = i == self.filter;
                let tint = match k { Some(Kind::Added) => p.win, Some(Kind::Removed) => p.loss, Some(Kind::Renamed) => p.gilt, None => p.muted };
                h_flex().id(("activity-filter", i)).gap(px(8.)).items_center().px(px(12.)).py(px(7.)).rounded(px(7.)).cursor_pointer()
                    .text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(if on { p.text } else { p.muted })
                    .when(on, |d| d.bg(p.surface2))
                    .when(!on, |d| d.hover(|s| s.text_color(p.text)))
                    .on_click(cx.listener(move |this, _, _, cx| { this.filter = i; cx.notify(); }))
                    .child(icon(ic, px(14.), if on { p.text } else { p.muted }))
                    .child(name.to_string())
                    .child(div().font_family(ui::MONO).text_size(px(12.)).text_color(tint).child(count(*k).to_string()))
            }));
        let toolbar = ui::card(cx).p(px(12.)).flex_row().items_center().justify_between()
            .child(tabs)
            .child(div().pr_2().font_family(ui::MONO).text_size(px(12.)).text_color(p.faint).child(format!("{} SHOWN", events.len())));

        let body = if events.is_empty() {
            ui::card(cx).py(px(28.)).items_center()
                .child(icon("k-friends", px(22.), p.faint))
                .child(ui::muted(if a.log.events.is_empty() {
                    "Nothing yet. New friends, removed friends and name changes show up here from now on."
                } else { "No events of this kind." }, cx)).into_any_element()
        } else {
            // Timeline: a thin rail with a dot per event, the event card on the right.
            v_flex().gap(px(12.)).children(events.into_iter().map(|e| {
                let (tag, ic, color, says) = match e.kind {
                    Kind::Added => ("Friend added", "plus", p.win, "is now on your friend list."),
                    Kind::Removed => ("Friend removed", "minus", p.loss, "is no longer on your friend list."),
                    Kind::Renamed => ("Name changed", "replace", p.gilt, "is the new name."),
                };
                let name = div().font_weight(FontWeight::BOLD).text_size(px(15.)).text_color(color).child(e.name.clone());
                let line = match (&e.kind, &e.old) {
                    (Kind::Renamed, Some(old)) => h_flex().gap_2().items_baseline()
                        .child(div().text_size(px(14.)).text_color(p.muted).line_through().child(old.clone()))
                        .child(icon("arrow-right", px(13.), p.faint))
                        .child(name),
                    _ => h_flex().gap(px(6.)).items_baseline().child(name).child(div().text_size(px(14.)).text_color(p.muted).child(says)),
                };
                h_flex().items_stretch().gap(px(14.))
                    .child(div().w(px(12.)).flex_none().relative()
                        .child(div().absolute().top(px(-12.)).bottom_0().left(px(5.)).w(px(1.)).bg(p.line))
                        .child(div().absolute().top(px(34.)).left(px(2.)).size(px(7.)).rounded_full().bg(color)))
                    .child(ui::card(cx).flex_1().flex_row().items_center().gap(px(16.)).py(px(14.))
                        .child(div().size(px(40.)).flex_none().rounded(px(9.)).bg(p.bg2).border_1().border_color(p.line)
                            .flex().items_center().justify_center().child(icon(ic, px(17.), color)))
                        .child(v_flex().flex_1().min_w_0().gap(px(5.))
                            .child(h_flex().gap_2().items_center().child(ui::pill(tag, color))
                                .child(div().text_size(px(12.)).text_color(p.muted).child(when(e.at_ms))))
                            .child(line)))
            })).into_any_element()
        };
        ui::scroll("activity", ui::page_head(Some("Friend list log"), "Friend activity", Some(sub.into()), Some(kpis), cx)
            .child(v_flex().gap(px(16.)).child(toolbar).child(body)))
    }
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(cx: &mut App) { cx.default_global::<Activity>(); }
