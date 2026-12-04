# KRYPTIX

A VALORANT companion app for Windows. It is a native Rust app built with [GPUI](https://www.gpui.rs/) and
[gpui-component](https://github.com/longbridge/gpui-component), in `native/`. All Riot tokens stay on your machine.
It is a clean reimplementation: no Xuhana code, images, icons or text are used.

The old Tauri + React version still lives in `src/` and `src-tauri/` until the native app has been tried with a live
account; see [Old Tauri app](#old-tauri-app).

## Run
The Riot Client must be running and signed in. VALORANT must have been launched at least once, because the region is
read from its log. Without a signed-in client, only Weapons, Strategies, Journal, Memos, Settings and Activity work.

```
cd native
cargo run                  # development build
cargo build --release      # native/target/release/kryptix.exe (slow the first time: LTO)
cargo test
```
**Installer:** after the release build, run NSIS 3 (`makensis native\installer\kryptix.nsi`; Tauri ships one in
`%LOCALAPPDATA%\tauri\NSIS`). It writes `native\target\release\KRYPTIX-Setup-<version>.exe`: a per-user install (no
admin) into `%LOCALAPPDATA%\Programs\KRYPTIX` with Start menu and desktop shortcuts and an uninstaller that keeps your
settings. Pass `/DVERSION=x.y.z` to change the version.

`native/rust-toolchain.toml` pins Rust 1.100.1 (gpui-component needs it); rustup installs it on first build.

Keys: **Ctrl+K** search pages, **Ctrl+1…9** jump to a page, overlay hotkey (default **Alt+F**, change it in Settings
if another app holds it).

## Features
| Page | What it does |
|---|---|
| Dashboard | Rank dial, peak, today's ranked session (games, RR, streak), wallet, form over the last 10 games |
| Live | Agent select and in-game lobby: rank, peak, level, win rate, form, Vandal/Phantom skin, card, party markers, phase timer, a player's career drawer, "played with you ×N" |
| History | Match list with queue filter; per match: Scoreboard, Rounds, Fights (kill matrix, duels), Timeline (kills, plant, defuse per round), Economy (eco / force / full buy per round) |
| Stats | Rank history chart; win %, K/D, ACS per agent and map; kills per weapon |
| Journal | Match journal: notes, tags, mood, optional local video; opens prefilled from a match |
| Players | Search by Name#TAG, profile, recent matches, memo; HenrikDev career stats when a key is set |
| Friends | Grouped by status, requests, join / invite, **match reminders** (notify when a watched friend finishes a match, returns to menus or comes online; each watch lasts 6 h) |
| Activity | Friend list timeline: added, removed, renamed |
| Party / Chat | Members, invite, kick, leave; conversations and messages, notification for new DMs |
| Shop | Daily offers, featured bundles with skin preview videos, Night Market (click to reveal), wishlist alerts |
| Collection / Loadout | Owned items, wishlist; current loadout, presets, randomiser |
| Weapons | Stats and damage by range, skins with levels and chromas, upgrade costs, equip skin / chroma / buddy |
| Progression | Account level, daily ticket, missions, battle pass and agent contracts |
| Leaderboard | Per act, paged, name search (your server group only) |
| Strategies | Strategy board per map: pen, line, arrow, eraser, notes, agent and utility markers, range circles, steps with playback, library, JSON import / export |
| Memos | Notes per player |
| Settings | Theme, overlay, hotkey, Discord, start with Windows, safe mode, notifications, Henrik key, cache, update check |

The **overlay** is a small always-on-top window with your rank, today's session and the live match. It shows over
VALORANT in borderless or windowed mode only (not exclusive fullscreen), and it is not click-through.

## How it works
- `native/src/riot.rs`: reads `%LOCALAPPDATA%\Riot Games\Riot Client\Config\lockfile`, gets tokens from the Riot
  Client's local `/entitlements/v1/token`, reads region and shard from `ShooterGame.log` and the client version from
  valorant-api.com, then calls `pd`, `glz` and `shared`. On an expired token it signs in again once.
- `native/src/api.rs`: one method per Riot endpoint (`Api::call` for the rest). Finished match details are cached on
  disk and never fetched twice; ranks are kept in memory for 5 minutes.
- `native/src/content.rs`, `asset_cache.rs`: names and images from valorant-api.com, cached on disk.
- `native/src/background.rs`, `jobs.rs`: app-wide polls (overview, friends) that feed reminders, activity and Discord.
- One folder per page (`dashboard/`, `live/`, `history/`, `friends/`, `shop/`, `strategies/`, …), each with
  `view()` and `init()`; `shell/` is the window chrome (rail, palette, sign-in gate).

**Your data:** settings and notes in `%APPDATA%\KRYPTIX` (`settings.json`, `notes.json`, `journal.json`,
`strategies.json`, `friend-reminders.json`, `friend-activity/`, `live_recent.json`); caches in
`%LOCALAPPDATA%\KRYPTIX\cache`. Nothing is sent anywhere except Riot, valorant-api.com, and HenrikDev when you add a
key.

## Setup
- **Discord status:** create an application at https://discord.com/developers/applications and paste its Application
  ID in Settings → Discord.
- **HenrikDev stats:** get a key at https://docs.henrikdev.xyz and paste it in Settings.
- **Updates:** Settings checks `releases/latest/download/latest.json` on GitHub and opens the releases page when a
  newer version exists. It does not install updates itself. GitHub only serves that file anonymously from a
  **public** repository.

## Deliberately not copied from Xuhana
- **Phoning home:** Xuhana's server calls (device check, presence badges, ban kill switch, collection and loadout
  sharing) send your ID and every lobby player's ID to the developer. KRYPTIX has no server.
- **Hidden players:** a player with "hide my name" on is never unmasked. Their name is never fetched or stored; the
  agent name is shown instead, and their full scoreboard is not opened. Safe mode (on by default) also skips looking
  up opponents.

## Old Tauri app
`src/` (React UI) and `src-tauri/` (Rust backend) are the previous version: `npm install && npm run tauri dev`.
Its release workflow (`.github/workflows/release.yml`) still builds that version and needs the
`TAURI_SIGNING_PRIVATE_KEY` secret. It will be removed once the native app is confirmed working.

## Risk
This app uses Riot's undocumented client APIs, as all tools of this kind do. That is against Riot's Terms of Service
and can change with any patch. Writing your loadout or sending messages acts on the real account.
