//! Leaderboard
use gpui::*;

pub fn view(_arg: Option<String>, _window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| crate::ui::Todo("Leaderboard")).into()
}
