//! What is known of a game for an older system: what kind it is, who made it, the year,
//! how many can play, and its name as it is written out.
//!
//! It is asked by the system and the name ([`of`]), or by the short word an arcade or
//! ScummVM game's file goes by ([`by_word`]). Files are named in many ways ("Lantern
//! Keeper, The (Europe) (Rev 1)", "lantern keeper"), so names are compared without their
//! articles, marks and remarks; where that leaves two games alike, nothing is said
//! rather than what may be the other's.
//!
//! The facts are in `data/game-facts.bin`, which `scripts/game_facts.py` distils from
//! libretro-database (CC BY-SA 4.0, and so is that file; the credit is in
//! `data/NOTICES.md`). Each system's part is unpacked when it is first asked for, and
//! kept: some milliseconds for the largest, so ask on a thread that draws nothing.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::{Arc, Mutex, OnceLock};

const FILE: &[u8] = include_bytes!("../../data/game-facts.bin");

/// The most one system's part may be, unpacked.
const LARGEST: u64 = 32 << 20;

/// The genres said, each with the kind of game it is (a key of
/// [`crate::categories::GAME_KINDS`]). In the script's order, which the file's numbers
/// go by.
pub const GENRES: [(&str, &str); 24] = [
    ("Survival horror", "adventure"),
    ("Point and click", "adventure"),
    ("Interactive fiction", "adventure"),
    ("Role-playing", "rpg"),
    ("Pinball", "arcade"),
    ("Fighting", "action"),
    ("Beat 'em up", "action"),
    ("Shoot 'em up", "shooter"),
    ("Shooter", "shooter"),
    ("Platform", "arcade"),
    ("Racing", "racing"),
    ("Sports", "sports"),
    ("Music", "kids"),
    ("Quiz", "puzzle"),
    ("Casino", "board"),
    ("Board game", "board"),
    ("Card game", "board"),
    ("Puzzle", "puzzle"),
    ("Strategy", "strategy"),
    ("Simulation", "simulation"),
    ("Educational", "kids"),
    ("Party games", "kids"),
    ("Adventure", "adventure"),
    ("Action", "action"),
];

/// What is known of one game. What is not known is empty, or 0.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// Its name written out, without region or version.
    pub name: String,
    /// One of [`GENRES`], in English.
    pub genre: &'static str,
    /// A key of [`crate::categories::GAME_KINDS`].
    pub kind: &'static str,
    /// Who made it; where only that is known, who published it.
    pub maker: String,
    /// When it first came out.
    pub year: u16,
    /// The most that can play at once.
    pub players: u8,
    /// It is said to be for adults. (That it is not is never said: few games are marked.)
    pub adult: bool,
}

/// What a short word stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Word {
    Game(Facts),
    /// No game, but what a machine starts from.
    Starts,
}

#[derive(Default)]
struct Part {
    makers: Vec<Box<str>>,
    names: Vec<Box<str>>,
    /// Maker, genre, year and players of each.
    rest: Vec<(u16, u8, u16, u8)>,
    /// Where a name is, by how it is compared; `None` for one that several games share.
    strict: HashMap<String, Option<u32>>,
    loose: HashMap<String, Option<u32>>,
    words: HashMap<Box<str>, u32>,
}

/// The parts in the file, by system.
fn parts() -> &'static HashMap<&'static str, &'static [u8]> {
    static PARTS: OnceLock<HashMap<&str, &[u8]>> = OnceLock::new();
    PARTS.get_or_init(|| listed(FILE))
}

fn listed(file: &[u8]) -> HashMap<&str, &[u8]> {
    let Some(end) = file.windows(2).position(|two| two == b"\n\n") else { return HashMap::new() };
    let (list, parts) = (std::str::from_utf8(&file[..end]).unwrap_or_default(), &file[end + 2..]);
    let one = |line: &'_ str| -> Option<(usize, usize)> {
        let mut cells = line.split('\t').skip(1).map(str::parse::<usize>);
        Some((cells.next()?.ok()?, cells.next()?.ok()?))
    };
    let mut found = HashMap::new();
    for line in list.lines().skip(1) {
        let part = one(line).and_then(|(at, long)| parts.get(at..at.checked_add(long)?));
        if let (Some(part), Some(key)) = (part, line.split('\t').next()) {
            found.insert(key, part);
        }
    }
    found
}

