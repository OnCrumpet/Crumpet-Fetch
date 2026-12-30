//! The made-up games of the demo that come from no shop's shelf: itch.io's and FreeToGame's
//! as those two write their lists, a shelf of the person's own console games, and games that
//! two other launchers have. All of it is invented, so that a client's screens can be seen,
//! and shown to others, without a network and without anything of this device's.

use crate::account::{ItchAccount, ItchFiles, ItchGame, ItchSystems, ItchUpload};
use crate::elsewhere::{Ask, Launcher, Through};
use crate::error::Result;
use crate::games::Copy;
use crate::model::{AppId, SourceKind};
use crate::retro::facts::Facts;
use crate::retro::starts::{Get, Missing, Start, RETROARCH};
use crate::retro::{self, Found, Shelf};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

struct OnItch {
    key: &'static str,
    number: u64,
    name: &'static str,
    about: &'static str,
    maker: &'static str,
    /// As itch.io's feed names it, and as its list of that kind is called.
    genre: (&'static str, &'static str),
    /// In cents: the usual price and today's.
    usual: u64,
    now: u64,
    /// In the list of games for this old console, and in no other.
    console: &'static str,
}

const ITCH: [OnItch; 4] = [
    OnItch {
        key: "tarnlight/marrowmere",
        number: 900_001,
        name: "Marrowmere",
        about: "Row between drowned villages and light their lamps again. (Fictional game.)",
        maker: "Tarnlight",
        genre: ("Adventure", "genre-adventure"),
        usual: 0,
        now: 0,
        console: "",
    },
    OnItch {
        key: "quincewood/paper-lighthouse",
        number: 900_002,
        name: "Paper Lighthouse",
        about: "A small puzzle about folding a coast until every ship is home. (Fictional game.)",
        maker: "Quincewood",
        genre: ("Puzzle", "genre-puzzle"),
        usual: 500,
        now: 300,
        console: "",
    },
    // The one the made-up account owns.
    OnItch {
        key: "hollowreed/the-ninth-ferry",
        number: 900_003,
        name: "The Ninth Ferry",
        about: "Eight ferries came back. You sell the tickets for the next one. (Fictional game.)",
        maker: "Hollowreed",
        genre: ("Role Playing", "genre-rpg"),
        usual: 800,
        now: 800,
        console: "",
    },
    OnItch {
        key: "tarnlight/pocket-comet",
        number: 900_004,
        name: "Pocket Comet",
        about: "Steer a comet with two buttons. (Fictional game.)",
        maker: "Tarnlight",
        genre: ("Action", "genre-action"),
        usual: 0,
        now: 0,
        console: "tag-gameboy-rom", // (not shown)
    },
];

const OWNED: &str = "hollowreed/the-ninth-ferry";

fn dollars(cents: u64) -> String {
    format!("${}.{:02}", cents / 100, cents % 100)
}

impl OnItch {
    /// (Drawn by the demo, as every address of this kind is.)
    fn picture(&self) -> String {
        format!("https://img.itch.zone/demo/{}/docs/screenshot-1.png", self.key.split('/').nth(1).unwrap_or_default())
    }

    fn page(&self) -> String {
        crate::source::itch::page(self.key).unwrap_or_default()
    }

    fn cut(&self) -> u64 {
        ((self.usual - self.now) * 100).checked_div(self.usual).unwrap_or(0)
    }

    /// As a feed has it.
    fn item(&self) -> String {
        let yes = |on: bool| if on { "yes" } else { "no" };
        let sale = match self.cut() {
            0 => String::new(),
            cut => format!(
                "<discountpercent>{cut}</discountpercent><fullPrice>{}</fullPrice><saleends>{} 18:00:00</saleends>",
                dollars(self.usual),
                crate::model::date_from_unix(crate::library::now_unix() as i64 + 5 * 86_400)
            ),
        };
        format!(
            "<item><guid>{page}</guid><title>{name} [{genre}]</title><plainTitle>{name}</plainTitle><link>{page}</link>\
             <description><![CDATA[{about}]]></description><imageurl>{picture}</imageurl><price>{price}</price>{sale}\
             <platforms><windows>{windows}</windows><linux>{linux}</linux><osx>no</osx></platforms>\
             <pubDate>Tue, 01 Dec 2026 10:00:00 GMT</pubDate></item>",
            page = self.page(),
            name = self.name,
            genre = self.genre.0,
            about = self.about,
            picture = self.picture(),
            price = dollars(self.now),
            windows = yes(self.console.is_empty()),
            linux = yes(self.console.is_empty()),
        )
    }

