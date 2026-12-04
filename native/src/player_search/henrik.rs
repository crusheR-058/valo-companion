//! Career statistics from the public HenrikDev API (api.henrikdev.xyz), with the user's own key.
//! Only the player's puuid is sent; nothing about other players is requested.
use crate::{theme::pal, ui};
use gpui::{prelude::*, *};
use gpui_component::{h_flex, v_flex};
use serde_json::Value;

const BASE: &str = "https://api.henrikdev.xyz/valorant";

#[derive(Clone, Debug, PartialEq)]
pub struct HistPoint { pub date_ms: i64, pub elo: i64, pub tier: String, pub change: i64 }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Career {
    pub matches: usize,
    pub wins: usize,
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
    pub headshots: i64,
    pub shots: i64,
    pub damage: i64,
    pub score: i64,
    pub rounds: i64,
    /// (agent name, games), most played first.
    pub agents: Vec<(String, usize)>,
}

#[derive(Clone, Debug)]
pub struct Stats { pub region: String, pub level: i64, pub card: String, pub history: Vec<HistPoint>, pub career: Career }

async fn get(key: &str, path: &str) -> Result<Value, String> {
    let r = reqwest::Client::new().get(format!("{BASE}{path}")).header("Authorization", key).header("User-Agent", "KRYPTIX")
        .send().await.map_err(|e| format!("Couldn't reach HenrikDev: {e}"))?;
    match r.status().as_u16() {
        200 => r.json().await.map_err(|e| e.to_string()),
        401 | 403 => Err("HenrikDev refused the API key. Check it in Settings.".into()),
        404 => Err("HenrikDev has no data for this player yet.".into()),
        429 => Err("HenrikDev rate limit reached. Try again in a minute.".into()),
        s => Err(format!("HenrikDev answered {s}.")),
    }
}

pub async fn fetch(key: String, puuid: String) -> Result<Stats, String> {
    if !crate::api::is_uuid(&puuid) { return Err("Invalid player id.".into()); }
    let acc = get(&key, &format!("/v1/by-puuid/account/{puuid}")).await?;
    let region = acc["data"]["region"].as_str().unwrap_or("").to_lowercase();
    if region.is_empty() || !region.chars().all(|c| c.is_ascii_alphabetic()) { return Err("HenrikDev doesn't know this player's region.".into()); }
    let (hp, mp) = (format!("/v1/by-puuid/mmr-history/{region}/{puuid}"), format!("/v1/by-puuid/lifetime/matches/{region}/{puuid}?size=50"));
    let (h, m) = tokio::join!(get(&key, &hp), get(&key, &mp));
    Ok(Stats {
        level: acc["data"]["account_level"].as_i64().unwrap_or(0),
        card: acc["data"]["card"]["wide"].as_str().unwrap_or("").to_string(),
        region,
        history: history(&h?),
        // Match stats are optional: the rank history still shows when they fail.
        career: m.map(|m| career(&m, &puuid)).unwrap_or_default(),
    })
}

/// Rank history, oldest first.
pub fn history(v: &Value) -> Vec<HistPoint> {
    let mut out: Vec<HistPoint> = v["data"].as_array().into_iter().flatten().filter_map(|e| Some(HistPoint {
        date_ms: e["date_raw"].as_i64()? * 1000,
        elo: e["elo"].as_i64()?,
        tier: e["currenttierpatched"].as_str().unwrap_or("").to_string(),
        change: e["mmr_change_to_last_game"].as_i64().unwrap_or(0),
    })).collect();
    out.sort_by_key(|p| p.date_ms);
    out
}

/// Totals over the lifetime matches HenrikDev returns.
pub fn career(v: &Value, puuid: &str) -> Career {
    let mut c = Career::default();
    let mut agents: Vec<(String, usize)> = vec![];
    for m in v["data"].as_array().into_iter().flatten() {
        let s = &m["stats"];
        if s["puuid"].as_str().is_some_and(|p| !p.eq_ignore_ascii_case(puuid)) { continue; }
        let i = |v: &Value| v.as_i64().unwrap_or(0);
        let team = s["team"].as_str().unwrap_or("").to_lowercase();
        let (red, blue) = (i(&m["teams"]["red"]), i(&m["teams"]["blue"]));
        let (mine, theirs) = if team == "red" { (red, blue) } else { (blue, red) };
        c.matches += 1;
        if mine > theirs { c.wins += 1; }
        c.rounds += red + blue;
        c.kills += i(&s["kills"]);
        c.deaths += i(&s["deaths"]);
        c.assists += i(&s["assists"]);
        c.score += i(&s["score"]);
        c.damage += i(&s["damage"]["made"]);
        let (hd, bd, lg) = (i(&s["shots"]["head"]), i(&s["shots"]["body"]), i(&s["shots"]["leg"]));
        c.headshots += hd;
        c.shots += hd + bd + lg;
        let a = s["character"]["name"].as_str().unwrap_or("").to_string();
        if !a.is_empty() {
            match agents.iter_mut().find(|(n, _)| *n == a) { Some(x) => x.1 += 1, None => agents.push((a, 1)) }
        }
    }
    agents.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    c.agents = agents;
    c
}

