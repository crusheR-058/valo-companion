//! KRYPTIX palettes. Pages read colours with `pal(cx)`; `apply` also maps them onto gpui-component's theme
//! so buttons, inputs, lists and tabs match.
use gpui::{App, Hsla, Rgba, Window, rgb, rgba};
use gpui_component::{Theme, ThemeMode};

#[derive(Clone, Copy)]
pub struct Palette {
    pub id: &'static str,
    pub name: &'static str,
    pub dark: bool,
    pub bg: Hsla,
    pub bg2: Hsla,
    pub surface: Hsla,
    pub surface2: Hsla,
    pub line: Hsla,
    pub line2: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    pub gilt: Hsla,
    pub win: Hsla,
    pub loss: Hsla,
    pub accent_ink: Hsla,
}

fn c(hex: u32) -> Hsla { rgb(hex).into() }
fn a(rgb_hex: u32, alpha: f32) -> Hsla {
    let Rgba { r, g, b, .. } = rgba(rgb_hex << 8 | 0xff);
    Rgba { r, g, b, a: alpha }.into()
}

pub fn palettes() -> [Palette; 4] {
    [
        // Near-black panels and signal red.
        Palette { id: "kryptix", name: "KRYPTIX", dark: true,
            bg: c(0x0a0a0b), bg2: c(0x0d0d0f), surface: c(0x121214), surface2: c(0x1a1a1d), line: a(0xffffff, 0.07), line2: a(0xffffff, 0.13),
            text: c(0xf2f2f3), muted: c(0x9a9aa2), faint: c(0x5c5c64), accent: c(0xff4655), gilt: c(0xf2c14e), win: c(0x3ecf8e), loss: c(0xff4655), accent_ink: c(0xffffff) },
        Palette { id: "ink", name: "Ink & pearl", dark: true,
            bg: c(0x0e1216), bg2: c(0x11161b), surface: c(0x151b21), surface2: c(0x1b222a), line: a(0xece8e1, 0.08), line2: a(0xece8e1, 0.14),
            text: c(0xece8e1), muted: c(0x8b939c), faint: c(0x5d656e), accent: c(0x86e0cf), gilt: c(0xd4b27a), win: c(0x86e0cf), loss: c(0xd98282), accent_ink: c(0x0b1714) },
        Palette { id: "crimson", name: "Crimson", dark: true,
            bg: c(0x140d10), bg2: c(0x181014), surface: c(0x1d1418), surface2: c(0x251a1f), line: a(0xf0e1e1, 0.08), line2: a(0xf0e1e1, 0.15),
            text: c(0xf1e6e3), muted: c(0xa2908f), faint: c(0x6f5f60), accent: c(0xe8a0a6), gilt: c(0xd9b27e), win: c(0x9fd8c5), loss: c(0xe8858d), accent_ink: c(0x1d0e11) },
        Palette { id: "daylight", name: "Daylight", dark: false,
            bg: c(0xeef0f2), bg2: c(0xe6e9ec), surface: c(0xf8f9fa), surface2: c(0xffffff), line: a(0x0e1216, 0.08), line2: a(0x0e1216, 0.16),
            text: c(0x11161b), muted: c(0x5b636c), faint: c(0x8a929a), accent: c(0x1f8f7c), gilt: c(0x9a7333), win: c(0x1f8f7c), loss: c(0xb8484d), accent_ink: c(0xffffff) },
    ]
}

/// The palette chosen in Settings, with opaque panel colours (KRYPTIX red when unknown).
fn solid(cx: &App) -> Palette {
    let id = crate::store::settings(cx).theme.clone();
    palettes().into_iter().find(|p| p.id == id).unwrap_or(palettes()[0])
}

/// The palette for pages: panels are translucent glass over the app backdrop.
pub fn pal(cx: &App) -> Palette {
    let mut p = solid(cx);
    let (a1, a2) = if p.dark { (0.52, 0.66) } else { (0.62, 0.74) };
    p.surface = p.surface.opacity(a1);
    p.surface2 = p.surface2.opacity(a2);
    p.bg2 = p.bg2.opacity(if p.dark { 0.6 } else { 0.7 });
    p
}

/// Applies the chosen palette to gpui-component. Call at startup and when the theme setting changes.
pub fn apply(window: Option<&mut Window>, cx: &mut App) {
    let p = pal(cx);
    let s = solid(cx);
    Theme::change(if p.dark { ThemeMode::Dark } else { ThemeMode::Light }, window, cx);
    let t = Theme::global_mut(cx);
    t.font_family = crate::ui::HEAD.into();
    t.radius = gpui::px(8.);
    t.radius_lg = gpui::px(12.);
    t.background = p.bg;
    t.foreground = p.text;
    t.border = p.line2;
    t.input = p.line2;
    t.ring = p.accent;
    t.caret = p.accent;
    t.primary = p.accent;
    t.primary_hover = p.accent.opacity(0.85);
    t.primary_active = p.accent.opacity(0.7);
    t.primary_foreground = p.accent_ink;
    t.button_primary = p.accent;
    t.button_primary_hover = p.accent.opacity(0.85);
    t.button_primary_active = p.accent.opacity(0.7);
    t.button_primary_foreground = p.accent_ink;
    t.secondary = p.surface2;
    t.secondary_hover = p.line2;
    t.secondary_active = p.line;
    t.secondary_foreground = p.text;
    t.muted = p.surface;
    t.muted_foreground = p.muted;
    // Menus and popups float over content, so they stay solid.
    t.popover = s.surface2;
    t.popover_foreground = p.text;
    t.colors.list = p.surface;
    t.list_hover = p.surface2;
    t.list_active = p.accent.opacity(0.14);
    t.list_active_border = p.accent;
    t.list_head = p.bg2;
    t.list_even = p.bg2;
    t.table = p.surface;
    t.table_head = p.bg2;
    t.table_hover = p.surface2;
    t.table_even = p.bg2;
    t.table_row_border = p.line;
    t.tab = gpui::transparent_black();
    t.tab_active = p.surface2;
    t.tab_bar = p.bg2;
    t.tab_foreground = p.muted;
    t.tab_active_foreground = p.text;
    t.sidebar = p.bg2;
    t.sidebar_border = p.line;
    t.sidebar_foreground = p.text;
    t.sidebar_accent = p.surface2;
    t.sidebar_accent_foreground = p.text;
    t.sidebar_primary = p.accent;
    t.sidebar_primary_foreground = p.accent_ink;
    t.selection = p.accent.opacity(0.3);
    t.scrollbar_thumb = p.line2;
    t.title_bar = p.bg2;
    t.title_bar_border = p.line;
    t.success = p.win;
    t.danger = p.loss;
    t.window_border = p.line;
    t.chart_1 = p.accent;
    t.chart_2 = p.win;
    t.chart_3 = p.gilt;
    // Buttons read derived tokens, not the fields above; rebuild them.
    t.tokens = gpui_component::ThemeTokens::from(&t.colors);
}
