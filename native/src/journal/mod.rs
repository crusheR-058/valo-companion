//! Match journal: notes on your games with tags, a mood rating and an optional local video, kept in
//! `journal.json` on this device. `view(Some(match_id))` opens that match's entry, or a new one prefilled
//! with map, agent, score and K/D/A.
use crate::{
    background::api,
    content::content,
    games::{self, Game},
    history::{agent_name, analysis::queue_label, map_name},
    pages::{PageId, navigate},
    paths,
    rt::load,
    theme::pal,
    ui,
};
use gpui::{prelude::*, *};
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputState, Textarea, TextareaState},
    v_flex,
};
use serde::{Deserialize, Serialize};

const FILE: &str = "journal.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: String,
    pub match_id: Option<String>,
    /// Unix ms: the match start, or when the entry was written.
    pub date_ms: i64,
    pub title: String,
    pub notes: String,
    pub tags: Vec<String>,
    /// 1 (awful) … 5 (great).
    pub mood: u8,
    pub video: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Book { entries: Vec<Entry> }

/// "Tilt, good comms ,tilt" → ["tilt", "good comms"]: trimmed, lower case, no blanks or repeats.
fn parse_tags(s: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in s.split(',').map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()) {
        if !out.contains(&t) { out.push(t); }
    }
    out
}

/// Every tag in use, sorted.
fn all_tags(entries: &[Entry]) -> Vec<String> {
    let mut v: Vec<String> = entries.iter().flat_map(|e| e.tags.iter().cloned()).collect();
    v.sort();
    v.dedup();
    v
}

/// Title and opening notes for a match entry.
fn prefill(g: &Game, map: &str, agent: &str) -> (String, String) {
    let result = if g.won { "Win" } else { "Loss" };
    (format!("{map} · {agent} · {result} {}", g.score()),
     format!("{} / {} / {} K/D/A · {:.0} ACS\n\n", g.kills(), g.deaths(), g.assists(), g.acs()))
}

pub fn view(arg: Option<String>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut j = Journal { book: paths::load_json(FILE), filter: None, editor: None, pending: None, _task: None };
        if let Some(id) = arg {
            match j.book.entries.iter().find(|e| e.match_id.as_deref() == Some(id.as_str())).cloned() {
                Some(e) => j.edit(e, false, window, cx),
                None => j.new_entry(Some(id), window, cx),
            }
        }
        j
    }).into()
}

pub struct Journal {
    book: Book,
    /// Tag filter for the list.
    filter: Option<String>,
    editor: Option<Editor>,
    /// Match prefill that arrived; applied on the next render (setting input text needs the window).
    pending: Option<(String, String, String, i64)>,
    _task: Option<Task<()>>,
}

struct Editor {
    /// Id, match, date and mood; text fields live in the inputs until Save.
    entry: Entry,
    is_new: bool,
    /// "Ascent · Jett · Competitive" for match entries.
    match_line: Option<String>,
    confirm_delete: bool,
    title: Entity<InputState>,
    notes: Entity<TextareaState>,
    tags: Entity<InputState>,
    video: Entity<InputState>,
}

impl Journal {
    fn edit(&mut self, e: Entry, is_new: bool, window: &mut Window, cx: &mut Context<Self>) {
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Title").default_value(e.title.clone()));
        let notes = cx.new(|cx| TextareaState::new(window, cx).placeholder("What went well, what to work on…").default_value(e.notes.clone()));
        let tags = cx.new(|cx| InputState::new(window, cx).placeholder("Tags, comma separated: tilt, good comms").default_value(e.tags.join(", ")));
        let video = cx.new(|cx| InputState::new(window, cx).placeholder("Video file (optional)").default_value(e.video.clone().unwrap_or_default()));
        self.editor = Some(Editor { entry: e, is_new, match_line: None, confirm_delete: false, title, notes, tags, video });
        if let Some(id) = self.editor.as_ref().and_then(|ed| ed.entry.match_id.clone()) { self.load_match(id, cx); }
    }

    fn new_entry(&mut self, match_id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let e = Entry { id: format!("e{}", ui::now_ms()), match_id, date_ms: ui::now_ms(), mood: 3, ..Default::default() };
        self.edit(e, true, window, cx);
    }