    /// As its `data.json` has it.
    fn data(&self) -> Value {
        let mut said = json!({
            "id": self.number, "title": self.name, "tags": [self.genre.0, "Short"],
            "authors": [{ "name": self.maker }], "cover_image": self.picture(),
            "links": { "self": self.page() },
        });
        if self.now > 0 {
            said["price"] = json!(dollars(self.now));
        }
        if self.cut() > 0 {
            let day = crate::model::date_from_unix(crate::library::now_unix() as i64 + 5 * 86_400);
            said["original_price"] = json!(dollars(self.usual));
            said["sale"] = json!({ "rate": self.cut(), "end_date": format!("{day} 18:00:00") });
        }
        said
    }
}

/// A game on FreeToGame, as its list says it.
struct Free {
    id: u64,
    name: &'static str,
    /// What its page's address ends in.
    word: &'static str,
    about: &'static str,
    genre: &'static str,
    maker: &'static str,
    platform: &'static str,
    released: &'static str,
}

const FREE: [Free; 4] = [
    Free {
        id: 91_001,
        name: "Harbour of Many",
        word: "harbour-of-many",
        about: "Forty players run one busy harbour, and nobody is in charge. (Fictional game.)",
        genre: "Strategy",
        maker: "Low Tide Games",
        platform: "PC (Windows), Web Browser",
        released: "2026-11-20",
    },
    Free {
        id: 91_002,
        name: "Kitebound",
        word: "kitebound",
        about: "Races between kites over a town that moves its washing lines. (Fictional game.)",
        genre: "Racing",
        maker: "Wren & Ash",
        platform: "Web Browser",
        released: "2026-10-02",
    },
    Free {
        id: 91_003,
        name: "Mossfall Online",
        word: "mossfall-online",
        about: "A slow world to explore with friends, one valley a season. (Fictional game.)",
        genre: "MMORPG",
        maker: "Quince",
        platform: "PC (Windows)",
        released: "2026-08-14",
    },
    Free {
        id: 91_004,
        name: "Thimble Cards",
        word: "thimble-cards",
        about: "A card game played in the time it takes to boil water. (Fictional game.)",
        genre: "Card Game",
        maker: "Tarn Studio",
        platform: "Web Browser",
        released: "2025-12-09",
    },
];

/// What the made-up itch.io and FreeToGame answer. `None` for any other address.
pub(super) fn get(url: &str) -> Option<String> {
    if url == "https://www.freetogame.com/api/games" {
        let one = |game: &Free| {
            let Free { id, name, word, about, genre, maker, platform, released } = game;
            json!({ "id": id, "title": name, "short_description": about, "genre": genre, "platform": platform,
                "publisher": maker, "developer": maker, "release_date": released,
                "thumbnail": format!("https://www.freetogame.com/g/{id}/docs/screenshot-1.png"),
                "freetogame_profile_url": format!("https://www.freetogame.com/{word}") })
        };
        return Some(Value::Array(FREE.iter().map(one).collect()).to_string());
    }
    if let Some(page) = url.strip_suffix("/data.json") {
        return ITCH.iter().find(|game| game.page() == page).map(|game| game.data().to_string());
    }
    let list = url.strip_prefix("https://itch.io/games/")?.strip_suffix(".xml")?;
    let has = |part: &str| list.split('/').any(|one| one == part);
    let wanted = |game: &&OnItch| {
        let system = !has("platform-osx") && !has("platform-android");
        let kind = match () {
            _ if !game.console.is_empty() => return has(game.console),
            _ if list.contains("tag-") => false,
            _ if has("free") => game.now == 0,
            _ if has("on-sale") => game.cut() > 0,
            _ if list.contains("genre-") => has(game.genre.1),
            _ => true,
        };
        system && kind
    };
    let items: String = ITCH.iter().filter(wanted).map(OnItch::item).collect();
    Some(format!("<?xml version=\"1.0\"?><rss version=\"2.0\"><channel>{items}</channel></rss>"))
}

