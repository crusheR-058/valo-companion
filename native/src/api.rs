//! Every Riot call the app makes. Ported from the Tauri `valorant_*` commands; no UI code here.
//! All methods are async and run on the tokio runtime (see `rt.rs`); tokens never leave `Riot`.
use crate::riot::{Base::*, Riot};
use reqwest::Method;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub const SKIN_TYPE: &str = "e7c63390-eda7-46e0-bb7a-a6abdacd2433";
pub const VP: &str = "85ad13f7-3d1b-5128-9eb2-7cd8ee0b5741";
pub const RADIANITE: &str = "e59aa87c-4cbf-517a-5983-6e81511be9b7";
pub const KC: &str = "85ca954a-41f2-ce94-9b45-8ca3dd39a00d";
const GET: Method = Method::GET;
const MMR_TTL: Duration = Duration::from_secs(300);

pub type R = Result<Value, String>;

#[derive(Clone)]
pub struct Api(Arc<Inner>);

struct Inner {
    riot: Riot,
    /// Short-lived memory cache for data that changes slowly (ranks), keyed by request path.
    memo: Mutex<HashMap<String, (Instant, Value)>>,
}

impl gpui::Global for Api {}

impl Api {
    pub fn new() -> Self {
        Api(Arc::new(Inner { riot: Riot::new(), memo: Mutex::new(HashMap::new()) }))
    }
    fn r(&self) -> &Riot { &self.0.riot }

    /// Raw Riot call for feature modules that need an endpoint not wrapped below.
    /// `{puuid}` in `path` becomes your id. Base: Local (Riot Client), Pd, Glz, Shared.
    pub async fn call(&self, base: crate::riot::Base, method: Method, path: &str, body: Option<Value>) -> R {
        self.r().call(base, method, path, body).await
    }

    async fn mmr(&self, puuid: &str) -> R {
        let key = format!("mmr:{puuid}");
        if let Some((t, v)) = self.0.memo.lock().unwrap().get(&key) {
            if t.elapsed() < MMR_TTL { return Ok(v.clone()); }
        }
        let v = self.r().call(Pd, GET, &format!("/mmr/v1/players/{puuid}"), None).await?;
        self.0.memo.lock().unwrap().insert(key, (Instant::now(), v.clone()));
        Ok(v)
    }

    /// Riot moves local chat endpoints between versions; try the newest first.
    async fn local_first(&self, paths: &[&str]) -> R {
        let mut last = Err("no endpoint".to_string());
        for p in paths {
            last = self.r().call(Local, GET, p, None).await;
            if last.is_ok() { return last; }
        }
        last
    }

    pub async fn names(&self, puuids: Vec<String>) -> R {
        if puuids.is_empty() { return Ok(json!([])); }
        self.r().call(Pd, Method::PUT, "/name-service/v2/players", Some(json!(puuids))).await
    }

    // ---------- account / dashboard ----------
    pub async fn overview(&self) -> R {
        let a = self.r().auth().await?;
        let session = self.r().call(Local, GET, "/chat/v1/session", None).await?;
        let mmr = self.r().call(Pd, GET, "/mmr/v1/players/{puuid}", None).await?;
        Ok(json!({ "puuid": a.puuid, "region": a.region, "session": session, "mmr": mmr }))
    }

    pub async fn clear_caches(&self) { self.r().clear().await; self.0.memo.lock().unwrap().clear(); }

    /// Signs in early so the first page doesn't wait for the lockfile, token and log reads.
    pub async fn warmup(&self) -> R {
        let a = self.r().auth().await?;
        Ok(json!({ "puuid": a.puuid, "region": a.region }))
    }

    pub async fn me(&self) -> Result<String, String> { Ok(self.r().auth().await?.puuid) }

    // ---------- matches ----------
    pub async fn match_history(&self, puuid: Option<String>, start: u32, end: u32, queue: Option<String>) -> R {
        let who = puuid.unwrap_or("{puuid}".into());
        let q = queue.map(|q| format!("&queue={q}")).unwrap_or_default();
        self.r().call(Pd, GET, &format!("/match-history/v1/history/{who}?startIndex={start}&endIndex={end}{q}"), None).await
    }

    /// Finished matches never change, so details are kept on disk and served from there next time.
    pub async fn match_details(&self, match_id: String) -> R {
        if !is_uuid(&match_id) { return Err("Invalid match id.".into()); }
        let file = crate::paths::cache_dir().join("matches").join(format!("{match_id}.json"));
        if let Ok(text) = std::fs::read_to_string(&file) {
            if let Ok(v) = serde_json::from_str(&text) { return Ok(v); }
        }
        let v = self.r().call(Pd, GET, &format!("/match-details/v1/matches/{match_id}"), None).await?;
        if let Some(dir) = file.parent() { let _ = std::fs::create_dir_all(dir); }
        let _ = std::fs::write(&file, v.to_string());
        Ok(v)
    }

