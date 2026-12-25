//! Game makers' own launchers (Battle.net, Ubisoft Connect, the EA app, Rockstar's), and
//! the games played through each.
//!
//! None of these makers publishes a list of its games for others to read, and their terms
//! forbid copying their stores. So the list is kept by hand, in the same repository as the
//! run recipes, one file for each launcher: a game's name, its kind, the number the
//! launcher knows it by and Steam's number where it is sold there too. It comes with
//! Crumpet Market (`data/launchers.json`) and is fetched again as the recipes are, so that
//! a game is added without a new release.
//!
//! The list says what, never how, as a run recipe does: what a launcher is started with,
//! where it is on the disk and where it is to be had are written here, and a list can only
//! name a launcher that is known here ([`PROGRAMS`]). What it gives a game to be started
//! by is checked to be a plain word.

use crate::model::{AppId, SourceKind};
use crate::platform::{Os, Platform};
use crate::published;
use serde::{Deserialize, Serialize};

/// Where the list is published.
pub const SHARED: &str =
    "https://raw.githubusercontent.com/OnCrumpet/Crumpet-Fetch-Run-Recipes/published/launchers.json";

/// The form one launcher's entry is written in. A newer one is left out.
pub const FORMAT: u32 = 1;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Launcher {
    #[serde(default)]
    pub format: u32,
    /// The versions of Crumpet Fetch this entry is for (see `docs/VERSIONING.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetch: Option<String>,
    /// One of [`PROGRAMS`]' ids.
    pub id: String,
    /// What people call it: "Battle.net".
    pub name: String,
    /// Whose games they are.
    pub maker: String,
    pub games: Vec<Game>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Game {
    /// Lower-case letters, digits and hyphens: `diablo-iv`.
    pub id: String,
    pub name: String,
    /// A key of `categories::GAME_KINDS`.
    #[serde(default)]
    pub kind: String,
    /// What the launcher knows it by (`WTCG`, `5266`). Empty where that is not known: the
    /// launcher is then only opened, and the game chosen there.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    /// Its number at Steam, where it is sold there as well: its pictures come from there.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub steam: String,
    /// There is a version for the Mac. (Every one has a version for Windows.)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mac: bool,
    /// It costs nothing to play.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub free: bool,
}

/// How a launcher is asked for one of its games.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// Told in words as it starts: `--exec=launch WTCG`, with the game's code at the end.
    Word(&'static str),
    /// Handed an address of its own kind: `uplay://launch/5266`.
    Address(&'static str),
    /// No way to ask for one game is known.
    Not,
}

/// One launcher: where it is to be had, where it is once installed, how it is asked.
#[derive(Debug, Clone, Copy)]
pub struct Program {
    pub id: &'static str,
    /// winget's package, which Linux too installs it from, through Proton.
    pub winget: &'static str,
    /// Homebrew's cask, where there is a version for the Mac.
    pub cask: Option<&'static str>,
    /// The program, inside `Program Files (x86)` or `Program Files`, the likelier first: this says whether it is here.
    pub paths: &'static [&'static str],
    pub mac_app: &'static str,
    pub asked: Asked,
}

/// The launchers known here.
///
/// How each is asked is as Lutris (GPL-3.0) asks them, read in its source on 2026-12-24;
/// none of its code is here. [See `install::launcher` for
/// what was tried with the real ones.]
pub const PROGRAMS: [Program; 4] = [
    Program {
        id: "battle-net",
        winget: "Blizzard.BattleNet",
        cask: Some("battle-net"),
        paths: &["Battle.net/Battle.net.exe"], // (not shown)
        mac_app: "/Applications/Battle.net.app",
        asked: Asked::Word("--exec=launch "), // (not shown)
    },
    Program {
        id: "ubisoft-connect",
        winget: "Ubisoft.Connect",
        cask: None,
        paths: &["Ubisoft/Ubisoft Game Launcher/UbisoftConnect.exe"], // (not shown)
        mac_app: "",
        asked: Asked::Address("uplay://launch/"),
    },
    Program {
        id: "ea-app",
        winget: "ElectronicArts.EADesktop",
        cask: Some("ea"),
        // (Windows sees the newest version by a link beside them, which Linux cannot read.)
        paths: &[
            "Electronic Arts/EA Desktop/EA Desktop/EALauncher.exe", // (not shown)
            "Electronic Arts/EA Desktop/*/EA Desktop/EALauncher.exe", // (not shown)
        ],
        mac_app: "/Applications/EA app.app",
        asked: Asked::Not,
    },
    Program {
        id: "rockstar-games",
        winget: "RockstarGames.Launcher",
        cask: None,
        paths: &["Rockstar Games/Launcher/Launcher.exe"], // (not shown)
        mac_app: "",
        asked: Asked::Not,
    },
];

pub fn program(id: &str) -> Option<&'static Program> {
    PROGRAMS.iter().find(|program| program.id == id)
}