/// The itch.io account of somebody made up, who bought one of the games there. For a client
/// that shows the demo as signed in: `Catalog::set_itch` takes it, with [`itch_files`].
pub fn itch_account() -> ItchAccount {
    let owned = |game: &OnItch| ItchGame {
        key: game.key.to_string(),
        id: game.number,
        download_key: 77,
        title: game.name.to_string(),
        about: game.about.to_string(),
        maker: game.maker.to_string(),
        cover: game.picture(),
        kind: "game".to_string(),
        systems: ItchSystems { windows: true, linux: true, ..Default::default() },
        ..ItchGame::default()
    };
    ItchAccount { name: "Ada".to_string(), owned: ITCH.iter().filter(|game| game.key == OWNED).map(owned).collect() }
}

/// The files of the made-up itch.io's games. They can be offered; there is nothing to fetch.
pub fn itch_files() -> Arc<dyn ItchFiles> {
    struct Files;
    impl ItchFiles for Files {
        fn files(&self, game: u64, _: Option<u64>) -> Result<Vec<ItchUpload>> {
            let Some(game) = ITCH.iter().find(|one| one.number == game && one.console.is_empty()) else {
                return Ok(Vec::new());
            };
            let one = |id: u64, system: &str, systems: ItchSystems| ItchUpload {
                id: game.number * 10 + id,
                file: format!("{}-{system}.zip", game.name.to_lowercase().replace(' ', "-")),
                size: 48_300_000,
                systems,
                version: "1.2 (2026-12-01)".to_string(),
                published: "2026-12-01".to_string(),
                ..ItchUpload::default()
            };
            Ok(vec![
                one(1, "linux", ItchSystems { linux: true, ..Default::default() }), // (not shown)
                one(2, "windows", ItchSystems { windows: true, ..Default::default() }), // (not shown)
            ])
        }
    }
    Arc::new(Files)
}

/// Where the made-up person keeps their own console games.
const FOLDER: &str = "/home/ada/Games"; // (not shown)

/// The person's own console games: system, file, name, and what is known of each (genre, kind,
/// maker, year, players).
type Own = (&'static str, &'static str, &'static str, (&'static str, &'static str, &'static str, u16, u8));
const OWN: [Own; 5] = [
    ("snes", "Lantern Reach.sfc", "Lantern Reach", ("Role-playing", "rpg", "Marlow Works", 1994, 1)),
    ("gb", "Tin Orchard.gb", "Tin Orchard", ("Puzzle", "puzzle", "Fenwick Soft", 1991, 2)),
    // Nothing here plays it: the program that would is to be had at the made-up Flathub.
    ("gc", "Saltglass Harbour.rvz", "Saltglass Harbour", ("Adventure", "adventure", "Marlow Works", 2003, 1)),
    ("psx", "Brass Meridian.chd", "Brass Meridian", ("Racing", "racing", "Orrery", 1998, 4)),
    ("dos", "Cellar of Clocks", "Cellar of Clocks", ("Point and click", "adventure", "Pale Lantern", 1993, 1)),
];

/// The made-up shelf of the person's own console games.
pub fn own_games() -> Shelf {
    let folder = PathBuf::from(FOLDER);
    let one = |own: &Own| {
        let system = retro::system(own.0)?;
        Some(Found { path: folder.join(own.0).join(own.1), system, name: own.2.to_string() })
    };
    let mut games: Vec<Found> = OWN.iter().filter_map(one).collect();
    games.sort_by_key(|game| game.name.to_lowercase());
    Shelf {
        games,
        unknown: vec![folder.join("Untitled disc.iso")],
        missing: vec![PathBuf::from("/run/media/ada/Drive")], // (not shown)
        too_many: false,
    }
}

