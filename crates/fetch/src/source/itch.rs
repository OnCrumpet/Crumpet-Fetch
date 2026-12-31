//! itch.io: games put up by the people who make them, with no one in between.
//!
//! What is read, and nothing else of the site:
//!
//! * `https://itch.io/games/<list>.xml`: any of its browse pages as a feed, which its
//!   documentation offers to programs (itch.io/docs/api/overview): 36 games a page, each
//!   with its price, its discount and the systems it is for.
//! * `https://<maker>.itch.io/<game>/data.json`: a game's price, tags, makers and pictures,
//!   which itch.io documents for other people's websites (itch.io/docs/api/javascript).
//! * the list of a game's files, for a person who is signed in (see [`ItchFiles`]).
//!
//! Its search page is one its `robots.txt` asks programs to leave alone, and its interface
//! has no search for other people's programs, signed in or not. So a search here goes
//! through what the person's account owns, and [`Source::searches`] says so. The game's page
//! is for people to read, and is only ever opened in their browser: buying happens there.
//! [The feeds, `data.json` and `robots.txt` were read on 2026-12-29.]
//!
//! Anyone puts anything up. A feed does not say that a game is for adults, though some are
//! in every list: only a game's tags do. So none is listed before its tags have been read,
//! and one whose tags cannot be read is left out.

use super::{Browsed, Searches, Source};
use crate::account::{ItchDownload, ItchFiles, ItchGame, ItchSystems, ItchUpload};
use crate::asset::{classify, AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::giveaways::{Giveaway, Keeps};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Discount, Release, SourceKind};
use crate::platform::{Os, Platform};
use crate::shelves::Shelf;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

/// What the source knows of the person's account: nothing, signed out.
#[derive(Clone, Default)]
pub struct Mine {
    pub owned: Vec<ItchGame>,
    pub files: Option<Arc<dyn ItchFiles>>,
}

pub struct Itch {
    http: Arc<dyn Http>,
    platform: Platform,
    mine: Arc<RwLock<Mine>>,
    /// What the feeds said of the games they listed, by key: their one line of text and
    /// their systems are said nowhere else.
    listed: Mutex<HashMap<String, Listed>>,
}

/// What is said of one on Linux whose maker made it for Windows alone.
pub const ON_LINUX: &str = "Made for Windows: its maker has no Linux version of it. It runs on Linux through Proton, which works for most games but not all.";

/// How many games a page of a feed has.
const PAGE: usize = 36;
/// How many of them are shown at a time: the tags of each are asked for first, one small
/// answer each, so a row is kept short.
const ROW: usize = 12;
/// Of a page that is far longer than itch.io makes them, only this many are read.
const MOST: usize = 100;
/// How many games' lines are kept, before those of long ago are forgotten.
const REMEMBERED: usize = 4_000;
/// Of a game with very many files, only this many are read.
const MOST_FILES: usize = 60;

/// The page of a game, by its key.
pub fn page(key: &str) -> Option<String> {
    let (maker, game) = key.split_once('/').filter(|_| crate::account::itch_key_ok(key))?;
    Some(format!("https://{maker}.itch.io/{game}")) // (not shown)
}

/// The key of a game, by the address of its page (`https://glasswing.itch.io/tidewater`).
/// `None` for any other place, itch.io's own pages among them.
pub fn key_of(address: &str) -> Option<String> {
    let rest = address.trim().trim_start_matches("https://").trim_start_matches("http://");
    let rest = rest.split(['?', '#']).next()?;
    let (host, path) = rest.split_once('/')?;
    let maker = host.to_ascii_lowercase().strip_suffix(".itch.io")?.to_string();
    if ["www", "api", "static", "img"].contains(&maker.as_str()) {
        return None;
    }
    let key = format!("{maker}/{}", path.split('/').next()?);
    crate::account::itch_key_ok(&key).then_some(key)
}

/// One of itch.io's own pictures.
fn picture(url: &str) -> Option<String> {
    let odd = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '@' | '\\');
    (url.starts_with("https://img.itch.zone/") && !url.contains(odd)).then(|| url.to_string())
}

/// A price as it is shown: in itch.io's words, which are in the seller's own money, and
/// "Free" for nothing.
fn price(said: &str) -> Option<String> {
    let said = said.trim();
    match said.chars().any(|c| c.is_ascii_digit()) {
        false => None,
        true if said.chars().all(|c| !c.is_ascii_digit() || c == '0') => Some("Free".to_string()),
        true => Some(said.chars().take(20).collect()),
    }
}

/// What a game on sale usually costs. (Nothing: then nothing is taken off it, whatever is said.)
fn usual_price(said: &str) -> Option<String> {
    price(said).filter(|was| was != "Free") // (not shown)
}