    /// Ranked RR changes per match, newest first.
    pub async fn competitive_updates(&self, puuid: Option<String>, start: u32, end: u32) -> R {
        let who = puuid.unwrap_or("{puuid}".into());
        self.r().call(Pd, GET, &format!("/mmr/v1/players/{who}/competitiveupdates?startIndex={start}&endIndex={end}&queue=competitive"), None).await
    }

    // ---------- players ----------
    pub async fn search_player(&self, name: String, tag: String) -> R {
        let q = format!("/player-account/aliases/v1/lookup?gameName={}&tagLine={}", urlencode(&name), urlencode(&tag));
        self.r().call(Local, GET, &q, None).await
    }

    pub async fn player_profile(&self, puuid: String) -> R {
        let mmr = self.mmr(&puuid).await?;
        let name = self.names(vec![puuid.clone()]).await?;
        Ok(json!({ "puuid": puuid, "name": name[0], "mmr": mmr }))
    }

    /// Fallback when the exact Name#TAG lookup fails: partial match over the players in your recent matches.
    // shortcut: 10 matches fetched one by one, widen it once the details are cached.
    pub async fn deep_search(&self, query: String) -> R {
        let h = self.r().call(Pd, GET, "/match-history/v1/history/{puuid}?startIndex=0&endIndex=10", None).await?;
        let mut out: Vec<Value> = vec![];
        for m in h["History"].as_array().into_iter().flatten() {
            let id = m["MatchID"].as_str().unwrap_or_default().to_string();
            let Ok(d) = self.match_details(id).await else { continue };
            for p in match_players(&d, &query) {
                if !out.iter().any(|o| o["puuid"] == p["puuid"]) { out.push(p); }
            }
        }
        Ok(json!(out))
    }

    // ---------- live match ----------
    /// `{phase: "idle"|"pregame"|"ingame", me, match, players, loadouts, names}`.
    pub async fn live_match(&self) -> R {
        let r = self.r();
        let me = r.auth().await?.puuid;
        let (phase, m, players, kind, id) = if let Ok(p) = r.call(Glz, GET, "/core-game/v1/players/{puuid}", None).await {
            let id = p["MatchID"].as_str().unwrap_or("").to_string();
            let m = r.call(Glz, GET, &format!("/core-game/v1/matches/{id}"), None).await?;
            let players = m["Players"].clone();
            ("ingame", m, players, "core-game", id)
        } else if let Ok(p) = r.call(Glz, GET, "/pregame/v1/players/{puuid}", None).await {
            let id = p["MatchID"].as_str().unwrap_or("").to_string();
            let m = r.call(Glz, GET, &format!("/pregame/v1/matches/{id}"), None).await?;
            let players = m["AllyTeam"]["Players"].clone();
            ("pregame", m, players, "pregame", id)
        } else {
            return Ok(json!({ "phase": "idle", "me": me }));
        };
        // Players with "Hide my name" on stay hidden: their names are never requested.
        let visible: Vec<String> = players.as_array().into_iter().flatten()
            .filter(|p| p["Subject"] == me.as_str() || p["PlayerIdentity"]["Incognito"] != true)
            .filter_map(|p| p["Subject"].as_str().map(String::from)).collect();
        // Equipped skins. Optional: the match view still works if Riot refuses this.
        let loadouts = r.call(Glz, GET, &format!("/{kind}/v1/matches/{id}/loadouts"), None).await.unwrap_or(Value::Null);
        Ok(json!({ "phase": phase, "me": me, "match": m, "players": players, "loadouts": loadouts, "names": self.names(visible).await? }))
    }

    pub async fn scout_player(&self, puuid: String) -> R { self.mmr(&puuid).await }

    /// Blocked players, used to flag them in the live match.
    pub async fn blocked_puuids(&self) -> R {
        let b = self.local_first(&["/chat/v6/blocked", "/chat/v5/blocked", "/chat/v4/blocked"]).await?;
        Ok(json!(b["blocked"].as_array().into_iter().flatten().map(|p| p["puuid"].clone()).collect::<Vec<_>>()))
    }

