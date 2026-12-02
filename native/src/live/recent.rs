//! Everyone you shared a lobby with (`live_recent.json`), for "played with you N times" and the idle list.
//! Names of players who hide theirs are never stored: they keep `name: None`, and any name saved
//! for them earlier is wiped the moment they show up hidden.
use super::model::{Lobby, Phase};
use serde::{Deserialize, Serialize};

pub const FILE: &str = "live_recent.json";
const KEEP: usize = 600;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Seen {
    pub puuid: String,
    pub name: Option<String>,
    pub agent: String,
    pub map: String,
    pub match_id: String,
    /// Unix ms.
    pub time: i64,
    pub teammate: bool,
}

/// Adds or updates this lobby's players (one entry per player per match). Returns true when something changed.
pub fn record(list: &mut Vec<Seen>, lobby: &Lobby, now: i64) -> bool {
    if lobby.phase == Phase::Idle || lobby.match_id.is_empty() { return false; }
    let mut changed = false;
    for p in lobby.players.iter().filter(|p| !p.me) {
        if p.hidden {
            for s in list.iter_mut().filter(|s| s.puuid == p.puuid && s.name.is_some()) { s.name = None; changed = true; }
        }
        let next = Seen {
            puuid: p.puuid.clone(), name: if p.hidden { None } else { p.name.clone() }, agent: p.agent.clone(),
            map: lobby.map.clone(), match_id: lobby.match_id.clone(), time: now, teammate: p.ally,
        };
        match list.iter_mut().find(|s| s.puuid == p.puuid && s.match_id == lobby.match_id) {
            Some(s) => {
                // Keep the first-seen time; agent and name fill in during agent select.
                let upd = Seen { time: s.time, agent: if next.agent.is_empty() { s.agent.clone() } else { next.agent.clone() }, name: next.name.clone().or(s.name.clone().filter(|_| !p.hidden)), ..next };
                if *s != upd { *s = upd; changed = true; }
            }
            None => { list.push(next); changed = true; }
        }
    }
    if list.len() > KEEP {
        list.sort_by(|a, b| b.time.cmp(&a.time));
        list.truncate(KEEP);
    }
    changed
}

/// Earlier matches with `puuid`, not counting `current_match`.
pub fn times(list: &[Seen], puuid: &str, current_match: &str) -> usize {
    list.iter().filter(|s| s.puuid == puuid && s.match_id != current_match).count()
}

/// Newest entry per player, newest first.
pub fn latest(list: &[Seen], n: usize) -> Vec<&Seen> {
    let mut v: Vec<&Seen> = list.iter().collect();
    v.sort_by(|a, b| b.time.cmp(&a.time));
    let mut out: Vec<&Seen> = vec![];
    for s in v {
        if !out.iter().any(|o| o.puuid == s.puuid) { out.push(s); }
        if out.len() == n { break; }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::model::Player;

    fn lobby(id: &str, hidden: bool) -> Lobby {
        Lobby {
            phase: Phase::Ingame, match_id: id.into(), map: "m".into(),
            players: vec![
                Player { puuid: "me".into(), me: true, ally: true, ..Default::default() },
                Player { puuid: "x".into(), ally: false, agent: "a".into(), hidden, name: (!hidden).then(|| "X#1".into()), ..Default::default() },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn records_once_per_match_and_counts() {
        let mut l = vec![];
        assert!(record(&mut l, &lobby("m1", false), 10));
        assert!(!record(&mut l, &lobby("m1", false), 20));
        assert_eq!(l.len(), 1, "me is never recorded, x once per match");
        assert_eq!(l[0].time, 10);
        assert!(!l[0].teammate);
        record(&mut l, &lobby("m2", false), 30);
        assert_eq!(times(&l, "x", "m2"), 1);
        assert_eq!(latest(&l, 5).len(), 1);
        assert_eq!(latest(&l, 5)[0].match_id, "m2");
    }

    #[test]
    fn hidden_players_never_keep_a_name() {
        let mut l = vec![];
        record(&mut l, &lobby("m1", false), 10);
        assert_eq!(l[0].name.as_deref(), Some("X#1"));
        record(&mut l, &lobby("m2", true), 20);
        assert!(l.iter().all(|s| s.name.is_none()));
        assert!(!record(&mut l, &Lobby::default(), 30));
    }
}
