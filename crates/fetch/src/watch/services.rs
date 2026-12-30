//! The streaming services, each a plugin of its own.
//!
//! With a key, which there are in a country is the Streaming Availability API's word
//! (`streaming::services`), so one nobody has heard of here is offered in the country it is
//! in. Without one they are those of `KNOWN` that Wikidata has ids or shows for. What
//! neither has a word for is in `KNOWN` too: where a service's site is, and how to search
//! it.

use super::Kind;
use super::{How, Logo, Paid};
use serde::{Deserialize, Serialize};

/// What every service's plugin id begins with.
pub const PLUGIN: &str = "watch:"; // (not shown)

/// A streaming service there is in the person's country.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Service {
    /// `netflix`, `joyn`.
    pub id: String,
    pub name: String,
    pub logo: Option<Logo>,
    /// What it is at the Streaming Availability API: `None` without a key, and for the few
    /// that are not there. Then a list is of what is known without a key.
    pub there: Option<There>,
    /// It has movies, and shows, as far as is known.
    pub movies: bool,
    pub shows: bool,
    /// Where it comes among the country's services: the smallest first.
    pub order: u32,
}

/// A service at the Streaming Availability API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct There {
    pub id: String,
    /// The ways it has anything at all in this country.
    pub how: Vec<How>,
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

    /// Its films are free for everyone, in every country.
    pub fn is_free_for_everyone(&self) -> bool {
        known_by(&self.id).is_some_and(|known| known.free.is_some())
    }

    /// Is there anything on it that is paid for so? A client offers only those: Netflix
    /// sells nothing by the piece, and Fandango at Home little else. `true` for everything
    /// included where nobody has said.
    pub fn offers(&self, paid: Paid) -> bool {
        match &self.there {
            Some(there) => there.how.iter().any(|how| how.paid() == paid),
            None => paid == Paid::Included,
        }
    }
}

/// A title's page at a service, by an id Wikidata has: the property, the kind it is for
/// (`None` for both), and the address with `{}` for the id.
pub(super) type Exact = (&'static str, Option<Kind>, &'static str);

pub(super) struct Known {
    pub id: &'static str,
    pub name: &'static str,
    /// Its id at the Streaming Availability API, empty for one that is in no country there.
    /// [Read from its published list of 70 countries on 2026-12-29.]
    pub there: &'static str,
    /// Its names at TVmaze, as [`plain`] writes them.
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
    /// Its films are free for everyone, everywhere.
    pub free: Option<Free>,
}

/// How the films of a place that gives them away are known.
#[derive(Clone, Copy)]
pub(super) enum Free {
    /// Wikidata names the film's file at Wikimedia Commons, and says that it is the whole
    /// film.
    Commons,
    /// These: a film's Wikidata item, and its page there with `{}` for this.
    These(&'static [(&'static str, &'static str)], &'static str),
}

/// What Wikidata writes beside a film's file (its property P10) where that is all of it,
/// and not a trailer or a scene: "full video available on Wikimedia Commons".
pub(crate) const WHOLE_FILM: &str = "Q89347362"; // (not shown)

#[allow(clippy::too_many_arguments)] // (A table's columns.)
const fn known(
    id: &'static str,
    name: &'static str,
    there: &'static str,
    names: &'static [&'static str],
    item: Option<&'static str>,
    countries: &'static [&'static str],
    front: &'static str,
    search: Option<&'static str>,
    exact: &'static [Exact],
) -> Known {
    Known { id, name, there, names, item, countries, front, search, exact, free: None }
}

/// A place whose films anyone may see for nothing.
const fn free(
    id: &'static str,
    name: &'static str,
    front: &'static str,
    search: Option<&'static str>,
    films: Free,
) -> Known {
    Known { free: Some(films), ..known(id, name, "", &[], None, &[], front, search, &[]) }
}

const MOVIE: Option<Kind> = Some(Kind::Movie);
const SHOW: Option<Kind> = Some(Kind::Show);

