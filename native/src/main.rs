#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! KRYPTIX: a native VALORANT companion (GPUI). Layout follows one module per feature:
//! shell/ (window chrome), background + jobs (app-wide polls), api + riot (Riot calls),
//! and a folder per page (dashboard/, live/, history/, friends/, shop/, strategies/, …).

mod activity;
mod api;
mod asset_cache;
mod assets;
mod background;
mod chat;
mod collection;
mod content;
mod dashboard;
mod games;
mod discord;
mod friends;
mod history;
mod jobs;
mod journal;
mod leaderboard;
mod live;
mod loadouts;
mod memo;
mod overlay;
mod pages;
mod party;
mod paths;
mod player_search;
mod progression;
mod riot;
mod rt;
mod settings;
mod shell;
mod shop;
mod stats;
mod store;
mod strategies;
mod theme;
mod ui;
mod weapons;

use gpui::{prelude::*, *};
use gpui_component::Root;

fn main() {
    gpui_platform::application().with_assets(assets::Assets).run(|cx: &mut App| {
        gpui_component::init(cx);
        // App face (ui::HEAD). SIL OFL, see assets/fonts/OFL-Poppins.txt.
        use std::borrow::Cow::Borrowed;
        if let Err(e) = cx.text_system().add_fonts(vec![
            Borrowed(include_bytes!("../assets/fonts/Poppins-Regular.ttf")),
            Borrowed(include_bytes!("../assets/fonts/Poppins-Medium.ttf")),
            Borrowed(include_bytes!("../assets/fonts/Poppins-SemiBold.ttf")),
            Borrowed(include_bytes!("../assets/fonts/Poppins-Bold.ttf")),
        ]) {
            eprintln!("font: {e}");
        }
        store::init(cx);
        theme::apply(None, cx);
        cx.set_global(api::Api::new());
        content::init(cx);
        background::init(cx);
        shell::bind_keys(cx);
        crate::discord::init(cx);

        // Feature hooks run before the window opens: its first page may read their state (e.g. LiveState).
        dashboard::init(cx); live::init(cx); history::init(cx); stats::init(cx); player_search::init(cx);
        friends::init(cx); activity::init(cx); party::init(cx); chat::init(cx);
        shop::init(cx); collection::init(cx); loadouts::init(cx); weapons::init(cx);
        progression::init(cx); leaderboard::init(cx); strategies::init(cx); journal::init(cx); memo::init(cx); settings::init(cx);
        let bounds = Bounds::centered(None, size(px(1320.), px(840.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions { title: Some("KRYPTIX".into()), ..Default::default() }),
                window_min_size: Some(size(px(980.), px(640.))),
                ..Default::default()
            },
            |window, cx| {
                let shell = cx.new(|cx| shell::Shell::new(window, cx));
                cx.new(|cx| Root::new(shell, window, cx))
            },
        ).expect("open main window");
        crate::overlay::init(cx);
        cx.on_window_closed(|cx, _| if cx.windows().is_empty() { cx.quit() }).detach();
        cx.activate(true);
    });
}