    /// Loads the match (from the disk cache when possible) for the header line and, on new entries, the prefill.
    fn load_match(&mut self, id: String, cx: &mut Context<Self>) {
        let a = api(cx);
        self._task = Some(load(cx, async move {
            let me = a.me().await?;
            let m = a.match_details(id).await?;
            games::game_of(m, &me).ok_or_else(|| "You did not play in this match.".to_string())
        }, |this, r, cx| {
            let Ok(g) = r else { return };
            let c = content(cx);
            let (map, agent) = (map_name(&c, g.map_id()), agent_name(&c, g.agent()));
            let Some(ed) = &mut this.editor else { return };
            ed.match_line = Some(format!("{map} · {agent} · {} · {}", queue_label(g.queue()), crate::history::date(g.started_ms())));
            if ed.is_new {
                let (title, notes) = prefill(&g, &map, &agent);
                this.pending = Some((g.id().to_string(), title, notes, g.started_ms()));
            }
        }));
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = self.editor.take() else { return };
        let mut e = ed.entry;
        e.title = ed.title.read(cx).value().trim().to_string();
        if e.title.is_empty() { e.title = "Untitled".into(); }
        e.notes = ed.notes.read(cx).value().to_string();
        e.tags = parse_tags(&ed.tags.read(cx).value());
        e.video = Some(ed.video.read(cx).value().trim().trim_matches('"').to_string()).filter(|v| !v.is_empty());
        match self.book.entries.iter_mut().find(|x| x.id == e.id) {
            Some(x) => *x = e,
            None => self.book.entries.push(e),
        }
        paths::save_json(FILE, &self.book);
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = &mut self.editor else { return };
        if !ed.confirm_delete { ed.confirm_delete = true; cx.notify(); return; }
        let id = ed.entry.id.clone();
        self.book.entries.retain(|e| e.id != id);
        self.editor = None;
        paths::save_json(FILE, &self.book);
    }

    fn browse_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Choose a video".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update_in(cx, |j, window, cx| {
                if let Some(ed) = &j.editor { ed.video.update(cx, |s, cx| s.set_value(path.to_string_lossy().as_ref(), window, cx)); }
            }).ok();
        }).detach();
    }
}

/// Opens a local video with the default player. Only existing files; nothing is ever uploaded.
fn open_video(path: &str, window: &mut Window, cx: &mut App) {
    let path = path.trim().trim_matches('"');
    if !std::path::Path::new(path).is_file() { ui::toast(window, cx, "That video file was not found."); return; }
    if let Err(e) = std::process::Command::new("explorer").arg(path).spawn() { ui::toast(window, cx, format!("Couldn't open the video: {e}")); }
}

impl Render for Journal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let (Some((id, title, notes, date)), Some(ed)) = (self.pending.take(), &mut self.editor) {
            if ed.entry.match_id.as_deref() == Some(id.as_str()) {
                ed.entry.date_ms = date;
                if ed.title.read(cx).value().is_empty() { ed.title.update(cx, |s, cx| s.set_value(title.as_str(), window, cx)); }
                if ed.notes.read(cx).value().is_empty() { ed.notes.update(cx, |s, cx| s.set_value(notes.as_str(), window, cx)); }
            }
        }
        match &self.editor {
            Some(ed) => editor(ed, cx).into_any_element(),
            None => self.list(cx).into_any_element(),
        }
    }
}

impl Journal {
    fn list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = pal(cx);
        let tags = all_tags(&self.book.entries);
        let new = Button::new("new").label("New entry").primary()
            .on_click(cx.listener(|this, _, window, cx| { this.new_entry(None, window, cx); cx.notify(); }));
        let mut entries: Vec<&Entry> = self.book.entries.iter()
            .filter(|e| self.filter.as_ref().is_none_or(|t| e.tags.contains(t))).collect();
        entries.sort_by(|a, b| b.date_ms.cmp(&a.date_ms));

        // Toolbar: tag filter tabs, then a thin rule and a summary strip.
        let names: Vec<String> = std::iter::once("All".to_string()).chain(tags.iter().cloned()).collect();
        let selected = self.filter.as_ref().and_then(|f| tags.iter().position(|t| t == f)).map(|i| i + 1).unwrap_or(0);
        let tabs = h_flex().flex_wrap().gap_1().children(names.into_iter().enumerate().map(|(i, name)| {
            let on = i == selected;
            let f = i.checked_sub(1).and_then(|i| tags.get(i).cloned());
            h_flex().id(("tag", i)).px(px(12.)).py(px(6.)).rounded(px(7.)).cursor_pointer()
                .text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(if on { p.text } else { p.muted })
                .when(on, |d| d.bg(p.surface2)).when(!on, |d| d.hover(|s| s.text_color(p.text)))
                .on_click(cx.listener(move |this, _, _, cx| { this.filter = f.clone(); cx.notify(); }))
                .child(name)
        }));
        let (n, avg) = (self.book.entries.len(), self.book.entries.iter().filter(|e| e.mood > 0).map(|e| e.mood as f32).sum::<f32>());
        let rated = self.book.entries.iter().filter(|e| e.mood > 0).count();
        let strip = format!("{} SHOWN · {n} ENTRIES · {} TAGS{}", entries.len(), tags.len(),
            if rated > 0 { format!(" · AVG MOOD {:.1}", avg / rated as f32) } else { String::new() });
        let toolbar = (n > 0).then(|| ui::card(cx).p(px(12.)).gap(px(10.))
            .child(tabs)
            .child(ui::rule(cx))
            .child(div().px_1().font_family(ui::MONO).text_size(px(12.)).text_color(p.muted).child(strip)));

