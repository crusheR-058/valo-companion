//! Pure parsing of the `api.live_match` payload (players, teams, cosmetics, phase timer), of scouting
//! data (rank, peak, win rate, form) and of your own presence (score). No UI here, so it is easy to test.
use serde_json::Value;
use std::collections::HashMap;

pub const VANDAL: &str = "9c82e19d-4575-0200-1a81-3eacf00cf872";
pub const PHANTOM: &str = "ee8e8d15-496b-07ac-e5f6-8fae5d4c7b1a";
const SKIN_SOCKET: &str = "bcef87d6-209b-46c6-8b19-fbe40bd95abc";
const CHROMA_SOCKET: &str = "3ad1b2b2-acdb-4524-852f-954a76ddae0a";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Phase { #[default] Idle, Pregame, Ingame }

/// An equipped skin: skin uuid and chroma uuid (either may be empty).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skin { pub skin: String, pub chroma: String }

#[derive(Clone, Debug, Default)]
pub struct Player {
    pub puuid: String,
    pub ally: bool,
    pub me: bool,
    pub agent: String,
    /// Agent select state: "locked", "selected" or "" (pregame only).
    pub select: String,
    /// "Name#TAG", only for players who do not hide their name.
    pub name: Option<String>,
    /// "Hide my name" is on: never show or store a name for them.
    pub hidden: bool,
    pub level: Option<i64>,
    pub card: String,
    pub vandal: Option<Skin>,
    pub phantom: Option<Skin>,
}

#[derive(Clone, Debug, Default)]
pub struct Lobby {
    pub phase: Phase,
    pub match_id: String,
    /// Map uuid or `mapUrl`; `content.map` takes either.
    pub map: String,
    pub queue: String,
    pub players: Vec<Player>,
    /// Seconds left in agent select when this was fetched.
    pub phase_left: Option<f64>,
}

impl Lobby {
    pub fn allies(&self) -> impl Iterator<Item = &Player> { self.players.iter().filter(|p| p.ally) }
    pub fn enemies(&self) -> impl Iterator<Item = &Player> { self.players.iter().filter(|p| !p.ally) }
}

fn s(v: &Value) -> String { v.as_str().unwrap_or("").to_string() }
/// First non-empty string among fields that moved between endpoints.
fn first(vs: &[&Value]) -> String { vs.iter().map(|v| s(v)).find(|x| !x.is_empty()).unwrap_or_default() }

/// Equipped skin for `weapon` in a live-match loadout (`Items` keyed by weapon id, skin and chroma in sockets).
fn skin_in(items: &Value, weapon: &str) -> Option<Skin> {
    let it = items.as_object()?.iter().find(|(k, _)| k.eq_ignore_ascii_case(weapon))?.1;
    let skin = s(&it["Sockets"][SKIN_SOCKET]["Item"]["ID"]);
    if skin.is_empty() { return None; }
    Some(Skin { skin, chroma: s(&it["Sockets"][CHROMA_SOCKET]["Item"]["ID"]) })
}

pub fn parse(d: &Value) -> Lobby {
    let phase = match d["phase"].as_str() { Some("pregame") => Phase::Pregame, Some("ingame") => Phase::Ingame, _ => Phase::Idle };
    if phase == Phase::Idle { return Lobby::default(); }
    let me = d["me"].as_str().unwrap_or("");
    let m = &d["match"];
    let raw: Vec<Value> = d["players"].as_array().cloned().unwrap_or_default();
    let my_team = raw.iter().find(|p| p["Subject"] == me).map(|p| s(&p["TeamID"])).unwrap_or_default();
    let names: HashMap<String, String> = d["names"].as_array().into_iter().flatten()
        .filter(|n| !n["GameName"].as_str().unwrap_or("").is_empty())
        .map(|n| (s(&n["Subject"]), format!("{}#{}", s(&n["GameName"]), s(&n["TagLine"])))).collect();
    // core-game loadouts carry the Subject; pregame ones come in the same order as the players.
    let loadouts: Vec<Value> = d["loadouts"]["Loadouts"].as_array().cloned().unwrap_or_default();
    let items_of = |i: usize, puuid: &str| -> Value {
        let inner = |x: &Value| if x["Loadout"].is_object() { x["Loadout"].clone() } else { x.clone() };
        loadouts.iter().map(inner).find(|l| l["Subject"] == puuid)
            .or_else(|| if phase == Phase::Pregame { loadouts.get(i).map(inner) } else { None })
            .map(|l| l["Items"].clone()).unwrap_or(Value::Null)
    };
    let players = raw.iter().enumerate().map(|(i, p)| {
        let puuid = s(&p["Subject"]);
        let id = &p["PlayerIdentity"];
        let is_me = puuid == me;
        let hidden = !is_me && id["Incognito"] == true;
        let items = items_of(i, &puuid);
        Player {
            ally: phase == Phase::Pregame || s(&p["TeamID"]) == my_team,
            me: is_me,
            agent: s(&p["CharacterID"]),
            select: s(&p["CharacterSelectionState"]),
            name: if hidden { None } else { names.get(&puuid).cloned() },
            hidden,
            level: if id["HideAccountLevel"] == true && !is_me { None } else { id["AccountLevel"].as_i64() },
            card: s(&id["PlayerCardID"]),
            vandal: skin_in(&items, VANDAL),
            phantom: skin_in(&items, PHANTOM),
            puuid,
        }
    }).collect();
    Lobby {
        phase,
        match_id: first(&[&m["MatchID"], &m["ID"]]),
        map: s(&m["MapID"]),
        queue: first(&[&m["QueueID"], &m["MatchmakingData"]["QueueID"]]),
        players,
        phase_left: m["PhaseTimeRemainingNS"].as_f64().map(|ns| ns / 1e9).filter(|_| phase == Phase::Pregame),
    }
}

/// Party id → colour index for parties with two or more players in this lobby.
/// Party ids come from presences, so only friends (and you) can be grouped.
pub fn parties(players: &[Player], party_of: &HashMap<String, String>) -> HashMap<String, usize> {
    let mut groups: Vec<(String, Vec<String>)> = vec![];
    for p in players {
        let Some(pid) = party_of.get(&p.puuid).filter(|x| !x.is_empty()) else { continue };
        match groups.iter_mut().find(|(g, _)| g == pid) { Some(g) => g.1.push(p.puuid.clone()), None => groups.push((pid.clone(), vec![p.puuid.clone()])) }
    }
    groups.into_iter().filter(|(_, m)| m.len() > 1).enumerate()
        .flat_map(|(i, (_, m))| m.into_iter().map(move |puuid| (puuid, i))).collect()
}

/// What we know about a player from `/mmr` and their recent ranked updates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scout {
    pub tier: i64,
    pub rr: i64,
    pub peak: i64,
    pub wins: i64,
    pub games: i64,
    /// Newest first; true = RR gained.
    pub form: Vec<bool>,
}

