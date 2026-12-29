//! The games that have community add-ons here, where each one's are, and how the key of
//! such an add-on is written.

use crate::model::{AddsTo, AppId, SourceKind};

/// Where a game's add-ons are published.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    /// Projects on GitHub, each with its own releases.
    GitHub,
    /// Thunderstore, with one community for each game.
    Thunderstore {
        /// The package there that is the mod loader itself, made up for this game: whose
        /// it is, and its name.
        loader: (&'static str, &'static str),
    },
    /// The Balatro Mod Index, as it comes with Crumpet Fetch (see `source::addons::balatro`).
    BalatroIndex,
    /// ModLinks, Hollow Knight's list (see `source::addons::hollow_knight`).
    ModLinks,
    /// CKAN, Kerbal Space Program's (see `source::addons::kerbal`).
    Ckan,
    /// ContentDB, Luanti's (see `source::addons::luanti`).
    ContentDb,
}

impl Site {
    /// What it is called in an add-on's key.
    fn word(self) -> &'static str {
        match self {
            Site::GitHub => GITHUB,
            Site::Thunderstore { .. } => THUNDERSTORE,
            Site::BalatroIndex => "balatro-mod-index", // (not shown)
            Site::ModLinks => "modlinks",              // (not shown)
            Site::Ckan => "ckan",                      // (not shown)
            Site::ContentDb => "contentdb",            // (not shown)
        }
    }

    /// Is all of it one list that is had whole, and looked through here?
    pub(crate) fn is_one_list(self) -> bool {
        !matches!(self, Site::GitHub | Site::Thunderstore { .. })
    }
}

/// A game that has community add-ons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Game {
    source: SourceKind,
    key: &'static str,
    pub name: &'static str,
    /// What it is called in its add-ons' keys. At Thunderstore, its community's name.
    pub word: &'static str,
    /// What people type for it, where that is not only its name.
    pub short: &'static [&'static str],
    /// Its name is an everyday word: "peak design" does not ask for the game.
    pub everyday: bool,
    pub site: Site,
    /// Its ids in other stores, for one that is the same program from each and keeps its
    /// add-ons in the same place.
    also: &'static [(SourceKind, &'static str)],
}

const fn at_steam(
    number: &'static str,
    name: &'static str,
    word: &'static str,
    loader: (&'static str, &'static str),
) -> Game {
    let site = Site::Thunderstore { loader };
    Game { source: SourceKind::Steam, key: number, name, word, short: &[], everyday: false, site, also: &[] }
}

/// A game at Steam whose add-ons are all on one list.
const fn on_a_list(number: &'static str, name: &'static str, word: &'static str, site: Site) -> Game {
    Game { source: SourceKind::Steam, key: number, name, word, short: &[], everyday: false, site, also: &[] }
}

const fn called(game: Game, short: &'static [&'static str]) -> Game {
    Game { short, ..game }
}

const fn everyday(game: Game) -> Game {
    Game { everyday: true, ..game }
}

/// The mod loader as several communities share it.
const SHARED: (&str, &str) = ("BepInEx", "BepInExPack"); // (not shown)

/// [Seen on 2026-12-29: each community in Thunderstore's own list, its number at Steam in
/// Thunderstore's list of games and at Steam's store under this name, and its loader among
/// what the community's packages say they need. Left out: games whose add-ons are put in
/// another way than by BepInEx, and Subnautica, where most still are.]
pub const GAMES: &[Game] = &[
    // (not shown)
    Game {
        source: SourceKind::Launchers,
        key: "battle-net/world-of-warcraft",
        name: "World of Warcraft", // (not shown)
        word: "world-of-warcraft",
        short: &["wow", "warcraft"],
        everyday: false,
        site: Site::GitHub,
        also: &[],
    },
    at_steam("892970", "Valheim", "valheim", ("denikson", "BepInExPack_Valheim")),
    at_steam("1966720", "Lethal Company", "lethal-company", SHARED), // (not shown)
    called(at_steam("632360", "Risk of Rain 2", "riskofrain2", ("bbepis", "BepInExPack")), &["ror2"]), // (not shown)
    everyday(at_steam("3241660", "R.E.P.O.", "repo", SHARED)),
    at_steam("2881650", "Content Warning", "content-warning", SHARED), // (not shown)
    everyday(at_steam("3527290", "PEAK", "peak", ("BepInEx", "BepInExPack_PEAK"))),
    at_steam("1229490", "ULTRAKILL", "ultrakill", SHARED),
    at_steam("493520", "GTFO", "gtfo", ("BepInEx", "BepInExPack_GTFO")),
    everyday(at_steam("1557740", "ROUNDS", "rounds", ("BepInEx", "BepInExPack_ROUNDS"))),
    at_steam("1366540", "Dyson Sphere Program", "dyson-sphere-program", ("xiaoye97", "BepInEx")), // (not shown)
    at_steam("1092790", "Inscryption", "inscryption", ("BepInEx", "BepInExPack_Inscryption")),
    at_steam("1353230", "Bomb Rush Cyberfunk", "bomb-rush-cyberfunk", SHARED), // (not shown)
    called(
        at_steam(
            "1030300",
            "Hollow Knight: Silksong", // (not shown)
            "hollow-knight-silksong",
            ("silksong_modding", "BepInExPack_Silksong"),
        ),
        &["silksong"],
    ),
    at_steam("1385380", "Across the Obelisk", "across-the-obelisk", ("BepInEx", "BepInExPack_AcrossTheObelisk")), // (not shown)
    on_a_list("2379780", "Balatro", "balatro", Site::BalatroIndex),
    // (After Silksong, whose name begins as this one's does.)
    on_a_list("367520", "Hollow Knight", "hollow-knight", Site::ModLinks), // (not shown)
    called(on_a_list("220200", "Kerbal Space Program", "kerbal-space-program", Site::Ckan), &["ksp", "kerbal"]), // (not shown)
    // [Its names in the distributions as Repology has them, in `linuxphoneapps.json`.]
    Game {
        source: SourceKind::Flathub,
        key: "org.luanti.luanti",
        name: "Luanti",
        word: "luanti",
        short: &["minetest"],
        everyday: false,
        site: Site::ContentDb,
        also: &[
            (SourceKind::Flathub, "net.minetest.Minetest"),
            (SourceKind::GitHub, "luanti-org/luanti"),
            (SourceKind::Apk, "luanti"),
            (SourceKind::Apt, "luanti"),
            (SourceKind::Pacman, "luanti"),
            (SourceKind::Zypper, "luanti"),
            (SourceKind::Dnf, "minetest"),
        ],
    },
];

