//! Friend activity
use gpui::*;

pub fn view(_arg: Option<String>, _window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| crate::ui::Todo("Friend activity")).into()
}

/// Snapshots the friend list and records adds, removals and renames.
pub fn on_friends(_cx: &mut App) {}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}
