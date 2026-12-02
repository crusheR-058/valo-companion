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
    if let Some(acc) = account(cx).or_else(|| cx.global::<Activity>().account.clone()).or_else(newest_account) { select(cx, acc); }
    cx.new(|_| Page { filter: 0 }).into()
}

struct Page { filter: usize }

const FILTERS: [&str; 4] = ["All", "Added", "Removed", "Renamed"];

fn when(ms: i64) -> String { if ui::now_ms() - ms < 60_000 { "just now".into() } else { ui::ago(ms) } }

impl Render for Page {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let a = cx.global::<Activity>();
        let want = [None, Some(Kind::Added), Some(Kind::Removed), Some(Kind::Renamed)][self.filter];
        let events: Vec<_> = a.log.events.iter().rev().filter(|e| want.is_none_or(|k| e.kind == k)).cloned().collect();
        let tracking = a.log.snapshot.as_ref().map(|s| s.len());
        let me = cx.entity();
        let chips = ui::segmented("activity-filter", &FILTERS, self.filter, move |i, _, cx| me.update(cx, |this, cx| { this.filter = i; cx.notify(); }));
        let sub = match tracking {
            Some(n) => format!("Watching {n} friends on this account. Changes are saved on this PC."),
            None => "Sign in to the Riot Client once to start recording changes to your friend list.".into(),
        };
        let body = if events.is_empty() {
            ui::card(cx).child(ui::muted(if a.log.events.is_empty() {
                "Nothing yet. New friends, removed friends and name changes show up here from now on."
            } else { "No events of this kind." }, cx)).into_any_element()
        } else {
            v_flex().gap_2().children(events.into_iter().map(|e| {
                let (tag, color) = match e.kind { Kind::Added => ("Added", p.win), Kind::Removed => ("Removed", p.loss), Kind::Renamed => ("Renamed", p.accent) };
                let text = match (&e.kind, &e.old) {
                    (Kind::Renamed, Some(old)) => h_flex().gap_2().child(div().text_color(p.muted).child(old.clone())).child(div().text_color(p.faint).child("→")).child(e.name.clone()),
                    _ => h_flex().child(e.name.clone()),
                };
                ui::card(cx).flex_row().items_center().gap_3().py(px(12.))
                    .child(ui::dot(color))
                    .child(div().w(px(80.)).child(ui::pill(tag, color)))
                    .child(text.flex_1().font_weight(FontWeight::MEDIUM))
                    .child(ui::muted(when(e.at_ms), cx))
            })).into_any_element()
        };
        ui::scroll("activity", ui::page_col("Friend activity", Some(sub.into()), None, cx).child(h_flex().child(chips)).child(body))
    }
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(cx: &mut App) { cx.set_global(Activity::default()); }
