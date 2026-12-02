//! Pure calculations over Riot match details (`/match-details/v1/matches/{id}`): kills, scoreboard lines,
//! rounds, economy. No UI here, so everything is unit-tested. Every field is optional in practice
//! (old payloads, custom games, deathmatch), so reads fall back to empty/zero.
use serde_json::Value;
use std::collections::HashMap;

fn s(v: &Value) -> String { v.as_str().unwrap_or_default().to_string() }
fn rounds_of(m: &Value) -> &[Value] { m["roundResults"].as_array().map(Vec::as_slice).unwrap_or(&[]) }
fn players_of(m: &Value) -> &[Value] { m["players"].as_array().map(Vec::as_slice).unwrap_or(&[]) }

/// puuid → team id.
pub fn teams_by_player(m: &Value) -> HashMap<String, String> {
    players_of(m).iter().map(|p| (s(&p["subject"]), s(&p["teamId"]))).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Kill {
    /// 0-based round.
    pub round: i64,
    /// Milliseconds into the round.
    pub time: i64,
    pub killer: String,
    pub victim: String,
    /// "Weapon", "Ability", "Bomb", "Melee"… (Riot's `finishingDamage.damageType`).
    pub kind: String,
    /// Weapon uuid, or the ability slot ("Ability1", "Ultimate"…).
    pub item: String,
}

fn kill_of(k: &Value, round: i64) -> Kill {
    Kill {
        round,
        time: k["roundTime"].as_i64().or(k["timeSinceRoundStartMillis"].as_i64()).unwrap_or(0),
        killer: s(&k["killer"]),
        victim: s(&k["victim"]),
        kind: s(&k["finishingDamage"]["damageType"]),
        item: s(&k["finishingDamage"]["damageItem"]),
    }
}

/// Every kill of the match in round and time order, from the top-level list or (older payloads) from each round.
pub fn kills_of(m: &Value) -> Vec<Kill> {
    let mut out: Vec<Kill> = match m["kills"].as_array().filter(|k| !k.is_empty()) {
        Some(ks) => ks.iter().map(|k| kill_of(k, k["round"].as_i64().unwrap_or(0))).collect(),
        None => rounds_of(m).iter().flat_map(|r| {
            let n = r["roundNum"].as_i64().unwrap_or(0);
            r["playerStats"].as_array().into_iter().flatten()
                .flat_map(|ps| ps["kills"].as_array().into_iter().flatten())
                .map(move |k| kill_of(k, n))
        }).collect(),
    };
    out.sort_by_key(|k| (k.round, k.time));
    out
}

/// One scoreboard row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub subject: String,
    pub team: String,
    pub party: String,
    pub agent: String,
    pub tier: i64,
    pub score: i64,
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
    pub acs: f64,
    /// Average damage to enemies per round.
    pub adr: f64,
    /// Headshot share of hits on enemies, 0..100; None without damage data.
    pub hs: Option<f64>,
    pub first_bloods: i64,
    pub plants: i64,
    pub defuses: i64,
}

