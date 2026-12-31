//! Wikidata: the item an app is, found by an id the app already has, and what the item
//! says: who made it and published it, when it came out, its series, its website, its
//! age ratings, a game's genres, engine and composers, how it is played and by how many,
//! its trailer, what critics gave it, and the ids other places know it by (HowLongToBeat,
//! Repology, SteamGridDB, IsThereAnyDeal, IGDB, its channel at YouTube, its Wikipedia
//! articles).
//!
//! Awards are left out: a well-known game has a dozen and more (Hades, Cyberpunk 2077), a
//! magazine's joke among them, and nothing says which count.
//!
//! * The item holding an id: `api.php?action=query&list=search&srsearch=haswbstatement:P1733=1091500`
//!   (CirrusSearch's statement keyword; `|` between statements is "or").
//! * The item itself: `api.php?action=wbgetentities&ids=Q…&props=claims|labels|descriptions|aliases|sitelinks`.
//! * Names of the items it points to: `wbgetentities&props=labels`.
//! * By name, where no id matched: `api.php?action=wbsearchentities&search=…`.
//!
//! Wikidata's data is CC0. Wikimedia asks clients to name themselves with a way to
//! reach their makers (`http::CLIENT`), to ask one thing at a time, and to keep what
//! they were told; all three are done.
//!
//! HowLongToBeat has no interface for others and is not read: its id gives a link to
//! its page, nothing more.
//!
//! [Run against wikidata.org on 2026-12-13 for Cyberpunk 2077, Heroes of Might and
//! Magic III's GOG page, Hades, Kodi, Firefox and Heroic Games Launcher.]

use super::{plain_name, Candidate, Choice, Credit, Known, Matched, CC0};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const API: &str = "https://www.wikidata.org/w/api.php";
const NO_ID: &str = "a Wikidata item without its id"; // (not shown)

/// What Wikidata says of the item an app was matched to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    /// The item, `Q3182559`.
    pub item: String,
    /// Its name in the person's language, else in English.
    pub name: String,
    /// Wikidata's line about it ("2020 video game"), in the same language.
    pub description: String,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    /// When it first came out: `2020-12-10`, or `2020-12` or `2020` where only that
    /// much is known. Empty where nothing is.
    pub released: String,
    /// The series it is part of ("Cyberpunk").
    pub series: Vec<String>,
    /// Its official website.
    pub website: String,
    /// What the rating boards say: shown, never used to filter (Family mode goes by the
    /// app's own store).
    pub ratings: Vec<AgeRating>,
    /// A game's genres, the first few, in the person's language ("real-time strategy").
    #[serde(default)]
    pub genres: Vec<String>,
    /// How it is played: [`MODES`]' names, in English.
    #[serde(default)]
    pub modes: Vec<String>,
    /// What a game is made with ("Unreal Engine 4"), the first few.
    #[serde(default)]
    pub engines: Vec<String>,
    /// Who wrote a game's music, the first few.
    #[serde(default)]
    pub composers: Vec<String>,
    /// How many can play a game.
    #[serde(default)]
    pub players: Option<Players>,
    /// A link to a game's trailer on YouTube, empty where none is known. Nothing is to be
    /// loaded from there until the person asks for it.
    #[serde(default)]
    pub trailer: String,
    /// What critics gave it on average.
    #[serde(default)]
    pub score: Option<Score>,
    /// A link to its page at HowLongToBeat, which is all that is taken from there.
    pub how_long_to_beat: String,
    pub ids: OtherIds,
    /// Not every maker's channel at YouTube could be asked for just now: `ids.youtube` may
    /// lack some, and is worth asking for again soon.
    #[serde(skip)]
    pub channels_unsure: bool,
    /// Its articles on Wikipedia, by language (`en` → `Cyberpunk 2077`): only the
    /// person's language and English are asked for.
    pub wikipedia: BTreeMap<String, String>,
    /// Wikidata calls it a video game.
    pub game: bool,
    pub credit: Credit,
}

/// One rating board's word on a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgeRating {
    /// "PEGI", "ESRB", "USK".
    pub board: String,
    /// The rating as the board writes it: "PEGI 18", "Mature 17+".
    pub rating: String,
    /// The youngest age it is for, where the rating says one.
    pub age: Option<u8>,
}

/// How many can play a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Players {
    /// The fewest, where that is said.
    pub fewest: Option<u32>,
    pub most: u32,
}

/// What critics gave a game on average, by a site that gathers their reviews.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Score {
    /// Of a hundred.
    pub score: u8,
    /// Who gathered them: "OpenCritic".
    pub by: String,
    /// How many reviews it is of, where that is said.
    pub reviews: Option<u32>,
}

/// The ids other places know the item by, as Wikidata holds them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OtherIds {
    pub steam: Option<String>,
    /// GOG's product id, where the item says it beside the page.
    pub gog: Option<String>,
    pub gog_page: Option<String>,
    pub flathub: Option<String>,
    pub repository: Option<String>,
    pub fdroid: Option<String>,
    pub winget: Option<String>,
    pub how_long_to_beat: Option<String>,
    /// The project's name at Repology.
    pub repology: Option<String>,
    pub steamgriddb: Option<String>,
    /// IsThereAnyDeal's name for it (`cyberpunk-2077`).
    pub itad: Option<String>,
    /// IGDB's numbers for it (`113112`), which Twitch knows its games by too (see
    /// [`crate::live`]). More than one where Wikidata files its editions together:
    /// they are all the same game, so all are kept, unlike the ids above.
    pub igdb: Vec<String>,
    /// Where its videos may be found on YouTube (see [`crate::videos`]): its own channels,
    /// or for a game that has none those of whoever made and published it.
    pub youtube: Vec<Channel>,
}