/// A day itch.io says, as `YYYY-MM-DD`.
fn day(said: &str) -> String {
    crate::indexers::unix_of_date(said).map(crate::model::date_from_unix).unwrap_or_default()
}

/// The moment a sale ends, in seconds since 1970: "Tue, 05 Jan 2027 18:00:00 GMT", or
/// "2027-01-05 18:00:00".
fn moment(said: &str) -> Option<u64> {
    let clock = said.split_whitespace().find(|word| word.matches(':').count() == 2)?;
    let mut parts = clock.split(':').map(|part| part.parse::<i64>().ok());
    let (hour, minute, second) = (parts.next()??, parts.next()??, parts.next()??);
    let seconds = hour.clamp(0, 23) * 3600 + minute.clamp(0, 59) * 60 + second.clamp(0, 59);
    u64::try_from(crate::indexers::unix_of_date(said)? + seconds).ok()
}

/// A game as a feed lists it.
#[derive(Debug, Clone, Default, PartialEq)]
struct Listed {
    key: String,
    name: String,
    about: String,
    genre: String,
    price: Option<String>,
    discount: Option<Discount>,
    sale_ends: Option<u64>,
    image: Option<String>,
    systems: ItchSystems,
    /// It is played on its page.
    html: bool,
    published: String,
}

/// A feed's games, each that can be read.
fn read_feed(text: &str) -> Vec<Listed> {
    let mut rest = text;
    let mut found = Vec::new();
    for _ in 0..MOST {
        let Some((_, after)) = rest.split_once("<item>") else { break };
        let Some((item, after)) = after.split_once("</item>") else { break };
        rest = after;
        found.extend(read_item(item));
    }
    found
}

/// Is there a page after this one? It is as long as a page is, counted by what is on it and
/// not by what of that could be read.
fn is_full(text: &str) -> bool {
    text.matches("<item>").count() >= PAGE
}

/// The text of the first element of this name.
fn element(item: &str, name: &str) -> String {
    let inside = || {
        let (_, after) = item.split_once(&format!("<{name}>"))?;
        after.split_once(&format!("</{name}>")).map(|(inside, _)| inside.trim())
    };
    let inside = inside().unwrap_or_default();
    match inside.strip_prefix("<![CDATA[").and_then(|text| text.strip_suffix("]]>")) {
        Some(literal) => literal.to_string(),
        None => super::flathub::decode_entities(inside),
    }
}

/// Text of a stranger's on one line, without what moves or hides letters.
fn line(text: &str, most: usize) -> String {
    crate::stores::in_a_line(text, most)
}

fn read_item(item: &str) -> Option<Listed> {
    let key = key_of(&element(item, "link")).or_else(|| key_of(&element(item, "guid")))?;
    let name = line(&element(item, "plainTitle"), 120);
    if name.is_empty() {
        return None;
    }
    // "Tidewater [20% Off] [$3.99] [Shooter] [Windows]": the genre is the first of these that
    // is a kind of game.
    let title = element(item, "title");
    let marks = title.split('[').skip(1).filter_map(|mark| mark.split_once(']')).map(|(mark, _)| mark);
    let genre = marks.into_iter().find(|mark| crate::categories::map::game_kind(mark).is_some());
    let cut: u8 = element(item, "discountpercent").parse().ok().filter(|cut| (1..=100).contains(cut)).unwrap_or(0);
    let was = usual_price(&element(item, "fullPrice")).filter(|_| cut > 0);
    let has = |system: &str| item.contains(&format!("<{system}>yes</{system}>"));
    // (The picture is in the text a second time, as HTML.)
    let about = element(item, "description");
    let about = about.split('<').next().unwrap_or_default();
    Some(Listed {
        about: line(&super::flathub::decode_entities(about), 300),
        genre: genre.unwrap_or_default().to_string(),
        price: price(&element(item, "price")),
        sale_ends: was.as_ref().and_then(|_| moment(&element(item, "saleends"))),
        discount: was.map(|was| Discount { percent: cut, was }),
        image: picture(&element(item, "imageurl")),
        systems: ItchSystems { windows: has("windows"), mac: has("osx"), linux: has("linux"), android: has("android") },
        html: has("html"),
        published: day(&element(item, "pubDate")),
        name,
        key,
    })
}

/// A game as its `data.json` has it.
#[derive(Debug, Clone, Default, PartialEq)]
struct Data {
    id: u64,
    name: String,
    price: Option<String>,
    discount: Option<Discount>,
    sale_ends: Option<u64>,
    tags: Vec<String>,
    makers: Vec<String>,
    cover: Option<String>,
    pictures: Vec<String>,
}

