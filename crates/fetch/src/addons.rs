//! Add-ons: what is of no use without the game it is for, and where a list shows it.
//!
//! A search finds an add-on by its own name, and what somebody needs to know first is
//! which game it is for. So a list has the game first and its add-ons straight under it.

pub mod apps;
pub mod games;
pub mod kerbal;

use crate::model::{AppId, AppSummary, SourceKind};
use crate::platform::Os;

/// What others made for a game or an app (see `Catalog::community_add_ons`).
#[derive(Debug, Clone, PartialEq)]
pub struct Community {
    pub apps: Vec<AppSummary>,
    /// Every site in use that has something for this game answered. Where one did not, there
    /// may be more: with no `apps`, that is not "there are none".
    pub whole: bool,
    /// A site has more of them than are listed here. A search by name finds those.
    pub more: bool,
}

impl Community {
    /// What to say below them, in English: that there may be more, or how to find them.
    /// Empty where these are all. `searched`: the client's search looks for add-ons too.
    pub fn note(&self, searched: bool) -> &'static str {
        match (self.apps.is_empty(), self.whole, self.more) {
            (true, ..) => "",
            (_, false, _) => "Not every site answered, so there may be more.",
            (_, true, true) if searched => "There are more. Search for one by its name to find it.",
            (_, true, true) => "There are more than these.",
            (_, true, false) => "",
        }
    }

    /// The first of a list that was had whole.
    pub(crate) fn first_of(mut apps: Vec<AppSummary>, limit: usize) -> Community {
        let more = apps.len() > limit;
        apps.truncate(limit);
        Community { apps, whole: true, more }
    }
}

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

/// From how many letters on the first words of a name are enough to mean it.
pub(crate) const TELLING: usize = 6;

/// A name, or what was typed for one, in small letters and apart at everything that is no
/// letter, and where a number begins or ends ("Bartender4" is two).
fn parts(text: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for word in crate::source::addons::words(text) {
        let mut before = None;
        for c in word.chars() {
            let number = c.is_numeric();
            match parts.last_mut().filter(|_| before == Some(number)) {
                Some(part) => part.push(c),
                None => parts.push(c.to_string()),
            }
            before = Some(number);
        }
    }
    parts
}

/// Is this name what was typed, and no more? However its words are joined: "big wigs" is
/// BigWigs.
pub(crate) fn is_whole(typed: &str, name: &str) -> bool {
    let typed = parts(typed).concat();
    !typed.is_empty() && typed == parts(name).concat()
}

/// Did somebody who typed this mean the add-on of this name, though they named no game?
/// Where it is the whole name, or, from six letters on, the whole words that the name begins
/// with: "ferram" is Ferram Aerospace Research, "bartender" is Bartender4. A shorter
/// beginning is an everyday word more often than not ("steam", "clock", "video"), and one in
/// the middle of a word or a name says nothing: "steam" does not mean Steamodded.
pub(crate) fn is_meant(typed: &str, name: &str) -> bool {
    begins_with(&parts(typed).concat(), &parts(name))
}

/// The same with both taken apart.
fn begins_with(typed: &str, name: &[String]) -> bool {
    let ends_a_word = (1..=name.len()).any(|count| name[..count].concat() == typed);
    ends_a_word && (typed.chars().count() >= TELLING || name.concat() == typed)
}

/// Is the game or app that this add-on is for named in what was typed, by its whole name or
/// one of those that people type for it?
fn is_named(typed: &[String], add_on: &AppSummary, game: &AppSummary) -> bool {
    let Some(to) = &add_on.adds_to else { return false };
    let short = games::game(&to.id).filter(|game| !game.everyday).map_or(&[][..], |game| game.short);
    let words = apps::app(&to.id).map_or(&[][..], |app| app.words);
    let names = [to.name.as_str(), game.name.as_str()].into_iter().chain(short.iter().chain(words).copied());
    names.map(parts).any(|name| !name.is_empty() && typed.windows(name.len()).any(|some| some == name))
}

/// Is the add-on itself what was typed? Its game's words count in neither: "blood and wine"
/// is The Witcher 3: Wild Hunt - Blood and Wine.
fn is_strong(typed: &[String], add_on: &AppSummary, game: &AppSummary) -> bool {
    let its = parts(&game.name);
    let rest = |all: &[String]| all.iter().filter(|part| !its.contains(part)).cloned().collect::<Vec<_>>();
    begins_with(&rest(typed).concat(), &rest(&parts(&add_on.name)))
}