/// A channel at YouTube.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Channel {
    /// Its id (`UC` and 22 more letters).
    pub id: String,
    /// It is its maker's or publisher's, and so about their other games too.
    pub makers: bool,
}

/// What identifying an app came to: the item, or else what it might be.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub identity: Option<Identity>,
    pub candidates: Vec<Candidate>,
}

// The properties read. (Their numbers, not shown.)
const INSTANCE_OF: &str = "P31"; // (not shown)
const STEAM: &str = "P1733"; // (not shown)
const GOG_PAGE: &str = "P2725"; // (not shown)
const GOG_PRODUCT: &str = "P12727"; // (not shown)
const FLATHUB: &str = "P4655"; // (not shown)
const REPOSITORY: &str = "P1324"; // (not shown)
const FDROID: &str = "P3597"; // (not shown)
const WINGET: &str = "P12025"; // (not shown)
const WEBSITE: &str = "P856"; // (not shown)
const DEVELOPER: &str = "P178"; // (not shown)
const PUBLISHER: &str = "P123"; // (not shown)
const RELEASED: &str = "P577"; // (not shown)
const INCEPTION: &str = "P571"; // (not shown)
const SERIES: &str = "P179"; // (not shown)
const HLTB: &str = "P2816"; // (not shown)
const REPOLOGY: &str = "P6931"; // (not shown)
const STEAMGRIDDB: &str = "P12561"; // (not shown)
const ITAD: &str = "P12570"; // (not shown)
const GENRE: &str = "P136"; // (not shown)
const MODE: &str = "P404"; // (not shown)
const SCORE: &str = "P444"; // (not shown)
const ENGINE: &str = "P408"; // (not shown)
const COMPOSER: &str = "P86"; // (not shown)
const FEWEST_PLAYERS: &str = "P1872"; // (not shown)
const MOST_PLAYERS: &str = "P1873"; // (not shown)
const VIDEO: &str = "P1651"; // (not shown)
const ENDED: &str = "P582"; // (not shown)
const PLATFORM: &str = "P400"; // (not shown)
/// What a video on a game's item may be (its "object of statement has role"), the one to
/// show first. A video that says none of these is anything at all: a player's, a song.
/// [Of 75 videos on 50 games' items on 2026-12-29, 63 said one of these and 12 nothing.]
const TRAILERS: [&str; 9] = [
    "Q101002274", // (not shown) launch trailer
    "Q65972034",  // (not shown) video game trailer
    "Q99839991",  // (not shown) gameplay trailer
    "Q99840007",  // (not shown) cinematic trailer
    "Q110148429", // (not shown) story trailer
    "Q65552947",  // (not shown) announcement trailer
    "Q110153033", // (not shown) release date trailer
    "Q101002364", // (not shown) teaser trailer
    "",           // none said, and called a trailer in its title
];
/// The ways to play a game that are told, by item. The same names as the stores'.
pub const MODES: [(&str, &str); 3] = [("Q208850", "Single-player"), ("Q6895044", "Multiplayer"), ("Q1758804", "Co-op")]; // (not shown)
/// The sites that gather critics' reviews, the first that has a score counting. OpenCritic
/// goes first: its score is one for all a game's versions, Metacritic's is each version's.
/// [Seen on the items of nine games on 2026-12-29.]
const CRITICS: [(&str, &str); 3] =
    [("Q21039459", "OpenCritic"), ("Q150248", "Metacritic"), ("Q117190337", "Kritikanstvo")]; // (not shown)
const WINDOWS: &str = "Q1406"; // (not shown)
/// Fewer reviews than this say little.
const ENOUGH_REVIEWS: u32 = 5;
const IGDB: &str = "P5794"; // (not shown)
/// IGDB's number, said beside its name for the game.
const IGDB_NUMBER: &str = "P9043"; // (not shown)
/// The most of IGDB's numbers kept for one game.
const MOST_IGDB: usize = 5;
const YOUTUBE: &str = "P2397"; // (not shown)
/// The most channels at YouTube kept for one app, and the most makers asked for theirs.
const MOST_CHANNELS: usize = 3;
/// The boards whose ratings are read, by property: PEGI, ESRB, USK.
const BOARDS: [(&str, &str); 3] = [("P908", "PEGI"), ("P852", "ESRB"), ("P914", "USK")]; // (not shown)
/// What makes an item software or a game for matching by name: a developer, a
/// version, its code, a platform or system it runs on, or a store's id. A person, a
/// place or a word with the same name has none of these.
const SOFTWARE_LIKE: [&str; 9] = [DEVELOPER, "P348", REPOSITORY, "P400", "P306", STEAM, GOG_PAGE, FLATHUB, FDROID]; // (not shown)
/// What is never taken for the game itself when matching by name: downloadable
/// content, an expansion, a soundtrack, a demo, a mod.
const NOT_THE_GAME: [&str; 6] = ["Q1066707", "Q209163", "Q4176708", "Q100749465", "Q1755420", "Q865493"]; // (not shown)
/// The series that is called what its first game is (StarCraft).
const SERIES_OF_GAMES: &str = "Q7058673"; // (not shown)
const VIDEO_GAME: &str = "Q7889"; // (not shown)

