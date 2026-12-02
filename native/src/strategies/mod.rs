//! Strategy board: draw plans on a minimap (pen, line, arrow, range circle, agent and utility markers,
//! notes), in several steps that can be played back, saved per map in `strategies.json`, and
//! exported/imported as JSON files.
mod board;
mod library;
mod storage;

use crate::{content::content, theme::pal, ui};
use board::{COLORS, UTILS, geom};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, Sizable, button::{Button, ButtonVariants}, h_flex, input::{Input, InputEvent, InputState}, v_flex};
use std::{cell::Cell, rc::Rc, time::Duration};
use storage::{Item, Library, Step, Strategy};

#[derive(Clone, Copy, PartialEq)]
enum Tool { Pen, Line, Arrow, Circle, Eraser, Text, Agent, Utility }

const TOOLS: &[(Tool, &str)] = &[
    (Tool::Pen, "Pen"), (Tool::Line, "Line"), (Tool::Arrow, "Arrow"), (Tool::Circle, "Range"),
    (Tool::Eraser, "Eraser"), (Tool::Text, "Note"), (Tool::Agent, "Agent"), (Tool::Utility, "Utility"),
];

const UNDO_LIMIT: usize = 60;
const ERASE_TOL: f32 = 0.012;

pub fn view(_arg: Option<String>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Strategies::new(window, cx)).into()
}

pub struct Strategies {
    lib: Library,
    map: String,
    cur: Option<usize>,
    step: usize,
    tool: Tool,
    color: u32,
    agent: String,
    util: &'static str,
    draft: Option<Item>,
    drawing: bool,
    erased: bool,
    undo: Vec<(String, Vec<Step>)>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    name: Entity<InputState>,
    note: Entity<InputState>,
    playing: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

/// Competitive maps with a minimap (the ones with a tactical description): (uuid, name, minimap url).
fn maps(cx: &App) -> Vec<(String, String, String)> {
    let s = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
    let mut v: Vec<_> = content(cx).maps.list.iter()
        .filter(|m| m["tacticalDescription"].is_string() && m["displayIcon"].is_string())
        .map(|m| (s(&m["uuid"]), s(&m["displayName"]), s(&m["displayIcon"])))
        .collect();
    v.sort_by(|a, b| a.1.cmp(&b.1));
    v
}

impl Strategies {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Strategy name"));
        let note = cx.new(|cx| InputState::new(window, cx).placeholder("Note text, then click the map"));
        let _subs = vec![cx.subscribe(&name, |this: &mut Self, s, e: &InputEvent, cx| {
            if let (InputEvent::Change, Some(i)) = (e, this.cur) {
                let v = s.read(cx).value().to_string();
                if this.lib.strategies[i].name != v { this.lib.strategies[i].name = v; this.persist(); cx.notify(); }
            }
        })];
        let lib = storage::load();
        let map = lib.strategies.iter().max_by_key(|s| s.updated).map(|s| s.map.clone())
            .or_else(|| maps(cx).first().map(|m| m.0.clone())).unwrap_or_default();
        let mut s = Strategies {
            lib, map, cur: None, step: 0, tool: Tool::Pen, color: COLORS[0], agent: String::new(), util: UTILS[0].0,
            draft: None, drawing: false, erased: false, undo: vec![], bounds: Rc::new(Cell::new(Bounds::default())),
            name, note, playing: None, _subs,
        };
        let first = library::for_map(&s.lib, &s.map).first().copied();
        s.select(first, window, cx);
        s
    }

    fn persist(&mut self) {
        if let Some(i) = self.cur { self.lib.strategies[i].updated = ui::now_ms(); }
        storage::save(&self.lib);
    }