/// Scoreboard lines, grouped by team, best score first.
pub fn scoreboard(m: &Value) -> Vec<Line> {
    let team = teams_by_player(m);
    let kills = kills_of(m);
    let mut first: HashMap<String, i64> = HashMap::new();
    let mut last_round = None;
    for k in &kills {
        if last_round != Some(k.round) { *first.entry(k.killer.clone()).or_default() += 1; last_round = Some(k.round); }
    }
    let mut out: Vec<Line> = players_of(m).iter().filter(|p| p["isObserver"] != true).map(|p| {
        let me = s(&p["subject"]);
        let my_team = s(&p["teamId"]);
        let (mut dmg, mut head, mut hits) = (0i64, 0i64, 0i64);
        let (mut plants, mut defuses) = (0, 0);
        for r in rounds_of(m) {
            if r["bombPlanter"] == me.as_str() { plants += 1; }
            if r["bombDefuser"] == me.as_str() { defuses += 1; }
            let Some(ps) = r["playerStats"].as_array().and_then(|a| a.iter().find(|x| x["subject"] == me.as_str())) else { continue };
            for d in ps["damage"].as_array().into_iter().flatten() {
                // Self-damage and team damage do not count.
                if team.get(&s(&d["receiver"])).is_none_or(|t| *t == my_team) { continue; }
                dmg += d["damage"].as_i64().unwrap_or(0);
                let h = d["headshots"].as_i64().unwrap_or(0);
                head += h;
                hits += h + d["bodyshots"].as_i64().unwrap_or(0) + d["legshots"].as_i64().unwrap_or(0);
            }
        }
        let st = &p["stats"];
        let rounds = st["roundsPlayed"].as_f64().unwrap_or(0.).max(1.);
        Line {
            team: my_team, party: s(&p["partyId"]), agent: s(&p["characterId"]),
            tier: p["competitiveTier"].as_i64().unwrap_or(0),
            score: st["score"].as_i64().unwrap_or(0),
            kills: st["kills"].as_i64().unwrap_or(0), deaths: st["deaths"].as_i64().unwrap_or(0), assists: st["assists"].as_i64().unwrap_or(0),
            acs: st["score"].as_f64().unwrap_or(0.) / rounds,
            adr: dmg as f64 / rounds,
            hs: (hits > 0).then(|| head as f64 * 100. / hits as f64),
            first_bloods: first.get(&me).copied().unwrap_or(0),
            plants, defuses, subject: me,
        }
    }).collect();
    out.sort_by(|a, b| a.team.cmp(&b.team).then(b.score.cmp(&a.score)));
    out
}

/// True when the player turned on "Hide my name". Riot has used several spellings over time.
pub fn is_incognito(p: &Value) -> bool {
    [&p["isIncognito"], &p["incognito"], &p["playerIdentity"]["incognito"], &p["PlayerIdentity"]["Incognito"]].iter().any(|v| **v == true)
}

/// "Name#TAG" when it may be shown, else None (the caller shows the agent instead).
/// Hidden-name players are never shown. With safe mode on, only you and your party are named.
pub fn shown_name(p: &Value, me: &str, my_party: &str, safe: bool) -> Option<String> {
    let subject = p["subject"].as_str().unwrap_or_default();
    if subject != me {
        if is_incognito(p) { return None; }
        if safe && (my_party.is_empty() || p["partyId"] != my_party) { return None; }
    }
    let name = p["gameName"].as_str().filter(|n| !n.is_empty())?;
    Some(format!("{name}#{}", p["tagLine"].as_str().unwrap_or_default()))
}

/// Why a round ended, from `roundResultCode` (with `roundResult` as the fallback).
pub fn win_reason(round: &Value) -> &'static str {
    match round["roundResultCode"].as_str().unwrap_or_default() {
        "Elimination" => "Elimination",
        "Defuse" => "Spike defused",
        "Detonate" => "Spike detonated",
        "Surrendered" => "Surrender",
        _ => match round["roundResult"].as_str().unwrap_or_default() {
            r if r.contains("defus") => "Spike defused",
            r if r.contains("detonat") => "Spike detonated",
            r if r.contains("Elim") => "Elimination",
            "Surrendered" => "Surrender",
            _ => "Time ran out",
        },
    }
}

/// One round from the point of view of `me`.
#[derive(Clone, Debug, PartialEq)]
pub struct RoundRow {
    pub n: i64,
    pub won: bool,
    pub reason: &'static str,
    pub my_kills: usize,
    pub first_kill: bool,
    pub first_death: bool,
    pub plant_ms: Option<i64>,
    pub site: String,
    pub planter: String,
    pub defuse_ms: Option<i64>,
    pub defuser: String,
}