fn read_data(text: &str) -> Option<Data> {
    let said: Value = serde_json::from_str(text).ok()?;
    let text_of = |value: &Value, name: &str| value[name].as_str().unwrap_or_default().to_string();
    // (An empty list is written `{}` there, as the language it is made with does.)
    let texts = |value: &Value, most: usize| -> Vec<String> {
        value.as_array().into_iter().flatten().filter_map(|one| one.as_str()).take(most).map(str::to_string).collect()
    };
    let sale = &said["sale"];
    let cut = sale["rate"].as_f64().filter(|rate| (1.0..=100.0).contains(rate)).unwrap_or(0.0) as u8;
    let was = usual_price(&text_of(&said, "original_price")).filter(|_| cut > 0);
    let makers =
        said["authors"].as_array().into_iter().flatten().take(6).map(|maker| line(&text_of(maker, "name"), 60));
    Some(Data {
        id: said["id"].as_u64().filter(|id| *id > 0)?,
        name: Some(line(&text_of(&said, "title"), 120)).filter(|name| !name.is_empty())?,
        // (No price at all: its maker takes no money for it.)
        price: match said.get("price").and_then(Value::as_str) {
            Some(said) => price(said),
            None => Some("Free".to_string()),
        },
        sale_ends: was.as_ref().and_then(|_| moment(&text_of(sale, "end_date"))),
        discount: was.map(|was| Discount { percent: cut, was }),
        tags: texts(&said["tags"], 40).iter().map(|tag| line(tag, 40)).filter(|tag| !tag.is_empty()).collect(),
        makers: makers.filter(|name| !name.is_empty()).collect(),
        cover: picture(&text_of(&said, "cover_image")),
        pictures: texts(&said["screenshots"], 20).iter().filter_map(|url| picture(url)).collect(),
    })
}

/// Is a game with these tags, or this name, for adults? itch.io's own mark for it is not
/// among what it tells programs; what its makers tag such games with is.
/// [Two such games were looked at on 2026-12-29: both had "adult" and several of these.]
fn for_adults(tags: &[String], texts: &[&str]) -> bool {
    const TAGS: &[&str] = &[
        "adult",
        "nsfw",
        "18",
        "18-plus",
        "r18",
        "erotic",
        "erotica",
        "eroge",
        "hentai",
        "porn",
        "pornographic", // (not shown)
        "lewd",
        "sex",
        "sexual-content",
        "sexual",
        "ecchi",
        "futanari",
        "yiff",
        "bdsm",
        "fetish",
        "nukige", // (not shown)
    ];
    tags.iter().any(|tag| TAGS.contains(&tag.to_lowercase().as_str()))
        || crate::parental::speaks_of_adult_things(texts.iter().copied())
}

/// "boomer-shooter" as a person writes it: "Boomer shooter".
fn spoken(tag: &str) -> String {
    let words = tag.replace('-', " ");
    let mut letters = words.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// itch.io's list for a kind of game. Two of them it has under a tag only. [Each was asked
/// for on 2026-12-29.]
fn list_of_kind(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "action" => "genre-action",         // (not shown)
        "adventure" => "genre-adventure",   // (not shown)
        "arcade" => "genre-platformer",     // (not shown)
        "puzzle" => "genre-puzzle",         // (not shown)
        "board" => "tag-board-game",        // (not shown)
        "rpg" => "genre-rpg",               // (not shown)
        "shooter" => "genre-shooter",       // (not shown)
        "strategy" => "genre-strategy",     // (not shown)
        "simulation" => "genre-simulation", // (not shown)
        "racing" => "tag-racing",           // (not shown)
        "sports" => "genre-sports",         // (not shown)
        _ => return None,
    })
}

const TOP: &str = "top-sellers";
const NEW: &str = "new-and-popular";
const SALE: &str = "on-sale";
/// How many pages of that are looked through for what is given away: its order is what is
/// popular, not how much is taken off.
const SALE_PAGES: usize = 3;
const FREE: &str = "free";

/// Its lists for the end of the home page.
const SHELVES: [Shelf; 12] = {
    const fn shelf(key: &'static str, title: &'static str, first: usize) -> Shelf {
        Shelf { key, title, per: ROW, first }
    }
    [
        shelf("top", "Top sellers on itch.io", 1),
        shelf("sale", "Discounted on itch.io", 1),
        // (The home page's own rows are the start of these two.)
        shelf("new", NEW_ROW, 2),
        shelf("free", FREE_ROW, 2),
        shelf("rpg", "Role-playing games on itch.io", 1),
        shelf("strategy", "Strategy games on itch.io", 1),
        shelf("adventure", "Adventure games on itch.io", 1),
        shelf("action", "Action games on itch.io", 1),
        shelf("puzzle", "Puzzle games on itch.io", 1),
        shelf("simulation", "Simulation games on itch.io", 1),
        shelf("shooter", "Shooters on itch.io", 1),
        shelf("racing", "Racing games on itch.io", 1),
    ]
};