/// What is known of one of them (see [`crate::Catalog::facts_of`]).
pub(crate) fn facts_of(game: &Found) -> Option<Facts> {
    let own = OWN.iter().find(|own| own.0 == game.system.key && own.2 == game.name)?;
    let (genre, kind, maker, year, players) = own.3;
    Some(Facts { name: own.2.to_string(), genre, kind, maker: maker.to_string(), year, players, adult: false })
}

/// The program the made-up shelf's GameCube game is missing, which the made-up Flathub has.
pub(super) const PLAYER: (&str, &str) = ("org.example.Glassbox", "Glassbox"); // (not shown)

/// What starts one of them, or what is missing: each of the ways it can be, for one of them.
pub(crate) fn start(game: &Found, whole_screen: bool) -> std::result::Result<Start, Missing> {
    match game.system.key {
        "gc" => Err(Missing::Program {
            system: game.system,
            get: Some(Get { id: "glassbox", name: PLAYER.1, app: AppId::new(SourceKind::Flathub, PLAYER.0) }), // (not shown)
            known: None,
        }),
        "psx" => Err(Missing::Parts(vec!["Brass Meridian (Track 2).bin".to_string()])),
        "dos" => Err(Missing::Which(vec!["CLOCKS.EXE".to_string(), "CELLAR.EXE".to_string()])),
        _ => Ok(Start {
            id: RETROARCH,
            name: "RetroArch",
            // (Does nothing, wherever there is one.)
            program: PathBuf::from("true"), // (not shown)
            args: whole_screen.then(|| "--fullscreen".to_string()).into_iter().collect(),
            note: String::new(),
        }),
    }
}

