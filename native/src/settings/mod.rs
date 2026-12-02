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
    /// Open tab (index into `TABS`).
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
        div().id("hotkey").track_focus(&self.hotkey_focus).p_1().rounded(px(8.)).border_1().cursor_pointer()
            .border_color(if self.recording { p.accent } else { p.line2 }).bg(p.bg2)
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
                div().px_2().py_1().text_sm().text_color(p.accent).child("Press keys…").into_any_element()
            } else {
                h_flex().gap_1().children(keys.into_iter().map(|k| div().min_w(px(32.)).px_2().py(px(5.)).rounded(px(6.)).bg(p.surface2).border_1().border_color(p.line2)
                    .flex().justify_center().font_family(ui::MONO).font_weight(FontWeight::BOLD).text_size(px(13.)).text_color(p.text).child(k))).into_any_element()
            })
    }
}

/// Lucide icon from the embedded set.
fn icon(name: &str, size: Pixels, color: Hsla) -> Svg {
    svg().path(format!("icons/{name}.svg")).size(size).text_color(color).flex_none()
}

/// A setting: bold title and muted hint on the left, control on the right, a rule above.
fn row(title: &str, hint: Option<&str>, control: impl IntoElement, cx: &App) -> Div {
    let p = pal(cx);
    h_flex().justify_between().items_center().gap_6().py(px(16.)).border_t_1().border_color(p.line)
        .child(v_flex().flex_1().max_w(px(620.)).gap(px(3.))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).text_color(p.text).child(title.to_string()))
            .children(hint.map(|h| div().text_size(px(13.)).text_color(p.muted).child(h.to_string()))))
        .child(control)
}

fn toggle(id: &'static str, on: bool, f: fn(&mut crate::store::Settings, bool)) -> Switch {
    Switch::new(id).checked(on).on_click(move |v: &bool, _, cx| { let v = *v; update_settings(cx, |s| f(s, v)); })
}

/// Tab label, Lucide icon, card title, card subtitle.
const TABS: [(&str, &str, &str, &str); 7] = [
    ("Appearance", "palette", "Appearance", "Colours for every page, picked in one click."),
    ("Safety", "eye-off", "Safety", "What the app shows about other players."),
    ("Overlay", "frame", "In-game overlay", "A small panel over the game, one hotkey away."),
    ("Notifications", "bell", "Notifications", "Pick what KRYPTIX tells you about."),
    ("Discord", "k-chat", "Discord", "Share what you're playing on your Discord profile."),
    ("Player stats", "k-stats", "Player statistics", "Extra data for player profiles."),
    ("App", "settings-2", "App", "Start-up, storage and updates."),
];

/// The tab's card: title, subtitle and icon on top; rows follow.
fn section(tab: usize, cx: &App) -> Div {
    let p = pal(cx);
    let (_, ic, name, sub) = TABS[tab];
    ui::card(cx).w_full().p(px(28.)).gap_0()
        .child(h_flex().justify_between().items_start().pb(px(20.))
            .child(v_flex().gap(px(4.))
                .child(ui::title(name, px(24.)).text_color(p.text))
                .child(div().text_size(px(13.)).text_color(p.muted).child(sub)))
            .child(icon(ic, px(18.), p.faint)))
}

