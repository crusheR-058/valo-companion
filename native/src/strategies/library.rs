//! Saved strategies for the selected map: pick, duplicate, delete (rename is the name field above the board).
use super::{Strategies, storage::{Library, Strategy, new_id}};
use crate::{theme::pal, ui};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, button::{Button, ButtonVariants}, h_flex, v_flex};

/// Copies strategy `i` right after it as "<name> (copy)"; returns the copy's index.
pub fn duplicate(lib: &mut Library, i: usize) -> Option<usize> {
    let mut s: Strategy = lib.strategies.get(i)?.clone();
    s.id = new_id();
    s.name = format!("{} (copy)", s.name);
    s.updated = ui::now_ms();
    lib.strategies.insert(i + 1, s);
    Some(i + 1)
}

/// Indices of the strategies on `map`, newest first.
pub fn for_map(lib: &Library, map: &str) -> Vec<usize> {
    let mut v: Vec<usize> = (0..lib.strategies.len()).filter(|&i| lib.strategies[i].map == map).collect();
    v.sort_by_key(|&i| std::cmp::Reverse(lib.strategies[i].updated));
    v
}

impl Strategies {
    pub(super) fn library(&self, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let rows = for_map(&self.lib, &self.map);
        ui::card(cx).gap_1()
            .child(h_flex().justify_between().items_center().mb_1()
                .child(ui::label("Saved on this map", cx))
                .child(Button::new("new-strat").label("New").small().primary().on_click(cx.listener(|this, _, window, cx| { this.create(window, cx); }))))
            .when(rows.is_empty(), |d| d.child(ui::muted("Nothing saved yet. Draw on the map to start one.", cx)))
            .children(rows.into_iter().map(|i| {
                let s = &self.lib.strategies[i];
                let on = self.cur == Some(i);
                h_flex().id(("strat", i)).gap_1().items_center().px_2().py_1().cursor_pointer()
                    .when(on, |d| d.bg(linear_gradient(90., linear_color_stop(p.accent.opacity(0.2), 0.), linear_color_stop(p.accent.opacity(0.), 1.)))
                        .border_l(px(3.)).border_color(p.accent))
                    .hover(|d| d.bg(p.surface2))
                    .on_click(cx.listener(move |this, _, window, cx| this.select(Some(i), window, cx)))
                    .child(v_flex().flex_1().min_w_0()
                        .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(s.name.clone()))
                        .child(div().text_xs().text_color(p.muted).child(format!("{} step{} · {}", s.steps.len(), if s.steps.len() == 1 { "" } else { "s" }, ui::ago(s.updated)))))
                    .child(Button::new(("dup", i)).label("Copy").xsmall().ghost().on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        let n = duplicate(&mut this.lib, i);
                        this.persist();
                        this.select(n, window, cx);
                    })))
                    .child(Button::new(("del", i)).label("Delete").xsmall().ghost().on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.lib.strategies.remove(i);
                        this.persist();
                        this.select(None, window, cx);
                    })))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::{Library, Strategy, duplicate, for_map};
    #[test]
    fn duplicate_and_filter() {
        let mut lib = Library { strategies: vec![
            Strategy { id: "a".into(), name: "A".into(), map: "m1".into(), updated: 1, ..Default::default() },
            Strategy { id: "b".into(), name: "B".into(), map: "m2".into(), updated: 2, ..Default::default() },
        ] };
        assert_eq!(duplicate(&mut lib, 0), Some(1));
        assert_eq!(lib.strategies[1].name, "A (copy)");
        assert_ne!(lib.strategies[1].id, "a");
        assert_eq!(for_map(&lib, "m1"), vec![1, 0], "newest first");
        assert_eq!(duplicate(&mut lib, 9), None);
    }
}
