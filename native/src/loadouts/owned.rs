//! What you own (entitlements by item type) and the loadout edits built on it: equip a skin, a buddy,
//! randomise, apply. Shared by the Loadout, Weapons and Collection pages.
use crate::{api::{Api, SKIN_TYPE}, background::{api, refresh_loadout}, content::Content, ui};
use gpui::{App, Window};
use serde_json::{Value, json};
use std::collections::HashSet;

pub const CHROMA_TYPE: &str = "3ad1b2b2-acdb-4524-852f-954a76ddae0a";
pub const BUDDY_TYPE: &str = "dd3bf334-87f3-40bd-b043-682a57a8dc3a";
pub const CARD_TYPE: &str = "3f296c07-64c3-494c-923b-fe692a4fa1bd";
pub const SPRAY_TYPE: &str = "d5f120f8-ff8c-4aac-92ea-f2b5acbe9475";
pub const TITLE_TYPE: &str = "de7caa6b-adf7-4588-bbd1-143831e786c6";

#[derive(Clone, Default, Debug)]
pub struct Owned {
    /// Lower-case item ids of every owned skin level, chroma, buddy level, card, spray and title.
    pub items: HashSet<String>,
    /// (buddy level id, instance id): each copy of a buddy can sit on one gun.
    pub buddies: Vec<(String, String)>,
}

fn ids(v: &Value) -> impl Iterator<Item = &Value> { v["Entitlements"].as_array().into_iter().flatten() }

/// Skins are required; the other types are best effort so one refused call doesn't blank the page.
pub async fn fetch(a: Api) -> Result<Owned, String> {
    let (s, c, b, k, p, t) = tokio::join!(
        a.inventory(Some(SKIN_TYPE.into())), a.inventory(Some(CHROMA_TYPE.into())), a.inventory(Some(BUDDY_TYPE.into())),
        a.inventory(Some(CARD_TYPE.into())), a.inventory(Some(SPRAY_TYPE.into())), a.inventory(Some(TITLE_TYPE.into())),
    );
    let s = s?;
    let rest: Vec<Value> = [c, b.clone(), k, p, t].into_iter().filter_map(Result::ok).collect();
    let mut o = Owned::default();
    for e in ids(&s).chain(rest.iter().flat_map(ids)) {
        if let Some(id) = e["ItemID"].as_str() { o.items.insert(id.to_lowercase()); }
    }
    if let Ok(b) = b {
        o.buddies = ids(&b).filter_map(|e| Some((e["ItemID"].as_str()?.to_lowercase(), e["InstanceID"].as_str()?.to_lowercase()))).collect();
    }
    Ok(o)
}

fn lc(v: &Value) -> String { v.as_str().unwrap_or_default().to_lowercase() }

impl Owned {
    pub fn has(&self, id: &str) -> bool { self.items.contains(&id.to_lowercase()) }
    /// The default ("Standard") skin is always yours.
    pub fn skin(&self, skin: &Value, weapon: &Value) -> bool {
        lc(&skin["uuid"]) == lc(&weapon["defaultSkinUuid"]) || skin["levels"].as_array().into_iter().flatten().any(|l| self.has(&lc(&l["uuid"])))
    }
    /// Highest owned level (the first one for the default skin).
    pub fn best_level<'a>(&self, skin: &'a Value) -> Option<&'a Value> {
        let levels = skin["levels"].as_array()?;
        levels.iter().rev().find(|l| self.has(&lc(&l["uuid"]))).or(levels.first())
    }
    /// The base chroma comes with the skin.
    pub fn chroma(&self, skin: &Value, weapon: &Value, i: usize) -> bool {
        if i == 0 { return self.skin(skin, weapon) }
        skin["chromas"][i]["uuid"].as_str().is_some_and(|id| self.has(id))
    }
}

/// Puts `skin` (and optionally one of its chromas, else the base) on `weapon_id`.
pub fn equip_skin(loadout: &Value, weapon_id: &str, skin: &Value, chroma: Option<&str>, owned: &Owned) -> Value {
    let mut l = loadout.clone();
    let level = owned.best_level(skin).map(|v| v["uuid"].clone()).unwrap_or(Value::Null);
    let chroma = chroma.map(Value::from).unwrap_or_else(|| skin["chromas"][0]["uuid"].clone());
    for g in l["Guns"].as_array_mut().into_iter().flatten() {
        if lc(&g["ID"]) == weapon_id.to_lowercase() {
            g["SkinID"] = skin["uuid"].clone();
            g["SkinLevelID"] = level.clone();
            g["ChromaID"] = chroma.clone();
        }
    }
    l
}

