//! Public game content from valorant-api.com (names, images, tiers), cached on disk.
//! Read it anywhere with `content(cx)`; it is empty until the first load finishes, then windows refresh.
use gpui::{App, Global};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

/// One list from valorant-api.com, indexed by lower-case uuid.
#[derive(Default)]
pub struct Table { pub list: Vec<Value>, idx: HashMap<String, usize> }

impl Table {
    fn new(list: Vec<Value>, key: &str) -> Self {
        let idx = list.iter().enumerate().filter_map(|(i, v)| v[key].as_str().map(|k| (k.to_lowercase(), i))).collect();
        Table { list, idx }
    }
    pub fn get(&self, id: &str) -> Option<&Value> { self.idx.get(&id.to_lowercase()).map(|&i| &self.list[i]) }
}

#[derive(Default)]
pub struct Content {
    pub agents: Table,
    pub maps: Table,
    maps_by_url: HashMap<String, usize>,
    /// Tiers of the newest episode, index = tier number.
    pub tiers: Vec<Value>,
    pub weapons: Table,
    /// skin uuid → (weapon index, skin)
    pub skins: HashMap<String, (usize, Value)>,
    /// skin level or chroma uuid → skin uuid
    pub skin_of: HashMap<String, String>,
    pub buddies: Table,
    /// buddy level uuid → buddy uuid
    pub buddy_of: HashMap<String, String>,
    pub cards: Table,
    pub titles: Table,
    pub sprays: Table,
    pub bundles: Table,
    pub seasons: Table,
    pub contracts: Table,
    pub gamemodes: Table,
}

impl Content {
    pub fn agent(&self, id: &str) -> Option<&Value> { self.agents.get(id) }
    /// By uuid or by `mapUrl` ("/Game/Maps/Ascent/Ascent"), which is what presences and matches use.
    pub fn map(&self, id_or_url: &str) -> Option<&Value> {
        self.maps_by_url.get(&id_or_url.to_lowercase()).map(|&i| &self.maps.list[i]).or_else(|| self.maps.get(id_or_url))
    }
    pub fn tier(&self, n: i64) -> Option<&Value> { self.tiers.iter().find(|t| t["tier"].as_i64() == Some(n)) }
    /// "ASCENDANT 1" → "Ascendant 1"; 0/unknown → "Unrated".
    pub fn tier_name(&self, n: i64) -> String {
        match self.tier(n).and_then(|t| t["tierName"].as_str()) {
            Some(s) if n > 0 => title_case(s),
            _ => "Unrated".into(),
        }
    }
    /// Skin from a skin, level or chroma uuid, with its weapon.
    pub fn skin(&self, id: &str) -> Option<(&Value, &Value)> {
        let id = id.to_lowercase();
        let skin_id = self.skin_of.get(&id).cloned().unwrap_or(id);
        self.skins.get(&skin_id).map(|(w, s)| (s, &self.weapons.list[*w]))
    }
    pub fn buddy(&self, id: &str) -> Option<&Value> {
        let id = id.to_lowercase();
        self.buddies.get(self.buddy_of.get(&id).map(String::as_str).unwrap_or(&id))
    }

    fn build(raw: HashMap<&'static str, Vec<Value>>) -> Self {
        let get = |k: &str| raw.get(k).cloned().unwrap_or_default();
        let maps = Table::new(get("maps"), "uuid");
        let maps_by_url = maps.list.iter().enumerate()
            .filter_map(|(i, m)| m["mapUrl"].as_str().map(|u| (u.to_lowercase(), i))).collect();
        let weapons = Table::new(get("weapons"), "uuid");
        let (mut skins, mut skin_of) = (HashMap::new(), HashMap::new());
        for (wi, w) in weapons.list.iter().enumerate() {
            for s in w["skins"].as_array().into_iter().flatten() {
                let sid = s["uuid"].as_str().unwrap_or_default().to_lowercase();
                for sub in s["levels"].as_array().into_iter().flatten().chain(s["chromas"].as_array().into_iter().flatten()) {
                    if let Some(u) = sub["uuid"].as_str() { skin_of.insert(u.to_lowercase(), sid.clone()); }
                }
                skins.insert(sid, (wi, s.clone()));
            }
        }
        let buddies = Table::new(get("buddies"), "uuid");
        let buddy_of = buddies.list.iter().flat_map(|b| {
            let id = b["uuid"].as_str().unwrap_or_default().to_lowercase();
            b["levels"].as_array().into_iter().flatten().filter_map(move |l| l["uuid"].as_str().map(|u| (u.to_lowercase(), id.clone())))
        }).collect();
        Content {
            agents: Table::new(get("agents"), "uuid"),
            maps, maps_by_url,
            tiers: get("competitivetiers").last().and_then(|e| e["tiers"].as_array().cloned()).unwrap_or_default(),
            weapons, skins, skin_of, buddies, buddy_of,
            cards: Table::new(get("playercards"), "uuid"),
            titles: Table::new(get("playertitles"), "uuid"),
            sprays: Table::new(get("sprays"), "uuid"),
            bundles: Table::new(get("bundles"), "uuid"),
            seasons: Table::new(get("seasons"), "uuid"),
            contracts: Table::new(get("contracts"), "uuid"),
            gamemodes: Table::new(get("gamemodes"), "uuid"),
        }
    }
}