fn read(packed: &[u8]) -> Option<Part> {
    let mut text = String::new();
    flate2::read::GzDecoder::new(packed).take(LARGEST).read_to_string(&mut text).ok()?;
    let mut lines = text.split('\n');
    let mut cells = || Some(lines.next()?.split('\t'));
    let (makers, words, names) = (cells()?, cells()?, cells()?);
    let numbers =
        [cells()?, cells()?, cells()?, cells()?].map(|cells| cells.map(|cell| cell.parse::<u16>().unwrap_or(0)));
    let [maker, genre, year, players] = numbers;
    let rest = maker.zip(genre).zip(year.zip(players));
    let mut part = Part {
        makers: makers.map(Box::from).collect(),
        names: names.map(Box::from).collect(),
        rest: rest.map(|((maker, genre), (year, players))| (maker, genre as u8, year, players as u8)).collect(),
        ..Part::default()
    };
    for (word, at) in words.filter(|word| !word.is_empty()).zip(0..) {
        part.words.insert(word.to_lowercase().into(), at);
    }
    for (name, at) in part.names.iter().zip(0..) {
        // (Two sets of one arcade game have one name, and what is said of both is so.)
        let same =
            |other: u32| part.names[other as usize] == *name && part.rest[other as usize] == part.rest[at as usize];
        for (key, map) in [(strict(name), &mut part.strict), (loose(name), &mut part.loose)] {
            if key.is_empty() {
                continue;
            }
            map.entry(key).and_modify(|known| *known = known.filter(|other| same(*other))).or_insert(Some(at));
        }
    }
    (part.names.len() == part.rest.len()).then_some(part)
}

/// A system's part, unpacked once.
fn part(system: &str) -> Option<Arc<Part>> {
    static KEPT: Mutex<Option<HashMap<&'static str, Arc<Part>>>> = Mutex::new(None);
    let (key, packed) = parts().get_key_value(system)?;
    // (Unpacked while the others wait: they would do the same work.)
    let mut kept = KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let kept = kept.get_or_insert_with(HashMap::new);
    if let Some(part) = kept.get(key) {
        return Some(part.clone());
    }
    let part = Arc::new(read(packed)?);
    kept.insert(key, part.clone());
    Some(part)
}

/// The words of a name without its remarks "(Europe)" and "[!]", in small letters, with
/// accents taken off the letters that carry them.
fn words(name: &str) -> Vec<String> {
    let mut plain = String::new();
    let mut deep = 0;
    for c in name.chars() {
        match c {
            '(' | '[' => deep += 1,
            ')' | ']' => deep = (deep - 1).max(0),
            _ if deep > 0 => {}
            // ("Keeper's" is one word, and "Keepers" the same.)
            '\'' | '’' | '`' | '.' => {}
            '&' | '+' => plain.push_str(" and "),
            _ => plain.extend(c.to_lowercase().map(without_accent)),
        }
    }
    plain.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(String::from).collect()
}

fn without_accent(c: char) -> char {
    match c {
        'à'..='å' | 'ā' => 'a', // (not shown)
        'ç' | 'č' => 'c',
        'è'..='ë' | 'ē' | 'ě' => 'e', // (not shown)
        'ì'..='ï' | 'ī' => 'i',       // (not shown)
        'ñ' => 'n',
        'ò'..='ö' | 'ø' | 'ō' => 'o', // (not shown)
        'ù'..='ü' | 'ū' => 'u',       // (not shown)
        'ý' | 'ÿ' => 'y',
        _ => c,
    }
}

/// How a name is compared first: its letters and digits.
fn strict(name: &str) -> String {
    words(name).concat()
}

