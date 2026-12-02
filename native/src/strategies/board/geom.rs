//! Board geometry in normalised 0..1 coordinates: window → board, hit-testing for the eraser, arrow heads.
use crate::strategies::storage::{Item, Pt};

/// Window position → board point (0..1), clamped to the board.
pub fn normalise(x: f32, y: f32, ox: f32, oy: f32, w: f32, h: f32) -> Pt {
    [((x - ox) / w.max(1.)).clamp(0., 1.), ((y - oy) / h.max(1.)).clamp(0., 1.)]
}

pub fn dist(a: Pt, b: Pt) -> f32 { ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt() }

/// Distance from `p` to the segment a–b.
pub fn dist_to_segment(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    if len2 == 0. { return dist(p, a); }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.);
    dist(p, [a[0] + t * dx, a[1] + t * dy])
}

/// Whether the eraser at `p` (radius `tol`) touches the item.
pub fn hits(item: &Item, p: Pt, tol: f32) -> bool {
    match item {
        Item::Pen { pts, .. } => match pts.as_slice() {
            [one] => dist(p, *one) <= tol,
            _ => pts.windows(2).any(|w| dist_to_segment(p, w[0], w[1]) <= tol),
        },
        Item::Line { a, b, .. } | Item::Arrow { a, b, .. } => dist_to_segment(p, *a, *b) <= tol,
        Item::Circle { c, edge, .. } => (dist(p, *c) - dist(*c, *edge)).abs() <= tol,
        // Markers are drawn about 0.03 of the board wide.
        Item::Agent { at, .. } | Item::Utility { at, .. } => dist(p, *at) <= tol + 0.02,
        Item::Text { at, .. } => dist(p, *at) <= tol + 0.03,
    }
}

/// The two barb ends of an arrow head at `b`, `len` long, 28° off the shaft.
pub fn arrow_head(a: Pt, b: Pt, len: f32) -> (Pt, Pt) {
    let ang = (b[1] - a[1]).atan2(b[0] - a[0]);
    let barb = |off: f32| [b[0] - len * (ang + off).cos(), b[1] - len * (ang + off).sin()];
    let o = 28f32.to_radians();
    (barb(o), barb(-o))
}

/// Pen strokes record a point only after the pointer moved this far, to keep files small.
pub const PEN_STEP: f32 = 0.004;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalises_and_clamps() {
        assert_eq!(normalise(150., 300., 100., 100., 200., 400.), [0.25, 0.5]);
        assert_eq!(normalise(0., 900., 100., 100., 200., 400.), [0., 1.]);
    }
    #[test]
    fn segment_distance() {
        assert!((dist_to_segment([0.5, 0.1], [0., 0.], [1., 0.]) - 0.1).abs() < 1e-6);
        assert!((dist_to_segment([2., 0.], [0., 0.], [1., 0.]) - 1.).abs() < 1e-6);
        assert!((dist_to_segment([0.3, 0.4], [0., 0.], [0., 0.]) - 0.5).abs() < 1e-6);
    }
    #[test]
    fn eraser_hits() {
        let pen = Item::Pen { pts: vec![[0.1, 0.1], [0.5, 0.1], [0.5, 0.5]], color: 0 };
        assert!(hits(&pen, [0.5, 0.3], 0.01));
        assert!(!hits(&pen, [0.3, 0.3], 0.01));
        let circle = Item::Circle { c: [0.5, 0.5], edge: [0.7, 0.5], color: 0 };
        assert!(hits(&circle, [0.5, 0.7], 0.01));
        assert!(!hits(&circle, [0.5, 0.5], 0.01), "inside the ring is not on it");
        let agent = Item::Agent { at: [0.2, 0.2], agent: String::new() };
        assert!(hits(&agent, [0.22, 0.2], 0.01));
        assert!(!hits(&agent, [0.3, 0.2], 0.01));
    }
    #[test]
    fn arrow_head_is_behind_the_tip() {
        let (l, r) = arrow_head([0., 0.], [1., 0.], 0.1);
        assert!(l[0] < 1. && r[0] < 1.);
        assert!((l[1] + r[1]).abs() < 1e-6, "barbs are symmetric");
    }
}
