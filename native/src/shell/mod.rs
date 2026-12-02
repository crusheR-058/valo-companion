//! The main window: sidebar rail, the current page (or the "start the Riot Client" gate), Ctrl+K palette,
//! Ctrl+1…9 shortcuts.
mod gate;
mod palette;
mod rail;

use crate::{background::shared, pages::{self, NavRequest, PageId}, rt::Remote, theme::pal};
use gpui::{prelude::*, *};
use gpui_component::h_flex;
use std::collections::HashMap;

actions!(kryptix, [OpenPalette, ClosePalette, Page1, Page2, Page3, Page4, Page5, Page6, Page7, Page8, Page9]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-k", OpenPalette, None),
        KeyBinding::new("escape", ClosePalette, None),
        KeyBinding::new("ctrl-1", Page1, None), KeyBinding::new("ctrl-2", Page2, None), KeyBinding::new("ctrl-3", Page3, None),
        KeyBinding::new("ctrl-4", Page4, None), KeyBinding::new("ctrl-5", Page5, None), KeyBinding::new("ctrl-6", Page6, None),
        KeyBinding::new("ctrl-7", Page7, None), KeyBinding::new("ctrl-8", Page8, None), KeyBinding::new("ctrl-9", Page9, None),
    ]);
}

pub struct Shell {
    page: PageId,
    /// Pages keep their state while you move around; a navigation with an argument rebuilds the page.
    views: HashMap<PageId, AnyView>,
    palette: Option<Entity<palette::Palette>>,
    focus: FocusHandle,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Root syncs gpui-component's theme to the system appearance; put the KRYPTIX palette back on top.
        crate::theme::apply(Some(window), cx);
        cx.set_global(NavRequest::default());
        cx.observe_global_in::<NavRequest>(window, |this, window, cx| {
            // global_mut counts as a change and re-fires this observer, so only take when a request is waiting.
            if cx.global::<NavRequest>().0.is_none() { return; }
            if let Some((page, arg)) = cx.global_mut::<NavRequest>().0.take() { this.go(page, arg, window, cx); }
        }).detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut s = Shell { page: PageId::Dashboard, views: HashMap::new(), palette: None, focus };
        // Debug builds: KRYPTIX_PAGE=weapons opens that page, so screenshots need no key presses.
        let start = std::env::var("KRYPTIX_PAGE").ok().filter(|_| cfg!(debug_assertions))
            .and_then(|q| pages::all().find(|i| i.label.eq_ignore_ascii_case(&q) || format!("{:?}", i.id).eq_ignore_ascii_case(&q)).map(|i| i.id));
        s.go(start.unwrap_or(PageId::Dashboard), None, window, cx);
        s
    }

    pub fn go(&mut self, page: PageId, arg: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if arg.is_some() || !self.views.contains_key(&page) {
            let v = page.build(arg, window, cx);
            self.views.insert(page, v);
        }
        self.page = page;
        self.palette = None;
        cx.notify();
    }

    fn go_index(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = pages::all().nth(i) { self.go(item.id, None, window, cx); }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let gated = matches!(shared(cx).overview, Remote::Failed(_)) && !self.page.offline();
        let body: AnyElement = if gated {
            gate::render(window, cx).into_any_element()
        } else {
            self.views.get(&self.page).cloned().map(|v| v.into_any_element()).unwrap_or_else(|| div().into_any_element())
        };
        h_flex()
            .id("shell")
            .track_focus(&self.focus)
            .key_context("Shell")
            .size_full()
            .bg(p.bg)
            .text_color(p.text)
            .font_family(crate::ui::HEAD)
            .on_action(cx.listener(|this, _: &OpenPalette, window, cx| { this.palette = Some(palette::Palette::new(window, cx)); cx.notify(); }))
            .on_action(cx.listener(|this, _: &ClosePalette, _, cx| { this.palette = None; cx.notify(); }))
            .on_action(cx.listener(|t, _: &Page1, w, cx| t.go_index(0, w, cx)))
            .on_action(cx.listener(|t, _: &Page2, w, cx| t.go_index(1, w, cx)))
            .on_action(cx.listener(|t, _: &Page3, w, cx| t.go_index(2, w, cx)))
            .on_action(cx.listener(|t, _: &Page4, w, cx| t.go_index(3, w, cx)))
            .on_action(cx.listener(|t, _: &Page5, w, cx| t.go_index(4, w, cx)))
            .on_action(cx.listener(|t, _: &Page6, w, cx| t.go_index(5, w, cx)))
            .on_action(cx.listener(|t, _: &Page7, w, cx| t.go_index(6, w, cx)))
            .on_action(cx.listener(|t, _: &Page8, w, cx| t.go_index(7, w, cx)))
            .on_action(cx.listener(|t, _: &Page9, w, cx| t.go_index(8, w, cx)))
            .relative()
            .child(crate::ui::app_backdrop(cx))
            .child(rail::render(self.page, cx))
            .child(div().flex_1().h_full().min_w_0().overflow_hidden().child(body))
            .children(self.palette.clone().map(|pv| {
                div().absolute().inset_0().bg(black().opacity(0.5)).flex().justify_center().pt(px(90.))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| { this.palette = None; cx.notify(); }))
                    .child(pv)
            }))
    }
}
