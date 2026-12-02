//! Private notes about players, keyed by Riot ID ("Name#TAG") in `notes.memos`. Shown next to that
//! player in the live match and on their profile. Stored only on this PC.
use crate::{pages::{PageId, navigate}, store::{notes, update_notes}, theme::pal, ui};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, Sizable, button::{Button, ButtonVariants}, h_flex, input::{Input, InputEvent, InputState, Textarea, TextareaState}, v_flex};

pub fn view(arg: Option<String>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Memos::new(arg, window, cx)).into()
}

pub struct Memos {
    search: Entity<InputState>,
    new_id: Entity<InputState>,
    text: Entity<TextareaState>,
    open: Option<String>,
    _subs: Vec<Subscription>,
}

/// "Name#TAG" with both parts present, trimmed; None otherwise.
pub fn riot_id(s: &str) -> Option<String> {
    let (n, t) = s.trim().split_once('#')?;
    let (n, t) = (n.trim(), t.trim());
    (!n.is_empty() && !t.is_empty() && !t.contains('#')).then(|| format!("{n}#{t}"))
}

/// Memo ids matching `q` (name or text, case-insensitive), sorted by name.
pub fn filter<'a>(memos: impl Iterator<Item = (&'a String, &'a String)>, q: &str) -> Vec<String> {
    let q = q.trim().to_lowercase();
    let mut v: Vec<String> = memos.filter(|(k, t)| q.is_empty() || k.to_lowercase().contains(&q) || t.to_lowercase().contains(&q))
        .map(|(k, _)| k.clone()).collect();
    v.sort_by_key(|k| k.to_lowercase());
    v
}

impl Memos {
    fn new(arg: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search memos"));
        let new_id = cx.new(|cx| InputState::new(window, cx).placeholder("Name#TAG"));
        let text = cx.new(|cx| TextareaState::new(window, cx).rows(12).placeholder("What should you remember about this player?"));
        let _subs = vec![
            cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe_in(&new_id, window, |this, _, e: &InputEvent, window, cx| match e {
                InputEvent::PressEnter { .. } => this.add(window, cx),
                _ => cx.notify(),
            }),
            cx.subscribe(&text, |this: &mut Self, s, e: &InputEvent, cx| {
                if let (InputEvent::Change, Some(id)) = (e, this.open.clone()) {
                    let v = s.read(cx).value().to_string();
                    if notes(cx).memos.get(&id) != Some(&v) { update_notes(cx, |n| { n.memos.insert(id, v); }); }
                }
            }),
        ];
        let mut m = Memos { search, new_id, text, open: None, _subs };
        let first = arg.and_then(|a| riot_id(&a)).or_else(|| notes(cx).memos.keys().next().cloned());
        if let Some(id) = first { m.open(id, window, cx); }
        m
    }

    fn open(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let t = notes(cx).memos.get(&id).cloned().unwrap_or_default();
        self.open = Some(id);
        self.text.update(cx, |s, cx| { s.set_value(t, window, cx); s.focus(window, cx); });
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.new_id.read(cx).value().to_string();
        let Some(id) = riot_id(&raw) else { ui::toast(window, cx, "Use the full Riot ID, like Name#TAG."); return };
        if !notes(cx).memos.contains_key(&id) { update_notes(cx, |n| { n.memos.insert(id.clone(), String::new()); }); }
        self.new_id.update(cx, |s, cx| s.set_value("", window, cx));
        self.open(id, window, cx);
    }

    fn delete(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        update_notes(cx, |n| { n.memos.remove(&id); });
        if self.open.as_ref() == Some(&id) {
            self.open = None;
            let next = notes(cx).memos.keys().next().cloned();
            match next { Some(n) => self.open(n, window, cx), None => self.text.update(cx, |s, cx| s.set_value("", window, cx)) }
        }
        cx.notify();
    }
}

impl Render for Memos {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let q = self.search.read(cx).value().to_string();
        let memos = &notes(cx).memos;
        let ids = filter(memos.iter(), &q);
        let previews: Vec<(String, String)> = ids.iter().map(|k| (k.clone(), memos[k].lines().next().unwrap_or("").chars().take(60).collect())).collect();
        let total = memos.len();
        let can_add = riot_id(&self.new_id.read(cx).value()).is_some();