    // ---------- loadout / inventory / store ----------
    pub async fn loadout(&self) -> R {
        self.r().call(Pd, GET, "/personalization/v3/players/{puuid}/playerloadout", None).await
    }
    pub async fn apply_loadout(&self, loadout: Value) -> R {
        self.r().call(Pd, Method::PUT, "/personalization/v3/players/{puuid}/playerloadout", Some(loadout)).await
    }
    pub async fn inventory(&self, item_type: Option<String>) -> R {
        let t = item_type.unwrap_or(SKIN_TYPE.into());
        self.r().call(Pd, GET, &format!("/store/v1/entitlements/{{puuid}}/{t}"), None).await
    }
    pub async fn storefront(&self) -> R {
        self.r().call(Pd, Method::POST, "/store/v3/storefront/{puuid}", Some(json!({}))).await
    }
    pub async fn wallet(&self) -> R { self.r().call(Pd, GET, "/store/v1/wallet/{puuid}", None).await }
    /// Every store item's price; used to value the collection.
    pub async fn offers(&self) -> R { self.r().call(Pd, GET, "/store/v1/offers/", None).await }

    // ---------- social (Riot Client local API) ----------
    /// `{friends: [...], presences: [...]}`
    pub async fn friends(&self) -> R {
        let friends = self.local_first(&["/chat/v6/friends", "/chat/v4/friends"]).await?;
        let presences = self.local_first(&["/chat/v4/presences", "/chat/v6/presences"]).await?;
        Ok(json!({ "friends": friends["friends"], "presences": presences["presences"] }))
    }
    pub async fn friend_requests(&self) -> R { self.local_first(&["/chat/v6/friendrequests", "/chat/v4/friendrequests"]).await }
    /// Sending a request back to someone who requested you accepts it.
    pub async fn send_friend_request(&self, name: String, tag: String) -> R {
        self.r().call(Local, Method::POST, "/chat/v4/friendrequests", Some(json!({ "game_name": name, "game_tag": tag }))).await
    }
    pub async fn decline_friend_request(&self, puuid: String) -> R {
        self.r().call(Local, Method::DELETE, "/chat/v4/friendrequests", Some(json!({ "puuid": puuid }))).await
    }
    pub async fn chat_conversations(&self) -> R { self.r().call(Local, GET, "/chat/v6/conversations", None).await }
    pub async fn chat_history(&self, cid: String) -> R {
        self.r().call(Local, GET, &format!("/chat/v6/messages?cid={}", urlencode(&cid)), None).await
    }
    pub async fn send_message(&self, cid: String, message: String, msg_type: Option<String>) -> R {
        let body = json!({ "cid": cid, "message": message, "type": msg_type.unwrap_or("chat".into()) });
        self.r().call(Local, Method::POST, "/chat/v6/messages", Some(body)).await
    }

    // ---------- party ----------
    pub async fn party(&self) -> R {
        let p = self.r().call(Glz, GET, "/parties/v1/players/{puuid}", None).await?;
        self.r().call(Glz, GET, &format!("/parties/v1/parties/{}", p["CurrentPartyID"].as_str().unwrap_or("")), None).await
    }
    pub async fn invite_to_party(&self, party_id: String, name: String, tag: String) -> R {
        let path = format!("/parties/v1/parties/{party_id}/invites/name/{}/tag/{}", urlencode(&name), urlencode(&tag));
        self.r().call(Glz, Method::POST, &path, None).await
    }
    /// Removing a player from your party (only works when you own it).
    pub async fn party_kick(&self, puuid: String) -> R {
        if !is_uuid(&puuid) { return Err("Invalid player id.".into()); }
        self.r().call(Glz, Method::DELETE, &format!("/parties/v1/players/{puuid}"), None).await
    }
    pub async fn party_request_join(&self, party_id: String) -> R {
        self.r().call(Glz, Method::POST, &format!("/parties/v1/parties/{party_id}/request"), None).await
    }

    // ---------- progression / content / leaderboard ----------
    pub async fn contracts(&self) -> R { self.r().call(Pd, GET, "/contracts/v1/contracts/{puuid}", None).await }
    pub async fn daily_ticket(&self) -> R { self.r().call(Pd, GET, "/daily-ticket/v1/{puuid}", None).await }
    pub async fn account_xp(&self) -> R { self.r().call(Pd, GET, "/account-xp/v1/players/{puuid}", None).await }
    pub async fn item_upgrades(&self) -> R { self.r().call(Pd, GET, "/contract-definitions/v3/item-upgrades", None).await }
    pub async fn content(&self) -> R { self.r().call(Shared, GET, "/content-service/v3/content", None).await }
    pub async fn leaderboard(&self, season_id: String, start: u32, size: u32) -> R {
        let region = self.r().auth().await?.region;
        self.r().call(Pd, GET, &format!("/mmr/v1/leaderboards/affinity/{region}/queue/competitive/season/{season_id}?startIndex={start}&size={size}"), None).await
    }
}