const NEW_ROW: &str = "New and popular on itch.io";
const FREE_ROW: &str = "Free games on itch.io";

/// Is this an archive that can be unpacked here (see `install::itch`)? itch.io's own app
/// takes others too (.7z, .rar), for which nothing here can.
pub fn unpacks(file: &str) -> bool {
    let file = file.to_ascii_lowercase();
    [".zip", ".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tar.xz", ".txz"].iter().any(|end| file.ends_with(end))
    // (not shown)
}

/// What one of a game's files is, for one of the systems it is marked for. `None` for what
/// is not a program there.
fn info_of(upload: &ItchUpload, os: Os) -> Option<AssetInfo> {
    let mut info = classify(&upload.file).filter(|info| info.format != Format::Torrent)?;
    info.format = match info.format {
        // A game on itch.io is mostly just its files, zipped, or one program that is the
        // whole game: both are put in a folder of the game's own.
        Format::Archive if os != Os::Android && os != Os::MacOs && unpacks(&upload.file) => Format::ItchGame,
        Format::Exe if os == Os::Windows => Format::ItchGame,
        // (What says which system it is for by its ending is for that one, whatever is ticked.)
        format if format.implied_os().is_none_or(|only| only == os) && format != Format::Binary => format,
        _ => return None,
    };
    info.os = TargetOs::Known(os);
    Some(info)
}

fn asset(name: String, url: String, size: u64, info: AssetInfo) -> Asset {
    Asset { name, size, url, digest: None, info: Some(info), adds_source: None, classic: false }
}

impl Itch {
    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> Itch {
        Itch { http, platform: platform.clone(), mine: Default::default(), listed: Default::default() }
    }

    /// Share what the catalog knows of the person's account.
    pub fn for_account(mut self, mine: Arc<RwLock<Mine>>) -> Self {
        self.mine = mine;
        self
    }

    fn owned(&self, key: &str) -> Option<ItchGame> {
        self.mine.read().unwrap().owned.iter().find(|game| game.key.eq_ignore_ascii_case(key)).cloned()
    }

    fn line_of(&self, key: &str) -> Option<Listed> {
        self.listed.lock().unwrap().get(key).cloned()
    }

    fn data(&self, key: &str) -> Result<Data> {
        let page = page(key).ok_or_else(|| Error::NotFound(format!("itch.io has no game under \"{key}\".")))?;
        let said = self.http.get(&format!("{page}/data.json"))?; // (not shown)
        read_data(&said).ok_or_else(|| Error::Parse("itch.io's answer about this game could not be read.".to_string()))
    }

    /// Does it run here, by the systems its maker ticked? One that is played on its page does
    /// everywhere, and a Windows game does on Linux through Proton.
    fn runs_here(&self, systems: ItchSystems, html: bool) -> bool {
        html || systems.list().iter().any(|os| self.takes(*os))
    }

    fn takes(&self, os: Os) -> bool {
        os == self.platform.os || (os == Os::Windows && self.platform.runs_windows())
    }

    /// The feed of one of its lists. Where few of its games run (a phone, a Mac), itch.io is
    /// asked for those alone.
    fn address(&self, list: &str, page: usize) -> String {
        let system = match self.platform.os {
            Os::Android => "platform-android",                              // (not shown)
            Os::MacOs => "platform-osx",                                    // (not shown)
            Os::Linux if !self.platform.runs_windows() => "platform-linux", // (not shown)
            _ => "",
        };
        // (Its own order of the parts: a sorting first, then the system, then a kind.)
        // [For a Mac it has the last two the other way round, and leads there from here: seen
        // on 2026-12-29.]
        let first = [TOP, NEW, SALE, FREE].contains(&list);
        let parts = if first { [list, system] } else { [system, list] };
        let path = parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("/");
        let page = if page > 1 { format!("?page={page}") } else { String::new() };
        format!("https://itch.io/games/{path}.xml{page}")
    }

    /// The games of a page of a feed that can be read, and whether another page follows.
    fn feed(&self, address: &str) -> Result<(Vec<Listed>, bool)> {
        let text = self.http.get(address)?;
        if !text.contains("<rss") && !text.contains("<channel>") {
            return Err(Error::Parse("itch.io did not answer with a list of games.".to_string()));
        }
        let found = read_feed(&text);
        let mut listed = self.listed.lock().unwrap();
        if listed.len() > REMEMBERED {
            listed.clear();
        }
        listed.extend(found.iter().map(|game| (game.key.clone(), game.clone())));
        Ok((found, is_full(&text)))
    }