        let list = ui::card(cx).w(px(320.)).flex_none().gap_1()
            .child(h_flex().gap_2()
                .child(div().flex_1().child(Input::new(&self.new_id).small()))
                .child(Button::new("add").label("New memo").small().primary().disabled(!can_add).on_click(cx.listener(|this, _, window, cx| this.add(window, cx)))))
            .child(Input::new(&self.search).small())
            .child(div().pt_2().pb_1().child(ui::label(format!("Players · {total}"), cx)))
            .when(previews.is_empty(), |d| d.child(div().py_4().child(ui::muted(if total == 0 { "No memos yet." } else { "No memo matches." }, cx))))
            .children(previews.into_iter().enumerate().map(|(i, (id, preview))| {
                let on = self.open.as_ref() == Some(&id);
                let pick = id.clone();
                v_flex().id(("memo", i)).px_2().py_1p5().cursor_pointer().border_l(px(3.))
                    .when(on, |d| d.border_color(p.accent)
                        .bg(linear_gradient(90., linear_color_stop(p.accent.opacity(0.22), 0.), linear_color_stop(p.accent.opacity(0.), 1.))))
                    .when(!on, |d| d.border_color(gpui::transparent_black()).hover(|d| d.bg(p.surface2)))
                    .on_click(cx.listener(move |this, _, window, cx| this.open(pick.clone(), window, cx)))
                    .child(ui::title(id, px(20.)).text_color(if on { p.text } else { p.muted }))
                    .child(div().text_xs().text_color(p.muted).truncate().child(if preview.is_empty() { "Empty".to_string() } else { preview }))
            }));

        let editor = match self.open.clone() {
            None => ui::card(cx).flex_1().child(ui::muted("Pick a memo or add one with the player's Name#TAG.", cx)),
            Some(id) => {
                let (del, prof) = (id.clone(), id.clone());
                ui::card_hot(cx).flex_1()
                    .child(h_flex().justify_between().items_center().pb_2().border_b_1().border_color(p.line)
                        .child(h_flex().gap_2().items_center()
                            .child(div().w(px(3.)).h(px(24.)).bg(p.accent))
                            .child(ui::title(id, px(30.)).text_color(p.text)))
                        .child(h_flex().gap_2()
                            .child(Button::new("profile").label("Open profile").small().ghost()
                                .on_click(move |_, _, cx| navigate(cx, PageId::Players, Some(prof.clone()))))
                            .child(Button::new("delete").label("Delete").small().ghost()
                                .on_click(cx.listener(move |this, _, window, cx| this.delete(del.clone(), window, cx))))))
                    .child(Textarea::new(&self.text))
                    .child(ui::muted("Saved as you type.", cx))
            }
        };

        ui::scroll("memos", ui::page_col("Player memos", Some("Private notes, shown as a badge next to that player in the live match. Stored only on this PC.".into()), None, cx)
            .child(h_flex().gap_4().items_start().child(list).child(editor)))
    }
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}

#[cfg(test)]
mod tests {
    use super::{filter, riot_id};
    use std::collections::BTreeMap;
    #[test]
    fn riot_ids() {
        assert_eq!(riot_id(" TenZ # 0505 ").as_deref(), Some("TenZ#0505"));
        assert_eq!(riot_id("TenZ"), None);
        assert_eq!(riot_id("#tag"), None);
        assert_eq!(riot_id("a#b#c"), None);
    }
    #[test]
    fn search_name_and_text() {
        let m: BTreeMap<String, String> = [("b#1".into(), "smurf".into()), ("A#2".into(), "nice".into())].into();
        assert_eq!(filter(m.iter(), ""), vec!["A#2", "b#1"]);
        assert_eq!(filter(m.iter(), "SMU"), vec!["b#1"]);
        assert_eq!(filter(m.iter(), "a#"), vec!["A#2"]);
    }
}