pub fn rounds(m: &Value, me: &str, my_team: &str) -> Vec<RoundRow> {
    let kills = kills_of(m);
    rounds_of(m).iter().map(|r| {
        let n = r["roundNum"].as_i64().unwrap_or(0);
        let rk: Vec<&Kill> = kills.iter().filter(|k| k.round == n).collect();
        RoundRow {
            n,
            won: r["winningTeam"] == my_team,
            reason: win_reason(r),
            my_kills: rk.iter().filter(|k| k.killer == me).count(),
            first_kill: rk.first().is_some_and(|k| k.killer == me),
            first_death: rk.first().is_some_and(|k| k.victim == me),
            plant_ms: r["plantRoundTime"].as_i64().filter(|_| !r["bombPlanter"].as_str().unwrap_or_default().is_empty()),
            site: s(&r["plantSite"]),
            planter: s(&r["bombPlanter"]),
            defuse_ms: r["defuseRoundTime"].as_i64().filter(|_| !r["bombDefuser"].as_str().unwrap_or_default().is_empty()),
            defuser: s(&r["bombDefuser"]),
        }
    }).collect()
}

/// (killer, victim) → kills.
pub fn matrix(kills: &[Kill]) -> HashMap<(String, String), u32> {
    let mut out = HashMap::new();
    for k in kills.iter().filter(|k| k.killer != k.victim && !k.killer.is_empty()) {
        *out.entry((k.killer.clone(), k.victim.clone())).or_default() += 1;
    }
    out
}

// ---------- economy ----------

/// Buy type of a team in a round, from the average loadout value per player at the end of the buy phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Buy { Pistol, Eco, Force, Full }

impl Buy {
    pub fn label(self) -> &'static str {
        match self { Buy::Pistol => "Pistol", Buy::Eco => "Eco", Buy::Force => "Force", Buy::Full => "Full buy" }
    }
}

/// Below this average loadout a team is saving: sidearm or nothing, maybe light shields (Sheriff + light = 1,200).
pub const ECO_BELOW: i64 = 2000;
/// From this average a team has rifles/Operator with shields (Phantom + light shields + utility ≈ 3,600).
/// In between (SMGs, shotguns, Bulldog, rifles without shields) is a force buy.
pub const FULL_FROM: i64 = 3500;

pub fn classify(avg_loadout: i64) -> Buy {
    if avg_loadout < ECO_BELOW { Buy::Eco } else if avg_loadout < FULL_FROM { Buy::Force } else { Buy::Full }
}

/// First round of each half, where everyone starts with 800 credits.
pub fn is_pistol(m: &Value, round: i64) -> bool {
    let half = if m["matchInfo"]["queueID"] == "swiftplay" { 4 } else { 12 };
    round == 0 || round == half
}

#[derive(Clone, Debug, PartialEq)]
pub struct TeamEco { pub loadout: i64, pub spent: i64, pub buy: Buy }

/// A team's loadout value and spending in one round.
pub fn team_eco(m: &Value, round: &Value, team: &str, by_player: &HashMap<String, String>) -> TeamEco {
    let (mut loadout, mut spent, mut n) = (0, 0, 0);
    for ps in round["playerStats"].as_array().into_iter().flatten() {
        if by_player.get(&s(&ps["subject"])).map(String::as_str) != Some(team) { continue; }
        loadout += ps["economy"]["loadoutValue"].as_i64().unwrap_or(0);
        spent += ps["economy"]["spent"].as_i64().unwrap_or(0);
        n += 1;
    }
    let n_round = round["roundNum"].as_i64().unwrap_or(0);
    let buy = if is_pistol(m, n_round) { Buy::Pistol } else { classify(loadout / n.max(1)) };
    TeamEco { loadout, spent, buy }
}

// ---------- labels ----------

pub fn queue_label(q: &str) -> String {
    match q {
        "" => "Custom".into(),
        "competitive" => "Competitive".into(),
        "unrated" => "Unrated".into(),
        "swiftplay" => "Swiftplay".into(),
        "spikerush" => "Spike Rush".into(),
        "deathmatch" => "Deathmatch".into(),
        "hurm" => "Team Deathmatch".into(),
        "ggteam" => "Escalation".into(),
        "onefa" => "Replication".into(),
        "premier" => "Premier".into(),
        other => crate::content::title_case(other),
    }
}