    /// These games as they are shown, each with its tags read: without those that could not
    /// be (see the top of this file).
    fn looked_up(&self, games: &[Listed]) -> Vec<AppSummary> {
        let keys: Vec<&str> = games.iter().map(|game| game.key.as_str()).collect();
        let one = |key: &str| -> Vec<AppSummary> { self.summary(key).into_iter().collect() };
        super::read_lists(&keys, one).into_iter().flatten().collect()
    }

    /// The first of a list's games that run here.
    fn some_of(&self, list: &str, limit: usize) -> Vec<AppSummary> {
        let (mut games, _) = self.feed(&self.address(list, 1)).unwrap_or_default();
        games.retain(|game| self.runs_here(game.systems, game.html));
        games.truncate(limit.min(PAGE));
        self.looked_up(&games)
    }

    /// What is said of a game, from each place that says something of it.
    fn put_together(&self, key: &str, data: Option<&Data>) -> Option<AppSummary> {
        let (owned, listed) = (self.owned(key), self.line_of(key));
        let first = |texts: [Option<String>; 3]| texts.into_iter().flatten().find(|text| !text.is_empty());
        let name = first([
            data.map(|data| data.name.clone()),
            listed.as_ref().map(|game| game.name.clone()),
            owned.as_ref().map(|game| line(&game.title, 120)),
        ])?;
        let mut app = AppSummary::new(AppId::new(SourceKind::Itch, key), name);
        app.owned = owned.is_some();
        app.summary = first([
            listed.as_ref().map(|game| game.about.clone()),
            owned.as_ref().map(|game| line(&game.about, 300)),
            None,
        ])
        .unwrap_or_default();
        // (Where nobody says, the name in the address: it is the maker's own.)
        let maker = key.split('/').next().map(str::to_string);
        let makers = data.map(|data| data.makers.join(", "));
        app.author = first([makers, owned.as_ref().map(|game| line(&game.maker, 60)), maker]).unwrap_or_default();
        app.homepage = page(key)?;
        app.icon_url = data
            .and_then(|data| data.cover.clone())
            .or_else(|| listed.as_ref()?.image.clone())
            .or_else(|| picture(&owned.as_ref()?.cover));
        if owned.as_ref().is_none_or(ItchGame::is_game) {
            app.categories = vec!["games"];
        }
        let tags = data.map(|data| data.tags.clone()).unwrap_or_default();
        let genre = listed.as_ref().map(|game| game.genre.clone()).filter(|genre| !genre.is_empty());
        app.game_kind = genre
            .into_iter()
            .chain(tags.iter().map(|tag| spoken(tag)))
            .find_map(|tag| crate::categories::map::game_kind(&tag));
        app.adult = for_adults(&tags, &[&app.name, &app.summary]);
        match (data, &listed) {
            (Some(data), _) => (app.price, app.discount) = (data.price.clone(), data.discount.clone()),
            (None, Some(game)) => (app.price, app.discount) = (game.price.clone(), game.discount.clone()),
            _ => {}
        }
        Some(app)
    }

    /// The systems it is for, as far as anything says: its files first, for whoever may see
    /// them, then its maker's ticks.
    fn systems(&self, key: &str, files: &[ItchUpload]) -> Option<(ItchSystems, bool)> {
        let listed = self.line_of(key);
        let mut all = listed.as_ref().map(|game| game.systems).or(self.owned(key).map(|game| game.systems));
        for file in files.iter().map(|file| file.systems) {
            let all = all.get_or_insert_with(Default::default);
            all.windows |= file.windows;
            all.mac |= file.mac;
            all.linux |= file.linux;
            all.android |= file.android;
        }
        let html = listed.is_some_and(|game| game.html);
        all.filter(|all| html || !all.list().is_empty()).map(|all| (all, html))
    }

    /// The files of a game the person may download: one they own, or one that costs nothing.
    /// itch.io shows them to nobody who has not signed in.
    fn uploads(&self, key: &str, data: Option<&Data>) -> Result<Vec<ItchUpload>> {
        let Some(files) = self.mine.read().unwrap().files.clone() else { return Ok(Vec::new()) };
        let Some((game, download_key)) = self.right_to(key, data) else { return Ok(Vec::new()) };
        let mut uploads = match files.files(game, Some(download_key).filter(|key| *key > 0)) {
            Ok(uploads) => uploads,
            // (Its maker may hand its files to nobody but on the page.)
            // (Nor to a sign-in the person took back on itch.io. Its page is there all the same.)
            Err(Error::NotFound(_) | Error::Told(_) | Error::Status { code: 400..=404, .. }) => Vec::new(),
            Err(other) => return Err(other),
        };
        // The newest first: a maker may leave the old ones up.
        uploads.sort_by(|a, b| b.published.cmp(&a.published).then(b.id.cmp(&a.id)));
        uploads.truncate(MOST_FILES);
        Ok(uploads)
    }