/// And then: without articles, and with "II" as 2.
fn loose(name: &str) -> String {
    let number = |word: String| -> String {
        // (Not I, V and X: those are letters as often.)
        let numbers = ["ii", "iii", "iv", "vi", "vii", "viii", "ix", "xi", "xii", "xiii"]; // (not shown)
        let which = [2, 3, 4, 6, 7, 8, 9, 11, 12, 13];
        numbers.iter().position(|one| *one == word).map_or(word, |at| which[at].to_string())
    };
    words(name).into_iter().filter(|word| !matches!(word.as_str(), "the" | "a" | "an")).map(number).collect()
}

impl Part {
    fn at(&self, at: u32) -> Option<Facts> {
        let at = at as usize;
        let (maker, genre, year, players) = *self.rest.get(at)?;
        // (128 and more: it is for adults.)
        let said = usize::from(genre & 127).checked_sub(1).and_then(|genre| GENRES.get(genre));
        let (genre_said, kind) = said.copied().unwrap_or_default();
        Some(Facts {
            name: self.names.get(at)?.to_string(),
            genre: genre_said,
            kind,
            maker: self.makers.get(usize::from(maker)).map(|maker| maker.to_string()).unwrap_or_default(),
            year,
            players,
            adult: genre & 128 != 0,
        })
    }

    fn named(&self, name: &str) -> Option<Facts> {
        // (Alike to the letter counts for more; but where that is two games, a freer look
        // finds the same two.)
        let at = match self.strict.get(&strict(name)) {
            Some(at) => *at,
            None => self.loose.get(&loose(name)).copied().flatten(),
        };
        self.at(at?).filter(|facts| !facts.name.is_empty())
    }
}

/// What is known of the game of this name for a system (a [`super::System`]'s key).
/// `None` where it is not known, or where two games are called that.
pub fn of(system: &str, name: &str) -> Option<Facts> {
    part(system)?.named(name)
}

/// What the short word stands for that an arcade game's zip ("arcade") or a game in
/// ScummVM ("scummvm") goes by.
pub fn by_word(system: &str, word: &str) -> Option<Word> {
    let part = part(system)?;
    let facts = part.at(*part.words.get(word.to_lowercase().as_str())?)?;
    Some(if facts.name.is_empty() { Word::Starts } else { Word::Game(facts) })
}

/// The same for a game that was found: by its name, or by the short word its file goes by
/// where the system has those.
pub fn of_game(game: &super::Found) -> Option<Facts> {
    let by_its_word = || match by_word(game.system.key, &super::stem(&game.path)) {
        Some(Word::Game(facts)) => Some(facts),
        _ => None,
    };
    match game.system.key {
        "arcade" | "scummvm" => by_its_word().or_else(|| of(game.system.key, &game.name)), // (not shown)
        system => of(system, &game.name),
    }
}