/// Balatro's mods come with Crumpet Fetch, and many are called by an everyday word
/// ("Blueprint"). One that was found by its name, by somebody who did not name the game and
/// doesn't have it, makes way for an app of that very name from anywhere else, and the game
/// that came along with it goes too. (Not for a project on a code host: anybody can call one
/// anything.)
pub(crate) fn make_way_for_apps(typed: &str, answers: &mut [Vec<AppSummary>]) {
    let game = games::with(games::Site::BalatroIndex);
    let is_it = |app: &AppSummary| app.id == game.id();
    let is_mod = |app: &AppSummary| {
        app.id.source == SourceKind::AddOns && app.adds_to.as_ref().is_some_and(|to| to.id == game.id())
    };
    let is_the_app = |app: &AppSummary| {
        !is_from_others(app)
            && !app.id.source.is_forge()
            && is_whole(typed, &app.name)
            && crate::rank::can_be_taken_at_its_name(app)
    };
    let all = || answers.iter().flatten();
    let here = all().any(|app| is_it(app) && app.installed_version.is_some());
    let named = parts(typed).iter().any(|part| *part == game.word);
    if here || named || !all().any(is_the_app) {
        return;
    }
    for answer in answers.iter_mut().filter(|answer| answer.iter().any(is_mod)) {
        answer.retain(|app| !is_mod(app) && !is_it(app));
    }
}

/// Is this what other people made, from a site for that, and not what a store sells?
fn is_from_others(app: &AppSummary) -> bool {
    matches!(app.id.source, SourceKind::AddOns | SourceKind::Extensions)
}

/// What an add-on is to its game in a search.
#[derive(Clone, Copy)]
struct Under {
    /// The place of the game in the list.
    game: usize,
    /// There may be no end of them, and nobody named the game: only the first few are shown.
    a_few: bool,
    /// It brings its game up to where it stands itself.
    lifts: bool,
}

/// How many add-ons that others made a search shows under a game or app that was not named
/// in it.
const UNDER_ONE: usize = 3;