impl Program {
    /// What it is told as it starts, to come up with this game. Nothing where no way is
    /// known, or the code is not a plain word: it then opens as it does by itself.
    pub fn words(&self, code: &str) -> Vec<String> {
        match self.asked {
            Asked::Word(start) | Asked::Address(start) if code_ok(code) && !code.is_empty() => {
                vec![format!("{start}{code}")]
            }
            _ => Vec::new(),
        }
    }

    /// The page the launcher itself is installed from on this device.
    pub fn page(&self, platform: &Platform) -> Option<AppId> {
        match platform.os {
            Os::Windows | Os::Linux => Some(AppId::new(SourceKind::Winget, self.winget)),
            Os::MacOs => self.cask.map(|cask| AppId::new(SourceKind::Homebrew, cask)),
            _ => None,
        }
    }
}

/// The numbers at Steam of the launchers' games shown so far, by their keys here: for
/// whoever has only the game and asks whether Steam's of the same name is it.
static AT_STEAM: std::sync::RwLock<std::collections::BTreeMap<String, String>> =
    std::sync::RwLock::new(std::collections::BTreeMap::new());

pub(crate) fn note_at_steam(key: &str, number: &str) {
    if !number.is_empty() && at_steam(key).as_deref() != Some(number) {
        AT_STEAM.write().unwrap_or_else(|e| e.into_inner()).insert(key.to_string(), number.to_string());
    }
}

pub(crate) fn at_steam(key: &str) -> Option<String> {
    AT_STEAM.read().unwrap_or_else(|e| e.into_inner()).get(key).cloned()
}

