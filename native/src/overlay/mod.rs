//! In-game overlay: a small borderless, always-on-top, see-through window with your rank, today's session
//! and the live match. The global hotkey (Settings, default Alt+F) shows and hides it even while the game
//! has focus. It never takes focus from the game. Works over borderless/windowed VALORANT; exclusive
//! fullscreen draws over every window, so nothing can show there.
use crate::{
    api::rank_of,
    background::{api, shared},
    content::content,
    games::{self, Session},
    live::{self, model::Phase},
    rt::{every, load},
    store::settings,
    theme::pal,
    ui,
};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use gpui::{prelude::*, *};
use gpui_component::{h_flex, v_flex};
use std::time::Duration;

const WIDTH: f32 = 340.;
/// Height before the first layout; then the window shrinks to the panel so it never blocks clicks below it.
const START_HEIGHT: f32 = 160.;
const PAD: f32 = 24.;

#[derive(Default)]
struct Overlay {
    window: Option<WindowHandle<OverlayView>>,
    manager: Option<GlobalHotKeyManager>,
    /// Registered hotkey and the settings it came from (`overlay`, `hotkey`).
    hotkey: Option<HotKey>,
    applied: Option<(bool, String)>,
    /// Corner the open window was placed in, and the panel height it was sized for.
    corner: String,
    height: f32,
}
impl Global for Overlay {}

pub fn init(cx: &mut App) {
    // The manager must live on the UI thread: its hidden window gets WM_HOTKEY through GPUI's message loop.
    let manager = GlobalHotKeyManager::new().map_err(|e| eprintln!("overlay hotkey: {e}")).ok();
    cx.set_global(Overlay { manager, ..Default::default() });
    // Closing the main window must not leave the app running for the overlay alone.
    cx.on_window_closed(|cx, _| {
        let Some(h) = cx.global::<Overlay>().window else { return };
        if cx.windows().iter().all(|w| w.window_id() == h.window_id()) { close(cx); }
    }).detach();
    cx.spawn(async move |cx| loop {
        cx.update(|cx| {
            sync(cx);
            while let Ok(e) = GlobalHotKeyEvent::receiver().try_recv() {
                let ours = cx.global::<Overlay>().hotkey.is_some_and(|h| h.id() == e.id());
                if ours && e.state() == HotKeyState::Pressed { toggle(cx); }
            }
        });
        cx.background_executor().timer(Duration::from_millis(120)).await;
    }).detach();
}

/// Applies setting changes: (un)registers the hotkey, closes the overlay when turned off, moves it to a new corner.
fn sync(cx: &mut App) {
    let s = settings(cx);
    let want = (s.overlay, s.hotkey.trim().to_string());
    let corner = s.overlay_corner.clone();
    let o = cx.global_mut::<Overlay>();
    if o.applied.as_ref() != Some(&want) {
        if let (Some(m), Some(h)) = (&o.manager, o.hotkey.take()) { let _ = m.unregister(h); }
        let err = if !want.0 { None } else {
            match (&o.manager, want.1.parse::<HotKey>()) {
                (Some(m), Ok(h)) => match m.register(h) {
                    Ok(()) => { o.hotkey = Some(h); None }
                    Err(_) => Some(format!("{} is already used by another app. Pick another hotkey in Settings.", want.1)),
                },
                (_, Err(_)) => Some(format!("\"{}\" is not a valid hotkey.", want.1)),
                (None, _) => Some("Global hotkeys are unavailable.".to_string()),
            }
        };
        o.applied = Some(want.clone());
        if let Some(e) = err { ui::system_notify(cx, "Overlay hotkey", e); }
        if !want.0 { close(cx); return; }
    }
    let o = cx.global::<Overlay>();
    if o.window.is_some() && o.corner != corner { close(cx); open(cx); }
}

pub fn toggle(cx: &mut App) {
    if cx.global::<Overlay>().window.is_some() { close(cx) } else if settings(cx).overlay { open(cx) }
}

fn close(cx: &mut App) {
    if let Some(h) = cx.global_mut::<Overlay>().window.take() { let _ = h.update(cx, |_, w, _| w.remove_window()); }
    cx.global_mut::<crate::live::LiveState>().overlay_open = false;
}