/// `Q` and digits: a Wikidata item.
pub fn is_item(text: &str) -> bool {
    text.len() > 1 && text.starts_with('Q') && text[1..].chars().all(|c| c.is_ascii_digit())
}

/// What identifying an app depends on, to tell when to do it again.
pub fn inputs(known: &Known, language: &str, choice: Option<&Choice>) -> String {
    let choice = match choice {
        Some(Choice::Item(item)) => item.clone(),
        Some(Choice::None) => "none".to_string(),
        None => String::new(),
    };
    let ids = [
        &known.steam,
        &known.gog_page,
        &known.flathub,
        &known.fdroid,
        &known.winget,
        &known.repository,
        &known.website,
    ];
    let ids: Vec<&str> = ids.iter().map(|id| id.as_deref().unwrap_or("")).collect();
    // What is read of an item, by a number raised when more is: what was kept before
    // lacks the new part, and would for weeks.
    const READ: u8 = 4;
    format!(
        "{READ}|{}|{}|{}|{}|{choice}|{language}",
        known.name,
        known.developer,
        known.year.unwrap_or(0),
        ids.join(",")
    )
}

/// The two letters of a language, for Wikidata and Wikipedia (`pt-BR` is `pt`).
pub fn language_code(language: &str) -> String {
    let code = language.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    if code.len() >= 2 && code.len() <= 3 && code.chars().all(|c| c.is_ascii_lowercase()) {
        code
    } else {
        "en".to_string()
    }
}

/// The item an app is, and what it says; or, where nothing could be matched, what it
/// might be. `ask_repology`: whether Repology may be asked which project a package is of.
pub fn identify(
    http: &dyn Http,
    known: &Known,
    language: &str,
    choice: Option<&Choice>,
    ask_repology: bool,
) -> Result<Found> {
    let language = language_code(language);
    match choice {
        Some(Choice::None) => return Ok(Found::default()),
        Some(Choice::Item(item)) => {
            let entities = entities(http, std::slice::from_ref(item), &language)?;
            let identity = entities.first().map(|entity| read(http, entity, &language, Matched::Chosen)).transpose()?;
            return Ok(Found { identity, candidates: Vec::new() });
        }
        None => {}
    }
    for (statements, how) in hard_ids(known) {
        let items = holding(http, &statements)?;
        match items.as_slice() {
            [] => continue,
            [item] => {
                let entities = entities(http, std::slice::from_ref(item), &language)?;
                let identity = entities.first().map(|entity| read(http, entity, &language, how)).transpose()?;
                return Ok(Found { identity, candidates: Vec::new() });
            }
            // More than one item says it has this id: the one that goes by the app's
            // name, else none of them, for the person to choose from.
            several => {
                let entities = entities(http, several, &language)?;
                let named: Vec<&Value> = entities.iter().filter(|entity| named_as(entity, &known.name)).collect();
                if let [only] = named.as_slice() {
                    return Ok(Found { identity: Some(read(http, only, &language, how)?), candidates: Vec::new() });
                }
                let candidates = entities.iter().take(3).map(|entity| candidate(entity, &language)).collect();
                return Ok(Found { identity: None, candidates });
            }
        }
    }
    // A package of it, through the project Repology puts it in, which Wikidata's
    // items name (a package's own name, "supertuxkart-git", is not the app's).
    if ask_repology && !known.packages.is_empty() {
        if let Some((project, _)) = super::repology::project(http, known, &super::Ids::default())? {
            let items = holding(http, &[format!("{REPOLOGY}={project}")])?;
            if let [item] = items.as_slice() {
                let entities = entities(http, std::slice::from_ref(item), &language)?;
                let identity =
                    entities.first().map(|entity| read(http, entity, &language, Matched::Package)).transpose()?;
                return Ok(Found { identity, candidates: Vec::new() });
            }
        }
    }
    // Its website, which more than one thing may share (a maker's site): only an item
    // that also goes by the app's name.
    if let Some(website) = &known.website {
        let items = holding(http, &website_statements(website))?;
        if !items.is_empty() {
            let entities = entities(http, &items, &language)?;
            let named: Vec<&Value> =
                entities.iter().filter(|entity| named_as(entity, &known.name) && !excluded(entity)).collect();
            if let [only] = named.as_slice() {
                return Ok(Found {
                    identity: Some(read(http, only, &language, Matched::NameAndWebsite)?),
                    candidates: Vec::new(),
                });
            }
        }
    }
    by_name(http, known, &language)
}

/// The statements to look an app's item up by, each with how a match by it is
/// described: its stores' ids first, the address of its code last.
fn hard_ids(known: &Known) -> Vec<(Vec<String>, Matched)> {
    let mut ids = Vec::new();
    let one = |property: &str, value: &Option<String>| {
        value.as_ref().filter(|value| !value.contains(['|', ' ', '"'])).map(|value| vec![format!("{property}={value}")])
    };
    let wanted = [
        (one(STEAM, &known.steam), Matched::SteamId),
        (one(GOG_PAGE, &known.gog_page), Matched::GogId),
        (one(FLATHUB, &known.flathub), Matched::FlathubId),
        (one(FDROID, &known.fdroid), Matched::FDroidId),
        (one(WINGET, &known.winget), Matched::WingetId),
    ];
    for (statements, how) in wanted {
        if let Some(statements) = statements {
            ids.push((statements, how));
        }
    }
    if let Some(code) = known.repository.as_deref().and_then(super::code_address) {
        // As Wikidata's editors write it: with or without `.git` or a slash at the end.
        let lower = code.to_lowercase();
        let mut spellings = vec![code.clone(), format!("{code}.git"), format!("{code}/")];
        if lower != code {
            spellings.push(lower);
        }
        ids.push((spellings.iter().map(|url| format!("{REPOSITORY}={url}")).collect(), Matched::Repository));
    }
    ids
}