    fn select(&mut self, i: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.cur = i.filter(|&i| i < self.lib.strategies.len());
        self.step = 0;
        self.undo.clear();
        self.playing = None;
        let name = self.cur.map(|i| self.lib.strategies[i].name.clone()).unwrap_or_default();
        self.name.update(cx, |s, cx| s.set_value(name, window, cx));
        cx.notify();
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let n = library::for_map(&self.lib, &self.map).len() + 1;
        self.lib.strategies.push(Strategy { id: storage::new_id(), name: format!("Strategy {n}"), map: self.map.clone(), ..Default::default() });
        let i = self.lib.strategies.len() - 1;
        self.select(Some(i), window, cx);
        self.persist();
        i
    }

    fn strategy(&self) -> Option<&Strategy> { self.cur.map(|i| &self.lib.strategies[i]) }

    fn items(&self) -> Vec<Item> {
        self.strategy().and_then(|s| s.steps.get(self.step)).map(|s| s.items.clone()).unwrap_or_default()
    }

    fn snapshot(&mut self, i: usize) {
        let s = &self.lib.strategies[i];
        self.undo.push((s.id.clone(), s.steps.clone()));
        if self.undo.len() > UNDO_LIMIT { self.undo.remove(0); }
    }

    /// Runs `f` on the current step after an undo snapshot; starts a strategy when none is open.
    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut Vec<Item>)) {
        let i = match self.cur { Some(i) => i, None => self.create(window, cx) };
        self.snapshot(i);
        let s = &mut self.lib.strategies[i];
        self.step = self.step.min(s.steps.len() - 1);
        f(&mut s.steps[self.step].items);
        self.persist();
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        let (Some(i), Some((id, steps))) = (self.cur, self.undo.pop()) else { return };
        let s = &mut self.lib.strategies[i];
        if s.id == id {
            s.steps = steps;
            self.step = self.step.min(s.steps.len() - 1);
            self.persist();
        }
        cx.notify();
    }

    fn point(&self, pos: Point<Pixels>) -> storage::Pt {
        let b = self.bounds.get();
        geom::normalise(f32::from(pos.x), f32::from(pos.y), f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height))
    }

    fn erase(&mut self, pt: storage::Pt, window: &mut Window, cx: &mut Context<Self>) {
        if !self.items().iter().any(|it| geom::hits(it, pt, ERASE_TOL)) { return; }
        let keep = |it: &Item| !geom::hits(it, pt, ERASE_TOL);
        match self.cur {
            // Later hits in the same drag share the first hit's undo snapshot.
            Some(i) if self.erased => {
                self.lib.strategies[i].steps[self.step].items.retain(keep);
                self.persist();
                cx.notify();
            }
            _ => { self.erased = true; self.edit(window, cx, |items| items.retain(keep)); }
        }
    }

    fn down(&mut self, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let pt = self.point(pos);
        let color = self.color;
        self.playing = None;
        let item = match self.tool {
            Tool::Pen => { self.draft = Some(Item::Pen { pts: vec![pt], color }); None }
            Tool::Line => { self.draft = Some(Item::Line { a: pt, b: pt, color }); None }
            Tool::Arrow => { self.draft = Some(Item::Arrow { a: pt, b: pt, color }); None }
            Tool::Circle => { self.draft = Some(Item::Circle { c: pt, edge: pt, color }); None }
            Tool::Eraser => { self.erased = false; self.drawing = true; self.erase(pt, window, cx); return; }
            Tool::Text => {
                let text = self.note.read(cx).value().trim().to_string();
                if text.is_empty() { ui::toast(window, cx, "Type the note first, then click the map."); return; }
                Some(Item::Text { at: pt, text, color })
            }
            Tool::Agent if self.agent.is_empty() => { ui::toast(window, cx, "Pick an agent first."); return; }
            Tool::Agent => Some(Item::Agent { at: pt, agent: self.agent.clone() }),
            Tool::Utility => Some(Item::Utility { at: pt, util: self.util.to_string(), color }),
        };
        match item {
            Some(it) => self.edit(window, cx, |items| items.push(it)),
            None => { self.drawing = true; cx.notify(); }
        }
    }

    fn drag(&mut self, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.drawing { return; }
        let pt = self.point(pos);
        match &mut self.draft {
            Some(Item::Pen { pts, .. }) => if pts.last().is_none_or(|l| geom::dist(*l, pt) >= geom::PEN_STEP) { pts.push(pt) },
            Some(Item::Line { b, .. } | Item::Arrow { b, .. }) => *b = pt,
            Some(Item::Circle { edge, .. }) => *edge = pt,
            _ if self.tool == Tool::Eraser => { self.erase(pt, window, cx); return; }
            _ => return,
        }
        cx.notify();
    }

    fn up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawing = false;
        if let Some(d) = self.draft.take() {
            // A click without movement makes no line, arrow or circle.
            let empty = match &d {
                Item::Line { a, b, .. } | Item::Arrow { a, b, .. } => geom::dist(*a, *b) < 0.005,
                Item::Circle { c, edge, .. } => geom::dist(*c, *edge) < 0.005,
                _ => false,
            };
            if !empty { self.edit(window, cx, |items| items.push(d)); }
        }
        cx.notify();
    }

    fn add_step(&mut self, cx: &mut Context<Self>) {
        let Some(i) = self.cur else { return };
        self.snapshot(i);
        let s = &mut self.lib.strategies[i];
        // A new step starts as a copy of the current one, so units move on from where they were.
        let copy = s.steps[self.step].clone();
        s.steps.insert(self.step + 1, copy);
        self.step += 1;
        self.persist();
        cx.notify();
    }

    fn remove_step(&mut self, cx: &mut Context<Self>) {
        let Some(i) = self.cur.filter(|&i| self.lib.strategies[i].steps.len() > 1) else { return };
        self.snapshot(i);
        let s = &mut self.lib.strategies[i];
        s.steps.remove(self.step);
        self.step = self.step.min(s.steps.len() - 1);
        self.persist();
        cx.notify();
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.playing.take().is_some() { cx.notify(); return; }
        let n = self.strategy().map(|s| s.steps.len()).unwrap_or(0);
        if n < 2 { return; }
        self.step = 0;
        self.playing = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1200)).await;
            let more = this.update(cx, |v, cx| {
                v.step = (v.step + 1).min(n - 1);
                let more = v.step + 1 < n;
                if !more { v.playing = None; }
                cx.notify();
                more
            });
            if !matches!(more, Ok(true)) { break; }
        }));
        cx.notify();
    }

    fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.strategy().cloned() else { return };
        let map = maps(cx).into_iter().find(|m| m.0 == s.map).map(|m| m.1).unwrap_or_default();
        let dir = std::env::var_os("USERPROFILE").map(|h| std::path::PathBuf::from(h).join("Documents")).unwrap_or_else(crate::paths::data_dir);
        let rx = cx.prompt_for_new_path(&dir, Some(&storage::file_name(&map, &s.name)));
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(path))) = rx.await else { return };
            let msg = match std::fs::write(&path, storage::export(&s)) {
                Ok(()) => format!("Exported to {}", path.display()),
                Err(e) => format!("Couldn't export: {e}"),
            };
            cx.update(|window, cx| ui::toast(window, cx, msg)).ok();
        }).detach();
    }

    fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Import strategy".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            // Strategy files are small; refuse anything big before reading it.
            let r = match std::fs::metadata(&path) {
                Ok(m) if m.len() > 5_000_000 => Err("That file is too big to be a strategy.".to_string()),
                Ok(_) => std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| storage::import(&t)),
                Err(e) => Err(e.to_string()),
            };
            this.update_in(cx, |v, window, cx| match r {
                Ok(s) => {
                    v.map = s.map.clone();
                    v.lib.strategies.push(s);
                    let i = v.lib.strategies.len() - 1;
                    v.select(Some(i), window, cx);
                    v.persist();
                    ui::toast(window, cx, "Strategy imported.");
                }
                Err(e) => ui::toast(window, cx, e),
            }).ok();
        }).detach();
    }

    fn tools(&self, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        ui::card(cx).gap(px(12.))
            .child(ui::section_head("Tools", None, px(14.), cx))
            .child(h_flex().flex_wrap().gap_1().children(TOOLS.iter().enumerate().map(|(i, (t, name))| {
                let t = *t;
                let b = Button::new(("tool", i)).label(*name).small();
                (if t == self.tool { b.primary() } else { b.ghost() }).on_click(cx.listener(move |this, _, _, cx| { this.tool = t; cx.notify(); }))
            })))
            .child(ui::section_head("Colour", None, px(14.), cx))
            .child(h_flex().gap(px(8.)).children(COLORS.iter().enumerate().map(|(i, &c)| {
                div().id(("col", i)).size(px(22.)).rounded_full().bg(board::color(c)).cursor_pointer()
                    .border_2().border_color(if c == self.color { p.text } else { p.line2 })
                    .on_click(cx.listener(move |this, _, _, cx| { this.color = c; cx.notify(); }))
            })))
            .when(self.tool == Tool::Text, |d| d.child(Input::new(&self.note).small()))
            .when(self.tool == Tool::Utility, |d| d.child(h_flex().flex_wrap().gap_1().children(UTILS.iter().enumerate().map(|(i, (id, name, _))| {
                let b = Button::new(("util", i)).label(*name).xsmall();
                (if *id == self.util { b.primary() } else { b.ghost() }).on_click(cx.listener(move |this, _, _, cx| { this.util = UTILS[i].0; cx.notify(); }))
            }))))
            .when(self.tool == Tool::Agent, |d| {
                let mut agents: Vec<(String, String)> = content(cx).agents.list.iter()
                    .map(|a| (a["uuid"].as_str().unwrap_or("").to_string(), a["displayName"].as_str().unwrap_or("").to_string())).collect();
                agents.sort_by(|a, b| a.1.cmp(&b.1));
                d.child(h_flex().flex_wrap().gap_1().children(agents.into_iter().map(|(id, _)| {
                    let pick = id.clone();
                    div().id(SharedString::from(format!("ag-{id}"))).rounded(px(8.)).border_2().cursor_pointer()
                        .border_color(if id == self.agent { p.accent } else { transparent_black() })
                        .on_click(cx.listener(move |this, _, _, cx| { this.agent = pick.clone(); cx.notify(); }))
                        .child(ui::agent_icon(&id, px(30.), cx))
                })))
            })
    }
}

