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

        // Left pane: add box, search, then the players divided by rules.
        let list = ui::card(cx).w(px(360.)).flex_none().p_0().gap_0()
            .child(v_flex().p(px(14.)).gap(px(10.))
                .child(h_flex().gap_2()
                    .child(div().flex_1().child(Input::new(&self.new_id).small()))
                    .child(Button::new("add").label("New memo").small().primary().disabled(!can_add).on_click(cx.listener(|this, _, window, cx| this.add(window, cx)))))
                .child(Input::new(&self.search).small()))
            .child(ui::rule(cx))
            .child(h_flex().justify_between().px(px(16.)).pt(px(14.)).pb(px(6.)).text_size(px(12.)).text_color(p.muted)
                .child("Players").child(div().font_family(ui::MONO).child(previews.len().to_string())))
            .when(previews.is_empty(), |d| d.child(div().px(px(16.)).pb(px(18.)).pt_1().child(ui::muted(if total == 0 { "No memos yet." } else { "No memo matches." }, cx))))
            .child(v_flex().px(px(8.)).pb(px(8.)).gap(px(2.)).children(previews.into_iter().enumerate().map(|(i, (id, preview))| {
                let on = self.open.as_ref() == Some(&id);
                let pick = id.clone();
                let initial = id.chars().next().unwrap_or('?').to_uppercase().to_string();
                h_flex().id(("memo", i)).gap(px(12.)).items_center().px(px(8.)).py(px(9.)).rounded(px(8.)).cursor_pointer()
                    .when(on, |d| d.bg(p.surface2))
                    .when(!on, |d| d.hover(|d| d.bg(p.surface2.opacity(0.5))))
                    .on_click(cx.listener(move |this, _, window, cx| this.open(pick.clone(), window, cx)))
                    .child(div().size(px(34.)).flex_none().rounded_full().bg(p.bg2).border_1().border_color(if on { p.accent } else { p.line2 })
                        .flex().items_center().justify_center().font_weight(FontWeight::BOLD).text_size(px(13.)).text_color(p.text).child(initial))
                    .child(v_flex().flex_1().min_w_0().gap(px(1.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).text_color(p.text).truncate().child(id))
                        .child(div().text_size(px(12.)).text_color(p.muted).truncate().child(if preview.is_empty() { "Empty".to_string() } else { preview })))
            })));

        let editor = match self.open.clone() {
            None => ui::card(cx).flex_1().min_h(px(320.)).items_center().justify_center()
                .child(svg().path("icons/k-memo.svg").size(px(22.)).text_color(p.faint))
                .child(ui::muted("Pick a memo or add one with the player's Name#TAG.", cx)),
            Some(id) => {
                let (del, prof) = (id.clone(), id.clone());
                ui::card(cx).flex_1().min_w_0().p(px(24.)).gap(px(16.))
                    .child(h_flex().justify_between().items_start()
                        .child(v_flex().gap(px(4.))
                            .child(ui::title(id, px(24.)).text_color(p.text))
                            .child(div().text_size(px(13.)).text_color(p.muted).child("Only you can see this note.")))
                        .child(h_flex().gap_2()
                            .child(Button::new("profile").label("Open profile").small()
                                .on_click(move |_, _, cx| navigate(cx, PageId::Players, Some(prof.clone()))))
                            .child(Button::new("delete").label("Delete").small().ghost()
                                .on_click(cx.listener(move |this, _, window, cx| this.delete(del.clone(), window, cx))))))
                    .child(ui::rule(cx))
                    .child(Textarea::new(&self.text))
                    .child(h_flex().gap_1p5().items_center().text_size(px(12.)).text_color(p.muted)
                        .child(svg().path("icons/circle-check.svg").size(px(13.)).text_color(p.muted)).child("Saved as you type"))
            }
        };

        let kpis = ui::kpis(vec![(total.to_string().into(), "Memos".into())], cx);
        ui::scroll("memos", ui::page_head(Some("Private notes"), "Player memos", Some("Shown as a badge next to that player in the live match. Stored only on this PC.".into()), Some(kpis), cx)
            .child(h_flex().gap(px(16.)).items_start().child(list).child(editor)))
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