impl Scout {
    pub fn win_rate(&self) -> Option<f64> { (self.games > 0).then(|| self.wins as f64 * 100. / self.games as f64) }
}

pub fn scout(mmr: &Value, updates: &Value) -> Scout {
    let (tier, rr, peak) = crate::api::rank_of(mmr);
    let season = mmr["LatestCompetitiveUpdate"]["SeasonID"].as_str().unwrap_or("");
    let info = &mmr["QueueSkills"]["competitive"]["SeasonalInfoBySeasonID"][season];
    let form = updates["Matches"].as_array().into_iter().flatten()
        .filter_map(|m| m["RankedRatingEarned"].as_i64()).filter(|e| *e != 0).take(5).map(|e| e > 0).collect();
    Scout {
        tier, rr, peak,
        wins: info["NumberOfWinsWithPlacements"].as_i64().or(info["NumberOfWins"].as_i64()).unwrap_or(0),
        games: info["NumberOfGames"].as_i64().unwrap_or(0),
        form,
    }
}

/// Your match score `(yours, theirs)` from your own presence, when in a match.
pub fn presence_score(presence: &Value) -> Option<(i64, i64)> {
    use base64::Engine;
    let raw = presence["private"].as_str()?;
    let j: Value = serde_json::from_slice(&base64::engine::general_purpose::STANDARD.decode(raw).ok()?).ok()?;
    let pick = |k: &str| j[k].as_i64().or(j["partyPresenceData"][k].as_i64()).or(j["matchPresenceData"][k].as_i64());
    Some((pick("partyOwnerMatchScoreAllyTeam")?, pick("partyOwnerMatchScoreEnemyTeam")?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ingame() -> Value {
        // Built in parts: one big json! literal trips the macro recursion limit.
        let sockets = json!({
            "bcef87d6-209b-46c6-8b19-fbe40bd95abc": { "Item": { "ID": "skinV" } },
            "3ad1b2b2-acdb-4524-852f-954a76ddae0a": { "Item": { "ID": "chromaV" } } });
        let items = json!({ "9C82E19D-4575-0200-1A81-3EACF00CF872": { "Sockets": sockets } });
        let players = json!([
            { "Subject": "me", "TeamID": "Blue", "CharacterID": "a1", "PlayerIdentity": { "AccountLevel": 50, "PlayerCardID": "c1" } },
            { "Subject": "ghost", "TeamID": "Blue", "CharacterID": "a2", "PlayerIdentity": { "Incognito": true, "AccountLevel": 7, "HideAccountLevel": true } },
            { "Subject": "foe", "TeamID": "Red", "CharacterID": "a3", "PlayerIdentity": { "AccountLevel": 120 } } ]);
        let names = json!([{ "Subject": "me", "GameName": "Me", "TagLine": "1" }, { "Subject": "foe", "GameName": "Foe", "TagLine": "EU" },
            { "Subject": "ghost", "GameName": "Leak", "TagLine": "X" }]);
        json!({ "phase": "ingame", "me": "me", "players": players, "names": names,
            "match": { "MatchID": "m1", "MapID": "/Game/Maps/Ascent/Ascent", "MatchmakingData": { "QueueID": "competitive" } },
            "loadouts": { "Loadouts": [{ "Loadout": { "Subject": "foe", "Items": items } }] } })
    }

    #[test]
    fn parses_teams_names_and_skins() {
        let l = parse(&ingame());
        assert_eq!(l.phase, Phase::Ingame);
        assert_eq!(l.match_id, "m1");
        assert_eq!(l.queue, "competitive");
        assert_eq!(l.allies().count(), 2);
        assert_eq!(l.enemies().count(), 1);
        let ghost = &l.players[1];
        // Hidden players never get a name, even if one slipped into the payload, nor a hidden level.
        assert!(ghost.hidden && ghost.name.is_none() && ghost.level.is_none());
        let foe = &l.players[2];
        assert_eq!(foe.name.as_deref(), Some("Foe#EU"));
        assert_eq!(foe.vandal, Some(Skin { skin: "skinV".into(), chroma: "chromaV".into() }));
        assert!(foe.phantom.is_none());
        assert_eq!(l.players[0].card, "c1");
    }

    #[test]
    fn pregame_timer_and_order_loadouts() {
        let items = json!({ "ee8e8d15-496b-07ac-e5f6-8fae5d4c7b1a": { "Sockets": {
            "bcef87d6-209b-46c6-8b19-fbe40bd95abc": { "Item": { "ID": "skinP" } } } } });
        let d = json!({ "phase": "pregame", "me": "me",
            "match": { "ID": "p1", "MapID": "m", "PhaseTimeRemainingNS": 42_500_000_000i64 },
            "players": [{ "Subject": "me", "CharacterID": "a", "CharacterSelectionState": "locked" }, { "Subject": "b" }],
            "names": [], "loadouts": { "Loadouts": [{}, { "Items": items }] } });
        let l = parse(&d);
        assert_eq!(l.match_id, "p1");
        assert_eq!(l.phase_left, Some(42.5));
        assert!(l.players.iter().all(|p| p.ally));
        assert_eq!(l.players[0].select, "locked");
        assert_eq!(l.players[1].phantom.as_ref().map(|s| s.skin.as_str()), Some("skinP"));
        assert_eq!(parse(&json!({ "phase": "idle" })).phase, Phase::Idle);
    }

    #[test]
    fn groups_only_parties_of_two_or_more() {
        let ps: Vec<Player> = ["a", "b", "c", "d"].iter().map(|x| Player { puuid: x.to_string(), ..Default::default() }).collect();
        let of: HashMap<String, String> = [("a", "P1"), ("b", "P1"), ("c", "P2"), ("d", "")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let g = parties(&ps, &of);
        assert_eq!(g.len(), 2);
        assert_eq!(g["a"], g["b"]);
        assert!(!g.contains_key("c") && !g.contains_key("d"));
    }

    #[test]
    fn scout_reads_season_and_form() {
        let mmr = json!({ "LatestCompetitiveUpdate": { "TierAfterUpdate": 15, "RankedRatingAfterUpdate": 30, "SeasonID": "s" },
            "QueueSkills": { "competitive": { "SeasonalInfoBySeasonID": { "s": { "NumberOfWins": 6, "NumberOfGames": 10, "WinsByTier": { "18": 1 } } } } } });
        let upd = json!({ "Matches": [{ "RankedRatingEarned": 20 }, { "RankedRatingEarned": 0 }, { "RankedRatingEarned": -14 }] });
        let sc = scout(&mmr, &upd);
        assert_eq!((sc.tier, sc.rr, sc.peak), (15, 30, 18));
        assert_eq!(sc.win_rate(), Some(60.));
        assert_eq!(sc.form, vec![true, false]);
        assert_eq!(Scout::default().win_rate(), None);
    }

    #[test]
    fn score_from_presence() {
        use base64::Engine;
        let enc = |v: Value| json!({ "private": base64::engine::general_purpose::STANDARD.encode(v.to_string()) });
        assert_eq!(presence_score(&enc(json!({ "partyOwnerMatchScoreAllyTeam": 7, "partyOwnerMatchScoreEnemyTeam": 5 }))), Some((7, 5)));
        assert_eq!(presence_score(&enc(json!({ "partyPresenceData": { "partyOwnerMatchScoreAllyTeam": 1, "partyOwnerMatchScoreEnemyTeam": 0 } }))), Some((1, 0)));
        assert_eq!(presence_score(&json!({})), None);
    }
}
