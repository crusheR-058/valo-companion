//! Friend list snapshots and the events found between them. One file per signed-in account:
//! `friend-activity/<account-puuid>.json`.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

const MAX_EVENTS: usize = 1000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Friend { pub name: String, pub tag: String }

impl Friend {
    pub fn id(&self) -> String { format!("{}#{}", self.name, self.tag) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind { Added, Removed, Renamed }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub kind: Kind,
    pub puuid: String,
    /// Current Name#TAG (the last known one for a removed friend).
    pub name: String,
    /// Previous Name#TAG, for renames.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old: Option<String>,
    pub at_ms: i64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Log {
    /// `None` until the first poll for this account; that first snapshot records no events.
    pub snapshot: Option<BTreeMap<String, Friend>>,
    /// Oldest first.
    pub events: Vec<Event>,
}

pub fn file(account: &str) -> String { format!("friend-activity/{account}.json") }

/// `{puuid: {name, tag}}` from the Riot `friends` array. Friends whose name has not loaded yet keep their
/// previous entry, so a blank name is never seen as a rename or a removal.
pub fn snapshot(friends: &[Value], prev: Option<&BTreeMap<String, Friend>>) -> BTreeMap<String, Friend> {
    friends.iter().filter_map(|f| {
        let id = f["puuid"].as_str()?.to_string();
        let name = f["game_name"].as_str().unwrap_or("").to_string();
        let tag = f["game_tag"].as_str().unwrap_or("").to_string();
        if name.is_empty() { return prev?.get(&id).cloned().map(|p| (id, p)); }
        Some((id, Friend { name, tag }))
    }).collect()
}

/// Events between two snapshots.
pub fn diff(old: &BTreeMap<String, Friend>, new: &BTreeMap<String, Friend>, at_ms: i64) -> Vec<Event> {
    let mut out = vec![];
    for (id, f) in new {
        match old.get(id) {
            None => out.push(Event { kind: Kind::Added, puuid: id.clone(), name: f.id(), old: None, at_ms }),
            Some(o) if o != f => out.push(Event { kind: Kind::Renamed, puuid: id.clone(), name: f.id(), old: Some(o.id()), at_ms }),
            _ => {}
        }
    }
    for (id, o) in old {
        if !new.contains_key(id) { out.push(Event { kind: Kind::Removed, puuid: id.clone(), name: o.id(), old: None, at_ms }); }
    }
    out
}

impl Log {
    /// Takes a new snapshot; true when something must be saved.
    pub fn apply(&mut self, new: BTreeMap<String, Friend>, at_ms: i64) -> bool {
        match &self.snapshot {
            Some(old) if *old == new => false,
            Some(old) => {
                self.events.extend(diff(old, &new, at_ms));
                let extra = self.events.len().saturating_sub(MAX_EVENTS);
                self.events.drain(..extra);
                self.snapshot = Some(new);
                true
            }
            None => { self.snapshot = Some(new); true }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snap(list: &[(&str, &str, &str)]) -> BTreeMap<String, Friend> {
        list.iter().map(|(id, n, t)| (id.to_string(), Friend { name: n.to_string(), tag: t.to_string() })).collect()
    }

    #[test]
    fn diff_finds_adds_removals_renames() {
        let old = snap(&[("a", "Ann", "EU1"), ("b", "Bob", "NA1"), ("c", "Cat", "1")]);
        let new = snap(&[("a", "Ann", "EU1"), ("b", "Robert", "NA1"), ("d", "Dan", "2")]);
        let ev = diff(&old, &new, 9);
        assert_eq!(ev.len(), 3);
        assert!(ev.contains(&Event { kind: Kind::Renamed, puuid: "b".into(), name: "Robert#NA1".into(), old: Some("Bob#NA1".into()), at_ms: 9 }));
        assert!(ev.contains(&Event { kind: Kind::Added, puuid: "d".into(), name: "Dan#2".into(), old: None, at_ms: 9 }));
        assert!(ev.contains(&Event { kind: Kind::Removed, puuid: "c".into(), name: "Cat#1".into(), old: None, at_ms: 9 }));
        assert!(diff(&old, &old, 9).is_empty());
    }

    #[test]
    fn first_snapshot_records_nothing() {
        let mut log = Log::default();
        assert!(log.apply(snap(&[("a", "Ann", "1"), ("b", "Bob", "2")]), 1));
        assert!(log.events.is_empty());
        assert!(!log.apply(snap(&[("a", "Ann", "1"), ("b", "Bob", "2")]), 2));
        assert!(log.apply(snap(&[("a", "Ann", "1")]), 3));
        assert_eq!(log.events.len(), 1);
        assert_eq!(log.events[0].kind, Kind::Removed);
    }

    #[test]
    fn blank_names_keep_previous_entry() {
        let prev = snap(&[("a", "Ann", "1")]);
        let raw = [json!({ "puuid": "a", "game_name": "", "game_tag": "" }), json!({ "puuid": "z", "game_name": "" })];
        assert_eq!(snapshot(&raw, Some(&prev)), prev);
        assert!(snapshot(&raw, None).is_empty());
    }
}