/// Put each add-on straight under the game or app it is for, and say which are (`true`).
/// Where what was `typed` names the game, the two stand where the first of them did, with
/// all its add-ons in their order. Where it does not, they go down to where the game stands: it
/// comes up to an add-on only where that is itself what was typed ("blood and wine"). And of
/// those that others made no more than the first three are kept; what a store itself found
/// for the search is all kept. An add-on whose game is not in the list stays
/// where it is. `of` is every listing that one entry stands for: one app from several stores
/// is one entry.
pub fn under_their_games<T>(
    typed: &str,
    all: Vec<T>,
    of: impl for<'a> Fn(&'a T) -> Vec<&'a AppSummary>,
) -> Vec<(T, bool)> {
    let typed = parts(typed);
    // For each entry, the place of its game. (Never one that is itself under a game: an
    // add-on's add-on stands beside it.)
    let game_of = |at: usize| -> Option<Under> {
        let mine = of(&all[at]);
        (0..all.len()).filter(|other| *other != at).find_map(|other| {
            let theirs = of(&all[other]);
            let (add_on, game) =
                mine.iter().find_map(|add_on| Some((add_on, theirs.iter().find(|game| is_for(add_on, game))?)))?;
            let named = is_named(&typed, add_on, game);
            let lifts = named || is_strong(&typed, add_on, game);
            Some(Under { game: other, a_few: !named && is_from_others(add_on), lifts })
        })
    };
    let first: Vec<Option<Under>> = (0..all.len()).map(game_of).collect();
    let games: Vec<Option<Under>> = first
        .iter()
        .map(|under| {
            let mut under = (*under)?;
            // (As far as the list goes, and no further than it is long.)
            for _ in 0..first.len() {
                match first[under.game] {
                    Some(next) => under.game = next.game,
                    None => return Some(under),
                }
            }
            None
        })
        .collect();
    // Where each game stands: its own place, or that of the first add-on that lifts it.
    let mut places: Vec<usize> = (0..all.len()).collect();
    for (at, under) in games.iter().enumerate() {
        if let Some(under) = under.filter(|under| under.lifts) {
            places[under.game] = places[under.game].min(at);
        }
    }
    let mut kept = vec![0; all.len()];
    let mut placed: Vec<((usize, bool, usize), T)> = Vec::with_capacity(all.len());
    for (at, one) in all.into_iter().enumerate() {
        let Some(under) = games[at] else {
            placed.push(((places[at], false, at), one));
            continue;
        };
        kept[under.game] += usize::from(under.a_few);
        if !under.a_few || kept[under.game] <= UNDER_ONE {
            placed.push(((places[under.game], true, at), one));
        }
    }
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

    fn placed(typed: &str, all: Vec<AppSummary>) -> Vec<(String, bool)> {
        let placed = under_their_games(typed, all, |app| vec![app]);
        placed.into_iter().map(|(app, under)| (app.id.to_string(), under)).collect()
    }

    fn said(list: &[(&str, bool)]) -> Vec<(String, bool)> {
        list.iter().map(|(id, under)| (id.to_string(), *under)).collect()
    }

    /// The same, called something, for a game that is called something.
    fn called(id: &str, name: &str, to: Option<(&str, &str)>) -> AppSummary {
        let mut app = AppSummary::new(AppId::parse(id).unwrap(), name);
        app.adds_to = to.map(|(to, name)| AddsTo { id: AppId::parse(to).unwrap(), name: name.to_string() });
        app
    }

    #[test]
    fn a_game_that_is_named_comes_first_and_its_add_ons_straight_under_it() {
        // The add-on was found first: its game comes up to it, and what stood between
        // them goes after both.
        let found = || {
            vec![
                app("steam:1", None),
                app("steam:21", Some("steam:2")),
                app("steam:3", None),
                app("steam:2", None),
                app("steam:22", Some("steam:2")),
                app("steam:23", Some("steam:2")),
                app("steam:24", Some("steam:2")),
            ]
        };
        let wanted = [
            ("steam:1", false),
            ("steam:2", false),
            ("steam:21", true),
            ("steam:22", true),
            ("steam:23", true),
            ("steam:24", true),
            ("steam:3", false),
        ];
        assert_eq!(placed("bars for steam:2", found()), said(&wanted));
        // Its game is not in the list: it stays where it was, and is under nothing.
        let alone = vec![app("steam:1", None), app("steam:21", Some("steam:2")), app("steam:3", None)];
        assert_eq!(placed("steam:2", alone), said(&[("steam:1", false), ("steam:21", false), ("steam:3", false)]));
        // By another of its names, and not by a part of one.
        let kerbal = || {
            let mut game = called("steam:220200", "Kerbal Space Program", None);
            game.summary = "Space".into();
            let to = Some(("steam:220200", "Kerbal Space Program"));
            vec![called("steam:9", "Sky", to), called("steam:3", "Other", None), game]
        };
        assert_eq!(placed("ksp sky", kerbal())[0].0, "steam:220200");
        assert_eq!(placed("space", kerbal())[0].0, "steam:3");
    }

    #[test]
    fn a_game_nobody_named_is_not_brought_up_by_a_weak_hit_and_shows_three_add_ons() {
        let codium = Some(("flathub:com.vscodium.codium", "VSCodium"));
        let add_on = |at: usize, name: &str| called(&format!("ext:open-vsx/a/{at}"), name, codium);
        let found = |first: &str| {
            let mut all = vec![add_on(0, first)];
            all.extend((1..=6).map(|at| called(&format!("steam:{at}"), &format!("Docker {at}"), None)));
            all.push(called("flathub:com.vscodium.codium", "VSCodium", None));
            all.extend((1..=11).map(|at| add_on(at, "Tools for Docker")));
            placed("docker", all).into_iter().map(|(id, _)| id).collect::<Vec<_>>()
        };
        let apps: Vec<String> = (1..=6).map(|at| format!("steam:{at}")).collect();
        let block = ["flathub:com.vscodium.codium", "ext:open-vsx/a/0", "ext:open-vsx/a/1", "ext:open-vsx/a/2"];
        let block = block.map(str::to_string).to_vec();
        assert_eq!(found("Tools for Docker"), [apps.clone(), block.clone()].concat());
        // One that is what was typed brings it up, and no more of the others with it.
        assert_eq!(found("Docker"), [block, apps].concat());
        // What a store found itself is all there, before and after those.
        let sold = |at: usize| called(&format!("steam:{at}"), "Tools for Docker", codium);
        let mut all: Vec<AppSummary> = (1..=5).map(sold).collect();
        all.extend((1..=5).map(|at| add_on(at, "Tools for Docker")));
        all.push(called("flathub:com.vscodium.codium", "VSCodium", None));
        all.extend((6..=9).map(sold));
        let of = |from: &str| {
            placed("docker", all.clone()).into_iter().filter(|(id, under)| *under && id.starts_with(from)).count()
        };
        assert_eq!((of("steam:"), of("ext:")), (9, 3));
        // Its name without its game's is what counts.
        let witcher = "The Witcher 3: Wild Hunt";
        let wine = called("steam:378648", &format!("{witcher} - Blood and Wine"), Some(("steam:292030", witcher)));
        let all = |typed: &str| {
            let others = [called("steam:5", "Blood", None), called("steam:292030", witcher, None)];
            placed(typed, std::iter::once(wine.clone()).chain(others).collect())[0].0.clone()
        };
        assert_eq!(all("blood and wine"), "steam:292030");
        assert_eq!(all("witcher blood and wine"), "steam:292030");
        assert_eq!(all("blood"), "steam:5");
    }

    #[test]
    fn a_mod_makes_way_for_an_app_and_not_for_a_project_anybody_called_so() {
        let of_balatro = Some(("steam:2379780", "Balatro"));
        let left = |typed: &str, other: &str, name: &str| {
            let made = vec![
                called("steam:2379780", "Balatro", None),
                called("addon:balatro-mod-index/balatro/a/Talisman", "Talisman", of_balatro),
                called("addon:modlinks/hollow-knight/a/Talisman", "Talisman", Some(("steam:367520", "Hollow Knight"))),
            ];
            let mut answers = [vec![called(other, name, None)], made];
            answers[0][0].popularity = Some(9_000);
            make_way_for_apps(typed, &mut answers);
            (answers[0].len(), answers[1].len())
        };
        assert_eq!(left("talisman", "flathub:org.example.Talisman", "Talisman"), (1, 1));
        assert_eq!(left("talisman", "github:someone/talisman", "talisman"), (1, 3));
        assert_eq!(left("talisman", "flathub:org.example.Talisman", "Talisman Studio"), (1, 3));
        let named = "balatro talisman";
        assert_eq!(left(named, "flathub:org.example.Talisman", "Balatro Talisman"), (1, 3), "the game is named");
    }

    #[test]
    fn a_name_is_meant_by_all_of_it_or_by_a_telling_beginning() {
        for (typed, name) in [
            ("steamodded", "Steamodded"),
            ("big wigs", "BigWigs"),
            ("ferram", "Ferram Aerospace Research"),
            ("Ferram aero-space", "Ferram Aero-Space Research"),
            ("bartender", "Bartender4"),
            ("clock", "Clock"),
        ] {
            assert!(is_meant(typed, name), "{typed}: {name}");
        }
        for (typed, name) in [
            ("steam", "Steamodded"),
            ("steam", "Steam Rails"),
            ("steamo", "Steamodded"),
            ("clock", "Balatro Clock"),
            ("discord", "My Discord"),
            ("art", "Art Box"),
            ("", "Anything"),
            ("!", "Anything"),
        ] {
            assert!(!is_meant(typed, name), "{typed}: {name}");
        }
        assert!(is_whole("Fools pack", "Fools-Pack") && !is_whole("reddit", "Reddit Jokers") && !is_whole("", ""));
    }

    #[test]
    fn add_ons_that_name_each_other_are_listed_once_each() {
        let round = vec![app("steam:1", Some("steam:2")), app("steam:2", Some("steam:1")), app("steam:3", None)];
        assert_eq!(placed("steam:1", round), said(&[("steam:1", false), ("steam:2", false), ("steam:3", false)]));
        // An add-on's add-on is under the game as well, and so is one that names itself
        // left where it is.
        let chain = vec![app("steam:12", Some("steam:11")), app("steam:11", Some("steam:1")), app("steam:1", None)];
        assert_eq!(placed("steam:1", chain), said(&[("steam:1", false), ("steam:12", true), ("steam:11", true)]));
        assert_eq!(placed("steam:9", vec![app("steam:9", Some("steam:9"))]), said(&[("steam:9", false)]));
    }
}
