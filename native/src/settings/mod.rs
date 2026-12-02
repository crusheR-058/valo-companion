//! Settings: theme, safe mode, overlay, notifications, Discord, HenrikDev key, Windows start-up, cache, updates.
//! This page only writes `store::Settings`; the features that use a setting read it themselves.
mod system;

use crate::{rt::load, store::{settings, update_settings}, theme::{palettes, pal}, ui};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, Sizable, button::{Button, ButtonVariants}, h_flex, input::{Input, InputEvent, InputState}, switch::Switch, v_flex};

use system::newer;

const CORNERS: &[(&str, &str)] = &[("top-left", "Top left"), ("top-right", "Top right"), ("bottom-left", "Bottom left"), ("bottom-right", "Bottom right")];
const OPACITY: &[f32] = &[0.6, 0.7, 0.8, 0.92, 1.0];

pub fn view(_arg: Option<String>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| SettingsPage::new(window, cx)).into()
}

pub struct SettingsPage {
    discord_id: Entity<InputState>,
    henrik: Entity<InputState>,
    show_key: bool,
    recording: bool,
    hotkey_focus: FocusHandle,
    autostart: Option<bool>,
    cache: Option<u64>,
    update: String,
    /// Section shown in the right panel (index into `SECTIONS`).
    tab: usize,
    _tasks: Vec<Task<()>>,
    _subs: Vec<Subscription>,
}

impl SettingsPage {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let s = settings(cx).clone();
        let discord_id = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. 1234567890123456789").default_value(s.discord_id.clone()));
        let henrik = cx.new(|cx| InputState::new(window, cx).placeholder("HDEV-…").masked(true).default_value(s.henrik_key.clone()));
        let _subs = vec![
            cx.subscribe_in(&discord_id, window, |_, st, e: &InputEvent, window, cx| if let InputEvent::Change = e {
                let raw = st.read(cx).value().to_string();
                let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
                if digits != raw { st.update(cx, |st, cx| st.set_value(digits.clone(), window, cx)); }
                if settings(cx).discord_id != digits { update_settings(cx, |s| s.discord_id = digits); }
            }),
            cx.subscribe(&henrik, |_, st, e: &InputEvent, cx| if let InputEvent::Change = e {
                let key = st.read(cx).value().trim().to_string();
                if settings(cx).henrik_key != key { update_settings(cx, |s| s.henrik_key = key); }
            }),
        ];
        let mut page = SettingsPage {
            discord_id, henrik, show_key: false, recording: false, hotkey_focus: cx.focus_handle(),
            autostart: None, cache: None, update: String::new(), tab: 0, _tasks: vec![], _subs,
        };
        page._tasks = vec![
            load(cx, async { Ok(system::autostart_enabled()) }, |this, r, _| this.autostart = r.ok()),
            load(cx, async { Ok(system::cache_size()) }, |this, r, _| this.cache = r.ok()),
        ];
        page
    }

    fn set_autostart(&mut self, on: bool, cx: &mut Context<Self>) {
        self._tasks.push(load(cx, async move { system::set_autostart(on) }, move |this, r, cx| match r {
            Ok(()) => { this.autostart = Some(on); update_settings(cx, |s| s.start_with_windows = on); }
            Err(e) => this.update = format!("Couldn't change start-up: {e}"),
        }));
    }

    fn clear_cache(&mut self, cx: &mut Context<Self>) {
        self._tasks.push(load(cx, async { Ok(system::clear_cache()) }, |this, r, _| {
            let freed = r.unwrap_or(0);
            this.cache = Some(0);
            this.update = format!("Cleared {}. Images download again after a restart.", system::mb(freed));
        }));
    }

    fn check_update(&mut self, cx: &mut Context<Self>) {
        self.update = "Checking…".into();
        self._tasks.push(load(cx, system::latest_version(), |this, r, _| {
            let cur = env!("CARGO_PKG_VERSION");
            this.update = match r {
                Ok(v) if newer(&v, cur) => format!("Version {v} is available."),
                Ok(_) => format!("You're on the latest version ({cur})."),
                Err(e) => format!("Couldn't check for updates: {e}"),
            };
        }));
        cx.notify();
    }

    fn hotkey(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = pal(cx);
        let value = settings(cx).hotkey.clone();
        let keys: Vec<String> = value.split('+').map(String::from).collect();
        div().id("hotkey").track_focus(&self.hotkey_focus).px_3().py_1().border_1().cursor_pointer()
            .border_color(if self.recording { p.accent } else { p.line2 }).bg(p.surface2)
            .on_click(cx.listener(|this, _, window, cx| { this.recording = true; window.focus(&this.hotkey_focus, cx); cx.notify(); }))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if !this.recording { return; }
                cx.stop_propagation();
                let k = &e.keystroke;
                if k.key == "escape" { this.recording = false; }
                else if let Some(h) = system::hotkey(k.modifiers.control, k.modifiers.alt, k.modifiers.shift, &k.key) {
                    update_settings(cx, |s| s.hotkey = h);
                    this.recording = false;
                }
                cx.notify();
            }))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| { this.recording = false; cx.notify(); }))
            .child(if self.recording {
                div().text_sm().text_color(p.accent).child("Press keys…").into_any_element()
            } else {
                h_flex().gap_1().children(keys.into_iter().map(|k| div().px_1p5().bg(p.surface).border_1().border_color(p.line2).border_b_2().font_family(ui::LABEL).font_weight(FontWeight::SEMIBOLD).text_sm().child(k.to_uppercase()))).into_any_element()
            })
    }
}