fn id_ok(id: &str) -> bool {
    (1..=60).contains(&id.len())
        && !id.starts_with('-')
        && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn code_ok(code: &str) -> bool {
    code.len() <= 40 && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Is this the key of a launcher's game: `battle-net/diablo-iv`?
pub fn key_ok(key: &str) -> bool {
    matches!(key.split_once('/'), Some((launcher, game)) if id_ok(launcher) && id_ok(game))
}

/// The address a game's entry carries: `crumpet-launcher:battle-net/WTCG`. It is never
/// handed to anything; the install reads it back with [`asked_in`].
pub fn address(launcher: &str, code: &str) -> String {
    format!("crumpet-launcher:{launcher}/{code}") // (not shown)
}

/// The launcher and the game's code in such an address.
pub fn asked_in(address: &str) -> Option<(&'static Program, &str)> {
    let (launcher, code) = address.strip_prefix("crumpet-launcher:")?.split_once('/')?;
    code_ok(code).then(|| program(launcher).map(|program| (program, code)))?
}

impl Launcher {
    /// What is wrong with this entry, for whoever writes one.
    pub fn problem(&self) -> Option<String> {
        if self.format > FORMAT {
            return Some("its form is newer than this reads".to_string()); // (not shown)
        }
        if program(&self.id).is_none() {
            return Some(format!("\"{}\" is no launcher known here", self.id)); // (not shown)
        }
        let plain = |text: &str| !text.trim().is_empty() && text.len() <= 100 && !text.chars().any(char::is_control);
        if !plain(&self.name) || !plain(&self.maker) {
            return Some("it needs a name and a maker".to_string()); // (not shown)
        }
        let mut seen = std::collections::HashSet::new();
        for game in &self.games {
            let number = game.steam.len() <= 12 && game.steam.chars().all(|c| c.is_ascii_digit());
            if !id_ok(&game.id) || !plain(&game.name) || !code_ok(&game.code) || !number || !seen.insert(&game.id) {
                return Some(format!("\"{}\" is no game", game.id)); // (not shown)
            }
        }
        None
    }
}

/// A published list as a copy of `version` reads it (see [`published::choose`]).
pub fn listed(text: &str, version: &str) -> Option<published::Chosen<Launcher>> {
    Some(published::choose(published::entries(text, "launchers")?, version, |entry| {
        serde_json::from_value::<Launcher>(entry).ok().filter(|launcher| launcher.problem().is_none())
    }))
}

/// The list that came with this version.
pub fn bundled() -> Vec<Launcher> {
    listed(include_str!("../data/launchers.json"), published::VERSION).map(|list| list.chosen).unwrap_or_default()
}

/// The list as text, the way it is published.
pub fn as_text(launchers: &[Launcher]) -> String {
    let list = serde_json::json!({ "format": published::LIST_FORMAT, "launchers": launchers });
    serde_json::to_string_pretty(&list).unwrap_or_default() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_that_comes_with_it_is_in_shape() {
        let list = listed(include_str!("../data/launchers.json"), published::VERSION).unwrap();
        assert!(list.unreadable.is_empty(), "{:?}", list.unreadable);
        assert_eq!(list.chosen.len(), PROGRAMS.len(), "every launcher known here has its games");
        for launcher in &list.chosen {
            assert!(!launcher.games.is_empty() && launcher.problem().is_none(), "{:?}", launcher.problem());
            for game in &launcher.games {
                assert!(crate::categories::GAME_KINDS.iter().any(|kind| kind.key == game.kind), "{}", game.id);
                assert!(key_ok(&format!("{}/{}", launcher.id, game.id)));
                assert!(!game.mac || program(&launcher.id).unwrap().cask.is_some(), "{}", game.id);
            }
        }
        assert_eq!(listed(&as_text(&list.chosen), published::VERSION).unwrap().chosen, list.chosen);
    }

    #[test]
    fn a_list_can_name_no_program_and_no_words_of_its_own() {
        let one = |id: &str, code: &str| {
            format!(
                r#"{{"format":2,"launchers":[{{"format":1,"id":"{id}","name":"A","maker":"B","games":[{{"id":"x","name":"X","code":"{code}"}}]}}]}}"#
            )
        };
        let read = |text: String| listed(&text, published::VERSION).unwrap().chosen.len();
        assert_eq!(read(one("battle-net", "WTCG")), 1);
        assert_eq!(read(one("somebody-elses", "WTCG")), 0, "a launcher that is not known here");
        assert_eq!(read(one("battle-net", "WTCG --other")), 0);
        assert_eq!(read(one("battle-net", "../x")), 0);
    }

    #[test]
    fn each_launcher_is_asked_for_a_game_in_its_own_way() {
        let words = |address: &str| asked_in(address).map(|(program, code)| program.words(code));
        assert_eq!(words(&address("battle-net", "WTCG")).unwrap(), ["--exec=launch WTCG"]);
        assert_eq!(words(&address("ubisoft-connect", "5266")).unwrap(), ["uplay://launch/5266"]);
        assert!(words(&address("ea-app", "")).unwrap().is_empty());
        assert_eq!(words("crumpet-launcher:battle-net/a b"), None);
        assert_eq!(words("https://example.org/battle-net/WTCG"), None);
        let page = |preset: &str, id: &str| {
            program(id).unwrap().page(&Platform::preset(preset).unwrap()).map(|page| page.to_string())
        };
        assert_eq!(page("linux-x64-arch", "ea-app").as_deref(), Some("winget:ElectronicArts.EADesktop"));
        assert_eq!(page("macos-arm64", "battle-net").as_deref(), Some("brew:battle-net"));
        assert_eq!(page("macos-arm64", "ubisoft-connect"), None);
    }
}
