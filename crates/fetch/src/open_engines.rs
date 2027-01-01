//! Free programs that play a game the person owns, in place of the program it came with:
//! OpenMW for Morrowind, ScummVM for LucasArts' adventures.
//!
//! Each needs the game's own files, from the person's own copy, and says so. A game is
//! known by its number at Steam or GOG, never by its name. The list is short and kept by
//! hand (`data/open-engines.json`); a program whose licence keeps others from handing it
//! on has a page to open and nothing to install.

use crate::model::{AppId, SourceKind};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const LIST: &str = include_str!("../data/open-engines.json");

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Listed {
    id: String,
    name: String,
    licence: String,
    page: String,
    /// By the system's name, as Rust writes it.
    #[serde(default)]
    apps: BTreeMap<String, String>,
    games: Vec<Game>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Game {
    name: String,
    #[serde(default)]
    steam: Vec<String>,
    #[serde(default)]
    gog: Vec<String>,
}

/// A program that plays a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Engine {
    /// A word of its own: `openmw`.
    pub id: String,
    pub name: String,
    /// As SPDX writes it, where it has a name for it; without "or later" where its makers do
    /// not say.
    pub licence: String,
    /// Its own page.
    pub page: String,
    /// What to install for it on this device. `None` where there is only the page to open.
    pub app: Option<AppId>,
    /// The game, as the list calls it.
    pub game: String,
}

impl Engine {
    /// What it needs, in words.
    pub fn needs(&self) -> String {
        format!("It needs the game files of your own copy of {}.", self.game)
    }
}

fn list() -> &'static [Listed] {
    static READ: OnceLock<Vec<Listed>> = OnceLock::new();
    READ.get_or_init(|| serde_json::from_str(LIST).unwrap_or_default())
}

/// The programs that play this game of Steam's or GOG's; none for most.
pub fn of(game: &AppId) -> Vec<Engine> {
    of_on(std::env::consts::OS, game)
}

fn of_on(system: &str, game: &AppId) -> Vec<Engine> {
    let is = |one: &&Game| match game.source {
        SourceKind::Steam => one.steam.contains(&game.key),
        SourceKind::Gog => one.gog.contains(&game.key),
        _ => false,
    };
    let one = |listed: &Listed| {
        let game = listed.games.iter().find(is)?;
        Some(Engine {
            id: listed.id.clone(),
            name: listed.name.clone(),
            licence: listed.licence.clone(),
            page: listed.page.clone(),
            app: listed.apps.get(system).and_then(|id| AppId::parse(id)),
            game: game.name.clone(),
        })
    };
    list().iter().filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_known_by_its_number_at_its_store() {
        let on = |system: &str, source, key: &str| of_on(system, &AppId::new(source, key));
        let morrowind = &on("linux", SourceKind::Steam, "22320")[0];
        assert_eq!(
            (morrowind.id.as_str(), morrowind.app.clone().unwrap().to_string().as_str()),
            ("openmw", "flathub:org.openmw.OpenMW")
        );
        assert!(morrowind.needs().contains("your own copy of The Elder Scrolls III: Morrowind"));
        // Two for one game; and GOG's number is not Steam's.
        assert_eq!(on("linux", SourceKind::Gog, "1207658835").len(), 2);
        assert!(on("linux", SourceKind::Steam, "1207658835").is_empty());
        assert!(on("linux", SourceKind::Flathub, "22320").is_empty());
        // Its licence keeps DevilutionX from being handed on: a page, and nothing to install.
        assert!(on("linux", SourceKind::Gog, "1412601690").iter().all(|engine| engine.app.is_none()));
        assert_eq!(on("android", SourceKind::Steam, "22320")[0].app, None);
    }

    #[test]
    fn the_list_holds_together() {
        assert!(list().len() > 10, "it could not be read");
        let mut ids = std::collections::HashSet::new();
        for one in list() {
            assert!(ids.insert(&one.id), "{}", one.id);
            assert!(one.page.starts_with("https://") && !one.licence.is_empty() && !one.games.is_empty());
            assert!(!one.apps.is_empty() || one.id == "devilutionx", "{}", one.id);
            for (system, app) in &one.apps {
                assert!(["linux", "windows", "macos"].contains(&system.as_str()));
                assert!(AppId::parse(app).is_some(), "{app}");
            }
            for (key, source) in one.games.iter().flat_map(|game| {
                let steam = game.steam.iter().map(|key| (key, SourceKind::Steam));
                steam.chain(game.gog.iter().map(|key| (key, SourceKind::Gog)))
            }) {
                assert!(AppId::parse(&AppId::new(source, key.as_str()).to_string()).is_some(), "{key}");
            }
            assert!(one.games.iter().all(|game| !game.steam.is_empty() || !game.gog.is_empty()));
        }
    }
}