/// A setting: title and hint on the left, control on the right.
fn row(title: &str, hint: Option<&str>, control: impl IntoElement, cx: &App) -> Div {
    h_flex().justify_between().items_center().gap_4().py_3().border_b_1().border_color(pal(cx).line)
        .child(v_flex().flex_1().gap_0p5()
            .child(div().font_family(ui::LABEL).font_weight(FontWeight::SEMIBOLD).text_color(pal(cx).text).child(title.to_uppercase()))
            .children(hint.map(|h| ui::muted(h.to_string(), cx))))
        .child(control)
}

fn toggle(id: &'static str, on: bool, f: fn(&mut crate::store::Settings, bool)) -> Switch {
    Switch::new(id).checked(on).on_click(move |v: &bool, _, cx| { let v = *v; update_settings(cx, |s| f(s, v)); })
}

const SECTIONS: [&str; 7] = ["Appearance", "Safety", "In-game overlay", "Notifications", "Discord", "Player statistics", "App"];

/// The right-hand options panel: big section title with a red tick, then the rows.
fn section(title: &str, cx: &App) -> Div {
    let p = pal(cx);
    ui::card_hot(cx).flex_1().min_w_0().p(px(24.)).gap_0()
        .child(h_flex().gap_2().items_center().pb_2()
            .child(div().w(px(4.)).h(px(28.)).bg(p.accent))
            .child(ui::title(title.to_string(), px(34.)).text_color(p.text)))
}