/// The systems something is known for, by their keys.
pub fn systems() -> HashSet<&'static str> {
    parts().keys().copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use std::io::Write;

    fn packed(text: &str) -> Vec<u8> {
        let mut to = GzEncoder::new(Vec::new(), flate2::Compression::fast());
        to.write_all(text.as_bytes()).unwrap();
        to.finish().unwrap()
    }

    /// A name and a word, and the numbers of a maker and a genre, a year and players.
    type Game = (&'static str, &'static str, u16, u16, u16, u16);

    fn made(games: &[Game]) -> Part {
        let column = |of: &dyn Fn(&Game) -> String| games.iter().map(of).collect::<Vec<_>>().join("\t");
        let lines = [
            "\tHarbour Works\tMoss & Kite".to_string(),
            column(&|game| game.1.to_string()),
            column(&|game| game.0.to_string()),
            column(&|game| game.2.to_string()),
            column(&|game| game.3.to_string()),
            column(&|game| game.4.to_string()),
            column(&|game| game.5.to_string()),
        ];
        read(&packed(&lines.join("\n"))).unwrap()
    }

    #[test]
    fn a_game_is_known_however_its_file_writes_its_name() {
        let part = made(&[
            ("The Lantern Keeper - Second Light", "", 1, 4, 1994, 2),
            ("Salt & Ember II", "", 2, 10, 1996, 1),
            ("Pokémoss", "", 0, 0, 1999, 0),
        ]);
        for name in [
            "The Lantern Keeper - Second Light",
            "Lantern Keeper, The - Second Light (Europe) (Rev 1) [!]",
            "lantern keeper: second light",
            "Lantern_Keeper_Second_Light",
        ] {
            assert_eq!(part.named(name).map(|facts| facts.year), Some(1994), "{name}");
        }
        let two = part.named("Salt and Ember 2 (USA)").unwrap();
        assert_eq!((two.name.as_str(), two.maker.as_str(), two.genre), ("Salt & Ember II", "Moss & Kite", "Platform"));
        assert_eq!((two.kind, two.players, two.adult), ("arcade", 1, false));
        assert_eq!(part.named("POKEMOSS").unwrap().name, "Pokémoss");
        // Another game of the same row is another game.
        for name in ["Salt & Ember", "Salt & Ember III", "Lantern Keeper", "", "(Europe)", "The"] {
            assert_eq!(part.named(name), None, "{name}");
        }
    }

    #[test]
    fn of_two_games_called_alike_nothing_is_said() {
        let part = made(&[
            ("The Orbit", "", 1, 4, 1994, 2),
            ("An Orbit", "", 2, 10, 1984, 1),
            ("Kite!", "", 1, 4, 1994, 2),
            ("Kite", "", 2, 4, 1994, 2),
        ]);
        assert_eq!(part.named("Orbit"), None);
        assert_eq!(part.named("The Orbit (Japan)").unwrap().year, 1994);
        assert_eq!(part.named("Kite"), None);
    }

    #[test]
    fn a_short_word_is_a_game_or_what_a_machine_starts_from() {
        let part = made(&[("Tidewater", "tidew", 1, 8, 1987, 2), ("", "harbios", 0, 0, 0, 0)]);
        assert_eq!(part.words.len(), 2);
        assert_eq!(part.at(part.words["tidew"]).unwrap().name, "Tidewater");
        assert_eq!(part.named(""), None);
        assert_eq!(part.at(part.words["harbios"]).unwrap().name, "");
    }

    #[test]
    fn a_broken_file_says_nothing() {
        assert!(listed(b"no list at all").is_empty());
        let file = b"x\ngood\t0\t2\nfar\t1\t99\nlong\t1\t18446744073709551615\nodd\n\nab";
        assert_eq!(listed(file).into_iter().collect::<Vec<_>>(), [("good", b"ab".as_slice())]);
        assert!(read(b"not packed").is_none());
        assert!(read(&packed("a\tb\n\nOne\tTwo\n1\n1\n1\n1")).is_none(), "fewer makers than games");
        // (A number of no maker and no genre there is.)
        let part = read(&packed("a\n\nOne\n9\n99\n1990\n1")).unwrap();
        let one = part.named("One").unwrap();
        assert_eq!((one.maker.as_str(), one.genre, one.year), ("", "", 1990));
    }

    #[test]
    fn the_file_that_is_carried_is_whole() {
        for key in systems() {
            assert!(crate::retro::system(key).is_some(), "{key}");
            let part = part(key).unwrap_or_else(|| panic!("{key} cannot be read"));
            assert!(!part.names.is_empty(), "{key}");
            for (maker, genre, year, _) in &part.rest {
                assert!(usize::from(*maker) < part.makers.len() && usize::from(genre & 127) <= GENRES.len());
                assert!(*year == 0 || (1950..=2100).contains(year), "{key} {year}");
            }
        }
        // A few games anyone can look up.
        let tetris = of("gb", "Tetris (World) (Rev 1)").unwrap();
        assert_eq!((tetris.name.as_str(), tetris.genre), ("Tetris", "Puzzle"));
        assert!(matches!(by_word("arcade", "neogeo"), Some(Word::Starts)));
        assert!(matches!(by_word("arcade", "PACMAN"), Some(Word::Game(facts)) if facts.year == 1980));
        assert_eq!(by_word("arcade", "glasswing"), None);
        assert_eq!(of("no such system", "Tetris"), None);
        assert!(GENRES.iter().all(|(_, kind)| crate::categories::GAME_KINDS.iter().any(|known| known.key == *kind)));
    }
}