/// The big ones. [The addresses behind the ids are Wikidata's own for each property, read
/// on 2026-12-29.]
#[rustfmt::skip]
pub(super) const KNOWN: &[Known] = &[
    known("netflix", "Netflix", "netflix", &["netflix", "netflix kids"], Some("Q907311"), &[], "www.netflix.com", // (not shown)
        Some("https://www.netflix.com/search?q={}"),
        &[("P1874", None, "https://www.netflix.com/title/{}")]),
    known("prime-video", "Prime Video", "prime", &["amazon prime video", "prime video", "amazon video"], Some("Q4740856"), &[], "www.primevideo.com", // (not shown)
        Some("https://www.primevideo.com/search?phrase={}"),
        &[("P14462", None, "https://www.primevideo.com/detail/{}"), ("P14440", None, "https://www.primevideo.com/detail/{}")]),
    known("disney-plus", "Disney+", "disney", &["disney plus"], Some("Q54958752"), &[], "www.disneyplus.com", None, // (not shown)
        &[("P13902", None, "https://www.disneyplus.com/browse/{}"),
          ("P7595", MOVIE, "https://www.disneyplus.com/movies/wd/{}"),
          ("P7596", SHOW, "https://www.disneyplus.com/series/wp/{}")]),
    known("hbo-max", "HBO Max", "hbo", &["hbo max", "max"], Some("Q65359104"), &[], "www.hbomax.com", None, // (not shown)
        &[("P8298", None, "https://play.hbomax.com/{}")]),
    known("hulu", "Hulu", "hulu", &["hulu"], Some("Q1630304"), &["US"], "www.hulu.com", None, // (not shown)
        &[("P6466", MOVIE, "https://www.hulu.com/movie/{}"), ("P6467", SHOW, "https://www.hulu.com/series/{}")]),
    known("apple-tv", "Apple TV", "apple", &["apple tv", "apple tv plus", "apple tv store", "apple itunes"], Some("Q62446736"), &[], "tv.apple.com", // (not shown)
        Some("https://tv.apple.com/search?term={}"),
        &[("P9586", MOVIE, "https://tv.apple.com/movie/{}"), ("P9751", SHOW, "https://tv.apple.com/show/{}")]),
    known("paramount-plus", "Paramount+", "paramount", &["paramount plus"], Some("Q27903045"), &[], "www.paramountplus.com", None, &[]), // (not shown)
    known("peacock", "Peacock", "peacock", &["peacock", "peacock plus"], Some("Q67765302"), &["US"], "www.peacocktv.com", None, &[]), // (not shown)
    known("crunchyroll", "Crunchyroll", "crunchyroll", &["crunchyroll"], None, &[], "www.crunchyroll.com", // (not shown)
        Some("https://www.crunchyroll.com/search?q={}"),
        &[("P11330", SHOW, "https://www.crunchyroll.com/series/{}")]),
    known("youtube", "YouTube", "", &["youtube"], Some("Q866"), &[], "www.youtube.com/feed/storefront", // (not shown)
        Some("https://www.youtube.com/results?search_query={}"), &[]),
    known("tubi", "Tubi", "tubi", &["tubi", "tubi tv"], None, &[], "tubitv.com", // (not shown)
        Some("https://tubitv.com/search/{}"),
        &[("P7760", MOVIE, "https://tubitv.com/movies/{}"), ("P7761", SHOW, "https://tubitv.com/series/{}")]),
    known("pluto-tv", "Pluto TV", "plutotv", &["pluto tv"], None, &[], "pluto.tv", Some("https://pluto.tv/search?query={}"), &[]), // (not shown)
    known("plex", "Plex", "plex", &["plex", "plex player", "plex channel"], None, &[], "watch.plex.tv", // (not shown)
        Some("https://watch.plex.tv/search?q={}"), &[]),
    known("roku-channel", "The Roku Channel", "roku", &["the roku channel"], None, &[], "therokuchannel.roku.com", None, &[]), // (not shown)
    known("mubi", "MUBI", "mubi", &["mubi"], None, &[], "mubi.com", // (not shown)
        Some("https://mubi.com/en/search/films?query={}"),
        &[("P7299", MOVIE, "https://mubi.com/films/{}")]),
    known("kanopy", "Kanopy", "kanopy", &["kanopy"], None, &[], "www.kanopy.com", None, // (not shown)
        &[("P7985", None, "https://www.kanopy.com/product/{}")]),
    known("fandango-at-home", "Fandango at Home", "fandango", &["fandango at home", "fandango at home free"], None, &["US"], "athome.fandango.com", None, // (not shown)
        &[("P7334", MOVIE, "https://athome.fandango.com/content/browse/details/wd/{}")]),
    known("amc-plus", "AMC+", "amc", &["amc plus"], None, &[], "www.amcplus.com", None, &[]), // (not shown)
    known("mgm-plus", "MGM+", "mgmplus", &["mgm plus"], Some("Q5383759"), &[], "www.mgmplus.com", None, &[]), // (not shown)
    known("starz", "Starz", "starz", &["starz"], Some("Q2422698"), &[], "www.starz.com", None, &[]), // (not shown)
    known("shudder", "Shudder", "shudder", &["shudder"], None, &[], "www.shudder.com", None, &[]), // (not shown)
    known("criterion-channel", "The Criterion Channel", "criterion", &["criterion channel", "the criterion channel"], None, &[], "www.criterionchannel.com", None, &[]), // (not shown)
    known("britbox", "BritBox", "britbox", &["britbox"], None, &[], "www.britbox.com", None, &[]), // (not shown)
    known("crave", "Crave", "crave", &["crave"], Some("Q1325985"), &["CA"], "www.crave.ca", None, &[]), // (not shown)
    known("bbc-iplayer", "BBC iPlayer", "iplayer", &["bbc iplayer"], Some("Q2557489"), &["GB"], "www.bbc.co.uk", None, &[]), // (not shown)
    known("itvx", "ITVX", "itvx", &["itvx"], Some("Q5975124"), &["GB"], "www.itv.com", None, &[]), // (not shown)
    known("channel-4", "Channel 4", "all4", &["channel 4", "all 4"], Some("Q501070"), &["GB"], "www.channel4.com", None, &[]), // (not shown)
    // Old films whose copyright has ended, and new ones given away by those who made them:
    // about 3,100 on 2026-12-29. (The same films as on WikiFlix, a volunteer's site that
    // is made of them. They are opened where they are kept, with their licence beside them.)
    free("wikimedia-commons", "Wikimedia Commons", "commons.wikimedia.org/wiki/Category:Films", // (not shown)
        Some("https://commons.wikimedia.org/w/index.php?title=Special:MediaSearch&type=video&search={}"), Free::Commons),
    // The films the makers of Blender make with it, under CC BY 4.0. [Its pages and their
    // items were looked up on 2026-12-29. Eight more have no item in Wikidata.]
    free("blender-studio", "Blender Studio", "studio.blender.org/films", None, // (not shown)
        Free::These(BLENDERS_FILMS, "https://studio.blender.org/projects/{}/")),
];

const BLENDERS_FILMS: &[(&str, &str)] = &[
    ("Q825197", "elephants-dream"),     // (not shown)
    ("Q282456", "big-buck-bunny"),      // (not shown)
    ("Q925587", "sintel"),              // (not shown)
    ("Q1173161", "tears-of-steel"),     // (not shown)
    ("Q20968125", "cosmos-laundromat"), // (not shown)
    ("Q64221136", "glass-half"),        // (not shown)
    ("Q35250860", "agent-327"),         // (not shown)
    ("Q64215000", "dailydweebs"),       // (not shown)
    ("Q64221221", "hero"),              // (not shown)
    ("Q62770443", "spring"),            // (not shown)
    ("Q95909732", "coffee-run"),        // (not shown)
    ("Q100999451", "sprite-fright"),    // (not shown)
    ("Q115715270", "charge"),           // (not shown)
    ("Q118732564", "wing-it"),          // (not shown)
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

/// The service of this name, as TVmaze writes it.
pub(super) fn called(name: &str) -> Option<&'static Known> {
    let said = plain(name);
    KNOWN.iter().find(|known| known.names.contains(&said.as_str()))
}
