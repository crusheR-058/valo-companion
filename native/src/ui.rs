//! Shared building blocks for every page. Pages should look alike, so reach for these first.
use crate::{asset_cache, content::content, rt::Remote, theme::pal};
use gpui::{prelude::*, *};
use gpui_component::{Sizable, button::{Button, ButtonVariants}, h_flex, v_flex};
use std::rc::Rc;

/// App face for titles, text and numbers (Poppins, bundled, SIL OFL; registered in main).
pub const HEAD: &str = "Poppins";
/// Labels and tags use the same face; kept as a name so call sites read clearly.
pub const LABEL: &str = HEAD;
/// Small technical captions (eyebrows, summary strips). Ships with Windows.
pub const MONO: &str = "Consolas";

/// Bold display text.
pub fn title(text: impl Into<SharedString>, size: Pixels) -> Div {
    div().font_family(HEAD).font_weight(FontWeight::BOLD).text_size(size).line_height(size * 1.2).child(text.into())
}

/// Small mono caption in the accent colour, above a page title.
pub fn eyebrow(text: impl Into<SharedString>, cx: &App) -> Div {
    div().font_family(MONO).font_weight(FontWeight::BOLD).text_size(px(12.)).text_color(pal(cx).accent).child(text.into().to_uppercase())
}

/// Page frame: title, optional subtitle and actions on the right. Add the body with `.child(...)`,
/// and wrap the whole thing in `scroll(id, ...)` when it can grow taller than the window.
pub fn page_col(title_text: impl Into<SharedString>, sub: Option<SharedString>, actions: Option<AnyElement>, cx: &App) -> Div {
    page_head(None, title_text, sub, actions, cx)
}

/// Same as `page_col` with a small eyebrow caption above the title.
pub fn page_head(eyebrow_text: Option<&str>, title_text: impl Into<SharedString>, sub: Option<SharedString>, right: Option<AnyElement>, cx: &App) -> Div {
    let p = pal(cx);
    v_flex().px(px(32.)).pt(px(28.)).pb(px(32.)).gap(px(22.)).w_full().child(
        h_flex().justify_between().items_center().gap_4().child(
            v_flex().gap(px(2.))
                .children(eyebrow_text.map(|e| eyebrow(e.to_string(), cx).mb_1()))
                .child(title(title_text, px(38.)).text_color(p.text))
                .children(sub.map(|s| div().text_size(px(14.)).text_color(p.muted).child(s))),
        ).children(right),
    )
}

/// Big numbers with captions, split by thin vertical rules (page header right side, hero strips).
pub fn kpis(items: Vec<(SharedString, SharedString)>, cx: &App) -> AnyElement {
    let p = pal(cx);
    h_flex().items_center().children(items.into_iter().enumerate().map(|(i, (value, caption))| {
        v_flex().px(px(22.)).py_1().when(i > 0, |d| d.border_l_1().border_color(p.line2))
            .child(title(value, px(28.)).text_color(p.text))
            .child(div().text_size(px(12.)).text_color(p.muted).child(caption))
    })).into_any_element()
}

/// Tiny upper-case caption over a bold value, for stat columns inside rows.
pub fn stat_cell(caption: impl Into<SharedString>, value: impl Into<SharedString>, color: Hsla, cx: &App) -> Div {
    v_flex().items_center().gap(px(2.)).min_w(px(64.))
        .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(10.)).text_color(pal(cx).muted).child(caption.into().to_uppercase()))
        .child(div().font_weight(FontWeight::BOLD).text_size(px(19.)).text_color(color).child(value.into()))
}

/// Section header: bold name, a thin rule to the right, and an optional count or note at the end.
pub fn section_head(name: impl Into<SharedString>, end: Option<SharedString>, size: Pixels, cx: &App) -> Div {
    let p = pal(cx);
    h_flex().w_full().gap_3().items_center()
        .child(div().font_weight(FontWeight::BOLD).text_size(size).text_color(p.text).flex_none().child(name.into()))
        .child(div().flex_1().h(px(1.)).bg(p.line))
        .children(end.map(|e| div().text_size(px(12.)).text_color(p.muted).flex_none().child(e)))
}

/// Thin full-width divider.
pub fn rule(cx: &App) -> Div { div().w_full().h(px(1.)).bg(pal(cx).line).flex_none() }

/// Full-bleed blurred art behind a page, darkened so text stays readable. `strength` 0..1 is how much art shows.
/// Put it as the first child of a `relative()` container; content after it sits on top.
pub fn backdrop(url: &str, strength: f32, cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let art = match asset_cache::blurred(url, cx) {
        Some(path) => img(path).size_full().object_fit(ObjectFit::Cover).into_any_element(),
        None => div().into_any_element(),
    };
    div().absolute().inset_0().overflow_hidden().bg(p.bg)
        .child(div().absolute().inset_0().opacity(strength.clamp(0., 1.)).child(art))
        .child(div().absolute().inset_0().bg(linear_gradient(180., linear_color_stop(p.bg.opacity(0.45), 0.), linear_color_stop(p.bg.opacity(0.85), 1.))))
        .into_any_element()
}