/// A website as Wikidata's editors write it: with or without `www.` or a slash at the
/// end, over https or http.
fn website_statements(url: &str) -> Vec<String> {
    let Some(domain) = super::domain(url) else { return Vec::new() };
    let mut spellings = vec![url.to_string()];
    for scheme in ["https", "http"] {
        for host in [domain.clone(), format!("www.{domain}")] {
            spellings.push(format!("{scheme}://{host}"));
            spellings.push(format!("{scheme}://{host}/"));
        }
    }
    spellings.dedup();
    spellings.into_iter().filter(|url| !url.contains(['|', ' ', '"'])).map(|url| format!("{WEBSITE}={url}")).collect()
}

/// The items holding any of these statements (at most five).
fn holding(http: &dyn Http, statements: &[String]) -> Result<Vec<String>> {
    if statements.is_empty() {
        return Ok(Vec::new());
    }
    let query = format!("haswbstatement:{}", statements.join("|"));
    let url = format!("{API}?action=query&list=search&srsearch={}&srlimit=5&srprop=&format=json", url_encode(&query));
    let answer: Value = serde_json::from_str(&super::get(http, &url)?)?;
    let hits = answer.pointer("/query/search").and_then(Value::as_array).ok_or_else(|| not_wikidata(&url))?;
    Ok(hits
        .iter()
        .filter_map(|hit| hit.get("title")?.as_str())
        .filter(|title| is_item(title))
        .map(str::to_string)
        .collect())
}

fn not_wikidata(url: &str) -> Error {
    Error::Parse(format!("{url} did not answer as Wikidata does")) // (not shown)
}

/// The items themselves, with their names in the person's language and English.
fn entities(http: &dyn Http, items: &[String], language: &str) -> Result<Vec<Value>> {
    let items: Vec<&String> = items.iter().filter(|item| is_item(item)).take(50).collect();
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let languages = languages(language);
    let sites = wikis(language).iter().map(|code| format!("{code}wiki")).collect::<Vec<_>>().join("|"); // (not shown)
    let ids = items.iter().map(|item| item.as_str()).collect::<Vec<_>>().join("|");
    let url = format!(
        "{API}?action=wbgetentities&ids={}&props=claims%7Clabels%7Cdescriptions%7Caliases%7Csitelinks&languages={}&sitefilter={}&format=json",
        url_encode(&ids),
        url_encode(&languages),
        url_encode(&sites)
    );
    let answer: Value = serde_json::from_str(&super::get(http, &url)?)?;
    let found = answer.get("entities").and_then(Value::as_object).ok_or_else(|| not_wikidata(&url))?;
    // In the order asked for, which is the search's.
    Ok(items
        .iter()
        .filter_map(|item| found.get(item.as_str()))
        .filter(|entity| entity.get("missing").is_none())
        .cloned()
        .collect())
}

/// `de|en|mul`, or `en|mul`: the person's language, English, and the name an item
/// has in every language (`mul`), which many now have instead of an English one.
fn languages(language: &str) -> String {
    if language == "en" {
        "en|mul".to_string()
    } else {
        format!("{language}|en|mul")
    }
}

/// The wikis of the person's language and English, for the articles.
fn wikis(language: &str) -> Vec<String> {
    let mut codes = vec![language.to_string()];
    if language != "en" {
        codes.push("en".to_string());
    }
    codes
}

/// The names of these items, in the person's language where there is one, else
/// English's.
fn labels(http: &dyn Http, items: &[String], language: &str) -> Result<BTreeMap<String, String>> {
    let names = called(http, items, language)?;
    Ok(names.into_iter().filter_map(|(item, names)| Some((item, names.into_iter().next()?))).collect())
}

/// Every name these items go by in the person's language and in English, that one first.
/// (An app's maker is written one way everywhere, whatever language the person reads.)
fn called(http: &dyn Http, items: &[String], language: &str) -> Result<BTreeMap<String, Vec<String>>> {
    let mut names = BTreeMap::new();
    let mut wanted: Vec<&String> = items.iter().filter(|item| is_item(item)).collect();
    wanted.sort();
    wanted.dedup();
    for chunk in wanted.chunks(50) {
        let ids = chunk.iter().map(|item| item.as_str()).collect::<Vec<_>>().join("|");
        let url = format!(
            "{API}?action=wbgetentities&ids={}&props=labels&languages={}&format=json",
            url_encode(&ids),
            url_encode(&languages(language))
        );
        let answer: Value = serde_json::from_str(&super::get(http, &url)?)?;
        let found = answer.get("entities").and_then(Value::as_object).ok_or_else(|| not_wikidata(&url))?;
        for (item, entity) in found {
            names.insert(item.clone(), texts_in(entity, "labels", language));
        }
    }
    Ok(names)
}

/// A label or description, in the person's language, else English.
fn text_in(entity: &Value, field: &str, language: &str) -> Option<String> {
    texts_in(entity, field, language).into_iter().next()
}

