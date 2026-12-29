//! Add-ons: what is of no use without the game it is for, and where a list shows it.
//!
//! A search finds an add-on by its own name, and what somebody needs to know first is
//! which game it is for. So a list has the game first and its add-ons straight under it,
//! wherever each would have stood by itself.

pub mod apps;
pub mod games;
pub mod kerbal;

use crate::model::{AppId, AppSummary};
use crate::platform::Os;

/// One version of a community add-on, as its site offers it for one game: what finding
/// hands to installing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// The add-on, whatever its version.
    pub id: AppId,
    pub name: String,
    pub version: String,
    /// A zip file, at an `https` address.
    pub url: String,
    pub file_name: String,
    pub size: Option<u64>,
    /// 64 letters of hexadecimal, where the site says.
    pub sha256: Option<String>,
    pub place: Place,
    /// Other add-ons it does not work without, each with the version it names (none, where
    /// any will do).
    pub needs: Vec<(AppId, String)>,
    /// Its files for other systems, where it is not the same everywhere: the one above is
    /// then for Windows (see [`Package::on`]).
    pub others: Vec<ForSystem>,
}

/// An add-on's file as it is made for one system. What counts is what the game is built for:
/// one that Proton runs on Linux is Windows'.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForSystem {
    pub os: Os,
    pub url: String,
    pub file_name: String,
    pub sha256: Option<String>,
}

impl Package {
    /// The same with the file for a game that is built for `os`.
    pub fn on(&self, os: Os) -> Package {
        let mut package = self.clone();
        if let Some(its) = self.others.iter().find(|other| other.os == os) {
            package.url = its.url.clone();
            package.file_name = its.file_name.clone();
            package.sha256 = its.sha256.clone();
            package.size = None;
        }
        package
    }
}

/// Where in a game an add-on goes, and in what shape its file is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// World of Warcraft: the file's folders go into `Interface/AddOns` of the versions of
    /// the game it is made for.
    Warcraft(Vec<Warcraft>),
    /// A game made with Unity, by its number at Steam: into the folders of the mod loader
    /// BepInEx, in the game's own folder.
    BepInEx(u64),
    /// BepInEx itself, as a site packs it for that game: into the game's own folder.
    BepInExItself(u64),
    /// Balatro: into a folder of this name among its mods, which are not in the game's own
    /// folder but where it keeps what was saved.
    Balatro { folder: String },
    /// Lovely, the loader without which Balatro takes no notice of mods: into the game's own
    /// folder.
    Lovely,
    /// Hollow Knight: into a folder of this name among the mods of the Modding API, in the
    /// game's own folder.
    HollowKnight { folder: String },
    /// The Modding API itself. It takes the place of files of the game's own, which are kept
    /// and put back when it is taken out, and is made for this version of the game and no other.
    HollowKnightApi { made_for: String },
    /// Kerbal Space Program: into its folders for mods, by the rules that come with each.
    Kerbal(kerbal::Install),
    /// Luanti: into a folder of this name among its games, mods or texture packs.
    Luanti { kind: Luanti, folder: String },
}

/// What there is for Luanti, which has a folder for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Luanti {
    /// Luanti alone has nothing to play: this is it, and is chosen when a world is made.
    Game,
    /// A mod, or several in one. It does nothing until it is turned on for a world.
    Mod,
    /// How everything looks. It is turned on for all of Luanti.
    Texture,
}

/// Balatro's number at Steam.
pub const BALATRO: u64 = 2_379_780;
/// Hollow Knight's.
pub const HOLLOW_KNIGHT: u64 = 367_520;
/// Kerbal Space Program's.
pub const KERBAL: u64 = 220_200;

/// The versions of World of Warcraft that are played side by side, each in a folder of its
/// own beside the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Warcraft {
    /// The game as it is today.
    Retail,
    /// The expansions played again, one after another.
    Classic,
    /// The game as it first was.
    ClassicEra,
}

impl Warcraft {
    pub const ALL: [Warcraft; 3] = [Warcraft::Retail, Warcraft::Classic, Warcraft::ClassicEra];

    /// Its folder in World of Warcraft's.
    pub fn folder(self) -> &'static str {
        match self {
            Warcraft::Retail => "_retail_",          // (not shown)
            Warcraft::Classic => "_classic_",        // (not shown)
            Warcraft::ClassicEra => "_classic_era_", // (not shown)
        }
    }
}