/// The app-wide backdrop: a VALORANT map splash (from valorant-api.com at runtime), a new map each day.
pub fn app_backdrop(cx: &mut App) -> AnyElement {
    let c = content(cx);
    let maps: Vec<&str> = c.maps.list.iter().filter(|m| m["tacticalDescription"].is_string()).filter_map(|m| m["splash"].as_str()).collect();
    let url = if maps.is_empty() { String::new() } else { maps[(now_ms() / 86_400_000) as usize % maps.len()].to_string() };
    backdrop(&url, 0.9, cx)
}

/// Wraps a scrolling page so `art` stays fixed behind it.
pub fn with_backdrop(art: AnyElement, page: impl IntoElement) -> Div {
    div().relative().size_full().child(art).child(div().absolute().inset_0().child(page))
}

/// Wraps page content in a vertical scroll area. `id` must be unique per page.
pub fn scroll(id: &'static str, body: impl IntoElement) -> Stateful<Div> {
    div().id(id).size_full().overflow_y_scroll().child(body)
}

/// Raised glass panel: translucent fill, a little lighter at the top, with a soft light edge.
pub fn card(cx: &App) -> Div {
    let p = pal(cx);
    let edge = if p.dark { white().opacity(0.09) } else { p.line2 };
    v_flex().relative().rounded(px(12.)).p(px(18.)).gap_2().border_1().border_color(edge)
        .bg(linear_gradient(180., linear_color_stop(p.surface2, 0.), linear_color_stop(p.surface, 0.45)))
}

/// The panel that matters most on a page: same shape, slightly stronger edge.
pub fn card_hot(cx: &App) -> Div {
    card(cx).border_color(pal(cx).line2)
}

/// Small upper-case label above a value.
pub fn label(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_size(px(11.)).text_color(pal(cx).muted).font_weight(FontWeight::SEMIBOLD).child(text.into().to_uppercase())
}

pub fn muted(text: impl Into<SharedString>, cx: &App) -> Div { div().text_sm().text_color(pal(cx).muted).child(text.into()) }

/// Label over a big number.
pub fn stat(name: impl Into<SharedString>, value: impl Into<SharedString>, cx: &App) -> Div {
    v_flex().gap(px(2.)).child(label(name, cx)).child(title(value, px(26.)).text_color(pal(cx).text))
}

/// Small bordered tag.
pub fn pill(text: impl Into<SharedString>, color: Hsla) -> Div {
    div().px(px(7.)).py(px(1.)).rounded(px(5.)).bg(color.opacity(0.10)).border_1().border_color(color.opacity(0.40)).text_color(color)
        .font_family(MONO).font_weight(FontWeight::BOLD).text_size(px(11.)).child(text.into().to_uppercase())
}

pub fn dot(color: Hsla) -> Div { div().size(px(8.)).rounded_full().bg(color).flex_none() }

/// Shows a spinner-ish placeholder, an error card with Retry, or the data.
pub fn remote<T>(
    r: &Remote<T>,
    retry: impl Fn(&mut Window, &mut App) + 'static,
    cx: &mut App,
    ready: impl FnOnce(&T, &mut App) -> AnyElement,
) -> AnyElement {
    let p = pal(cx);
    match r {
        Remote::Loading => div().h(px(120.)).w_full().rounded(px(12.)).bg(p.surface).border_1().border_color(p.line)
            .flex().items_center().justify_center().text_color(p.faint).text_sm().child("Loading…").into_any_element(),
        Remote::Failed(e) => card(cx).border_color(p.loss.opacity(0.4))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Couldn't load this"))
            .child(muted(e.clone(), cx))
            .child(h_flex().child(Button::new("retry").label("Retry").small().on_click(move |_, w, cx| retry(w, cx))))
            .into_any_element(),
        Remote::Ready(t) => ready(t, cx),
    }
}

/// Network image (downloaded once, then from disk). Shows an empty box of the same size until ready.
pub fn net_img(url: &str, w: Pixels, h: Pixels, cx: &mut App) -> AnyElement {
    match asset_cache::image(url, cx) {
        Some(path) => img(path).w(w).h(h).object_fit(ObjectFit::Contain).into_any_element(),
        None => div().w(w).h(h).flex_none().into_any_element(),
    }
}

/// Same, with `object-fit: cover` for backgrounds and cards.
pub fn net_img_cover(url: &str, cx: &mut App) -> AnyElement {
    match asset_cache::image(url, cx) {
        Some(path) => img(path).size_full().object_fit(ObjectFit::Cover).into_any_element(),
        None => div().size_full().into_any_element(),
    }
}