/// The games two other launchers have in the demo.
pub fn games_elsewhere() -> Vec<Copy> {
    let one = |launcher: Launcher, key: &str, name: &str, ask: Ask, hours: u64| {
        let mut copy = Copy::new(SourceKind::Elsewhere, format!("{}/{key}", launcher.word()), name);
        (copy.installed, copy.played) = (true, hours * 3600);
        copy.last = if hours > 0 { crate::library::now_unix().saturating_sub(hours * 86_400) } else { 0 };
        copy.icon = format!("https://demo.example/{key}/icon.png");
        copy.through = Some(Through::new(launcher, ask));
        copy
    };
    let heroic = |app: &str| Ask::Address(format!("heroic://launch/sideload/{app}")); // (not shown)
    vec![
        one(Launcher::Heroic, "windmill-line", "Windmill Line", heroic("windmill-line"), 6),
        one(Launcher::Heroic, "copperfin", "Copperfin", heroic("copperfin"), 0),
        one(Launcher::Lutris, "12", "Night Post", Ask::Words(vec!["lutris:rungameid/12".to_string()]), 31),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::platform::Platform;

    fn demo(preset: &str) -> Catalog {
        Catalog::demo(Platform::preset(preset).unwrap())
    }

    #[test]
    fn a_free_one_one_on_sale_and_one_owned_are_seen_at_itch() {
        let catalog = demo("linux-x64-debian");
        let row = |key: &str| -> Vec<String> {
            let itch = catalog.source(SourceKind::Itch).unwrap();
            let (apps, _) = itch.shelf(key, 1).unwrap().unwrap_or_default();
            apps.into_iter().map(|app| app.name).collect()
        };
        assert_eq!((row("top").len(), row("sale"), row("puzzle")), (3, vec!["Paper Lighthouse".into()], row("sale")));
        let page = |key: &str| catalog.details(&AppId::new(SourceKind::Itch, key)).unwrap();
        assert_eq!(page("tarnlight/marrowmere").summary.price.as_deref(), Some("Free"));
        let sale = page("quincewood/paper-lighthouse").summary;
        assert_eq!((sale.price.as_deref(), sale.discount.map(|cut| cut.percent)), (Some("$3.00"), Some(40)));
        let files = |catalog: &Catalog| {
            let options = catalog.details(&AppId::new(SourceKind::Itch, OWNED)).unwrap().release.unwrap().options;
            options.iter().filter(|option| option.info.format == crate::asset::Format::ItchGame).count()
        };
        assert_eq!(files(&catalog), 0, "signed out it only has its page");
        catalog.set_itch(itch_account().owned, Some(itch_files()));
        assert_eq!(files(&catalog), 1);
        let old: Vec<String> = catalog.console_games("gb", 5).into_iter().map(|app| app.name).collect();
        assert_eq!(old, ["Pocket Comet"]);
    }

    /// Each new source has a switch every client is given, and it reaches every road.
    #[test]
    fn a_switch_takes_a_source_out_of_every_list() {
        let mut catalog = demo("windows-x64");
        // (A search at itch.io is of what the person owns there.)
        catalog.set_itch(itch_account().owned, Some(itch_files()));
        for (kind, name) in [(SourceKind::Itch, "ninth ferry"), (SourceKind::FreeToGame, "kitebound")] {
            let roads = |catalog: &Catalog| {
                let of = |apps: Vec<crate::model::AppSummary>| apps.iter().any(|app| app.id.source == kind);
                let rows = |rows: Vec<crate::index::Section>| rows.into_iter().any(|row| of(row.apps));
                [
                    of(catalog.search(name).apps),
                    of(catalog.browse(kind, 10)),
                    rows(catalog.collections(10)) || rows(catalog.later_collections(10)),
                    rows(catalog.category_lists("Games", 10)),
                    rows(catalog.category_lists_from(kind, "Games", 10)),
                    of(catalog.console_games("gb", 10)),
                    // (Not asked where it is off.)
                    rows(catalog.more_collections(kind, 0, 10).ok().flatten().unwrap_or_default()),
                ]
            };
            catalog.disabled.clear();
            // (FreeToGame is on its own shelves and in a search, and in no list of all stores.)
            let itch = kind == SourceKind::Itch;
            assert_eq!(roads(&catalog), [true, itch, itch, itch, itch, itch, true], "{kind:?}");
            assert!(catalog.active_sources().contains(&kind));
            let mut switches = crate::switches::Switches::default();
            switches.set_source(kind, false);
            catalog.disabled = switches.disabled();
            assert_eq!(roads(&catalog), [false; 7], "{kind:?}");
        }
        let all = catalog.sources_to_switch();
        for kind in [SourceKind::Itch, SourceKind::FreeToGame, SourceKind::Elsewhere, SourceKind::Retro] {
            assert_eq!(all.iter().filter(|one| **one == kind).count(), 1, "{kind:?}");
        }
        assert!(!demo("android-arm64").sources_to_switch().contains(&SourceKind::Elsewhere));
    }

    /// Each of the ways one of the person's own games can be, and nothing of this device's.
    #[test]
    fn the_shelf_has_a_game_that_starts_and_one_whose_program_is_to_be_had() {
        let catalog = demo("linux-x64-debian");
        let here = catalog.players(&crate::dirs::Dirs::for_current_user());
        let kept = crate::retro::kept::Kept::default();
        let shelf = own_games();
        assert_eq!(shelf.games.len(), OWN.len());
        let start = |key: &str| {
            let game = shelf.games.iter().find(|game| game.system.key == key).unwrap();
            assert!(catalog.facts_of(game).is_some_and(|facts| facts.year > 1980 && !facts.genre.is_empty()));
            here.start(&kept, game, false)
        };
        assert_eq!(start("snes").unwrap().name, "RetroArch");
        let missing = start("gc").unwrap_err();
        assert_eq!(missing.words(), "Glassbox plays GameCube games, and is not on this device yet.");
        let page = catalog.details(&missing.get().unwrap().app).unwrap();
        assert!(!page.release.unwrap().options.is_empty(), "it can be installed from its page");
        assert!(matches!(start("dos"), Err(Missing::Which(_))) && matches!(start("psx"), Err(Missing::Parts(_))));
    }
}
