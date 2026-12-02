//! Friends
use gpui::*;

pub fn view(_arg: Option<String>, _window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| crate::ui::Todo("Friends")).into()
}

pub mod reminders;

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}