/// The same in each of those languages that has one.
fn texts_in(entity: &Value, field: &str, language: &str) -> Vec<String> {
    let text = |code: &&str| entity.pointer(&format!("/{field}/{code}/value"))?.as_str().map(str::to_string);
    [language, "en", "mul"].iter().filter_map(text).collect()
}

/// The statements of a property that count: the preferred ones where there are any,
/// else the normal ones; never the deprecated.
fn statements<'a>(entity: &'a Value, property: &str) -> Vec<&'a Value> {
    let all: Vec<&Value> = entity
        .pointer(&format!("/claims/{property}"))
        .and_then(Value::as_array)
        .map(|all| all.iter().collect())
        .unwrap_or_default();
    let ranked = |rank: &str| -> Vec<&Value> {
        all.iter().copied().filter(|s| s.get("rank").and_then(Value::as_str) == Some(rank)).collect()
    };
    let preferred = ranked("preferred");
    if preferred.is_empty() {
        ranked("normal")
    } else {
        preferred
    }
}

fn value_of(statement: &Value) -> Option<&Value> {
    statement.pointer("/mainsnak/datavalue/value")
}

/// A property's texts (an id, an address).
fn strings(entity: &Value, property: &str) -> Vec<String> {
    statements(entity, property).into_iter().filter_map(|s| value_of(s)?.as_str().map(str::to_string)).collect()
}

/// The items a property points to.
fn items(entity: &Value, property: &str) -> Vec<String> {
    statements(entity, property)
        .into_iter()
        .filter_map(|s| value_of(s)?.get("id")?.as_str().map(str::to_string))
        .collect()
}

/// The earliest date a property gives, written as precisely as it is known:
/// `2020-12-10`, `2020-12` or `2020`.
fn earliest(entity: &Value, property: &str) -> Option<String> {
    let mut dates: Vec<String> = statements(entity, property)
        .into_iter()
        .filter_map(|s| {
            let value = value_of(s)?;
            let time = value.get("time")?.as_str()?.strip_prefix('+')?;
            let precision = value.get("precision").and_then(Value::as_u64).unwrap_or(9);
            let date = time.get(..10)?;
            let (year, month, day) = (date.get(..4)?, date.get(5..7)?, date.get(8..10)?);
            if !year.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            Some(match precision {
                11.. if day != "00" => format!("{year}-{month}-{day}"),
                10.. if month != "00" => format!("{year}-{month}"),
                9.. => year.to_string(),
                _ => return None,
            })
        })
        .collect();
    dates.sort();
    dates.into_iter().next()
}

/// The items a statement is qualified with, by property.
fn qualified(statement: &Value, property: &str) -> Vec<String> {
    let said = statement.pointer(&format!("/qualifiers/{property}")).and_then(Value::as_array);
    let id = |one: &Value| one.pointer("/datavalue/value/id")?.as_str().map(str::to_string);
    said.into_iter().flatten().filter_map(id).collect()
}

/// Whether a statement is of every version of a game, or of the one for Windows.
fn for_windows(statement: &Value) -> bool {
    let versions = qualified(statement, PLATFORM);
    versions.is_empty() || versions.iter().any(|version| version == WINDOWS)
}

/// How many can play a game. Nothing where two numbers are given for it (Stardew Valley's
/// four, and eight since an update), or where the numbers cannot be right together.
fn players_of(entity: &Value) -> Option<Players> {
    let only = |property: &str| -> Option<u32> {
        let amount = |s: &Value| value_of(s)?.get("amount")?.as_str()?.trim_start_matches('+').parse().ok();
        let mut all: Vec<u32> =
            statements(entity, property).into_iter().filter(|s| for_windows(s)).filter_map(amount).collect();
        all.sort();
        all.dedup();
        if let [one] = all.as_slice() {
            Some(*one)
        } else {
            None
        }
    };
    let (fewest, most) = (only(FEWEST_PLAYERS).filter(|n| *n > 0), only(MOST_PLAYERS)?);
    // (Played with others and by one at most: one of the two is wrong, or of another version.)
    let together = items(entity, MODE).iter().any(|mode| MODES[1..].iter().any(|(item, _)| item == mode));
    (most > 0 && fewest.is_none_or(|n| n <= most) && !(together && most == 1)).then_some(Players { fewest, most })
}

/// The address of a game's trailer: of its videos the first of the first kind in
/// [`TRAILERS`], one that is in English or says no language before the others.
fn trailer_of(entity: &Value) -> Option<String> {
    let kind = |s: &Value| -> Option<usize> {
        let roles = qualified(s, "P3831"); // (not shown)
        let titled = || {
            let title = s.pointer("/qualifiers/P1476/0/datavalue/value/text").and_then(Value::as_str); // (not shown)
            let words = title.unwrap_or_default().to_lowercase();
            words.split(|c: char| !c.is_alphanumeric()).any(|word| word == "trailer").then_some(TRAILERS.len() - 1)
        };
        match roles.is_empty() {
            true => titled(),
            false => TRAILERS.iter().position(|trailer| roles.iter().any(|role| role == trailer)),
        }
    };
    let foreign = |s: &Value| {
        let languages = qualified(s, "P407"); // (not shown)
        !languages.is_empty() && !languages.iter().any(|language| language == "Q1860")
        // (not shown)
    };
    let video = |s: &Value| -> Option<String> {
        let id = value_of(s)?.as_str()?;
        let whole = id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        whole.then(|| format!("https://www.youtube.com/watch?v={id}"))
    };
    let all = statements(entity, VIDEO).into_iter().filter_map(|s| Some(((foreign(s), kind(s)?), video(s)?)));
    all.min_by_key(|(order, _)| *order).map(|(_, video)| video)
}