    /// The game's number, and the number of the person's right to it (0 where it costs
    /// nothing). `None` for one that is sold and not theirs.
    fn right_to(&self, key: &str, data: Option<&Data>) -> Option<(u64, u64)> {
        if let Some(game) = self.owned(key).filter(|game| game.id > 0) {
            return Some((game.id, game.download_key));
        }
        data.filter(|data| data.price.as_deref() == Some("Free")).map(|data| (data.id, 0))
        // (not shown)
    }

    /// Those files as what can be installed: one for each system a file is marked for.
    fn assets(&self, key: &str, data: Option<&Data>, uploads: &[ItchUpload]) -> Vec<Asset> {
        let Some((game, download_key)) = self.right_to(key, data) else { return Vec::new() };
        let mut found: Vec<(bool, Os, Asset)> = Vec::new();
        for upload in uploads {
            let mut systems = upload.systems.list();
            if systems.is_empty() {
                // Its maker ticked nothing: the file's own name may say.
                match classify(&upload.file).map(|info| info.os) {
                    Some(TargetOs::Known(os)) => systems.push(os),
                    _ => continue,
                }
            }
            for os in systems {
                let Some(info) = info_of(upload, os) else { continue };
                let download = ItchDownload { game, upload: upload.id, download_key, os };
                found.push((upload.demo, os, asset(line(&upload.file, 200), download.name(), upload.size, info)));
            }
        }
        // A part to try a game by is offered only for a system there is no whole one for.
        let whole: Vec<Os> = found.iter().filter(|(demo, ..)| !demo).map(|(_, os, _)| *os).collect();
        found.retain(|(demo, os, _)| !demo || !whole.contains(os));
        found.into_iter().map(|(.., asset)| asset).collect()
    }
}

/// Of several files, the place of the one the catalog offers first on this device (see
/// `Catalog::resolve_release`, which keeps the order given here between equals).
fn best_here(assets: &[Asset], platform: &Platform) -> Option<usize> {
    let fits = |(at, asset): (usize, &Asset)| {
        let verdict = crate::compat::evaluate(asset.info.as_ref()?, platform);
        verdict.usable().then(|| (crate::compat::is_borrowed(&verdict), std::cmp::Reverse(verdict.score), at))
    };
    assets.iter().enumerate().filter_map(fits).min().map(|(.., at)| at)
}

impl Source for Itch {
    fn kind(&self) -> SourceKind {
        SourceKind::Itch
    }

    /// Everywhere: a game may be for any of the systems, and many are played on their page.
    fn available_on(&self, _: &Platform) -> bool {
        true
    }