pub fn title_case(s: &str) -> String {
    s.to_lowercase().split(' ').map(|w| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }).collect::<Vec<_>>().join(" ")
}

#[derive(Default)]
struct ContentGlobal(Arc<Content>);
impl Global for ContentGlobal {}

pub fn content(cx: &App) -> Arc<Content> {
    cx.try_global::<ContentGlobal>().map(|c| c.0.clone()).unwrap_or_default()
}

const LISTS: &[(&str, &str)] = &[
    ("agents", "agents?isPlayableCharacter=true"), ("maps", "maps"), ("competitivetiers", "competitivetiers"),
    ("weapons", "weapons"), ("buddies", "buddies"), ("playercards", "playercards"), ("playertitles", "playertitles"),
    ("sprays", "sprays"), ("bundles", "bundles"), ("seasons", "seasons"), ("contracts", "contracts"), ("gamemodes", "gamemodes"),
];

/// Loads the disk copy at once (if any), then refreshes from the network.
pub fn init(cx: &mut App) {
    let cached: HashMap<&'static str, Vec<Value>> = LISTS.iter().filter_map(|(k, _)| {
        let t = std::fs::read_to_string(crate::paths::cache_dir().join("content").join(format!("{k}.json"))).ok()?;
        Some((*k, serde_json::from_str(&t).ok()?))
    }).collect();
    let had_cache = cached.len() == LISTS.len();
    cx.set_global(ContentGlobal(Arc::new(Content::build(cached))));

    crate::rt::load_app(cx, async move {
        let http = reqwest::Client::new();
        let mut raw = HashMap::new();
        for (k, path) in LISTS {
            let v: Value = http.get(format!("https://valorant-api.com/v1/{path}")).send().await.map_err(|e| e.to_string())?
                .json().await.map_err(|e| e.to_string())?;
            let list = v["data"].as_array().cloned().unwrap_or_default();
            let dir = crate::paths::cache_dir().join("content");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join(format!("{k}.json")), Value::Array(list.clone()).to_string());
            raw.insert(*k, list);
        }
        Ok(raw)
    }, move |r, cx| match r {
        Ok(raw) => { cx.set_global(ContentGlobal(Arc::new(Content::build(raw)))); cx.refresh_windows(); }
        Err(e) if !had_cache => eprintln!("game content: {e}"),
        Err(_) => {}
    }).detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test; // gpui::* exports its own `test` macro, which shadows the std one
    use serde_json::json;
    #[test]
    fn indexes_skins_levels_and_maps() {
        let mut raw = HashMap::new();
        raw.insert("weapons", vec![json!({ "uuid": "W", "skins": [{ "uuid": "S", "levels": [{ "uuid": "L1" }], "chromas": [{ "uuid": "C1" }] }] })]);
        raw.insert("maps", vec![json!({ "uuid": "M", "mapUrl": "/Game/Maps/Ascent/Ascent", "displayName": "Ascent" })]);
        raw.insert("competitivetiers", vec![json!({ "tiers": [{ "tier": 0 }] }), json!({ "tiers": [{ "tier": 21, "tierName": "IMMORTAL 1" }] })]);
        let c = Content::build(raw);
        assert_eq!(c.skin("l1").unwrap().0["uuid"], "S");
        assert_eq!(c.skin("C1").unwrap().1["uuid"], "W");
        assert_eq!(c.map("/game/maps/ascent/ascent").unwrap()["displayName"], "Ascent");
        assert_eq!(c.tier_name(21), "Immortal 1");
        assert_eq!(c.tier_name(0), "Unrated");
    }
}