        let body = if self.book.entries.is_empty() {
            ui::card(cx).items_center().py(px(44.)).gap(px(10.))
                .child(svg().path("icons/k-journal.svg").size(px(24.)).text_color(p.faint))
                .child(ui::title("No entries yet", px(22.)).text_color(p.text))
                .child(ui::muted("Write down what happened in a match while it's fresh. Open a match in History and choose \"Add to journal\", or start a blank entry.", cx))
                .into_any_element()
        } else {
            v_flex().gap(px(12.)).children(entries.into_iter().enumerate().map(|(i, e)| {
                let entry = e.clone();
                let preview: String = e.notes.lines().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(140).collect();
                let mc = mood_color(e.mood, cx);
                ui::card(cx).id(("entry", i)).flex_row().items_center().gap(px(18.)).pl(px(22.)).overflow_hidden().cursor_pointer().hover(|s| s.border_color(p.line2))
                    .on_click(cx.listener(move |this, _, window, cx| { this.edit(entry.clone(), false, window, cx); cx.notify(); }))
                    .child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(mc))
                    .child(v_flex().flex_1().min_w_0().gap(px(6.))
                        .child(h_flex().gap_2().items_center()
                            .when(e.match_id.is_some(), |d| d.child(ui::pill("Match", p.muted)))
                            .when(e.video.is_some(), |d| d.child(ui::pill("Video", p.muted)))
                            .child(div().text_size(px(12.)).text_color(p.muted).child(crate::history::date(e.date_ms))))
                        .child(ui::title(e.title.clone(), px(20.)).min_w_0().truncate().text_color(p.text))
                        .when(!preview.is_empty(), |d| d.child(div().text_size(px(13.)).text_color(p.muted).truncate().child(preview)))
                        .when(!e.tags.is_empty(), |d| d.child(h_flex().gap_1().flex_wrap().children(e.tags.iter().map(|t| ui::pill(t.clone(), p.accent))))))
                    .child(div().w(px(1.)).h(px(44.)).bg(p.line))
                    .child(v_flex().items_center().gap(px(6.)).min_w(px(72.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(10.)).text_color(p.muted).child("MOOD"))
                        .child(mood_pips(e.mood, cx)))
                    .child(svg().path("icons/chevron-right.svg").size(px(16.)).text_color(p.faint))
            })).into_any_element()
        };
        ui::scroll("journal", ui::page_head(Some("Match notes"), "Journal", Some("Your notes on each match. Saved on this device only.".into()), Some(new.into_any_element()), cx)
            .child(v_flex().gap(px(16.)).children(toolbar).child(body)))
    }
}

/// Mood as five round pips, the first `m` lit.
fn mood_pips(m: u8, cx: &App) -> Div {
    let (p, c) = (pal(cx), mood_color(m, cx));
    h_flex().gap(px(4.)).children((1..=5u8).map(|i| div().size(px(8.)).rounded_full().bg(if i <= m { c } else { p.line2 })))
}

/// Editor row, settings style: bold name and muted hint on the left, the control on the right, a rule above.
fn field_row(name: &str, hint: &str, control: impl IntoElement, cx: &App) -> Div {
    let p = pal(cx);
    h_flex().gap(px(24.)).items_start().py(px(16.)).border_t_1().border_color(p.line)
        .child(v_flex().w(px(220.)).flex_none().gap(px(3.))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).text_color(p.text).child(name.to_string()))
            .child(div().text_size(px(13.)).text_color(p.muted).child(hint.to_string())))
        .child(div().flex_1().min_w_0().child(control))
}

fn mood_color(m: u8, cx: &App) -> Hsla {
    let p = pal(cx);
    match m { 0..=2 => p.loss, 3 => p.muted, _ => p.win }
}