/// Match ids are UUIDs; anything else must never reach the file system.
pub fn is_uuid(id: &str) -> bool {
    id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

fn match_players(details: &Value, query: &str) -> Vec<Value> {
    let q = query.trim().to_lowercase();
    details["players"].as_array().into_iter().flatten()
        .filter(|p| format!("{}#{}", p["gameName"].as_str().unwrap_or(""), p["tagLine"].as_str().unwrap_or("")).to_lowercase().contains(&q))
        .map(|p| json!({ "puuid": p["subject"], "gameName": p["gameName"], "tagLine": p["tagLine"] }))
        .collect()
}

pub fn urlencode(s: &str) -> String {
    s.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect()
}

/// Riot presence `private` is base64 JSON; field names moved between patches.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Presence { pub loop_state: String, pub party_id: String, pub queue: String, pub map: String }

pub fn decode_presence(p: &Value) -> Presence {
    use base64::Engine;
    let Some(raw) = p["private"].as_str() else { return Presence::default() };
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(raw) else { return Presence::default() };
    let Ok(j) = serde_json::from_slice::<Value>(&bytes) else { return Presence::default() };
    let s = |a: &Value, b: &Value| a.as_str().or(b.as_str()).unwrap_or("").to_string();
    Presence {
        loop_state: s(&j["sessionLoopState"], &j["matchPresenceData"]["sessionLoopState"]),
        party_id: s(&j["partyId"], &j["partyPresenceData"]["partyId"]),
        queue: s(&j["queueId"], &j["queueId"]),
        map: s(&j["matchMap"], &j["matchPresenceData"]["matchMap"]),
    }
}

/// Current tier, RR and best tier ever reached, from an `/mmr/v1/players/{id}` response.
pub fn rank_of(mmr: &Value) -> (i64, i64, i64) {
    let u = &mmr["LatestCompetitiveUpdate"];
    let peak = mmr["QueueSkills"]["competitive"]["SeasonalInfoBySeasonID"].as_object().into_iter().flatten()
        .flat_map(|(_, s)| s["WinsByTier"].as_object().into_iter().flatten().filter_map(|(k, _)| k.parse::<i64>().ok()))
        .max().unwrap_or(0);
    (u["TierAfterUpdate"].as_i64().unwrap_or(0), u["RankedRatingAfterUpdate"].as_i64().unwrap_or(0), peak)
}

pub fn cache_path(name: &str) -> PathBuf { crate::paths::cache_dir().join(name) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn urlencode_riot_id() { assert_eq!(urlencode("Ab c#1"), "Ab%20c%231"); }

    #[test]
    fn match_ids_must_be_uuids() {
        assert!(is_uuid("7f3a9c2e-1b4d-4e8f-9a6b-2c5d8e1f3a7b"));
        assert!(!is_uuid("../../../../Windows/system32/x"));
        assert!(!is_uuid("7f3a9c2e-1b4d-4e8f-9a6b-2c5d8e1f3a7"));
    }

    #[test]
    fn deep_search_matches_partial_riot_id() {
        let d = json!({ "players": [
            { "subject": "a", "gameName": "TenZ", "tagLine": "0505" },
            { "subject": "b", "gameName": "Other", "tagLine": "EU1" },
        ]});
        let hits = match_players(&d, " tenz#05");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["puuid"], "a");
        assert!(match_players(&d, "nobody").is_empty());
    }

    #[test]
    fn presence_decodes_both_layouts() {
        use base64::Engine;
        let enc = |v: Value| json!({ "private": base64::engine::general_purpose::STANDARD.encode(v.to_string()) });
        assert_eq!(decode_presence(&enc(json!({ "sessionLoopState": "INGAME", "matchMap": "/Game/Maps/Ascent/Ascent" }))).loop_state, "INGAME");
        assert_eq!(decode_presence(&enc(json!({ "matchPresenceData": { "sessionLoopState": "PREGAME" } }))).loop_state, "PREGAME");
        assert_eq!(decode_presence(&json!({ "private": "%%%" })), Presence::default());
    }

    #[test]
    fn rank_reads_peak() {
        let m = json!({ "LatestCompetitiveUpdate": { "TierAfterUpdate": 18, "RankedRatingAfterUpdate": 40 },
            "QueueSkills": { "competitive": { "SeasonalInfoBySeasonID": { "a": { "WinsByTier": { "12": 1, "21": 2 } } } } } });
        assert_eq!(rank_of(&m), (18, 40, 21));
    }
}
