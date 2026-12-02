//! Every page, its sidebar group, label and icon. Adding a page = one enum variant + one NAV entry + one `build` arm.
use gpui::{AnyView, App, Global, Window};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PageId {
    Dashboard, Live, History, Stats, Players,
    Friends, Activity, Party, Chat,
    Shop, Collection, Loadout, Weapons,
    Progression, Leaderboard,
    Strategies, Journal, Memos, Settings,
}

pub struct NavItem { pub id: PageId, pub label: &'static str, pub icon: &'static str }
const fn n(id: PageId, label: &'static str, icon: &'static str) -> NavItem { NavItem { id, label, icon } }

use PageId::*;
pub const NAV: &[(&str, &[NavItem])] = &[
    ("Play", &[n(Dashboard, "Dashboard", "dashboard"), n(Live, "Live match", "live"), n(History, "History", "history"), n(Stats, "Stats", "stats"), n(Players, "Players", "players")]),
    ("Social", &[n(Friends, "Friends", "friends"), n(Activity, "Friend activity", "activity"), n(Party, "Party", "party"), n(Chat, "Chat", "chat")]),
    ("Collection", &[n(Shop, "Shop", "shop"), n(Collection, "Collection", "collection"), n(Loadout, "Loadout", "loadout"), n(Weapons, "Weapons", "weapons")]),
    ("Progress", &[n(Progression, "Progression", "progression"), n(Leaderboard, "Leaderboard", "leaderboard")]),
    ("Tools", &[n(Strategies, "Strategies", "strategies"), n(Journal, "Journal", "journal"), n(Memos, "Memos", "memo"), n(Settings, "Settings", "settings")]),
];

pub fn all() -> impl Iterator<Item = &'static NavItem> { NAV.iter().flat_map(|(_, items)| items.iter()) }

impl PageId {
    pub fn item(self) -> &'static NavItem { all().find(|i| i.id == self).expect("page in NAV") }

    /// Pages that work without the Riot Client.
    pub fn offline(self) -> bool { matches!(self, Weapons | Strategies | Journal | Memos | Settings | Activity) }

    /// Creates the page's view. `arg` carries context from navigation (a player query, a conversation id, a match id…).
    pub fn build(self, arg: Option<String>, window: &mut Window, cx: &mut App) -> AnyView {
        match self {
            Dashboard => crate::dashboard::view(arg, window, cx),
            Live => crate::live::view(arg, window, cx),
            History => crate::history::view(arg, window, cx),
            Stats => crate::stats::view(arg, window, cx),
            Players => crate::player_search::view(arg, window, cx),
            Friends => crate::friends::view(arg, window, cx),
            Activity => crate::activity::view(arg, window, cx),
            Party => crate::party::view(arg, window, cx),
            Chat => crate::chat::view(arg, window, cx),
            Shop => crate::shop::view(arg, window, cx),
            Collection => crate::collection::view(arg, window, cx),
            Loadout => crate::loadouts::view(arg, window, cx),
            Weapons => crate::weapons::view(arg, window, cx),
            Progression => crate::progression::view(arg, window, cx),
            Leaderboard => crate::leaderboard::view(arg, window, cx),
            Strategies => crate::strategies::view(arg, window, cx),
            Journal => crate::journal::view(arg, window, cx),
            Memos => crate::memo::view(arg, window, cx),
            Settings => crate::settings::view(arg, window, cx),
        }
    }
}

/// A navigation request; the shell picks it up. Use `navigate`.
#[derive(Default)]
pub struct NavRequest(pub Option<(PageId, Option<String>)>);
impl Global for NavRequest {}

/// Opens `page` (rebuilt with `arg` when one is given).
pub fn navigate(cx: &mut App, page: PageId, arg: Option<String>) {
    cx.set_global(NavRequest(Some((page, arg))));
}