fn editor(ed: &Editor, cx: &mut Context<Journal>) -> impl IntoElement + use<> {
    let p = pal(cx);
    let this = cx.entity().downgrade();
    let mood = ui::segmented("mood", &["1", "2", "3", "4", "5"], ed.entry.mood.clamp(1, 5) as usize - 1, move |i, _, cx| {
        this.update(cx, |v, cx| { if let Some(ed) = &mut v.editor { ed.entry.mood = i as u8 + 1; } cx.notify(); }).ok();
    });
    let video = ed.video.clone();
    let actions = h_flex().gap_2()
        .when(!ed.is_new, |d| d.child({
            let b = Button::new("delete").label(if ed.confirm_delete { "Really delete?" } else { "Delete" }).danger();
            b.on_click(cx.listener(|this, _, _, cx| { this.delete(cx); cx.notify(); }))
        }))
        .child(Button::new("cancel").label("Cancel").ghost().on_click(cx.listener(|this, _, _, cx| { this.editor = None; cx.notify(); })))
        .child(Button::new("save").label("Save").primary().on_click(cx.listener(|this, _, _, cx| { this.save(cx); cx.notify(); })));
    let title = if ed.is_new { "New entry" } else { "Edit entry" };
    ui::scroll("journal-edit", ui::page_head(Some("Journal"), title, Some("Saved on this device when you press Save.".into()), Some(actions.into_any_element()), cx)
        .child(v_flex().gap(px(16.))
        .children(ed.entry.match_id.clone().map(|id| {
            ui::card(cx).flex_row().items_center().gap(px(16.)).pl(px(22.)).overflow_hidden()
                .child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(p.accent))
                .child(v_flex().flex_1().gap(px(4.))
                    .child(h_flex().child(ui::pill("Match", p.accent)))
                    .child(ui::title(ed.match_line.clone().unwrap_or("Loading match…".into()), px(20.)).text_color(p.text)))
                .child(Button::new("open-match").label("Open match").small()
                    .on_click(move |_, _, cx| navigate(cx, PageId::History, Some(id.clone()))))
        }))
        .child(ui::card(cx).p(px(28.)).gap_0()
            .child(v_flex().gap(px(4.)).pb(px(20.))
                .child(ui::title("Entry", px(22.)).text_color(p.text))
                .child(div().text_size(px(13.)).text_color(p.muted).child("What happened, how it felt, and what to try next time.")))
            .child(field_row("Title", "A short name for this entry.", Input::new(&ed.title), cx))
            .child(field_row("Notes", "What went well, what to work on.", Textarea::new(&ed.notes).h(px(220.)), cx))
            .child(field_row("Tags", "Comma separated, to filter the list later.", Input::new(&ed.tags), cx))
            .child(field_row("Mood", "1 awful · 5 great.", h_flex().gap_3().items_center().child(mood).child(mood_pips(ed.entry.mood, cx)), cx))
            .child(field_row("Video", "Opens in your default player. KRYPTIX only stores its path.", h_flex().gap_2().items_center()
                .child(div().flex_1().child(Input::new(&ed.video)))
                .child(Button::new("browse").label("Browse…").small().on_click(cx.listener(|this, _, window, cx| this.browse_video(window, cx))))
                .child(Button::new("play").label("Open video").small()
                    .on_click(move |_, window, cx| { let v = video.read(cx).value().to_string(); open_video(&v, window, cx); })), cx)))))
}

/// App-start hook (background polls, windows, tray…). Called once from main.
pub fn init(_cx: &mut App) {}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui::*` above also exports a `test` macro; this keeps `#[test]` the built-in one.
    use std::prelude::v1::test;
    use serde_json::json;

    #[test]
    fn tags_are_normalised() {
        assert_eq!(parse_tags("Tilt, good comms ,tilt,, "), vec!["tilt", "good comms"]);
        assert!(parse_tags("").is_empty());
    }

    #[test]
    fn tag_union_is_sorted() {
        let e = |t: &[&str]| Entry { tags: t.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        assert_eq!(all_tags(&[e(&["tilt", "aim"]), e(&["aim"])]), vec!["aim", "tilt"]);
    }

    #[test]
    fn prefill_from_match() {
        let m = json!({ "players": [{ "subject": "me", "teamId": "Red", "stats": { "kills": 20, "deaths": 10, "assists": 5, "score": 5000, "roundsPlayed": 20 } }],
            "teams": [{ "teamId": "Red", "won": true, "roundsWon": 13 }, { "teamId": "Blue", "won": false, "roundsWon": 7 }] });
        let g = games::game_of(m, "me").unwrap();
        let (title, notes) = prefill(&g, "Ascent", "Jett");
        assert_eq!(title, "Ascent · Jett · Win 13 – 7");
        assert!(notes.starts_with("20 / 10 / 5 K/D/A · 250 ACS"));
    }

    #[test]
    fn old_files_still_load() {
        let b: Book = serde_json::from_value(json!({ "entries": [{ "id": "x", "title": "t" }] })).unwrap();
        assert_eq!(b.entries[0].mood, 0);
        assert_eq!(b.entries[0].match_id, None);
    }
}
