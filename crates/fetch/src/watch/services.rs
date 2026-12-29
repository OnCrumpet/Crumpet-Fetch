//! The streaming services, each a plugin of its own.
//!
//! With a key, which there are in a country is The Movie Database's word
//! (`tmdb::services`), so a service nobody has heard of here is offered in the country it
//! is in. Without one they are those of [`KNOWN`] that Wikidata has ids or shows for. What
//! neither has a word for is in [`KNOWN`] too: where a service's site is, how to search
//! it, and which of its several entries are one service. (Netflix is listed once as itself and once "with
//! Ads"; both are Netflix to whoever has it.)

use super::Kind;
use serde::{Deserialize, Serialize};

/// What every service's plugin id begins with.
pub const PLUGIN: &str = "watch:"; // (not shown)

/// A streaming service there is in the person's country.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Service {
    /// `netflix`; `tmdb-1234` for one that is not in [`KNOWN`].
    pub id: String,
    pub name: String,
    pub logo: Option<String>,
    /// Its numbers at The Movie Database. None without a key.
    pub numbers: Vec<u32>,
    /// It has movies, and shows.
    pub movies: bool,
    pub shows: bool,
    /// Where it comes among the country's services: the smallest first.
    pub order: u32,
}

impl Service {
    /// What a client's list of plugins calls it: `watch:netflix`.
    pub fn plugin(&self) -> String {
        format!("{PLUGIN}{}", self.id)
    }

    pub fn has(&self, kind: Kind) -> bool {
        match kind {
            Kind::Movie => self.movies,
            Kind::Show => self.shows,
        }
    }
}

/// A title's page at a service, by an id Wikidata has: the property, the kind it is for
/// (`None` for both), and the address with `{}` for the id.
pub(super) type Exact = (&'static str, Option<Kind>, &'static str);

pub(super) struct Known {
    pub id: &'static str,
    pub name: &'static str,
    /// Its names at The Movie Database, as [`plain`] writes them.
    names: &'static [&'static str],
    /// Its Wikidata item, by which shows made for it are found: only where those are many
    /// enough for a list.
    pub item: Option<&'static str>,
    /// The countries it is in, where it is in few. Empty for one in many, or where that is
    /// not known here.
    pub countries: &'static [&'static str],
    /// Its front page, without the `https://`: of a place that has more than movies and TV,
    /// the part that has them.
    pub front: &'static str,
    /// The address of its own search, with `{}` for the words. Only where one was seen to
    /// answer. [Asked on 2026-12-29 without an account, from Canada. Disney+ and HBO Max
    /// had none at the addresses tried; Hulu and Peacock sent the asker elsewhere.]
    pub search: Option<&'static str>,
    pub exact: &'static [Exact],
}

#[allow(clippy::too_many_arguments)] // (A table's columns.)
const fn known(
    id: &'static str,
    name: &'static str,
    names: &'static [&'static str],
    item: Option<&'static str>,
    countries: &'static [&'static str],
    front: &'static str,
    search: Option<&'static str>,
    exact: &'static [Exact],
) -> Known {
    Known { id, name, names, item, countries, front, search, exact }
}

const MOVIE: Option<Kind> = Some(Kind::Movie);
const SHOW: Option<Kind> = Some(Kind::Show);