impl Render for SettingsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let s = settings(cx).clone();

        let themes = h_flex().flex_wrap().gap_3().children(palettes().into_iter().map(|t| {
            let on = t.id == s.theme;
            let id = t.id;
            v_flex().id(SharedString::from(format!("theme-{id}"))).gap_1p5().items_center().cursor_pointer()
                .on_click(move |_, window, cx| {
                    update_settings(cx, |s| s.theme = id.to_string());
                    crate::theme::apply(Some(window), cx);
                    cx.refresh_windows();
                })
                .child(h_flex().relative().w(px(140.)).h(px(80.)).overflow_hidden().p_2().gap_1p5().items_end().bg(t.bg)
                    .border_2().border_color(if on { p.accent } else { p.line2 })
                    .child(v_flex().flex_1().h_full().bg(t.surface).p_1p5().justify_between()
                        .child(div().font_family(ui::HEAD).text_size(px(20.)).text_color(t.text).child("AA"))
                        .child(div().h(px(3.)).w(px(36.)).bg(t.muted)))
                    .child(v_flex().gap_1().child(div().size(px(14.)).bg(t.accent)).child(div().size(px(14.)).bg(t.gilt)).child(div().size(px(14.)).bg(t.win)))
                    .when(on, |d| d.child(ui::notch(p.accent, px(14.)))))
                .child(div().font_family(ui::LABEL).font_weight(FontWeight::SEMIBOLD).text_size(px(12.)).text_color(if on { p.text } else { p.muted }).child(t.name.to_uppercase()))
        }));

        let corners = h_flex().gap_1().children(CORNERS.iter().enumerate().map(|(i, (k, label))| {
            let b = Button::new(("corner", i)).label(*label).small();
            (if s.overlay_corner == *k { b.primary() } else { b.ghost() }).on_click(move |_, _, cx| update_settings(cx, |s| s.overlay_corner = k.to_string()))
        }));
        let opacity = h_flex().gap_1().children(OPACITY.iter().enumerate().map(|(i, &o)| {
            let b = Button::new(("opacity", i)).label(format!("{:.0}%", o * 100.)).small();
            (if (s.overlay_opacity - o).abs() < 0.01 { b.primary() } else { b.ghost() }).on_click(move |_, _, cx| update_settings(cx, |s| s.overlay_opacity = o))
        }));

        let autostart = self.autostart.unwrap_or(s.start_with_windows);
        let has_update = self.update.starts_with("Version ");
        let about = h_flex().gap_2()
            .child(Button::new("check").label("Check for updates").small().on_click(cx.listener(|this, _, _, cx| this.check_update(cx))))
            .when(has_update, |d| d.child(Button::new("download").label("Download").small().primary().on_click(|_, _, cx| cx.open_url(system::RELEASES))));

        let panel = match self.tab {
            0 => section("Appearance", cx).child(div().pt_2().child(themes)),
            1 => section("Safety", cx)
                .child(row("Safe mode", Some("Hides opponent ranks, skins and levels, and anything about players who hide their name. Checks the live match every 15 s instead of 5 s."),
                    toggle("safe", s.safe_mode, |s, v| s.safe_mode = v), cx)),
            2 => section("In-game overlay", cx)
                .child(row("Overlay", Some("An always-on-top panel over the game, shown and hidden with the hotkey."), toggle("overlay", s.overlay, |s, v| s.overlay = v), cx))
                .child(row("Hotkey", Some("Click, then press a combination with Ctrl, Alt or Shift. Esc cancels."), self.hotkey(cx), cx))
                .child(row("Position", None, corners, cx))
                .child(row("Background opacity", None, opacity, cx)),
            3 => section("Notifications", cx)
                .child(row("Friend finished a match", None, toggle("n-friend", s.friend_notify, |s, v| s.friend_notify = v), cx))
                .child(row("Match reminders", Some("When a friend you are watching finishes their match."), toggle("n-remind", s.match_reminders, |s, v| s.match_reminders = v), cx))
                .child(row("New chat messages", None, toggle("n-chat", s.chat_notify, |s, v| s.chat_notify = v), cx))
                .child(row("Wishlist skin for sale", Some("Checks your shop while the app is open."), toggle("n-wish", s.wishlist_notify, |s, v| s.wishlist_notify = v), cx)),
            4 => section("Discord", cx)
                .child(row("Show my status on Discord", Some("Your activity, map, agent and rank."), toggle("discord", s.discord, |s, v| s.discord = v), cx))
                .child(row("Application ID", Some("Create an app on the Discord developer portal and paste its ID."),
                    div().w(px(260.)).child(Input::new(&self.discord_id).small()), cx))
                .child(h_flex().child(Button::new("portal").label("Open Discord developer portal").small().ghost()
                    .on_click(|_, _, cx| cx.open_url("https://discord.com/developers/applications")))),
            5 => section("Player statistics", cx)
                .child(row("HenrikDev API key", Some("Optional. Unlocks rank history and career stats on player profiles. Sent only to api.henrikdev.xyz."),
                    h_flex().gap_1().child(div().w(px(260.)).child(Input::new(&self.henrik).small()))
                        .child(Button::new("show-key").label(if self.show_key { "Hide" } else { "Show" }).small().ghost().on_click(cx.listener(|this, _, window, cx| {
                            this.show_key = !this.show_key;
                            let masked = !this.show_key;
                            this.henrik.update(cx, |s, cx| s.set_masked(masked, window, cx));
                            cx.notify();
                        }))), cx))
                .child(h_flex().child(Button::new("henrik").label("Get a key").small().ghost().on_click(|_, _, cx| cx.open_url("https://docs.henrikdev.xyz")))),
            _ => section("App", cx)
                .child(row("Start with Windows", Some("Opens KRYPTIX when you sign in to Windows."),
                    Switch::new("autostart").checked(autostart).disabled(self.autostart.is_none())
                        .on_click(cx.listener(|this, v: &bool, _, cx| this.set_autostart(*v, cx))), cx))
                .child(row("Close to tray", Some("The close button hides the window; quit from the tray icon."), toggle("tray", s.close_to_tray, |s, v| s.close_to_tray = v), cx))
                .child(row("Cache", Some(&format!("Downloaded images and match details: {}.", self.cache.map(system::mb).unwrap_or("…".into()))),
                    Button::new("clear-cache").label("Clear cache").small().disabled(self.cache == Some(0)).on_click(cx.listener(|this, _, _, cx| this.clear_cache(cx))), cx))
                .child(row("Updates", Some(if self.update.is_empty() { "Checks GitHub for a newer version." } else { &self.update }), about, cx))
                .child(row("Patch notes", None, Button::new("patch").label("Open patch notes").small().ghost()
                    .on_click(|_, _, cx| cx.open_url("https://playvalorant.com/news/tags/patch-notes/")), cx)),
        };

        // Game-options style: section list on the left, the chosen section on the right.
        let nav = v_flex().w(px(230.)).flex_none().gap(px(2.)).children(SECTIONS.iter().enumerate().map(|(i, name)| {
            let active = i == self.tab;
            h_flex().id(("section", i)).gap_3().px_3().py(px(10.)).cursor_pointer().border_l(px(3.))
                .font_family(ui::LABEL).font_weight(FontWeight::SEMIBOLD).text_size(px(13.))
                .when(active, |d| d.border_color(p.accent).text_color(p.text)
                    .bg(linear_gradient(90., linear_color_stop(p.accent.opacity(0.22), 0.), linear_color_stop(p.accent.opacity(0.), 1.))))
                .when(!active, |d| d.border_color(p.line).text_color(p.muted).hover(|s| s.bg(p.surface).text_color(p.text)))
                .on_click(cx.listener(move |this, _, _, cx| { this.tab = i; cx.notify(); }))
                .child(ui::title(format!("{:02}", i + 1), px(18.)).text_color(if active { p.accent } else { p.faint }))
                .child(div().child(name.to_uppercase()))
        }));

        ui::scroll("settings", ui::page_col("Settings", Some(format!("KRYPTIX {} · everything here stays on this PC", env!("CARGO_PKG_VERSION")).into()), None, cx)
            .child(h_flex().gap_4().items_start().child(nav).child(panel)))
    }
}

/// Quiet update check at start-up; the Download button lives in Settings.
pub fn init(cx: &mut App) {
    crate::rt::load_app(cx, system::latest_version(), |r, cx| {
        let Ok(v) = r else { return };
        if !newer(&v, env!("CARGO_PKG_VERSION")) { return; }
        if let Some(w) = cx.windows().first().copied() {
            w.update(cx, |_, window, cx| ui::toast(window, cx, format!("KRYPTIX {v} is available. Get it from Settings."))).ok();
        }
    }).detach();
}
