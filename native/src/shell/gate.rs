//! Shown instead of a page when the Riot Client can't be reached; reconnects by itself every 5 s.
use crate::{background::{api, refresh_overview, shared}, rt::{Remote, load_app}, theme::pal, ui};
use gpui::{prelude::*, *};
use gpui_component::{button::{Button, ButtonVariants}, h_flex, v_flex};

/// Matches the messages `Riot::login()` returns, most specific first.
pub fn explain(msg: &str) -> (&'static str, &'static str) {
    let m = msg.to_lowercase();
    if m.contains("not signed in") {
        ("Sign in to the Riot Client", "The Riot Client is open but no account is signed in. Sign in and this page connects on its own.")
    } else if m.contains("valorant log") || m.contains("region") {
        ("Launch VALORANT once", "Your region is read from VALORANT's log, which only exists after the game has run. Start VALORANT, then come back.")
    } else if m.contains("lockfile") || m.contains("connect") || m.contains("refused") {
        ("Start the Riot Client", "Open the Riot Client and sign in. KRYPTIX connects as soon as it's running; you don't need to restart anything.")
    } else {
        ("Can't reach Riot", "The Riot Client is running but didn't answer. This usually clears up within a few seconds.")
    }
}

pub fn render(_window: &mut Window, cx: &mut App) -> impl IntoElement {
    let p = pal(cx);
    let msg = match &shared(cx).overview { Remote::Failed(e) => e.clone(), _ => String::new() };
    let (title, body) = explain(&msg);
    v_flex().size_full().items_center().justify_center().gap_3().p(px(40.))
        .child(div().w(px(48.)).h(px(4.)).bg(p.accent))
        .child(ui::title(title, px(44.)).text_color(p.text))
        .child(div().max_w(px(460.)).text_center().text_color(p.muted).child(body))
        .child(h_flex().gap_3().items_center()
            .child(Button::new("retry").primary().label("Try again now").on_click(|_, _, cx| {
                let a = api(cx);
                load_app(cx, async move { a.clear_caches().await; Ok(()) }, |_, cx| refresh_overview(cx)).detach();
            }))
            .child(ui::muted("Checking every 5 seconds", cx)))
        .child(div().text_xs().text_color(p.faint).max_w(px(520.)).child(msg))
}

#[cfg(test)]
mod tests {
    #[test]
    fn explains_login_errors() {
        assert_eq!(super::explain("Not signed in to the Riot Client.").0, "Sign in to the Riot Client");
        assert_eq!(super::explain("VALORANT log not found. Launch VALORANT once.").0, "Launch VALORANT once");
        assert_eq!(super::explain("Riot Client lockfile was not found.").0, "Start the Riot Client");
        assert_eq!(super::explain("500").0, "Can't reach Riot");
    }
}