impl Game {
    pub fn id(&self) -> AppId {
        AppId::new(self.source, self.key)
    }

    /// Its number at Steam, for one that is had there.
    pub fn steam(&self) -> Option<u64> {
        (self.source == SourceKind::Steam).then(|| self.key.parse().ok()).flatten()
    }

    pub fn adds_to(&self) -> AddsTo {
        AddsTo { id: self.id(), name: self.name.to_string() }
    }
}

/// The game of this id, if it has community add-ons here. (Not the same game from another
/// store, where that is another copy: an add-on is put into the one that Steam or Battle.net
/// keeps.)
pub fn game(id: &AppId) -> Option<&'static Game> {
    let is = |(source, key): &(SourceKind, &str)| *source == id.source && *key == id.key;
    GAMES.iter().find(|game| is(&(game.source, game.key)) || game.also.iter().any(is))
}

/// The game whose add-ons are the one list at `site`.
pub(crate) fn with(site: Site) -> &'static Game {
    GAMES.iter().find(|game| game.site == site).unwrap_or(&GAMES[0])
}

/// An add-on's key, taken apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key<'a> {
    /// `github/<game>/<owner>/<repository>`
    GitHub { game: &'a str, project: &'a str },
    /// `thunderstore/<community>/<whose>/<name>`
    Thunderstore { game: &'a str, namespace: &'a str, name: &'a str },
    /// `<site>/<game>/<whose>/<name>`, on a site that is one list.
    Listed { site: Site, game: &'a str, whose: &'a str, name: &'a str },
}

const GITHUB: &str = "github"; // (not shown)
const THUNDERSTORE: &str = "thunderstore"; // (not shown)

impl<'a> Key<'a> {
    /// `None` for anything that is not written just so. Its parts end up in addresses.
    pub fn read(key: &'a str) -> Option<Key<'a>> {
        let parts: Vec<&str> = key.split('/').collect();
        let [site, game, whose, name] = parts[..] else { return None };
        let game_ok = game.len() <= 60
            && !game.is_empty()
            && game.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        let part_ok = |part: &str| {
            (1..=128).contains(&part.len())
                && !part.starts_with(['.', '-'])
                && !part.contains("..")
                && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        };
        if !game_ok || !part_ok(whose) || !part_ok(name) {
            return None;
        }
        match site {
            GITHUB => Some(Key::GitHub { game, project: &key[key.len() - whose.len() - name.len() - 1..] }),
            THUNDERSTORE => Some(Key::Thunderstore { game, namespace: whose, name }),
            _ => {
                let site = GAMES.iter().map(|game| game.site).find(|one| one.is_one_list() && one.word() == site)?;
                Some(Key::Listed { site, game, whose, name })
            }
        }
    }

    /// Which game it is for, where that is one with add-ons on this site.
    pub fn game(&self) -> Option<&'static Game> {
        let (word, site) = match self {
            Key::GitHub { game, .. } => (game, GITHUB),
            Key::Thunderstore { game, .. } => (game, THUNDERSTORE),
            Key::Listed { site, game, .. } => (game, site.word()),
        };
        GAMES.iter().find(|game| game.word == *word && game.site.word() == site)
    }
}

/// The id of the add-on for World of Warcraft that this project on GitHub is.
pub fn on_github(game: &Game, project: &str) -> AppId {
    AppId::new(SourceKind::AddOns, format!("{GITHUB}/{}/{project}", game.word))
}

/// The id of this package in a game's community at Thunderstore.
pub fn at_thunderstore(game: &Game, namespace: &str, name: &str) -> AppId {
    AppId::new(SourceKind::AddOns, format!("{THUNDERSTORE}/{}/{namespace}/{name}", game.word))
}

/// The id of an add-on on a game's one list.
pub fn on_the_list(game: &Game, whose: &str, name: &str) -> AppId {
    AppId::new(SourceKind::AddOns, format!("{}/{}/{whose}/{name}", game.site.word(), game.word))
}

/// The add-on's page at its site. `None` for a key that is not one.
pub fn page(key: &str) -> Option<String> {
    Some(match Key::read(key)? {
        Key::GitHub { project, .. } => format!("https://github.com/{project}"),
        Key::Thunderstore { game, namespace, name } => {
            format!("https://thunderstore.io/c/{game}/p/{namespace}/{name}/")
        }
        // (Its source knows the page of each.)
        Key::Listed { .. } => return None,
    })
}

/// The add-on whose page at Thunderstore this is, from the address without `https://`.
pub fn from_page(address: &str) -> Option<AppId> {
    let path = address.strip_prefix("thunderstore.io/c/")?.split(['?', '#']).next()?;
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let [community, "p", namespace, name, ..] = parts[..] else { return None };
    let key = format!("{THUNDERSTORE}/{community}/{namespace}/{name}");
    Key::read(&key)?.game()?;
    Some(AppId::new(SourceKind::AddOns, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_read_only_where_it_is_written_just_so() {
        let github = Key::read("github/world-of-warcraft/BigWigsMods/BigWigs");
        assert_eq!(github, Some(Key::GitHub { game: "world-of-warcraft", project: "BigWigsMods/BigWigs" }));
        let valheim = Key::read("thunderstore/valheim/denikson/BepInExPack_Valheim").unwrap();
        assert_eq!(valheim.game().map(|game| game.id().to_string()).as_deref(), Some("steam:892970"));
        assert!(crate::model::valid_key(SourceKind::AddOns, "github/world-of-warcraft/a/b"));
        for wrong in [
            "github/world-of-warcraft/BigWigsMods",
            "github/world-of-warcraft/a/b/c",
            "github/world-of-warcraft/a/..",
            "github/../a/b",
            "github/World/a/b",
            "github/world-of-warcraft/a/b?per_page=9",
            "github/world-of-warcraft/a/b#c",
            "github/world-of-warcraft//b",
            "thunderstore/valheim/a/b..c",
            "thunderstore/valheim/a/-b",
            "elsewhere/valheim/a/b",
        ] {
            assert_eq!(Key::read(wrong), None, "{wrong}");
            assert!(!crate::model::valid_key(SourceKind::AddOns, wrong), "{wrong}");
        }
        // Well written, and of no game that is known: no add-on of World of Warcraft is at
        // Thunderstore, and none of Valheim's on GitHub.
        for unknown in ["thunderstore/world-of-warcraft/a/b", "github/valheim/a/b", "thunderstore/some-other-game/a/b"]
        {
            assert_eq!(Key::read(unknown).unwrap().game(), None, "{unknown}");
        }
    }

    #[test]
    fn every_game_is_one_that_can_be_opened_and_is_there_once() {
        for (at, game) in GAMES.iter().enumerate() {
            assert!(crate::model::valid_key(game.source, game.key), "{}", game.name);
            assert_eq!(super::game(&game.id()), Some(game));
            for (source, key) in game.also {
                assert!(crate::model::valid_key(*source, key), "{key}");
                assert_eq!(super::game(&AppId::new(*source, *key)), Some(game));
            }
            assert!(GAMES[..at].iter().all(|other| other.word != game.word && other.id() != game.id()));
            if let Site::Thunderstore { loader } = game.site {
                let id = at_thunderstore(game, loader.0, loader.1);
                assert_eq!(Key::read(&id.key).and_then(|key| key.game()), Some(game));
            }
        }
        // The launchers' list has World of Warcraft by the key that is written here.
        let listed = crate::launchers::bundled();
        assert!(listed
            .iter()
            .any(|one| one.games.iter().any(|game| format!("{}/{}", one.id, game.id) == GAMES[0].key)));
    }

    #[test]
    fn a_pasted_page_leads_to_the_add_on() {
        let page = page("thunderstore/valheim/RandyKnapp/EpicLoot").unwrap();
        let id = AppId::from_user_input(&page).unwrap();
        assert_eq!(id.to_string(), "addon:thunderstore/valheim/RandyKnapp/EpicLoot");
        assert_eq!(AppId::parse(&id.to_string()), Some(id));
        assert_eq!(AppId::from_user_input("https://thunderstore.io/c/unknown-game/p/a/b/"), None);
    }
}