/// The big ones. [The addresses behind the ids are Wikidata's own for each property, read
/// on 2026-12-29. The names could not be read from The Movie Database, for want of a key:
/// one that differs is still offered, as a service of its own that leads to its list.]
#[rustfmt::skip]
pub(super) const KNOWN: &[Known] = &[
    known("netflix", "Netflix", &["netflix", "netflix kids"], Some("Q907311"), &[], "www.netflix.com", // (not shown)
        Some("https://www.netflix.com/search?q={}"),
        &[("P1874", None, "https://www.netflix.com/title/{}")]),
    known("prime-video", "Prime Video", &["amazon prime video", "prime video", "amazon video"], Some("Q4740856"), &[], "www.primevideo.com", // (not shown)
        Some("https://www.primevideo.com/search?phrase={}"),
        &[("P14462", None, "https://www.primevideo.com/detail/{}"), ("P14440", None, "https://www.primevideo.com/detail/{}")]),
    known("disney-plus", "Disney+", &["disney plus"], Some("Q54958752"), &[], "www.disneyplus.com", None, // (not shown)
        &[("P13902", None, "https://www.disneyplus.com/browse/{}"),
          ("P7595", MOVIE, "https://www.disneyplus.com/movies/wd/{}"),
          ("P7596", SHOW, "https://www.disneyplus.com/series/wp/{}")]),
    known("hbo-max", "HBO Max", &["hbo max", "max"], Some("Q65359104"), &[], "www.hbomax.com", None, // (not shown)
        &[("P8298", None, "https://play.hbomax.com/{}")]),
    known("hulu", "Hulu", &["hulu"], Some("Q1630304"), &["US"], "www.hulu.com", None, // (not shown)
        &[("P6466", MOVIE, "https://www.hulu.com/movie/{}"), ("P6467", SHOW, "https://www.hulu.com/series/{}")]),
    known("apple-tv", "Apple TV", &["apple tv", "apple tv plus", "apple tv store", "apple itunes"], Some("Q62446736"), &[], "tv.apple.com", // (not shown)
        Some("https://tv.apple.com/search?term={}"),
        &[("P9586", MOVIE, "https://tv.apple.com/movie/{}"), ("P9751", SHOW, "https://tv.apple.com/show/{}")]),
    known("paramount-plus", "Paramount+", &["paramount plus"], Some("Q27903045"), &[], "www.paramountplus.com", None, &[]), // (not shown)
    known("peacock", "Peacock", &["peacock", "peacock plus"], Some("Q67765302"), &["US"], "www.peacocktv.com", None, &[]), // (not shown)
    known("crunchyroll", "Crunchyroll", &["crunchyroll"], None, &[], "www.crunchyroll.com", // (not shown)
        Some("https://www.crunchyroll.com/search?q={}"),
        &[("P11330", SHOW, "https://www.crunchyroll.com/series/{}")]),
    known("youtube", "YouTube", &["youtube"], Some("Q866"), &[], "www.youtube.com/feed/storefront", // (not shown)
        Some("https://www.youtube.com/results?search_query={}"), &[]),
    known("tubi", "Tubi", &["tubi", "tubi tv"], None, &[], "tubitv.com", // (not shown)
        Some("https://tubitv.com/search/{}"),
        &[("P7760", MOVIE, "https://tubitv.com/movies/{}"), ("P7761", SHOW, "https://tubitv.com/series/{}")]),
    known("pluto-tv", "Pluto TV", &["pluto tv"], None, &[], "pluto.tv", Some("https://pluto.tv/search?query={}"), &[]), // (not shown)
    known("plex", "Plex", &["plex", "plex player", "plex channel"], None, &[], "watch.plex.tv", // (not shown)
        Some("https://watch.plex.tv/search?q={}"), &[]),
    known("roku-channel", "The Roku Channel", &["the roku channel"], None, &[], "therokuchannel.roku.com", None, &[]), // (not shown)
    known("mubi", "MUBI", &["mubi"], None, &[], "mubi.com", // (not shown)
        Some("https://mubi.com/en/search/films?query={}"),
        &[("P7299", MOVIE, "https://mubi.com/films/{}")]),
    known("kanopy", "Kanopy", &["kanopy"], None, &[], "www.kanopy.com", None, // (not shown)
        &[("P7985", None, "https://www.kanopy.com/product/{}")]),
    known("fandango-at-home", "Fandango at Home", &["fandango at home", "fandango at home free"], None, &["US"], "athome.fandango.com", None, // (not shown)
        &[("P7334", MOVIE, "https://athome.fandango.com/content/browse/details/wd/{}")]),
    known("amc-plus", "AMC+", &["amc plus"], None, &[], "www.amcplus.com", None, &[]), // (not shown)
    known("mgm-plus", "MGM+", &["mgm plus"], Some("Q5383759"), &[], "www.mgmplus.com", None, &[]), // (not shown)
    known("starz", "Starz", &["starz"], Some("Q2422698"), &[], "www.starz.com", None, &[]), // (not shown)
    known("shudder", "Shudder", &["shudder"], None, &[], "www.shudder.com", None, &[]), // (not shown)
    known("criterion-channel", "The Criterion Channel", &["criterion channel", "the criterion channel"], None, &[], "www.criterionchannel.com", None, &[]), // (not shown)
    known("britbox", "BritBox", &["britbox"], None, &[], "www.britbox.com", None, &[]), // (not shown)
    known("crave", "Crave", &["crave"], Some("Q1325985"), &["CA"], "www.crave.ca", None, &[]), // (not shown)
    known("bbc-iplayer", "BBC iPlayer", &["bbc iplayer"], Some("Q2557489"), &["GB"], "www.bbc.co.uk", None, &[]), // (not shown)
    known("itvx", "ITVX", &["itvx"], Some("Q5975124"), &["GB"], "www.itv.com", None, &[]), // (not shown)
    known("channel-4", "Channel 4", &["channel 4", "all 4"], Some("Q501070"), &["GB"], "www.channel4.com", None, &[]), // (not shown)
];