pub fn agent_icon(agent_id: &str, size: Pixels, cx: &mut App) -> AnyElement {
    let url = content(cx).agent(agent_id).and_then(|a| a["displayIcon"].as_str().map(String::from)).unwrap_or_default();
    let p = pal(cx);
    div().size(size).flex_none().rounded(px(6.)).bg(p.surface2).overflow_hidden().child(net_img(&url, size, size, cx)).into_any_element()
}

/// Small rank icon, tier name and optional RR.
pub fn rank_chip(tier: i64, rr: Option<i64>, cx: &mut App) -> AnyElement {
    let c = content(cx);
    let p = pal(cx);
    let icon = c.tier(tier).and_then(|t| t["smallIcon"].as_str().map(String::from)).unwrap_or_default();
    h_flex().gap_1p5().items_center()
        .when(tier > 0, |d| d.child(net_img(&icon, px(20.), px(20.), cx)))
        .child(div().text_sm().text_color(if tier > 0 { p.text } else { p.muted }).child(c.tier_name(tier)))
        .children(rr.filter(|_| tier > 0).map(|rr| div().text_sm().text_color(p.muted).child(format!("· {rr} RR"))))
        .into_any_element()
}

/// Rank emblem inside a 100-tick bezel; lit ticks are the RR earned toward the next tier.
pub fn dial(tier: i64, rr: i64, size: Pixels, cx: &mut App) -> AnyElement {
    let p = pal(cx);
    let c = content(cx);
    let icon = c.tier(tier).and_then(|t| t["largeIcon"].as_str().map(String::from)).unwrap_or_default();
    let (on, off) = (p.accent, p.line2);
    let lit = rr.clamp(0, 100) as usize;
    let emblem = if tier > 0 { net_img(&icon, size * 0.5, size * 0.5, cx) } else { div().into_any_element() };
    div().size(size).relative().flex().items_center().justify_center()
        .child(canvas(|_, _, _| {}, move |b, _, window, _| {
            let center = b.center();
            let r_out = b.size.width.min(b.size.height) / 2.0 - px(2.);
            for i in 0..100 {
                let a = (i as f32) * std::f32::consts::TAU / 100.0 - std::f32::consts::FRAC_PI_2;
                let len = if i % 10 == 0 { px(13.) } else { px(8.) };
                let (s, co) = (a.sin(), a.cos());
                let p1 = point(center.x + r_out * co, center.y + r_out * s);
                let p2 = point(center.x + (r_out - len) * co, center.y + (r_out - len) * s);
                let mut pb = PathBuilder::stroke(px(1.6));
                pb.move_to(p1);
                pb.line_to(p2);
                if let Ok(path) = pb.build() { window.paint_path(path, if i < lit { on } else { off }); }
            }
        }).absolute().size_full())
        .child(emblem)
        .into_any_element()
}

/// Horizontal progress bar, 0..1.
pub fn bar(value: f32, color: Hsla, cx: &App) -> Div {
    div().h(px(6.)).w_full().rounded_full().overflow_hidden().bg(pal(cx).line).child(div().h_full().rounded_full().bg(color).w(relative(value.clamp(0., 1.))))
}

/// "5m ago", "3h ago", "2d ago" from a unix-ms timestamp.
pub fn ago(ms: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let m = (now - ms).max(0) / 60000;
    if m < 60 { format!("{m}m ago") } else if m < 1440 { format!("{}h ago", m / 60) } else { format!("{}d ago", m / 1440) }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// "1,234"
pub fn thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 { out.push(','); }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// Segmented choice (tabs-like) built from buttons. `on_pick` gets the index.
pub fn segmented(id: &'static str, items: &[&str], selected: usize, on_pick: impl Fn(usize, &mut Window, &mut App) + 'static) -> Div {
    let on_pick = Rc::new(on_pick);
    h_flex().gap_1().children(items.iter().enumerate().map(|(i, it)| {
        let f = on_pick.clone();
        let b = Button::new((id, i)).label(it.to_string()).small();
        let b = if i == selected { b.primary() } else { b.ghost() };
        b.on_click(move |_, w, cx| f(i, w, cx))
    }))
}

/// Toast inside the window (bottom corner), via gpui-component.
pub fn toast(window: &mut Window, cx: &mut App, text: impl Into<SharedString>) {
    use gpui_component::WindowExt;
    window.push_notification(text.into(), cx);
}

/// Windows notification (Action Center).
pub fn system_notify(cx: &mut App, title: impl Into<SharedString>, body: impl Into<SharedString>) {
    cx.show_system_notification(SystemNotification { tag: format!("kryptix-{}", now_ms()).into(), title: title.into(), body: body.into(), actions: vec![] });
}

#[cfg(test)]
mod tests {
    #[test]
    fn thousands_sep() {
        assert_eq!(super::thousands(1234567), "1,234,567");
        assert_eq!(super::thousands(-950), "-950");
        assert_eq!(super::thousands(0), "0");
    }
}