impl Render for Strategies {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let all_maps = maps(cx);
        if self.map.is_empty() { if let Some(m) = all_maps.first() { self.map = m.0.clone(); } }
        let icon = all_maps.iter().find(|m| m.0 == self.map).map(|m| m.2.clone()).unwrap_or_default();
        let vp = window.viewport_size();
        // Rail 232 + side panel 300 + page padding, gaps and the board card's padding.
        let size = (vp.height - px(320.)).min(vp.width - px(232. + 300. + 120.)).max(px(320.));

        let mut items = self.items();
        items.extend(self.draft.clone());
        let steps = self.strategy().map(|s| s.steps.len()).unwrap_or(1);

        // Map picker: banner tiles (the map's list art) in one card, red underline on the open map.
        let c = content(cx);
        let p = pal(cx);
        let art = |id: &str, k: &str| c.maps.get(id).and_then(|m| m[k].as_str()).unwrap_or("").to_string();
        let splash = art(&self.map, "splash");
        let map_row = h_flex().flex_wrap().gap(px(10.)).children(all_maps.iter().enumerate().map(|(i, (id, name, _))| {
            let on = *id == self.map;
            let banner = art(id, "listViewIcon");
            let id = id.clone();
            div().id(("map", i)).relative().w(px(148.)).h(px(52.)).rounded(px(8.)).overflow_hidden().cursor_pointer().bg(p.surface2)
                .border_1().border_color(if on { p.accent } else { p.line }).hover(|s| s.border_color(p.line2))
                .child(div().absolute().inset_0().child(ui::net_img_cover(&banner, cx)))
                .child(div().absolute().inset_0().bg(linear_gradient(90., linear_color_stop(p.bg.opacity(if on { 0.55 } else { 0.8 }), 0.), linear_color_stop(p.bg.opacity(if on { 0.05 } else { 0.45 }), 1.))))
                .child(div().absolute().left(px(12.)).bottom(px(8.)).font_weight(FontWeight::BOLD).text_size(px(15.)).text_color(if on { p.text } else { p.muted }).child(name.clone()))
                .when(on, |d| d.child(div().absolute().bottom_0().left_0().w_full().h(px(2.)).bg(p.accent)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if this.map != id {
                        this.map = id.clone();
                        let first = library::for_map(&this.lib, &this.map).first().copied();
                        this.select(first, window, cx);
                    }
                }))
        }));

        let board = board::render(&icon, items, self.bounds.clone(), size, cx)
            .id("board")
            .cursor(if self.tool == Tool::Eraser { CursorStyle::OperationNotAllowed } else { CursorStyle::Crosshair })
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| this.down(e.position, window, cx)))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, cx| if e.pressed_button == Some(MouseButton::Left) { this.drag(e.position, window, cx) }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, window, cx| this.up(window, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, window, cx| this.up(window, cx)));

        let step_bar = h_flex().w(size).gap_2().items_center()
            .child(Button::new("prev").label("‹").small().ghost().disabled(self.step == 0).on_click(cx.listener(|this, _, _, cx| { this.step = this.step.saturating_sub(1); cx.notify(); })))
            .child(div().font_family(ui::MONO).font_weight(FontWeight::BOLD).text_size(px(12.)).text_color(p.muted).min_w(px(80.)).text_center().child(format!("STEP {} / {steps}", self.step + 1)))
            .child(Button::new("next").label("›").small().ghost().disabled(self.step + 1 >= steps).on_click(cx.listener(|this, _, _, cx| { this.step += 1; cx.notify(); })))
            .child(Button::new("play").label(if self.playing.is_some() { "Stop" } else { "Play" }).small().disabled(steps < 2).on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx))))
            .child(Button::new("add-step").label("+ Step").small().ghost().disabled(self.cur.is_none()).on_click(cx.listener(|this, _, _, cx| this.add_step(cx))))
            .child(Button::new("rm-step").label("Remove step").small().ghost().disabled(steps < 2).on_click(cx.listener(|this, _, _, cx| this.remove_step(cx))))
            .child(div().flex_1())
            .child(Button::new("undo").label("Undo").small().ghost().disabled(self.undo.is_empty()).on_click(cx.listener(|this, _, _, cx| this.undo(cx))))
            .child(Button::new("clear").label("Clear step").small().ghost().disabled(self.items().is_empty())
                .on_click(cx.listener(|this, _, window, cx| this.edit(window, cx, |items| items.clear()))));

        let actions = h_flex().gap_2()
            .child(Button::new("import").label("Import").on_click(cx.listener(|this, _, window, cx| this.import(window, cx))))
            .child(Button::new("export").label("Export").disabled(self.cur.is_none()).on_click(cx.listener(|this, _, window, cx| this.export(window, cx))));

        let tools = self.tools(cx);
        let library = self.library(cx);
        let n_maps = all_maps.len();
        let picker = ui::card(cx).gap(px(12.))
            .child(ui::section_head("Maps", Some(n_maps.to_string().into()), px(14.), cx))
            .child(map_row);
        let page = ui::scroll("strategies", ui::page_head(Some("Plan your rounds"), "Strategies", Some("Plan executes and retakes on the minimap. Saved on this PC.".into()), Some(actions.into_any_element()), cx)
            .child(v_flex().gap(px(16.))
                .child(picker)
                .child(h_flex().gap(px(16.)).items_start()
                    .child(ui::card(cx).flex_none().gap(px(12.))
                        .child(div().w(size).child(Input::new(&self.name).disabled(self.cur.is_none())))
                        .child(board)
                        .child(ui::rule(cx))
                        .child(step_bar))
                    .child(v_flex().flex_1().min_w(px(300.)).gap(px(16.)).child(tools).child(library)))));
        ui::with_backdrop(ui::backdrop(&splash, 0.1, cx), page)
    }
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}