impl Render for SettingsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let s = settings(cx).clone();

        let all = palettes();
        let current = all.iter().find(|t| t.id == s.theme).map(|t| t.name).unwrap_or(all[0].name);
        let tiles = h_flex().flex_wrap().gap(px(14.)).children(all.into_iter().map(|t| {
            let on = t.id == s.theme;
            let id = t.id;
            v_flex().id(SharedString::from(format!("theme-{id}"))).gap(px(8.)).cursor_pointer()
                .on_click(move |_, window, cx| {
                    update_settings(cx, |s| s.theme = id.to_string());
                    crate::theme::apply(Some(window), cx);
                    cx.refresh_windows();
                })
                .child(h_flex().w(px(150.)).h(px(84.)).rounded(px(10.)).overflow_hidden().p_2().gap_1p5().items_end().bg(t.bg)
                    .border_2().border_color(if on { p.accent } else { p.line2 })
                    .child(v_flex().flex_1().h_full().rounded(px(6.)).bg(t.surface).p_1p5().justify_between()
                        .child(div().font_family(ui::HEAD).font_weight(FontWeight::BOLD).text_size(px(18.)).text_color(t.text).child("Aa"))
                        .child(div().h(px(3.)).w(px(36.)).rounded_full().bg(t.muted)))
                    .child(v_flex().gap_1()
                        .child(div().size(px(12.)).rounded_full().bg(t.accent))
                        .child(div().size(px(12.)).rounded_full().bg(t.gilt))
                        .child(div().size(px(12.)).rounded_full().bg(t.win))))
                .child(h_flex().gap_1p5().items_center()
                    .when(on, |d| d.child(icon("circle-check", px(13.), p.accent)))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(13.)).text_color(if on { p.text } else { p.muted }).child(t.name)))
        }));
        let themes = v_flex().gap(px(16.)).p(px(22.)).rounded(px(10.)).bg(p.bg2).border_1().border_color(p.line)
            .child(div().font_family(ui::MONO).font_weight(FontWeight::BOLD).text_size(px(11.)).text_color(p.muted).child("COLOUR THEME"))
            .child(h_flex().gap_3().items_center()
                .child(ui::title(current, px(28.)).text_color(p.text))
                .child(ui::pill("Active", p.win)))
            .child(tiles);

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
        let link = |id: &'static str, label: &'static str, url: &'static str| Button::new(id).label(label).small().ghost().on_click(move |_, _, cx| cx.open_url(url));

        let panel = match self.tab {
            0 => section(0, cx).child(themes),
            1 => section(1, cx)
                .child(row("Safe mode", Some("Hides opponent ranks, skins and levels, and anything about players who hide their name. Checks the live match every 15 s instead of 5 s."),
                    toggle("safe", s.safe_mode, |s, v| s.safe_mode = v), cx)),
            2 => section(2, cx)
                .child(row("Overlay", Some("An always-on-top panel over the game, shown and hidden with the hotkey."), toggle("overlay", s.overlay, |s, v| s.overlay = v), cx))
                .child(row("Hotkey", Some("Click, then press a combination with Ctrl, Alt or Shift. Esc cancels."), self.hotkey(cx), cx))
                .child(row("Position", Some("The corner of the screen the panel sits in."), corners, cx))
                .child(row("Background opacity", Some("How much of the game shows through the panel."), opacity, cx)),
            3 => section(3, cx)
                .child(row("Friend finished a match", Some("A Windows notification when a friend's match ends."), toggle("n-friend", s.friend_notify, |s, v| s.friend_notify = v), cx))
                .child(row("Match reminders", Some("When a friend you are watching finishes their match."), toggle("n-remind", s.match_reminders, |s, v| s.match_reminders = v), cx))
                .child(row("New chat messages", Some("Direct messages while KRYPTIX is in the background."), toggle("n-chat", s.chat_notify, |s, v| s.chat_notify = v), cx))
                .child(row("Wishlist skin for sale", Some("Checks your shop while the app is open."), toggle("n-wish", s.wishlist_notify, |s, v| s.wishlist_notify = v), cx)),
            4 => section(4, cx)
                .child(row("Show my status on Discord", Some("Your activity, map, agent and rank."), toggle("discord", s.discord, |s, v| s.discord = v), cx))
                .child(row("Application ID", Some("Create an app on the Discord developer portal and paste its ID."),
                    div().w(px(260.)).child(Input::new(&self.discord_id).small()), cx))
                .child(row("Developer portal", Some("Where Discord application IDs come from."), link("portal", "Open Discord developer portal", "https://discord.com/developers/applications"), cx)),
            5 => section(5, cx)
                .child(row("HenrikDev API key", Some("Optional. Unlocks rank history and career stats on player profiles. Sent only to api.henrikdev.xyz."),
                    h_flex().gap_1().child(div().w(px(260.)).child(Input::new(&self.henrik).small()))
                        .child(Button::new("show-key").label(if self.show_key { "Hide" } else { "Show" }).small().ghost().on_click(cx.listener(|this, _, window, cx| {
                            this.show_key = !this.show_key;
                            let masked = !this.show_key;
                            this.henrik.update(cx, |s, cx| s.set_masked(masked, window, cx));
                            cx.notify();
                        }))), cx))
                .child(row("No key yet?", Some("Keys are free from the HenrikDev documentation site."), link("henrik", "Get a key", "https://docs.henrikdev.xyz"), cx)),
            _ => section(6, cx)
                .child(row("Start with Windows", Some("Opens KRYPTIX when you sign in to Windows."),
                    Switch::new("autostart").checked(autostart).disabled(self.autostart.is_none())
                        .on_click(cx.listener(|this, v: &bool, _, cx| this.set_autostart(*v, cx))), cx))
                .child(row("Close to tray", Some("The close button hides the window; quit from the tray icon."), toggle("tray", s.close_to_tray, |s, v| s.close_to_tray = v), cx))
                .child(row("Cache", Some(&format!("Downloaded images and match details: {}.", self.cache.map(system::mb).unwrap_or("…".into()))),
                    Button::new("clear-cache").label("Clear cache").small().disabled(self.cache == Some(0)).on_click(cx.listener(|this, _, _, cx| this.clear_cache(cx))), cx))
                .child(row("Updates", Some(if self.update.is_empty() { "Checks GitHub for a newer version." } else { &self.update }), about, cx))
                .child(row("Patch notes", Some("The latest game changes on the official site."), link("patch", "Open patch notes", "https://playvalorant.com/news/tags/patch-notes/"), cx)),
        };

        // Horizontal tabs: icon and name, red underline on the open one.
        let tabs = h_flex().w_full().gap(px(4.)).border_b_1().border_color(p.line).children(TABS.iter().enumerate().map(|(i, (name, ic, _, _))| {
            let active = i == self.tab;
            h_flex().id(("section", i)).relative().gap(px(8.)).items_center().px(px(12.)).py(px(12.)).cursor_pointer()
                .text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(if active { p.text } else { p.muted })
                .when(!active, |d| d.hover(|s| s.text_color(p.text)))
                .on_click(cx.listener(move |this, _, _, cx| { this.tab = i; cx.notify(); }))
                .child(icon(ic, px(15.), if active { p.accent } else { p.muted }))
                .child(name.to_string())
                .when(active, |d| d.child(div().absolute().left_0().right_0().bottom(px(-1.)).h(px(2.)).bg(p.accent)))
        }));

        let saved = h_flex().gap_3().items_center().text_size(px(12.)).text_color(p.muted)
            .child(h_flex().gap_1p5().items_center().child(icon("circle-check", px(14.), p.muted)).child("Saved as you change it"))
            .child(div().w(px(1.)).h(px(14.)).bg(p.line2))
            .child(div().font_family(ui::MONO).child(format!("v{}", env!("CARGO_PKG_VERSION"))));

        ui::scroll("settings", ui::page_head(Some("Make it yours"), "Settings", Some("Small adjustments. Everything here stays on this PC.".into()), Some(saved.into_any_element()), cx)
            .child(v_flex().gap(px(18.)).child(tabs).child(panel)))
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
