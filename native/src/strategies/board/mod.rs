//! The drawing surface: minimap image, a canvas for strokes and shapes, and positioned markers
//! (agents, utility, notes) on top. Everything is stored normalised (0..1) and scaled to `size` here.
pub mod geom;

use super::storage::{Item, Pt};
use crate::{theme::pal, ui};
use gpui::{prelude::*, *};
use std::{cell::Cell, f32::consts::TAU, rc::Rc};

/// Utility markers: id, label, radius (fraction of the board).
pub const UTILS: &[(&str, &str, f32)] = &[
    ("smoke", "Smoke", 0.035), ("flash", "Flash", 0.014), ("molly", "Molly", 0.022),
    ("wall", "Wall", 0.014), ("recon", "Recon", 0.014), ("trap", "Trap", 0.014),
];

/// Pen colours (drawing data, not UI theme: they travel with exported strategies).
pub const COLORS: &[u32] = &[0xff4655, 0xffd166, 0x7fe0c8, 0x4ea8ff, 0xc792ea, 0xffffff, 0x111111];

pub fn color(hex: u32) -> Hsla { rgb(hex).into() }

fn util_radius(id: &str) -> f32 { UTILS.iter().find(|u| u.0 == id).map(|u| u.2).unwrap_or(0.014) }

/// Board of `size` px. `bounds` receives the canvas bounds each frame so mouse positions can be normalised.
pub fn render(map_icon: &str, items: Vec<Item>, bounds: Rc<Cell<Bounds<Pixels>>>, size: Pixels, cx: &mut App) -> Div {
    let p = pal(cx);
    let at = |pt: Pt, half: f32| (size * pt[0] - px(half), size * pt[1] - px(half));
    let mut markers: Vec<AnyElement> = vec![];
    for it in &items {
        match it {
            Item::Agent { at: pt, agent } => {
                let (x, y) = at(*pt, 16.);
                markers.push(div().absolute().left(x).top(y).size(px(32.)).rounded_full().overflow_hidden()
                    .border_2().border_color(p.text).bg(p.surface2).child(ui::agent_icon(agent, px(28.), cx)).into_any_element());
            }
            Item::Utility { at: pt, util, .. } => {
                let (x, y) = at(*pt, 9.);
                let letter = UTILS.iter().find(|u| u.0 == util).map(|u| &u.1[..1]).unwrap_or("?");
                markers.push(div().absolute().left(x).top(y).size(px(18.)).flex().items_center().justify_center()
                    .text_xs().font_weight(FontWeight::BOLD).text_color(white()).child(letter.to_string()).into_any_element());
            }
            Item::Text { at: pt, text, color: c } => {
                let (x, y) = (size * pt[0], size * pt[1] - px(11.));
                markers.push(div().absolute().left(x).top(y).px_1p5().rounded(px(4.)).bg(black().opacity(0.6))
                    .text_sm().font_weight(FontWeight::SEMIBOLD).text_color(color(*c)).child(text.clone()).into_any_element());
            }
            _ => {}
        }
    }
    div().relative().size(size).flex_none().rounded(px(12.)).overflow_hidden().bg(p.surface).border_1().border_color(p.line)
        .child(div().absolute().inset_0().child(ui::net_img(map_icon, size, size, cx)))
        .child(canvas(move |b, _, _| bounds.set(b), move |b, _, window, _| paint(&items, b, window)).absolute().size_full())
        .children(markers)
}

fn paint(items: &[Item], b: Bounds<Pixels>, window: &mut Window) {
    let s = b.size.width;
    let to = |p: Pt| point(b.origin.x + s * p[0], b.origin.y + b.size.height * p[1]);
    let stroke = |pts: &[Pt], c: Hsla, w: f32, window: &mut Window| {
        if pts.len() < 2 { return; }
        let mut pb = PathBuilder::stroke(px(w));
        pb.move_to(to(pts[0]));
        for p in &pts[1..] { pb.line_to(to(*p)); }
        if let Ok(path) = pb.build() { window.paint_path(path, c); }
    };
    let ring = |c: Pt, r: f32| -> Vec<Pt> { (0..=48).map(|i| { let a = i as f32 * TAU / 48.; [c[0] + r * a.cos(), c[1] + r * a.sin()] }).collect() };
    let disc = |c: Pt, r: f32, col: Hsla, window: &mut Window| {
        let mut pb = PathBuilder::fill();
        pb.add_polygon(&ring(c, r).iter().map(|p| to(*p)).collect::<Vec<_>>(), true);
        if let Ok(path) = pb.build() { window.paint_path(path, col); }
    };
    for it in items {
        match it {
            Item::Pen { pts, color: c } if pts.len() == 1 => disc(pts[0], 0.003, color(*c), window),
            Item::Pen { pts, color: c } => stroke(pts, color(*c), 3., window),
            Item::Line { a, b, color: c } => stroke(&[*a, *b], color(*c), 3., window),
            Item::Arrow { a, b, color: c } => {
                let (l, r) = geom::arrow_head(*a, *b, 0.022);
                stroke(&[*a, *b], color(*c), 3., window);
                stroke(&[l, *b, r], color(*c), 3., window);
            }
            Item::Circle { c, edge, color: col } => {
                let r = geom::dist(*c, *edge);
                disc(*c, r, color(*col).opacity(0.1), window);
                stroke(&ring(*c, r), color(*col), 2., window);
            }
            Item::Utility { at, util, color: c } => disc(*at, util_radius(util), color(*c).opacity(0.55), window),
            Item::Agent { .. } | Item::Text { .. } => {}
        }
    }
}