/// The score of the first of [`CRITICS`] that has one of a hundred, and of enough reviews
/// where it says how many. (OpenCritic has a second number, how many of the critics
/// recommend the game, which is written with a "%" and passed by here.)
fn score_of(entity: &Value) -> Option<Score> {
    let all = entity.pointer(&format!("/claims/{SCORE}")).and_then(Value::as_array);
    CRITICS.iter().find_map(|(site, name)| {
        let theirs = all.into_iter().flatten().filter(|s| qualified(s, "P447").iter().any(|by| by == site)); // (not shown)
        let read = |s: &Value| {
            if !for_windows(s) {
                return None;
            }
            let score = value_of(s)?.as_str()?.trim().strip_suffix("/100")?.trim().parse::<u8>().ok()?;
            let reviews = s.pointer("/qualifiers/P7887/0/datavalue/value/amount").and_then(Value::as_str); // (not shown)
            let reviews: Option<u32> = reviews.and_then(|n| n.trim_start_matches('+').parse().ok());
            (score <= 100 && reviews.is_none_or(|n| n >= ENOUGH_REVIEWS)).then(|| Score {
                score,
                by: name.to_string(),
                reviews,
            })
        };
        // (The preferred one is picked among this site's that can be read: it hides neither
        // another site's nor, where it is another version's, this site's own.)
        let ranked = |s: &Value| s.get("rank").and_then(Value::as_str).map(str::to_string);
        let read =
            theirs.filter(|s| ranked(s).as_deref() != Some("deprecated")).filter_map(|s| Some((ranked(s), read(s)?)));
        read.max_by_key(|(rank, score)| (rank.as_deref() == Some("preferred"), score.reviews)).map(|(_, score)| score)
    })
}

fn year_of(entity: &Value) -> Option<u16> {
    earliest(entity, RELEASED).or_else(|| earliest(entity, INCEPTION)).and_then(|date| date.get(..4)?.parse().ok())
}

/// Whether the item is something matching by name must never take for the app:
/// downloadable content, a soundtrack, a demo, a series. (Some thirty items say they are
/// both a game and the series it began: those are the game.)
fn excluded(entity: &Value) -> bool {
    let classes = items(entity, INSTANCE_OF);
    let is = |class: &str| classes.iter().any(|one| one == class);
    NOT_THE_GAME.iter().any(|class| is(class)) || (is(SERIES_OF_GAMES) && !is(VIDEO_GAME))
}

/// Whether the item is software or a game at all (see [`SOFTWARE_LIKE`]).
fn software_like(entity: &Value) -> bool {
    SOFTWARE_LIKE.iter().any(|property| entity.pointer(&format!("/claims/{property}")).is_some())
}

/// Whether the item goes by the app's name, in any language it was read in, or by
/// one of its other names.
fn named_as(entity: &Value, name: &str) -> bool {
    let wanted = plain_name(name);
    if wanted.is_empty() {
        return false;
    }
    let labels = entity.get("labels").and_then(Value::as_object).into_iter().flat_map(|all| all.values());
    let aliases = entity
        .get("aliases")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|all| all.values())
        .filter_map(Value::as_array)
        .flatten();
    labels.chain(aliases).filter_map(|text| text.get("value")?.as_str()).any(|text| plain_name(text) == wanted)
}

fn candidate(entity: &Value, language: &str) -> Candidate {
    let item = entity.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
    Candidate {
        link: format!("https://www.wikidata.org/wiki/{item}"),
        name: text_in(entity, "labels", language).unwrap_or_else(|| item.clone()),
        description: text_in(entity, "descriptions", language).unwrap_or_default(),
        year: year_of(entity),
        item,
    }
}

