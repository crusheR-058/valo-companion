//! Ctrl+K: jump to any page, or look up a player (Name#TAG). Enter picks the first match.
use crate::{pages::{self, PageId, navigate}, theme::pal};
use gpui::{prelude::*, *};
use gpui_component::{h_flex, input::{Input, InputEvent, InputState}, v_flex};

pub struct Palette { input: Entity<InputState>, _sub: Subscription }

/// Items for a query: matching pages, then "Find player" when there's text.
pub fn items(q: &str) -> Vec<(PageId, String, Option<String>)> {
    let q = q.trim();
    let ql = q.to_lowercase();
    let mut out: Vec<_> = pages::all().filter(|i| i.label.to_lowercase().contains(&ql)).map(|i| (i.id, i.label.to_string(), None)).collect();
    if !q.is_empty() { out.push((PageId::Players, format!("Find player \"{q}\""), Some(q.to_string()))); }
    out
}

impl Palette {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Jump to a page or find a player (Name#TAG)…"));
            input.update(cx, |s, cx| s.focus(window, cx));
            let _sub = cx.subscribe_in(&input, window, |this: &mut Self, _, e: &InputEvent, _, cx| match e {
                InputEvent::PressEnter { .. } => {
                    let q = this.input.read(cx).value().to_string();
                    if let Some((page, _, arg)) = items(&q).into_iter().next() { navigate(cx, page, arg); }
                }
                _ => cx.notify(),
            });
            Palette { input, _sub }
        })
    }
}

impl Render for Palette {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let q = self.input.read(cx).value().to_string();
        let list = items(&q);
        v_flex().w(px(560.)).max_h(px(440.)).bg(p.surface2).border_1().border_color(p.line2).rounded(px(14.)).p_2().gap_1()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(Input::new(&self.input))
            .child(div().id("palette-list").overflow_y_scroll().flex_1().children(list.into_iter().enumerate().map(|(i, (page, label, arg))| {
                h_flex().id(("pal", i)).gap_2().px_3().py_2().rounded(px(8.)).cursor_pointer().text_sm()
                    .when(i == 0, |d| d.bg(p.surface))
                    .hover(|s| s.bg(p.surface))
                    .on_click(move |_, _, cx| navigate(cx, page, arg.clone()))
                    .child(svg().path(format!("icons/k-{}.svg", page.item().icon)).size(px(15.)).text_color(p.muted))
                    .child(div().flex_1().child(label))
            })))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn palette_items() {
        let it = super::items("frie");
        assert!(it.iter().any(|(p, ..)| *p == super::PageId::Friends));
        assert_eq!(it.last().unwrap().2.as_deref(), Some("frie"));
        assert!(super::items("").iter().all(|(.., a)| a.is_none()));
    }
}