impl Career {
    pub fn kd(&self) -> f64 { self.kills as f64 / self.deaths.max(1) as f64 }
    pub fn hs_pct(&self) -> f64 { self.headshots as f64 * 100. / self.shots.max(1) as f64 }
    pub fn adr(&self) -> f64 { self.damage as f64 / self.rounds.max(1) as f64 }
    pub fn acs(&self) -> f64 { self.score as f64 / self.rounds.max(1) as f64 }
    pub fn win_pct(&self) -> f64 { self.wins as f64 * 100. / self.matches.max(1) as f64 }
}

/// Rank rating over time: line, dots coloured by gain/loss, faint lines every 100 (one tier).
pub fn chart(points: &[HistPoint], cx: &App) -> AnyElement {
    let p = pal(cx);
    if points.len() < 2 { return ui::muted("Not enough ranked games for a chart yet.", cx).into_any_element(); }
    let elos: Vec<i64> = points.iter().map(|x| x.elo).collect();
    let (lo, hi) = (*elos.iter().min().unwrap_or(&0), *elos.iter().max().unwrap_or(&0));
    let (lo, hi) = ((lo / 100) * 100, (hi / 100 + 1) * 100);
    let (accent, grid, win, loss) = (p.accent, p.line, p.win, p.loss);
    let pts = points.to_vec();
    v_flex().gap_1()
        .child(div().h(px(180.)).w_full().child(canvas(|_, _, _| {}, move |b, _, window, _| {
            let n = pts.len() as f32 - 1.;
            let span = (hi - lo).max(1) as f32;
            let at = |i: usize, elo: i64| point(b.origin.x + b.size.width * (i as f32 / n), b.origin.y + b.size.height * (1. - (elo - lo) as f32 / span));
            let mut g = lo;
            while g <= hi {
                let mut pb = PathBuilder::stroke(px(1.));
                pb.move_to(at(0, g));
                pb.line_to(point(b.origin.x + b.size.width, at(0, g).y));
                if let Ok(path) = pb.build() { window.paint_path(path, grid); }
                g += 100;
            }
            let mut pb = PathBuilder::stroke(px(2.));
            pb.move_to(at(0, pts[0].elo));
            for (i, x) in pts.iter().enumerate().skip(1) { pb.line_to(at(i, x.elo)); }
            if let Ok(path) = pb.build() { window.paint_path(path, accent); }
            for (i, x) in pts.iter().enumerate() {
                let c = at(i, x.elo);
                window.paint_quad(fill(Bounds::centered_at(c, size(px(6.), px(6.))), if x.change >= 0 { win } else { loss }).corner_radii(px(3.)));
            }
        }).size_full()))
        .child(h_flex().justify_between().text_xs().text_color(p.muted)
            .child(format!("{} · {}", points[0].tier, ui::ago(points[0].date_ms)))
            .child(format!("{} games", points.len()))
            .child(format!("{} · {}", points[points.len() - 1].tier, ui::ago(points[points.len() - 1].date_ms))))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Career, career, history};
    use serde_json::json;
    #[test]
    fn history_oldest_first() {
        let v = json!({ "data": [
            { "date_raw": 200, "elo": 1520, "currenttierpatched": "Diamond 3", "mmr_change_to_last_game": 18 },
            { "date_raw": 100, "elo": 1502, "currenttierpatched": "Diamond 3", "mmr_change_to_last_game": -14 },
            { "elo": 1 },
        ]});
        let h = history(&v);
        assert_eq!(h.len(), 2);
        assert_eq!((h[0].elo, h[1].elo, h[1].date_ms), (1502, 1520, 200_000));
    }
    #[test]
    fn career_totals() {
        let m = |team: &str, red: i64, blue: i64, agent: &str| json!({
            "stats": { "puuid": "P", "team": team, "kills": 20, "deaths": 10, "assists": 5, "score": 4000,
                "damage": { "made": 3000 }, "shots": { "head": 10, "body": 25, "leg": 5 }, "character": { "name": agent } },
            "teams": { "red": red, "blue": blue } });
        let v = json!({ "data": [m("Red", 13, 7, "Jett"), m("Blue", 13, 7, "Sova"), m("Red", 13, 11, "Jett")] });
        let c = career(&v, "p");
        assert_eq!((c.matches, c.wins, c.rounds), (3, 2, 64));
        assert_eq!(c.kd(), 2.);
        assert_eq!(c.hs_pct(), 25.);
        assert_eq!(c.agents[0], ("Jett".to_string(), 2));
        assert_eq!(career(&json!({}), "p"), Career::default());
    }
}