/// Matching by name: an item named as the app, of software or games, and that agrees
/// with it in one other fact (its developer, its website, its year). Exactly one, or
/// none and the candidates.
fn by_name(http: &dyn Http, known: &Known, language: &str) -> Result<Found> {
    if plain_name(&known.name).is_empty() {
        return Ok(Found::default());
    }
    let url = format!(
        "{API}?action=wbsearchentities&search={}&language={language}&uselang={language}&type=item&limit=7&format=json",
        url_encode(known.name.trim())
    );
    let answer: Value = serde_json::from_str(&super::get(http, &url)?)?;
    let hits: Vec<String> = answer
        .get("search")
        .and_then(Value::as_array)
        .ok_or_else(|| not_wikidata(&url))?
        .iter()
        .filter_map(|hit| hit.get("id")?.as_str().map(str::to_string))
        .collect();
    let entities: Vec<Value> = entities(http, &hits, language)?
        .into_iter()
        .filter(|entity| software_like(entity) && !excluded(entity))
        .collect();
    let named: Vec<&Value> = entities.iter().filter(|entity| named_as(entity, &known.name)).collect();
    // The second fact, for each named alike.
    let makers: Vec<String> = named.iter().flat_map(|entity| items(entity, DEVELOPER)).collect();
    let makers = if named.is_empty() || known.developer.trim().is_empty() {
        BTreeMap::new()
    } else {
        called(http, &makers, language)?
    };
    let mut agreeing: Vec<(&Value, Matched)> = named
        .iter()
        .filter_map(|entity| {
            let developer = plain_name(&known.developer);
            let made_by = !developer.is_empty()
                && items(entity, DEVELOPER)
                    .iter()
                    .filter_map(|maker| makers.get(maker))
                    .flatten()
                    .any(|maker| plain_name(maker) == developer);
            let site = known.website.as_deref().and_then(super::domain);
            let same_site = site.is_some() && strings(entity, WEBSITE).iter().any(|url| super::domain(url) == site);
            let same_year = known.year.is_some() && year_of(entity) == known.year;
            let how = if made_by {
                Matched::NameAndDeveloper
            } else if same_site {
                Matched::NameAndWebsite
            } else if same_year {
                Matched::NameAndYear
            } else {
                return None;
            };
            Some((*entity, how))
        })
        .collect();
    // A new game by the same maker with the same name (StarCraft, of 1998 and announced for
    // 2030): what can be had now is not the one still to come.
    let today = super::prices::day_of(crate::library::now_unix());
    if agreeing.len() > 1 && known.year.is_none_or(|year| today.get(..4) >= Some(year.to_string().as_str())) {
        agreeing.retain(|(entity, _)| earliest(entity, RELEASED).is_none_or(|date| date <= today));
    }
    if let [(only, how)] = agreeing.as_slice() {
        return Ok(Found { identity: Some(read(http, only, language, *how)?), candidates: Vec::new() });
    }
    // Those named alike first, then the rest the search found.
    let mut ordered: Vec<&Value> = named.clone();
    ordered.extend(entities.iter().filter(|entity| !named.iter().any(|seen| std::ptr::eq(*seen, *entity))));
    Ok(Found {
        identity: None,
        candidates: ordered.into_iter().take(3).map(|entity| candidate(entity, language)).collect(),
    })
}

/// The channels at YouTube an item has now, those that are somebody's own: YouTube makes
/// some up by itself ("Minecraft - Topic"), which upload nothing.
fn channels(entity: &Value, makers: bool) -> Vec<Channel> {
    let mut found: Vec<Channel> = Vec::new();
    for one in statements(entity, YOUTUBE) {
        let ended = one.pointer("/qualifiers/P582").is_some(); // (not shown)
        let named = one.pointer("/qualifiers/P1810/0/datavalue/value").and_then(Value::as_str); // (not shown)
        let made_up = named.is_some_and(|name| name.ends_with(" - Topic")); // (not shown)
        let Some(id) = value_of(one).and_then(Value::as_str).filter(|id| crate::videos::is_channel(id)) else {
            continue;
        };
        if !ended && !made_up && found.iter().all(|known| known.id != id) {
            found.push(Channel { id: id.to_string(), makers });
        }
    }
    found
}

/// The channels of a game's makers: one small question for each of the first few, as their
/// items are large and nothing else of them is wanted. And whether every one was answered.
fn makers_channels(http: &dyn Http, makers: &[&String]) -> (Vec<Channel>, bool) {
    let mut asked: Vec<&String> = Vec::new();
    for maker in makers.iter().filter(|maker| is_item(maker)) {
        if !asked.contains(maker) && asked.len() < MOST_CHANNELS {
            asked.push(maker);
        }
    }
    let (mut found, mut all) = (Vec::<Channel>::new(), true);
    for maker in asked {
        let url = format!("{API}?action=wbgetclaims&entity={maker}&property={YOUTUBE}&format=json");
        let answer = super::get(http, &url).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
        // (One of each: a large publisher has a channel for every country. An item that is no
        // longer there is an answer too, or it would be asked for again every hour.)
        let gone = |answer: &Value| answer.pointer("/error/code").and_then(Value::as_str) == Some("no-such-entity");
        match answer.filter(|answer| answer.get("claims").is_some() || gone(answer)) {
            Some(answer) => found.extend(channels(&answer, true).into_iter().take(1)),
            None => all = false,
        }
    }
    (found, all)
}

