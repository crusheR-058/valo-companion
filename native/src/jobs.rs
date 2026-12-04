//! Runs after every friends poll (15 s). Each feature that reacts to friends' presences hooks in here.
use gpui::App;

pub fn on_friends(cx: &mut App) {
    // Match reminders and the "friend just finished a match" alert (Settings → friend alerts).
    crate::friends::reminders::on_friends(cx);
    crate::activity::on_friends(cx);
    crate::discord::on_friends(cx);
}
