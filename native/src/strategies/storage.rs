//! Saved strategies (`strategies.json`) and JSON export/import of a single strategy.
use serde::{Deserialize, Serialize};

/// A point on the board, normalised to 0..1 of the minimap so it scales with the window.
pub type Pt = [f32; 2];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Item {
    Pen { pts: Vec<Pt>, color: u32 },
    Line { a: Pt, b: Pt, color: u32 },
    Arrow { a: Pt, b: Pt, color: u32 },
    /// Range circle: centre and a point on the edge, so the radius scales with the board.
    Circle { c: Pt, edge: Pt, color: u32 },
    Agent { at: Pt, agent: String },
    Utility { at: Pt, util: String, color: u32 },
    Text { at: Pt, text: String, color: u32 },
}

/// One frame of a strategy (e.g. "default", "execute", "post-plant").
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step { pub items: Vec<Item> }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Strategy {
    pub id: String,
    pub name: String,
    /// Map uuid (valorant-api.com).
    pub map: String,
    pub steps: Vec<Step>,
    pub updated: i64,
}

impl Default for Strategy {
    fn default() -> Self {
        Strategy { id: String::new(), name: "New strategy".into(), map: String::new(), steps: vec![Step::default()], updated: 0 }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Library { pub strategies: Vec<Strategy> }

const FILE: &str = "strategies.json";

pub fn load() -> Library { crate::paths::load_json(FILE) }
pub fn save(lib: &Library) { crate::paths::save_json(FILE, lib) }

pub fn new_id() -> String { format!("s{:x}", crate::ui::now_ms()) }

/// Parses an exported strategy. Points outside the board are clamped, empty step lists get one step,
/// and the strategy gets a fresh id so importing twice never overwrites anything.
pub fn import(text: &str) -> Result<Strategy, String> {
    let mut s: Strategy = serde_json::from_str(text).map_err(|e| format!("Not a KRYPTIX strategy: {e}"))?;
    if s.steps.is_empty() { s.steps.push(Step::default()); }
    for st in &mut s.steps {
        for it in &mut st.items { clamp_item(it); }
    }
    s.id = new_id();
    s.updated = crate::ui::now_ms();
    if s.name.trim().is_empty() { s.name = "Imported strategy".into(); }
    Ok(s)
}

pub fn export(s: &Strategy) -> String { serde_json::to_string_pretty(s).unwrap_or_default() }

fn clamp(p: &mut Pt) { for v in p.iter_mut() { *v = if v.is_finite() { v.clamp(0., 1.) } else { 0.5 }; } }

fn clamp_item(it: &mut Item) {
    match it {
        Item::Pen { pts, .. } => pts.iter_mut().for_each(clamp),
        Item::Line { a, b, .. } | Item::Arrow { a, b, .. } => { clamp(a); clamp(b); }
        Item::Circle { c, edge, .. } => { clamp(c); clamp(edge); }
        Item::Agent { at, .. } | Item::Utility { at, .. } | Item::Text { at, .. } => clamp(at),
    }
}

/// File name for an export: "Ascent - B split.json" without characters Windows refuses.
pub fn file_name(map: &str, name: &str) -> String {
    let raw = format!("{map} - {name}");
    let clean: String = raw.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c }).collect();
    format!("{}.json", clean.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_import_round_trip_gets_new_id_and_clamps() {
        let s = Strategy {
            id: "old".into(), name: "B split".into(), map: "m".into(), updated: 1,
            steps: vec![Step { items: vec![
                Item::Arrow { a: [0.1, 0.2], b: [1.5, -0.3], color: 0xff0000 },
                Item::Agent { at: [0.5, 0.5], agent: "a".into() },
            ] }],
        };
        let back = import(&export(&s)).unwrap();
        assert_ne!(back.id, "old");
        assert_eq!(back.name, "B split");
        assert_eq!(back.steps[0].items[0], Item::Arrow { a: [0.1, 0.2], b: [1.0, 0.0], color: 0xff0000 });
        assert_eq!(back.steps[0].items[1], s.steps[0].items[1]);
        assert!(import("{\"steps\": 3}").is_err());
        assert_eq!(import("{}").unwrap().steps.len(), 1);
    }
    #[test]
    fn export_file_name_is_safe() {
        assert_eq!(file_name("Ascent", "A/B: fast?"), "Ascent - A_B_ fast_.json");
    }
}