/// Everything read from the item, with the names of what it points to.
fn read(http: &dyn Http, entity: &Value, language: &str, matched: Matched) -> Result<Identity> {
    let item = entity
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_item(id))
        .ok_or_else(|| Error::Parse(NO_ID.into()))?
        .to_string(); // (not shown)
    let boards: Vec<(String, &str)> = BOARDS
        .iter()
        .flat_map(|(property, board)| items(entity, property).into_iter().map(move |rating| (rating, *board)))
        .collect();
    let (developers, series) = (items(entity, DEVELOPER), items(entity, SERIES));
    // (Of a game only: an app's "genre" here is what kind of program it is.)
    let game = items(entity, INSTANCE_OF).iter().any(|class| class == VIDEO_GAME);
    let genres: Vec<String> = items(entity, GENRE).into_iter().filter(|_| game).take(3).collect();
    // (Not one it is said to have been moved from.)
    let engines: Vec<String> = statements(entity, ENGINE)
        .into_iter()
        .filter(|s| game && s.pointer(&format!("/qualifiers/{ENDED}")).is_none())
        .filter_map(|s| value_of(s)?.get("id")?.as_str().map(str::to_string))
        .take(3)
        .collect();
    let composers: Vec<String> = items(entity, COMPOSER).into_iter().filter(|_| game).take(5).collect();
    let played = items(entity, MODE);
    // Who published it, not who did in one country (a statement with a place).
    let everywhere: Vec<String> = statements(entity, PUBLISHER)
        .into_iter()
        .filter(|s| s.pointer("/qualifiers/P291").is_none()) // (not shown)
        .filter_map(|s| value_of(s)?.get("id")?.as_str().map(str::to_string))
        .collect();
    let publishers = if everywhere.is_empty() { items(entity, PUBLISHER) } else { everywhere };
    let pointed: Vec<String> = developers
        .iter()
        .chain(&publishers)
        .chain(&series)
        .chain(&genres)
        .chain(&engines)
        .chain(&composers)
        .chain(boards.iter().map(|(rating, _)| rating))
        .cloned()
        .collect();
    let names = labels(http, &pointed, language)?;
    // A board's ratings are named the same everywhere ("PEGI 18"): its English name, for
    // the age in it.
    let english = if language == "en" || boards.is_empty() {
        names.clone()
    } else {
        let ratings: Vec<String> = boards.iter().map(|(rating, _)| rating.clone()).collect();
        labels(http, &ratings, "en")?
    };
    let named = |ids: &[String]| -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        for name in ids.iter().filter_map(|id| names.get(id)) {
            if !seen.contains(name) {
                seen.push(name.clone());
            }
        }
        seen
    };
    let mut ratings: Vec<AgeRating> = Vec::new();
    for (rating, board) in &boards {
        let Some(said) = english.get(rating) else { continue };
        let digits: String = said.chars().filter(char::is_ascii_digit).collect();
        let rating = AgeRating {
            board: board.to_string(),
            rating: said.clone(),
            age: digits.parse().ok().filter(|age| *age <= 21),
        };
        if !ratings.contains(&rating) {
            ratings.push(rating);
        }
    }
    let first = |property: &str| strings(entity, property).into_iter().next();
    // Another place's id only where the item has one: an item with two Steam ids (an
    // original and its remaster, filed together) says nothing sure of either.
    let only = |property: &str| {
        let mut all = strings(entity, property);
        all.sort();
        all.dedup();
        (all.len() == 1).then(|| all.remove(0))
    };
    // GOG's product id is said beside its page, not as a statement of its own.
    let gog = statements(entity, GOG_PAGE)
        .into_iter()
        .find_map(|s| s.pointer(&format!("/qualifiers/{GOG_PRODUCT}/0/datavalue/value"))?.as_str().map(str::to_string));
    let mut igdb: Vec<String> = Vec::new();
    for number in statements(entity, IGDB)
        .into_iter()
        .filter_map(|s| s.pointer(&format!("/qualifiers/{IGDB_NUMBER}/0/datavalue/value"))?.as_str())
    {
        if crate::live::is_number(number) && !igdb.iter().any(|known| known == number) && igdb.len() < MOST_IGDB {
            igdb.push(number.to_string());
        }
    }
    let game = items(entity, INSTANCE_OF).iter().any(|class| class == VIDEO_GAME);
    let (mut youtube, mut channels_known) = (channels(entity, false), true);
    if youtube.is_empty() && game {
        (youtube, channels_known) = makers_channels(http, &developers.iter().chain(&publishers).collect::<Vec<_>>());
    }
    youtube.truncate(MOST_CHANNELS);
    let ids = OtherIds {
        steam: only(STEAM),
        gog,
        gog_page: only(GOG_PAGE),
        flathub: only(FLATHUB),
        repository: strings(entity, REPOSITORY).iter().find_map(|url| super::code_address(url)),
        fdroid: only(FDROID),
        winget: only(WINGET),
        how_long_to_beat: only(HLTB).filter(|id| id.chars().all(|c| c.is_ascii_digit())),
        repology: only(REPOLOGY),
        steamgriddb: only(STEAMGRIDDB),
        itad: only(ITAD),
        igdb,
        youtube,
    };
    let mut wikipedia = BTreeMap::new();
    for code in wikis(language) {
        if let Some(title) = entity.pointer(&format!("/sitelinks/{code}wiki/title")).and_then(Value::as_str) {
            wikipedia.insert(code.to_string(), title.to_string());
        }
    }
    Ok(Identity {
        name: text_in(entity, "labels", language).unwrap_or_default(),
        description: text_in(entity, "descriptions", language).unwrap_or_default(),
        developers: named(&developers),
        publishers: named(&publishers),
        released: earliest(entity, RELEASED).or_else(|| earliest(entity, INCEPTION)).unwrap_or_default(),
        series: named(&series),
        website: first(WEBSITE)
            .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
            .unwrap_or_default(),
        ratings,
        genres: named(&genres),
        modes: MODES
            .iter()
            .filter(|(mode, _)| game && played.iter().any(|one| one == mode))
            .map(|(_, name)| name.to_string())
            .collect(),
        engines: named(&engines),
        composers: named(&composers),
        players: players_of(entity).filter(|_| game),
        trailer: trailer_of(entity).filter(|_| game).unwrap_or_default(),
        score: score_of(entity).filter(|_| game),
        how_long_to_beat: ids
            .how_long_to_beat
            .as_ref()
            .map(|id| format!("https://howlongtobeat.com/game/{id}"))
            .unwrap_or_default(),
        ids,
        channels_unsure: !channels_known,
        wikipedia,
        game,
        credit: Credit::new("Wikidata", format!("https://www.wikidata.org/wiki/{item}"), CC0, matched),
        item,
    })
}