pub(super) fn known_by(id: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|known| known.id == id)
}

/// A service's name without what tells its price plans apart: "Netflix Standard with Ads"
/// is `netflix`, "Paramount+ Essential" is `paramount plus`.
fn plain(name: &str) -> String {
    const PLANS: [&str; 7] = ["standard", "basic", "with", "ads", "premium", "essential", "free"]; // (not shown)
    let spelt = name.to_lowercase().replace('+', " plus ");
    let words: Vec<&str> = spelt.split_whitespace().collect();
    // (A service called nothing but such words keeps its name.)
    let kept: Vec<&str> = words.iter().copied().filter(|word| !PLANS.contains(word)).collect();
    if kept.is_empty() {
        words.join(" ")
    } else {
        kept.join(" ")
    }
}

/// A channel somebody pays for inside another service ("MUBI Amazon Channel"): whose
/// service that is. It is opened there, not on the channel's own site, where the person
/// has no account.
fn inside(name: &str) -> Option<&'static str> {
    const ENDS: [(&str, &str); 5] = [
        ("amazon channel", "prime-video"),        // (not shown)
        ("amzon channel", "prime-video"),         // (not shown)
        ("apple tv channel", "apple-tv"),         // (not shown)
        ("roku premium channel", "roku-channel"), // (not shown)
        ("on the roku channel", "roku-channel"),  // (not shown)
    ];
    let name = name.trim().to_lowercase();
    ENDS.iter().find(|(end, _)| name.ends_with(end)).map(|(_, service)| *service)
}

/// What an entry of The Movie Database's list is here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    /// The service's id.
    pub id: String,
    /// What to call it: the service's name, or the channel's own where it is one inside
    /// another service.
    pub name: String,
    pub channel: bool,
}

pub(super) fn entry(number: u32, name: &str) -> Entry {
    let name = name.trim();
    if let Some(service) = inside(name) {
        return Entry { id: service.to_string(), name: name.to_string(), channel: true };
    }
    let said = plain(name);
    match KNOWN.iter().find(|known| known.names.contains(&said.as_str())) {
        Some(known) => Entry { id: known.id.to_string(), name: known.name.to_string(), channel: false },
        None => Entry { id: format!("tmdb-{number}"), name: name.to_string(), channel: false }, // (not shown)
    }
}