/// Is `game` what this add-on is for? Also where the list has the game from another
/// store than the add-on's.
fn is_for(add_on: &AppSummary, game: &AppSummary) -> bool {
    add_on.adds_to.as_ref().is_some_and(|to| to.id == game.id || crate::merge::known_same(&to.id, &game.id))
}

/// Put each add-on straight under the game it is for, and say which are (`true`). The two
/// stand where the first of them did, and a game's add-ons keep their order. One whose
/// game is not in the list stays where it is. `of` is every listing that one entry stands
/// for: one app from several stores is one entry.
pub fn under_their_games<T>(all: Vec<T>, of: impl for<'a> Fn(&'a T) -> Vec<&'a AppSummary>) -> Vec<(T, bool)> {
    // For each entry, the place of its game. (Never one that is itself under a game: an
    // add-on's add-on stands beside it.)
    let game_of = |at: usize| -> Option<usize> {
        let mine = of(&all[at]);
        (0..all.len()).filter(|other| *other != at).find(|other| {
            let theirs = of(&all[*other]);
            mine.iter().any(|add_on| theirs.iter().any(|game| is_for(add_on, game)))
        })
    };
    let named: Vec<Option<usize>> = (0..all.len()).map(game_of).collect();
    let games: Vec<Option<usize>> = named
        .iter()
        .map(|game| {
            let mut game = (*game)?;
            // (As far as the list goes, and no further than it is long.)
            for _ in 0..named.len() {
                match named[game] {
                    Some(next) => game = next,
                    None => return Some(game),
                }
            }
            None
        })
        .collect();
    // Where each game stands: its own place, or that of its first add-on.
    let mut places: Vec<usize> = (0..all.len()).collect();
    for (at, game) in games.iter().enumerate() {
        if let Some(game) = game {
            places[*game] = places[*game].min(at);
        }
    }
    let mut placed: Vec<((usize, bool, usize), T)> = all
        .into_iter()
        .enumerate()
        .map(|(at, one)| ((places[games[at].unwrap_or(at)], games[at].is_some(), at), one))
        .collect();
    placed.sort_by_key(|(place, _)| *place);
    placed.into_iter().map(|((_, under, _), one)| (one, under)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AddsTo;

    fn app(id: &str, to: Option<&str>) -> AppSummary {
        let mut app = AppSummary::new(AppId::parse(id).unwrap(), id);
        app.adds_to = to.map(|to| AddsTo { id: AppId::parse(to).unwrap(), name: to.to_string() });
        app
    }

    fn placed(all: Vec<AppSummary>) -> Vec<(String, bool)> {
        let placed = under_their_games(all, |app| vec![app]);
        placed.into_iter().map(|(app, under)| (app.id.to_string(), under)).collect()
    }

    fn said(list: &[(&str, bool)]) -> Vec<(String, bool)> {
        list.iter().map(|(id, under)| (id.to_string(), *under)).collect()
    }

    #[test]
    fn a_game_comes_first_and_its_add_ons_straight_under_it() {
        // The add-on was found first: its game comes up to it, and what stood between
        // them goes after both.
        let found = vec![
            app("steam:1", None),
            app("steam:21", Some("steam:2")),
            app("steam:3", None),
            app("steam:2", None),
            app("steam:22", Some("steam:2")),
        ];
        let wanted =
            [("steam:1", false), ("steam:2", false), ("steam:21", true), ("steam:22", true), ("steam:3", false)];
        assert_eq!(placed(found), said(&wanted));
        // Its game is not in the list: it stays where it was, and is under nothing.
        let alone = vec![app("steam:1", None), app("steam:21", Some("steam:2")), app("steam:3", None)];
        assert_eq!(placed(alone), said(&[("steam:1", false), ("steam:21", false), ("steam:3", false)]));
    }

    #[test]
    fn add_ons_that_name_each_other_are_listed_once_each() {
        let round = vec![app("steam:1", Some("steam:2")), app("steam:2", Some("steam:1")), app("steam:3", None)];
        assert_eq!(placed(round), said(&[("steam:1", false), ("steam:2", false), ("steam:3", false)]));
        // An add-on's add-on is under the game as well, and so is one that names itself
        // left where it is.
        let chain = vec![app("steam:12", Some("steam:11")), app("steam:11", Some("steam:1")), app("steam:1", None)];
        assert_eq!(placed(chain), said(&[("steam:1", false), ("steam:12", true), ("steam:11", true)]));
        assert_eq!(placed(vec![app("steam:9", Some("steam:9"))]), said(&[("steam:9", false)]));
    }
}
