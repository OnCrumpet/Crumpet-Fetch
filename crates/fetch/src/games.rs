//! The person's games, from every place they have them, as one list.
//!
//! A game owned at Steam and at GOG is one game with two copies, not two rows. What is
//! known of it comes from whichever place says it: the cover and who can play it from
//! Steam's store, the picture from GOG's, how long it was played from each added up.
//! Which of the copies a press of Play starts is decided here too: the one that is
//! installed, and of two installed the one played last.
//!
//! Nothing here asks the network or reads a disk: the places are asked by what already
//! does that for each (`steam_titles`, `gog_titles`, `source::flathub`), and handed in.

use crate::elsewhere::{Launcher, Through};
use crate::merge::game_key_of;
use crate::model::{AppId, SourceKind};
use crate::steam_titles::Players;
use std::collections::HashMap;

/// One copy of a game: at one store, owned or installed or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    pub id: AppId,
    pub name: String,
    pub installed: bool,
    /// Its tall cover, or "" where the place has none: an address or a file on this device.
    pub cover: String,
    /// A picture that is not a tall cover (GOG's logo, a Flatpak's icon): an address or
    /// a file on this device.
    pub icon: String,
    pub players: Players,
    /// The console it is for, where it is one of the person's own files (`retro`), or "".
    pub system: &'static str,
    /// How long it was played, in seconds, and when last (seconds since the Unix epoch).
    pub played: u64,
    pub last: u64,
    /// The other program that installed it and starts it (see [`crate::elsewhere`]).
    /// Crumpet can neither update nor remove such a copy, and starts it by
    /// [`crate::elsewhere::start`]. `None` where Crumpet or the store of its id has it.
    pub through: Option<Through>,
}

impl Copy {
    pub fn new(source: SourceKind, key: impl Into<String>, name: impl Into<String>) -> Copy {
        Copy {
            id: AppId::new(source, key),
            name: name.into(),
            installed: false,
            cover: String::new(),
            icon: String::new(),
            players: Players::default(),
            system: "",
            played: 0,
            last: 0,
            through: None,
        }
    }

    /// Who keeps an installed copy up to date and removes it, in a line to show in place of
    /// "Update": another program, which does both, or nobody, for what is from a place Crumpet
    /// takes no games from any more (Amazon's, which it installed itself: it can still remove
    /// that). `None` where Crumpet does, or the store itself.
    pub fn kept_by(&self) -> Option<String> {
        let nobody = self.installed && self.id.source == SourceKind::Amazon;
        match &self.through {
            Some(through) => Some(through.kept_by()),
            None => nobody.then(|| crate::source::theirs::NO_MORE_UPDATES.to_string()),
        }
    }

    /// What another word on the same copy adds: that it is installed, say, to its being
    /// owned.
    fn also(&mut self, other: Copy) {
        let fill = |mine: &mut String, theirs: String| {
            if mine.is_empty() {
                *mine = theirs;
            }
        };
        fill(&mut self.name, other.name);
        fill(&mut self.cover, other.cover);
        fill(&mut self.icon, other.icon);
        // Of two that have it installed, the one Crumpet or the store itself keeps is the one
        // to start; and what is only owned says nothing of who installed it.
        self.through = match (self.installed, other.installed) {
            (true, true) if self.through.is_none() || other.through.is_none() => None,
            (false, true) => other.through,
            _ => self.through.take(),
        };
        self.installed |= other.installed;
        if self.players == Players::default() {
            self.players = other.players;
        }
        self.played = self.played.max(other.played);
        self.last = self.last.max(other.last);
    }
}

/// A game the person has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    /// Each copy, the one Play starts first.
    pub copies: Vec<Copy>,
}

impl Game {
    /// The copy Play starts, or installs where none is installed.
    pub fn first(&self) -> &Copy {
        &self.copies[0]
    }
    pub fn name(&self) -> &str {
        &self.first().name
    }
    pub fn installed(&self) -> bool {
        self.first().installed
    }
    /// The best picture there is of it, and whether that is a tall cover.
    pub fn picture(&self) -> (&str, bool) {
        let said = |of: fn(&Copy) -> &String| self.copies.iter().map(of).find(|picture| !picture.is_empty());
        match said(|copy| &copy.cover) {
            Some(cover) => (cover, true),
            None => (said(|copy| &copy.icon).map_or("", String::as_str), false),
        }
    }
    /// Who can play it, as far as any of its stores says.
    pub fn players(&self) -> Players {
        self.copies.iter().map(|copy| copy.players).find(|players| *players != Players::default()).unwrap_or_default()
    }
    /// How long it was played, all copies together.
    pub fn played(&self) -> u64 {
        self.copies.iter().map(|copy| copy.played).sum()
    }
    pub fn last(&self) -> u64 {
        self.copies.iter().map(|copy| copy.last).max().unwrap_or(0)
    }
}