/// Top-left of the overlay inside `area` for a corner name ("top-left", "bottom-right", …).
fn origin_for(corner: &str, area: Bounds<Pixels>, height: f32) -> Point<Pixels> {
    let x = if corner.ends_with("left") { area.origin.x + px(PAD) } else { area.origin.x + area.size.width - px(WIDTH + PAD) };
    let y = if corner.starts_with("bottom") { area.origin.y + area.size.height - px(height + PAD) } else { area.origin.y + px(PAD) };
    point(x, y)
}

fn open(cx: &mut App) {
    let Some(display) = cx.primary_display() else { return };
    let corner = settings(cx).overlay_corner.clone();
    let height = Some(cx.global::<Overlay>().height).filter(|h| *h > 0.).unwrap_or(START_HEIGHT);
    let bounds = Bounds { origin: origin_for(&corner, display.visible_bounds(), height), size: size(px(WIDTH), px(height)) };
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: Some(display.id()),
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    // Set before opening: the first layout (`fit`) reads it.
    cx.global_mut::<Overlay>().corner = corner;
    match cx.open_window(opts, |_, cx| cx.new(OverlayView::new)) {
        Ok(h) => {
            cx.global_mut::<Overlay>().window = Some(h);
            cx.global_mut::<crate::live::LiveState>().overlay_open = true;
            live::refresh(cx);
        }
        Err(e) => eprintln!("overlay window: {e}"),
    }
}

/// Fits the window to the panel's laid-out height. Top corners resize in place; bottom corners reopen
/// at the new origin, since GPUI has no window-move call (it only happens when the lobby size changes).
fn fit(h: Pixels, window: &mut Window, cx: &mut App) {
    let h = (h / px(1.)).ceil();
    let o = cx.global_mut::<Overlay>();
    if (o.height - h).abs() < 2. { return; }
    o.height = h;
    if o.corner.starts_with("bottom") { cx.defer(|cx| { close(cx); open(cx); }); } else { window.resize(size(px(WIDTH), px(h))); }
}

pub struct OverlayView {
    session: Option<Session>,
    tick: u32,
    _tasks: Vec<Task<()>>,
}

impl OverlayView {
    fn new(cx: &mut Context<Self>) -> Self {
        OverlayView {
            session: None,
            tick: 0,
            // Session every 60 s; the agent-select timer redraws every second.
            _tasks: vec![every(cx, Duration::from_secs(1), |this, cx| {
                if this.tick % 60 == 0 {
                    let a = api(cx);
                    this._tasks.truncate(1);
                    this._tasks.push(load(cx, async move { a.competitive_updates(None, 0, 20).await }, |this, r, _| {
                        if let Ok(u) = r { this.session = Some(games::session(&u, games::local_midnight_ms())); }
                    }));
                }
                this.tick = this.tick.wrapping_add(1);
                cx.notify();
            })],
        }
    }
}