/// Hangs a buddy (level id) on `weapon_id`, using a copy that no other gun holds. `None` removes it.
/// Returns None when every copy is already on another gun.
pub fn equip_buddy(loadout: &Value, weapon_id: &str, level: Option<(&str, &str)>, owned: &Owned) -> Option<Value> {
    let mut l = loadout.clone();
    let wid = weapon_id.to_lowercase();
    let used: HashSet<String> = l["Guns"].as_array().into_iter().flatten()
        .filter(|g| lc(&g["ID"]) != wid).map(|g| lc(&g["CharmInstanceID"])).filter(|s| !s.is_empty()).collect();
    let gun = l["Guns"].as_array_mut()?.iter_mut().find(|g| lc(&g["ID"]) == wid)?;
    let obj = gun.as_object_mut()?;
    match level {
        None => { for k in ["CharmInstanceID", "CharmID", "CharmLevelID"] { obj.remove(k); } }
        Some((buddy, lvl)) => {
            let inst = owned.buddies.iter().find(|(lv, i)| *lv == lvl.to_lowercase() && !used.contains(i))?.1.clone();
            obj.insert("CharmInstanceID".into(), json!(inst));
            obj.insert("CharmID".into(), json!(buddy));
            obj.insert("CharmLevelID".into(), json!(lvl));
        }
    }
    Some(l)
}

/// A random owned skin and chroma on every gun. `seed` makes it testable.
pub fn randomise(loadout: &Value, owned: &Owned, c: &Content, mut seed: u64) -> Value {
    let mut next = move |n: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed % n as u64) as usize };
    let mut l = loadout.clone();
    let guns: Vec<String> = l["Guns"].as_array().into_iter().flatten().map(|g| lc(&g["ID"])).collect();
    for wid in guns {
        let Some(w) = c.weapons.get(&wid) else { continue };
        let mine: Vec<&Value> = w["skins"].as_array().into_iter().flatten()
            .filter(|s| owned.skin(s, w) && !is_random(s)).collect();
        if mine.is_empty() { continue }
        let s = mine[next(mine.len())];
        let chromas: Vec<usize> = (0..s["chromas"].as_array().map_or(0, Vec::len)).filter(|&i| owned.chroma(s, w, i)).collect();
        let ch = chromas.get(next(chromas.len().max(1))).and_then(|&i| s["chromas"][i]["uuid"].as_str());
        l = equip_skin(&l, &wid, s, ch, owned);
    }
    l
}

/// The "Random Favorite Skin" placeholder entry in the weapon data.
pub fn is_random(skin: &Value) -> bool { skin["displayName"].as_str().is_some_and(|n| n.contains("Random Favorite")) }

/// Sends the loadout to Riot, then refreshes the shared copy.
pub fn put(loadout: Value, window: &mut Window, cx: &mut App) {
    let a = api(cx);
    let h = window.window_handle();
    crate::rt::load_app(cx, async move { a.apply_loadout(loadout).await }, move |r, cx| {
        let msg = match r { Ok(_) => "Loadout applied. It shows in game from the next menu or round.".to_string(), Err(e) => format!("Couldn't apply: {e}") };
        refresh_loadout(cx);
        h.update(cx, |_, w, cx| ui::toast(w, cx, msg)).ok();
    }).detach();
}

pub fn seed() -> u64 { (ui::now_ms() as u64) | 1 }

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(items: &[&str], buddies: &[(&str, &str)]) -> Owned {
        Owned { items: items.iter().map(|s| s.to_string()).collect(), buddies: buddies.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
    }
    fn lo() -> Value { json!({ "Guns": [{ "ID": "w1", "SkinID": "d" }, { "ID": "w2", "CharmInstanceID": "i1", "CharmID": "b", "CharmLevelID": "bl" }] }) }

    #[test]
    fn skin_uses_best_owned_level() {
        let skin = json!({ "uuid": "s", "levels": [{ "uuid": "l1" }, { "uuid": "l2" }, { "uuid": "l3" }], "chromas": [{ "uuid": "c0" }, { "uuid": "c1" }] });
        let o = owned(&["l1", "l2"], &[]);
        let l = equip_skin(&lo(), "W1", &skin, None, &o);
        assert_eq!(l["Guns"][0]["SkinLevelID"], "l2");
        assert_eq!(l["Guns"][0]["ChromaID"], "c0");
        assert!(o.chroma(&skin, &json!({}), 0) && !o.chroma(&skin, &json!({}), 1));
    }

    #[test]
    fn buddy_takes_a_free_copy() {
        let o = owned(&[], &[("bl", "i1"), ("bl", "i2")]);
        let l = equip_buddy(&lo(), "w1", Some(("b", "bl")), &o).unwrap();
        assert_eq!(l["Guns"][0]["CharmInstanceID"], "i2");
        // Both copies in use → refused.
        assert!(equip_buddy(&l, "w1", None, &o).is_some());
        let one = owned(&[], &[("bl", "i1")]);
        assert!(equip_buddy(&lo(), "w1", Some(("b", "bl")), &one).is_none());
        // Removing clears the keys.
        let r = equip_buddy(&lo(), "w2", None, &o).unwrap();
        assert!(r["Guns"][1].get("CharmID").is_none());
    }
}