/// Everything the person has, each game once, by name. `copies` may name the same copy
/// several times (owned, says the account; installed, says the disk).
pub fn joined(copies: impl IntoIterator<Item = Copy>) -> Vec<Game> {
    let mut each: Vec<Copy> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for copy in copies {
        // (One's own is known by its path, where two may differ in their capitals alone.)
        let id = match copy.id.source {
            SourceKind::Retro => copy.id.to_string(),
            _ => copy.id.to_string().to_lowercase(),
        };
        match at.get(&id) {
            Some(&known) => each[known].also(copy),
            None => {
                at.insert(id, each.len());
                each.push(copy);
            }
        }
    }
    each.retain(|copy| !copy.name.trim().is_empty());
    let mut games: Vec<Vec<Copy>> = Vec::new();
    // By the whole name first, and only then by the name without its printing: with
    // "BioShock" and "BioShock Remastered" at one store and only the second at the other,
    // the two that are the same game are found before the two that nearly are.
    let whole: Vec<fn(&str) -> String> = vec![crate::merge::squashed, game_key_of];
    let mut loose = each.into_iter().map(|copy| vec![copy]).collect::<Vec<_>>();
    for name_of in whole {
        games.clear();
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for these in loose {
            let name = name_of(&these[0].name);
            let places = by_name.entry(name.clone()).or_default();
            // Two things one store sells under nearly the same name are two things.
            // Nor is one that no name says anything of ([`stands_alone`]) any other.
            let apart = |one: &Vec<Copy>| {
                let two = |a: &Copy, b: &Copy| shop(a) != shop(b) && !stands_alone(a) && !stands_alone(b);
                one.iter().all(|a| these.iter().all(|b| two(a, b)))
            };
            match places.iter().copied().find(|&at| name.chars().count() >= 2 && apart(&games[at])) {
                Some(at) => games[at].extend(these),
                None => {
                    places.push(games.len());
                    games.push(these);
                }
            }
        }
        loose = std::mem::take(&mut games);
    }
    let mut found: Vec<Game> = loose
        .into_iter()
        .map(|mut copies| {
            copies.sort_by_key(|copy| std::cmp::Reverse((copy.installed, copy.last)));
            Game { copies }
        })
        .collect();
    found.sort_by_cached_key(|game| sorting_name(game.name()));
    found
}

/// Does its name not say which game it is, so that it is no other place's game of that name?
/// Decided here for all of them. A console's game is another than what a store sells under its
/// name. At itch.io anybody calls a game anything, and so does a person who adds one to a
/// launcher by hand.
pub fn stands_alone(copy: &Copy) -> bool {
    let through = copy.through.as_ref();
    matches!(copy.id.source, SourceKind::Retro | SourceKind::Itch)
        || through.is_some_and(|through| through.own_name || through.launcher == Launcher::Itch)
}

/// Whose shelf a copy is from: the store, or the program that keeps it where no store does.
fn shop(copy: &Copy) -> (SourceKind, &str) {
    let program = match copy.id.source {
        SourceKind::Elsewhere => copy.id.key.split('/').next().unwrap_or(""),
        _ => "",
    };
    (copy.id.source, program)
}

/// A name as a shelf is sorted by: "The Long Dark" is under L.
fn sorting_name(name: &str) -> String {
    let name = name.trim().to_lowercase();
    let rest = ["the ", "a ", "an "].iter().find_map(|article| name.strip_prefix(article)); // (not shown)
    rest.filter(|rest| !rest.is_empty()).unwrap_or(&name).to_string()
}

/// In what order a library is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Order {
    #[default]
    Name,
    /// Played last first; what was never played after it, by name.
    Recent,
    /// Played longest first.
    Longest,
}

/// Which games of a library are shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    /// Only what can be started now.
    pub installed: bool,
    /// Only games of this store.
    pub source: Option<SourceKind>,
    pub players: Option<Who>,
    /// Words typed: every one of them somewhere in the name.
    pub words: String,
}

/// Who is there to play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    Alone,
    /// Together, on the same side.
    Together,
    /// On the same screen.
    SameScreen,
}