impl Render for OverlayView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let s = settings(cx);
        let (opacity, safe, hotkey) = (s.overlay_opacity.clamp(0.3, 1.), s.safe_mode, s.hotkey.clone());
        let c = content(cx);

        let rank = shared(cx).overview.ready().map(|ov| rank_of(&ov["mmr"]));
        let rank_row = h_flex().gap_3().items_center()
            .children(rank.map(|(tier, rr, _)| {
                let icon = c.tier(tier).and_then(|t| t["smallIcon"].as_str().map(String::from)).unwrap_or_default();
                h_flex().gap_2().items_center()
                    .when(tier > 0, |d| d.child(ui::net_img(&icon, px(30.), px(30.), cx)))
                    .child(v_flex()
                        .child(ui::title(c.tier_name(tier), px(24.)).text_color(p.text))
                        .child(div().font_family(ui::LABEL).text_xs().text_color(p.accent).child(format!("{rr} RR"))))
            }))
            .child(div().flex_1())
            .children(self.session.clone().filter(|s| s.games > 0).map(|s| v_flex().items_end()
                .child(div().font_family(ui::HEAD).text_size(px(24.)).text_color(if s.rr >= 0 { p.win } else { p.loss })
                    .child(format!("{}{} RR", if s.rr >= 0 { "+" } else { "−" }, s.rr.abs())))
                .child(div().font_family(ui::LABEL).text_xs().text_color(p.muted).child(format!("{} TODAY{}", s.games, if s.streak.is_empty() { String::new() } else { format!(" · {}", s.streak) })))));

        let st = live::state(cx);
        let lobby = st.lobby.clone();
        let status = live::my_status(cx);
        let line = match lobby.phase {
            Phase::Pregame => format!("Agent select · {}{}", live::map_name(&lobby.map, cx),
                live::phase_left(cx).map(|t| format!(" · {}s", t.ceil() as i64)).unwrap_or_default()),
            Phase::Ingame => format!("Live · {}{}", live::map_name(&lobby.map, cx),
                status.as_ref().and_then(|s| s.score).map(|(a, b)| format!(" · {a}–{b}")).unwrap_or_default()),
            Phase::Idle => match status.as_ref().map(|s| s.loop_state.as_str()) {
                Some("MENUS") => "In the menus".into(),
                Some(_) => "Loading into a match…".into(),
                None => "Waiting for VALORANT".into(),
            },
        };
        let players: Vec<_> = lobby.players.iter().filter(|pl| pl.ally || !safe).cloned().collect();
        let rows = players.iter().enumerate().map(|(i, pl)| {
            let hidden = live::restricted(pl, safe);
            let sc = live::state(cx).scout.get(&pl.puuid).and_then(|r| r.ready()).cloned();
            let name = pl.name.clone().unwrap_or_else(|| format!("Hidden · {}", live::agent_name(&pl.agent, cx)));
            h_flex().gap_2().items_center().text_sm().pl(px(6.)).border_l_2().border_color(if pl.ally { p.win } else { p.loss })
                .when(i > 0 && players[i - 1].ally && !pl.ally, |d| d.mt_2())
                .child(ui::agent_icon(&pl.agent, px(22.), cx))
                .child(div().flex_1().min_w_0().truncate().text_color(if pl.ally { p.text } else { p.loss }).child(name))
                .child(match sc {
                    Some(sc) if !hidden => ui::rank_chip(sc.tier, Some(sc.rr), cx),
                    _ => div().text_color(p.faint).child("·").into_any_element(),
                })
        }).collect::<Vec<_>>();

        let panel = v_flex().relative().w_full().gap_3().p(px(14.)).pl(px(17.)).rounded(px(2.))
            .bg(p.bg.opacity(opacity)).border_1().border_color(p.line2).text_color(p.text)
            .child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(p.accent))
            .child(ui::notch(p.accent, px(12.)))
            .child(h_flex().items_center().justify_between()
                .child(ui::title("KRYPTIX", px(16.)).text_color(p.accent))
                .child(h_flex().gap_2().items_center()
                    .child(div().text_xs().text_color(p.faint).child(hotkey))
                    .child(div().id("ov-close").px_1().text_color(p.muted).cursor_pointer().hover(|s| s.text_color(p.text))
                        .on_click(|_, _, cx| close(cx)).child("×"))))
            .child(rank_row)
            .child(div().font_family(ui::LABEL).font_weight(FontWeight::SEMIBOLD).text_size(px(12.)).text_color(p.muted).child(line.to_uppercase()))
            .when(!rows.is_empty(), |d| d.child(v_flex().gap_1().children(rows)))
            .child(canvas(|b, window, cx| fit(b.size.height, window, cx), |_, _, _, _| {}).absolute().size_full());
        div().size_full().child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::origin_for;
    use gpui::{Bounds, point, px, size};
    #[test]
    fn corners() {
        let area = Bounds { origin: point(px(0.), px(0.)), size: size(px(1920.), px(1040.)) };
        assert_eq!(origin_for("top-left", area, 200.), point(px(24.), px(24.)));
        assert_eq!(origin_for("bottom-right", area, 200.), point(px(1920. - 340. - 24.), px(1040. - 200. - 24.)));
    }
}