    /// What the account owns, by its name (see the top of this file).
    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let query = super::searched(query);
        let words: Vec<&str> = query.split_whitespace().collect();
        if words.concat().chars().count() < 2 {
            return Ok(Vec::new());
        }
        let found: Vec<ItchGame> = {
            let mine = self.mine.read().unwrap();
            let named = |game: &&ItchGame| {
                let title = super::searched(&game.title);
                words.iter().all(|word| title.contains(word))
            };
            mine.owned.iter().filter(named).take(limit.clamp(1, ROW)).cloned().collect()
        };
        let keys: Vec<&str> = found.iter().map(|game| game.key.as_str()).collect();
        let one = |key: &str| -> Vec<AppSummary> { self.summary(key).into_iter().collect() };
        Ok(super::read_lists(&keys, one).into_iter().flatten().collect())
    }

    fn searches(&self) -> Searches {
        match self.mine.read().unwrap().files.is_some() || !self.mine.read().unwrap().owned.is_empty() {
            true => Searches::Owned,
            false => Searches::NothingSignedOut,
        }
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some("itch.io")
    }

    fn tags(&self, key: &str) -> Vec<String> {
        self.data(key).map(|data| data.tags.iter().map(|tag| spoken(tag)).collect()).unwrap_or_default()
    }

    fn lists_kind(&self, key: &str) -> bool {
        key == "games"
    }

    fn browse(&self, key: &str, game: Option<&str>, limit: usize) -> Option<Browsed> {
        let list = match (key, game) {
            ("games", None) => TOP,
            ("games", Some(kind)) => list_of_kind(kind)?,
            _ => return None,
        };
        let mut apps = self.some_of(list, limit);
        let kind = crate::categories::GAME_KINDS.iter().map(|kind| kind.key).find(|kind| Some(*kind) == game);
        for app in &mut apps {
            app.game_kind = app.game_kind.or(kind);
        }
        (!apps.is_empty()).then(|| Browsed { order: "Popular on itch.io".to_string(), apps })
    }

    fn collections(&self, limit: usize) -> Vec<(String, Vec<AppSummary>)> {
        [(NEW_ROW, NEW), (FREE_ROW, FREE)]
            .into_iter()
            .map(|(title, list)| (title.to_string(), self.some_of(list, limit.min(ROW))))
            .filter(|(_, apps)| !apps.is_empty())
            .collect()
    }

    /// The games whose makers take the whole price off until a day they named. (One without
    /// such a day may cost nothing for good, and is not said to be given away.) The list only
    /// says which to look at: the price and the day are as the game's own `data.json` has them.
    ///
    /// Neither says whether one keeps it. Its maker chooses between letting people have it for
    /// good and letting them download it only until that day (as itch.io's own people wrote at
    /// itch.io/post/1765581), which only its page tells.
    ///
    /// Looked up a row at a time, and no more than fill one: each takes a question of its own.
    /// [Tried with made-up answers in the shape of smaller cuts, which were seen on 2026-12-29:
    /// no whole one was.]
    fn giveaways(&self, limit: usize) -> Vec<Giveaway> {
        let whole = |cut: &Option<Discount>| cut.as_ref().is_some_and(|cut| cut.percent == 100);
        let now = crate::library::now_unix();
        let mut free: Vec<Listed> = Vec::new();
        for page in 1..=SALE_PAGES {
            let Ok((games, more)) = self.feed(&self.address(SALE, page)) else { break };
            for game in games {
                let new = !free.iter().any(|seen| seen.key == game.key);
                let theirs = self.owned(&game.key).is_some();
                let over = game.sale_ends.is_some_and(|end| end <= now);
                if new && !theirs && !over && whole(&game.discount) && self.runs_here(game.systems, game.html) {
                    free.push(game);
                }
            }
            if !more || free.iter().filter(|game| game.sale_ends.is_some()).count() >= PAGE {
                break;
            }
        }
        // Those with a day in the list first: of the others most may have none at all, and no
        // more than a page of them is asked for.
        free.sort_by_key(|game| game.sale_ends.is_none());
        free.truncate(PAGE);
        let ends = |app: &AppSummary| self.data(&app.id.key).ok()?.sale_ends.filter(|end| *end > now);
        let mut given: Vec<Giveaway> = Vec::new();
        for some in free.chunks(ROW) {
            let apps = self.looked_up(some).into_iter();
            given.extend(
                apps.filter(|app| whole(&app.discount) && app.price.as_deref() == Some("Free"))
                    .filter_map(|app| Some(Giveaway { until: Some(ends(&app)?), app, keeps: Keeps::Unsaid })),
            );
            // (What is for adults is left out for most people: it fills no row.)
            if given.iter().filter(|one| !one.app.adult).count() >= limit.min(ROW) {
                break;
            }
        }
        given.truncate(limit);
        given
    }

    fn shelves(&self) -> Vec<Shelf> {
        SHELVES.to_vec()
    }

    /// A third of a page of the feed at a time. (Its answer is kept, so that the other two
    /// thirds ask for nothing but their games' tags.)
    fn shelf(&self, key: &str, page: usize) -> Result<Option<(Vec<AppSummary>, bool)>> {
        let list = match key {
            "top" => TOP,
            "sale" => SALE,
            "new" => NEW,
            "free" => FREE,
            kind => match list_of_kind(kind).filter(|_| SHELVES.iter().any(|shelf| shelf.key == kind)) {
                Some(list) => list,
                None => return Ok(None),
            },
        };
        let (thirds, page) = (PAGE / ROW, page.max(1) - 1);
        let (games, more) = self.feed(&self.address(list, page / thirds + 1))?;
        let at = page % thirds;
        let part: Vec<Listed> = games.iter().skip(at * ROW).take(ROW).cloned().collect();
        if part.is_empty() && !more {
            return Ok(None);
        }
        let last = !more && games.len() <= (at + 1) * ROW;
        let here: Vec<Listed> = part.into_iter().filter(|game| self.runs_here(game.systems, game.html)).collect();
        Ok(Some((self.looked_up(&here), last)))
    }

    /// New games for old consoles, by the tags their makers use. (Most are files for an
    /// emulator, which itch.io has no tick for: nothing is left out for its systems.)
    fn console_games(&self, system: &str, limit: usize) -> Vec<AppSummary> {
        let tag = match system {
            "gb" => "tag-gameboy-rom", // (not shown)
            "nes" => "tag-nes-rom",    // (not shown)
            "gba" => "tag-gba-rom",    // (not shown)
            _ => return Vec::new(),
        };
        let (mut games, _) = self.feed(&format!("https://itch.io/games/free/{tag}.xml")).unwrap_or_default();
        games.truncate(limit.min(PAGE));
        self.looked_up(&games)
    }

    fn similar(&self, key: &str, limit: usize) -> Vec<AppSummary> {
        let kind = self.summary(key).ok().and_then(|app| list_of_kind(app.game_kind?));
        let mut apps = kind.map(|list| self.some_of(list, limit.min(ROW) + 1)).unwrap_or_default();
        apps.retain(|app| app.id.key != key);
        apps.truncate(limit);
        apps
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let gone = || Error::NotFound(format!("itch.io has no game under \"{key}\"."));
        let data = match self.data(key) {
            Ok(data) => Some(data),
            // (Its page may be gone from itch.io, which still owes the person the game. Where
            // itch.io only does not answer now, what the page says is not known: that is said.)
            Err(Error::NotFound(_) | Error::Status { code: 404 | 410, .. }) if self.owned(key).is_some() => None,
            Err(other) => return Err(other),
        };
        let mut app = self.put_together(key, data.as_ref()).ok_or_else(gone)?;
        // Its tags could not be read, and nothing else says that it is not for adults.
        app.adult |= data.is_none();
        if self.platform.runs_windows() {
            let only_windows = self.systems(key, &[]).is_some_and(|(on, html)| on.windows && !on.linux && !html);
            app.warning = only_windows.then(|| ON_LINUX.to_string());
        }
        Ok(app)
    }

    /// (Only what itch.io answered: of a game whose page cannot be read, no price is known.)
    fn prices(&self, keys: &[String]) -> Vec<(String, Option<String>, Option<Discount>)> {
        let said = |key: &String| self.data(key).ok().map(|data| (key.clone(), data.price, data.discount));
        keys.iter().filter_map(said).collect()
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        let said = self.put_together(key, None).map(|app| app.summary);
        Ok(said.filter(|text| !text.is_empty()))
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        let pictures = self.data(key).map(|data| data.pictures).unwrap_or_default();
        pictures.into_iter().take(crate::screenshots::MAX_PICTURES).collect()
    }

    fn standing(&self, key: &str, _language: &str) -> crate::standing::Standing {
        let released = self.line_of(key).map(|game| game.published).or(self.owned(key).map(|game| game.released));
        let sale_ends = self.data(key).ok().and_then(|data| data.sale_ends);
        crate::standing::Standing { released: released.unwrap_or_default(), sale_ends, ..Default::default() }
    }

    /// Its files, for a person who is signed in and may have them, and always its page.
    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        // (One the account owns and whose page is gone can still be downloaded.)
        let data = match self.data(key) {
            Ok(data) => Some(data),
            Err(_) if self.owned(key).is_some() => None,
            Err(other) => return Err(other),
        };
        let uploads = self.uploads(key, data.as_ref())?;
        let mut assets = self.assets(key, data.as_ref(), &uploads);
        let best = best_here(&assets, &self.platform);
        let of = best.and_then(|at| ItchDownload::read(&assets[at].url));
        // (Each file on itch.io has a version of its own: the one that is offered here counts.)
        let offered = of.and_then(|of| uploads.iter().find(|upload| upload.id == of.upload));
        let version = offered.map(|upload| upload.version.clone()).filter(|version| !version.is_empty());
        let published = offered.map(|upload| upload.published.clone()).or(self.line_of(key).map(|game| game.published));
        if let Some(page) = page(key) {
            let systems = match self.systems(key, &uploads) {
                Some((_, true)) | None => vec![self.platform.os],
                Some((systems, false)) => {
                    let mut systems = systems.list();
                    if self.platform.runs_windows() && systems.contains(&Os::Windows) && !systems.contains(&Os::Linux) {
                        systems.push(Os::Linux);
                    }
                    systems
                }
            };
            assets.extend(systems.into_iter().map(|os| {
                let info = AssetInfo {
                    format: Format::StoreApp,
                    os: TargetOs::Known(os),
                    arch: TargetArch::Unknown,
                    libc: None,
                    tv: false,
                    debug: false,
                    android: None,
                };
                asset("Get it on itch.io".to_string(), page.clone(), 0, info)
            }));
        }
        Ok(vec![Release {
            version: version.unwrap_or_else(|| "latest".to_string()),
            published: published.unwrap_or_default(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets,
        }])
    }
}

#[cfg(test)]
mod tests;