/// The games of `library` that are wanted, in this order. (A game whose stores do not
/// say who can play it is left out where that is asked: it is not known to fit.)
pub fn shown<'a>(library: &'a [Game], wanted: &Wanted, order: Order) -> Vec<&'a Game> {
    let words: Vec<String> = wanted.words.split_whitespace().map(str::to_lowercase).collect();
    let mut games: Vec<&Game> = library
        .iter()
        .filter(|game| !wanted.installed || game.installed())
        .filter(|game| wanted.source.is_none_or(|source| game.copies.iter().any(|copy| copy.id.source == source)))
        .filter(|game| {
            let players = game.players();
            match wanted.players {
                None => true,
                Some(Who::Alone) => players.alone,
                Some(Who::Together) => players.together,
                Some(Who::SameScreen) => players.same_screen,
            }
        })
        .filter(|game| {
            let name = game.name().to_lowercase();
            words.iter().all(|word| name.contains(word.as_str()))
        })
        .collect();
    match order {
        Order::Name => {}
        Order::Recent => games.sort_by_key(|game| std::cmp::Reverse(game.last())),
        Order::Longest => games.sort_by_key(|game| std::cmp::Reverse(game.played())),
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(source: SourceKind, key: &str, name: &str) -> Copy {
        Copy::new(source, key, name)
    }

    /// The same game of Amazon's may be here twice: by Heroic, and from when Crumpet installed it.
    #[test]
    fn who_updates_a_game_is_said_of_each_copy_by_itself() {
        let here = |through: Option<Through>| Copy {
            installed: true,
            through,
            ..Copy::new(SourceKind::Amazon, "0c-1", "Reef")
        };
        let heroics = || here(Some(Through::new(Launcher::Heroic, crate::elsewhere::Ask::Words(Vec::new()))));
        assert_eq!(heroics().kept_by().unwrap(), "Updated and removed in Heroic.");
        assert_eq!(here(None).kept_by().unwrap(), "Crumpet no longer updates this game.");
        assert_eq!(Copy { installed: false, ..here(None) }.kept_by(), None);
        // Of both the one Crumpet put here is the one it starts and can remove.
        for both in [[here(None), heroics()], [heroics(), here(None)]] {
            assert_eq!(joined(both)[0].first().kept_by().unwrap(), "Crumpet no longer updates this game.");
        }
    }

    #[test]
    fn a_game_owned_at_two_stores_is_one_game_and_play_starts_the_installed_copy() {
        let steam = Copy { cover: "tall.jpg".into(), played: 60, last: 5, ..at(SourceKind::Steam, "1", "Glasswing®") };
        let gog = Copy { installed: true, played: 30, ..at(SourceKind::Gog, "9", "Glasswing: Definitive Edition") };
        let games = joined([steam, gog]);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].first().id.source, SourceKind::Gog);
        assert!(games[0].installed());
        assert_eq!(games[0].picture(), ("tall.jpg", true));
        assert_eq!((games[0].played(), games[0].last()), (90, 5));
    }

    #[test]
    fn owned_and_installed_is_one_copy() {
        let owned = Copy { cover: "tall.jpg".into(), ..at(SourceKind::Steam, "1", "Glasswing") };
        let here = Copy { installed: true, last: 7, ..at(SourceKind::Steam, "1", "Glasswing") };
        let games = joined([owned, here]);
        assert_eq!((games.len(), games[0].copies.len()), (1, 1));
        assert!(games[0].installed() && !games[0].first().cover.is_empty());
    }

    #[test]
    fn two_games_of_one_store_stay_two_and_the_other_store_joins_the_right_one() {
        let games = joined([
            at(SourceKind::Steam, "1", "Tidewater"),
            at(SourceKind::Steam, "2", "Tidewater Remastered"),
            at(SourceKind::Gog, "9", "Tidewater Remastered"),
        ]);
        let sources: Vec<(&str, usize)> = games.iter().map(|game| (game.name(), game.copies.len())).collect();
        assert_eq!(sources, [("Tidewater", 1), ("Tidewater Remastered", 2)]);
        // A number at the end is another game, at whichever store.
        let two = joined([at(SourceKind::Steam, "1", "Tidewater"), at(SourceKind::Gog, "9", "Tidewater II")]);
        assert_eq!(two.len(), 2);
    }

    #[test]
    fn a_consoles_game_is_not_the_one_a_store_sells_under_its_name() {
        let games = joined([
            at(SourceKind::Steam, "1", "Tidewater"),
            at(SourceKind::Retro, "/games/snes/Tidewater.sfc", "Tidewater"),
            at(SourceKind::Retro, "/games/gb/Tidewater.gb", "Tidewater"),
            // (Two files on Linux, each of which can be started.)
            at(SourceKind::Retro, "/games/gb/tidewater.gb", "tidewater"),
        ]);
        assert_eq!(games.len(), 4);
    }

    #[test]
    fn a_game_from_itch_is_not_the_one_another_store_sells_under_its_name() {
        let itch = || at(SourceKind::Itch, "stranger/tidewater", "Tidewater");
        let steam = || at(SourceKind::Steam, "1", "Tidewater");
        assert_eq!((joined([itch(), steam()]).len(), joined([steam(), itch()]).len()), (2, 2));
        // The same one twice, owned and installed, is one.
        assert_eq!(joined([itch(), Copy { installed: true, ..itch() }]).len(), 1);
    }

    #[test]
    fn a_name_nobody_knows_is_not_shown_and_the_shelf_passes_over_the() {
        let names = ["The Orchard", "Moss", "", "A Quiet Bay", "Zinnia"];
        let games = joined(names.iter().enumerate().map(|(n, name)| at(SourceKind::Steam, &n.to_string(), name)));
        let shelf: Vec<&str> = games.iter().map(Game::name).collect();
        assert_eq!(shelf, ["Moss", "The Orchard", "A Quiet Bay", "Zinnia"]);
    }

    #[test]
    fn a_library_is_narrowed_and_sorted() {
        let sofa = Players { alone: true, others: true, together: true, same_screen: true };
        let games = joined([
            Copy { players: sofa, installed: true, last: 10, played: 5, ..at(SourceKind::Steam, "1", "Lantern Row") },
            Copy { last: 20, played: 1, ..at(SourceKind::Gog, "2", "Ember Row") },
            at(SourceKind::Flathub, "org.example.Moss", "Moss"),
        ]);
        let names = |wanted: Wanted, order| shown(&games, &wanted, order).iter().map(|g| g.name()).collect::<Vec<_>>();
        assert_eq!(names(Wanted::default(), Order::Recent), ["Ember Row", "Lantern Row", "Moss"]);
        assert_eq!(names(Wanted::default(), Order::Longest), ["Lantern Row", "Ember Row", "Moss"]);
        assert_eq!(names(Wanted { installed: true, ..Wanted::default() }, Order::Name), ["Lantern Row"]);
        assert_eq!(names(Wanted { players: Some(Who::SameScreen), ..Wanted::default() }, Order::Name), ["Lantern Row"]);
        assert_eq!(names(Wanted { source: Some(SourceKind::Gog), ..Wanted::default() }, Order::Name), ["Ember Row"]);
        assert_eq!(names(Wanted { words: "row em".into(), ..Wanted::default() }, Order::Name), ["Ember Row"]);
    }

    #[test]
    fn a_copy_another_program_keeps_is_started_by_whoever_has_it() {
        use crate::elsewhere::{Ask, Launcher, Through};
        let through = |launcher| Some(Through::new(launcher, Ask::Words(Vec::new())));
        let owned = at(SourceKind::Gog, "9", "Glasswing");
        let heroics = Copy { installed: true, through: through(Launcher::Heroic), ..owned.clone() };
        let here = Copy { installed: true, ..owned.clone() };
        let whose = |copies: Vec<Copy>| {
            let games = joined(copies);
            assert_eq!((games.len(), games[0].copies.len()), (1, 1));
            games[0].first().through.as_ref().map(|through| through.launcher)
        };
        assert_eq!(whose(vec![owned.clone(), heroics.clone()]), Some(Launcher::Heroic));
        assert_eq!(whose(vec![heroics.clone(), owned]), Some(Launcher::Heroic));
        // Installed twice: the one Crumpet or the store itself keeps.
        assert_eq!(whose(vec![heroics.clone(), here.clone()]), None);
        assert_eq!(whose(vec![here, heroics]), None);
    }

    #[test]
    fn a_name_joins_two_programs_games_but_never_one_that_a_person_typed() {
        use crate::elsewhere::{Ask, Launcher, Through};
        let other = |key: &str| at(SourceKind::Elsewhere, key, "Tidewater");
        let store = || at(SourceKind::Epic, "0a", "Tidewater");
        assert_eq!(joined([other("lutris/1"), other("ea/7"), store()]).len(), 1);
        assert_eq!(joined([other("lutris/1"), other("lutris/2")]).len(), 2);
        // A console's game somebody added to Steam under the name of the store's.
        let mut typed = other("steam/7");
        let ask = Ask::Address("steam://rungameid/7".to_string());
        typed.through = Some(Through { own_name: true, ..Through::new(Launcher::Steam, ask) });
        assert_eq!(joined([typed.clone(), store()]).len(), 2);
        assert_eq!(joined([store(), other("lutris/1"), typed]).len(), 2);
    }
}