/// "1:23" from milliseconds.
pub fn clock(ms: i64) -> String { format!("{}:{:02}", ms / 60000, (ms / 1000) % 60) }

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Built in parts: one big `json!` hits the macro recursion limit.
    fn sample() -> Value {
        let players = json!([
            { "subject": "a", "teamId": "Red", "partyId": "p1", "gameName": "Ann", "tagLine": "EU", "characterId": "jett",
              "stats": { "score": 600, "roundsPlayed": 2, "kills": 3, "deaths": 0, "assists": 1 } },
            { "subject": "b", "teamId": "Red", "partyId": "p2", "gameName": "Bob", "tagLine": "1", "isIncognito": true,
              "stats": { "score": 100, "roundsPlayed": 2, "kills": 0, "deaths": 1, "assists": 0 } },
            { "subject": "x", "teamId": "Blue", "partyId": "p3", "gameName": "Xi", "tagLine": "2",
              "stats": { "score": 300, "roundsPlayed": 2, "kills": 1, "deaths": 3, "assists": 0 } },
        ]);
        let r0_a = json!({ "subject": "a",
            "kills": [ { "roundTime": 5000, "killer": "a", "victim": "x", "finishingDamage": { "damageType": "Weapon", "damageItem": "W1" } } ],
            "damage": [ { "receiver": "x", "damage": 150, "headshots": 1, "bodyshots": 1, "legshots": 0 }, { "receiver": "b", "damage": 20, "headshots": 1 } ],
            "economy": { "loadoutValue": 800, "spent": 800 } });
        let r0_x = json!({ "subject": "x",
            "kills": [ { "roundTime": 9000, "killer": "x", "victim": "b", "finishingDamage": { "damageType": "Ability", "damageItem": "Ultimate" } } ],
            "economy": { "loadoutValue": 500, "spent": 500 } });
        let r0 = json!({ "roundNum": 0, "winningTeam": "Red", "roundResultCode": "Elimination", "bombPlanter": "a", "plantRoundTime": 40000, "plantSite": "A",
            "playerStats": [ r0_a, { "subject": "b", "kills": [], "economy": { "loadoutValue": 800, "spent": 600 } }, r0_x ] });
        let r1_a = json!({ "subject": "a",
            "kills": [ { "roundTime": 3000, "killer": "a", "victim": "x" }, { "roundTime": 1000, "killer": "a", "victim": "x" } ],
            "damage": [ { "receiver": "x", "damage": 150, "headshots": 0, "bodyshots": 2, "legshots": 0 } ],
            "economy": { "loadoutValue": 4300, "spent": 3900 } });
        let r1 = json!({ "roundNum": 1, "winningTeam": "Blue", "roundResultCode": "", "roundResult": "Round timer expired",
            "playerStats": [ r1_a, { "subject": "b", "economy": { "loadoutValue": 3900, "spent": 2900 } }, { "subject": "x", "economy": { "loadoutValue": 1000, "spent": 0 } } ] });
        json!({
            "matchInfo": { "queueID": "competitive" },
            "players": players,
            "roundResults": [r0, r1],
            "teams": [ { "teamId": "Red", "won": true, "roundsWon": 1 }, { "teamId": "Blue", "won": false, "roundsWon": 1 } ]
        })
    }

    #[test]
    fn kills_come_from_rounds_in_time_order() {
        let k = kills_of(&sample());
        assert_eq!(k.len(), 4);
        assert_eq!((k[0].round, k[0].time, k[0].killer.as_str()), (0, 5000, "a"));
        assert_eq!(k[1].kind, "Ability");
        assert_eq!((k[2].round, k[2].time), (1, 1000));
    }

    #[test]
    fn top_level_kills_win() {
        let m = json!({ "kills": [ { "round": 2, "roundTime": 10, "killer": "k", "victim": "v" } ], "roundResults": sample()["roundResults"] });
        assert_eq!(kills_of(&m), vec![Kill { round: 2, time: 10, killer: "k".into(), victim: "v".into(), kind: "".into(), item: "".into() }]);
    }

    #[test]
    fn scoreboard_adr_hs_first_bloods_plants() {
        let sb = scoreboard(&sample());
        let a = sb.iter().find(|l| l.subject == "a").unwrap();
        assert_eq!(a.acs, 300.);
        assert_eq!(a.adr, 150.); // 300 enemy damage / 2 rounds; team damage ignored
        assert_eq!(a.hs, Some(25.)); // 1 head of 4 hits on enemies
        assert_eq!((a.first_bloods, a.plants, a.defuses), (2, 1, 0));
        assert_eq!(sb.iter().find(|l| l.subject == "x").unwrap().hs, None);
        // Grouped by team, best score first.
        assert_eq!(sb.iter().map(|l| l.subject.as_str()).collect::<Vec<_>>(), ["x", "a", "b"]);
    }

    #[test]
    fn rounds_from_my_side() {
        let r = rounds(&sample(), "a", "Red");
        assert_eq!(r.len(), 2);
        assert!(r[0].won && r[0].first_kill && !r[0].first_death);
        assert_eq!((r[0].my_kills, r[0].reason, r[0].plant_ms, r[0].site.as_str()), (1, "Elimination", Some(40000), "A"));
        assert!(!r[1].won);
        assert_eq!((r[1].my_kills, r[1].reason, r[1].plant_ms), (2, "Time ran out", None));
    }

    #[test]
    fn kill_matrix_counts_pairs() {
        let m = matrix(&kills_of(&sample()));
        assert_eq!(m.get(&("a".into(), "x".into())), Some(&3));
        assert_eq!(m.get(&("x".into(), "b".into())), Some(&1));
        assert_eq!(m.get(&("x".into(), "a".into())), None);
    }

    #[test]
    fn buy_classifier_thresholds() {
        assert_eq!(classify(0), Buy::Eco);
        assert_eq!(classify(1200), Buy::Eco); // Sheriff + light shields
        assert_eq!(classify(ECO_BELOW), Buy::Force);
        assert_eq!(classify(2600), Buy::Force); // Spectre + heavy shields
        assert_eq!(classify(FULL_FROM - 1), Buy::Force);
        assert_eq!(classify(FULL_FROM), Buy::Full);
        assert_eq!(classify(4700), Buy::Full); // Vandal + heavy + utility
    }

    #[test]
    fn team_economy_per_round() {
        let m = sample();
        let by = teams_by_player(&m);
        let r = &m["roundResults"];
        assert_eq!(team_eco(&m, &r[0], "Red", &by), TeamEco { loadout: 1600, spent: 1400, buy: Buy::Pistol });
        assert_eq!(team_eco(&m, &r[1], "Red", &by), TeamEco { loadout: 8200, spent: 6800, buy: Buy::Full });
        assert_eq!(team_eco(&m, &r[1], "Blue", &by).buy, Buy::Eco);
        assert!(is_pistol(&m, 12) && !is_pistol(&m, 13));
        assert!(is_pistol(&json!({ "matchInfo": { "queueID": "swiftplay" } }), 4));
    }

    #[test]
    fn names_stay_hidden() {
        let m = sample();
        let p = |i: usize| &m["players"][i];
        assert_eq!(shown_name(p(0), "a", "p1", true).as_deref(), Some("Ann#EU"));
        // Hidden name: never shown, even with safe mode off.
        assert_eq!(shown_name(p(1), "a", "p1", false), None);
        // Safe mode: only you and your party.
        assert_eq!(shown_name(p(2), "a", "p1", true), None);
        assert_eq!(shown_name(p(2), "a", "p1", false).as_deref(), Some("Xi#2"));
        assert!(is_incognito(&json!({ "PlayerIdentity": { "Incognito": true } })));
    }

    #[test]
    fn reasons_and_clock() {
        assert_eq!(win_reason(&json!({ "roundResultCode": "Defuse" })), "Spike defused");
        assert_eq!(win_reason(&json!({ "roundResult": "Bomb detonated" })), "Spike detonated");
        assert_eq!(win_reason(&json!({})), "Time ran out");
        assert_eq!(clock(83_400), "1:23");
    }
}
